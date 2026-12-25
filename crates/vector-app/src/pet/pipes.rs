//! The rules of the game of pipes: tiles lie face down on a board, are turned over and swapped, and
//! have to lead a liquid that is already running to its goal. No drawing, no clock: `table.rs` has
//! those.

use serde::Deserialize;

use super::sim::Rng;
use super::sound::Cue;

/// Seconds to turn a tile over, in which nothing else can be done.
const FLIP_SECS: f32 = 0.125;
/// Seconds the liquid takes for a tile once it is let rush.
const RUSH_SECS: f32 = 1. / 24.;
/// Seconds the end of a game shows before the board goes.
const END_SECS: f32 = 1.6;
/// How often a short stings, and how long after each other.
const STINGS: u8 = 3;
const STING_SECS: f32 = 0.35;
/// Seconds between two moves of one that plays by itself.
const MOVE_SECS: f32 = 0.17;
/// Boards dealt before giving up on rules no board can meet.
const DEALS: usize = 2000;

/// Row and column; the liquid's ends lie just outside the board.
pub type Cell = (i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Up, Way::Down, Way::Left, Way::Right];

    pub fn name(self) -> &'static str {
        match self {
            Way::Up => "up",
            Way::Down => "down",
            Way::Left => "left",
            Way::Right => "right",
        }
    }
}

/// What a tile holds. An elbow is named after the corner its bend sits in: `ElbowTr` joins the left
/// side and the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    StraightH,
    StraightV,
    ElbowTr,
    ElbowBr,
    ElbowTl,
    ElbowBl,
    /// The liquid takes longer through it.
    SlowH,
    SlowV,
    /// The liquid is faster from it on.
    FastH,
    FastV,
    Alarm,
    Short,
}

impl Tile {
    pub const ALL: [Tile; 12] = [
        Tile::StraightH,
        Tile::StraightV,
        Tile::ElbowTr,
        Tile::ElbowBr,
        Tile::ElbowTl,
        Tile::ElbowBl,
        Tile::SlowH,
        Tile::SlowV,
        Tile::FastH,
        Tile::FastV,
        Tile::Alarm,
        Tile::Short,
    ];

    /// As in a pack's file names.
    pub fn name(self) -> &'static str {
        match self {
            Tile::StraightH => "straight-h",
            Tile::StraightV => "straight-v",
            Tile::ElbowTr => "elbow-tr",
            Tile::ElbowBr => "elbow-br",
            Tile::ElbowTl => "elbow-tl",
            Tile::ElbowBl => "elbow-bl",
            Tile::SlowH => "slow-h",
            Tile::SlowV => "slow-v",
            Tile::FastH => "fast-h",
            Tile::FastV => "fast-v",
            Tile::Alarm => "alarm",
            Tile::Short => "short",
        }
    }

    /// Ends the game when the liquid gets there, and can't be moved.
    pub fn trap(self) -> bool {
        matches!(self, Tile::Alarm | Tile::Short)
    }

    pub fn slow(self) -> bool {
        matches!(self, Tile::SlowH | Tile::SlowV)
    }

    pub fn fast(self) -> bool {
        matches!(self, Tile::FastH | Tile::FastV)
    }

    pub fn elbow(self) -> bool {
        matches!(self, Tile::ElbowTr | Tile::ElbowBr | Tile::ElbowTl | Tile::ElbowBl)
    }

    /// The tile whose work it does.
    fn plain(self) -> Tile {
        match self {
            Tile::SlowH | Tile::FastH => Tile::StraightH,
            Tile::SlowV | Tile::FastV => Tile::StraightV,
            t => t,
        }
    }

    /// Which way liquid going `way` leaves it; none if it can't come in from there.
    pub fn route(self, way: Way) -> Option<Way> {
        Some(match (self.plain(), way) {
            (Tile::StraightH, Way::Left | Way::Right) | (Tile::StraightV, Way::Up | Way::Down) => way,
            (Tile::ElbowBr, Way::Right) | (Tile::ElbowBl, Way::Left) => Way::Up,
            (Tile::ElbowTr, Way::Right) | (Tile::ElbowTl, Way::Left) => Way::Down,
            (Tile::ElbowBr, Way::Down) | (Tile::ElbowTr, Way::Up) => Way::Left,
            (Tile::ElbowBl, Way::Down) | (Tile::ElbowTl, Way::Up) => Way::Right,
            _ => return None,
        })
    }
}

pub fn step((r, c): Cell, way: Way) -> Cell {
    match way {
        Way::Up => (r - 1, c),
        Way::Down => (r + 1, c),
        Way::Left => (r, c - 1),
        Way::Right => (r, c + 1),
    }
}

fn toward(a: Cell, b: Cell) -> Way {
    if b.0 > a.0 {
        Way::Down
    } else if b.0 < a.0 {
        Way::Up
    } else if b.1 > a.1 {
        Way::Right
    } else {
        Way::Left
    }
}

/// One of a pack's boards.
#[derive(Clone, Debug, Deserialize)]
pub struct Rules {
    pub name: String,
    /// Tiles along a side.
    pub size: i32,
    /// Seconds the liquid takes for the start, for a tile, for a slow one, and for every tile after a
    /// fast one.
    pub first: f32,
    pub normal: f32,
    pub slow: f32,
    pub fast: f32,
    /// Where the liquid comes from and where it has to go.
    pub start: Cell,
    pub goal: Cell,
    /// How many of each tile lie face down.
    pub covered: Vec<(Tile, u16)>,
    /// Those that lie open from the start, by row and column.
    #[serde(default)]
    pub open: Vec<(Tile, i32, i32)>,
    /// How many pets an alarm calls in.
    #[serde(default)]
    pub alarm: usize,
}

impl Rules {
    /// Whether a board can be laid by them at all.
    pub fn sound(&self) -> bool {
        let n = self.size;
        // No more fit where the film shows.
        if !(3..=6).contains(&n) {
            return false;
        }
        let along = |v: i32| (0..n).contains(&v);
        let beside = |(r, c): Cell| (r == -1 || r == n) && along(c) || (c == -1 || c == n) && along(r);
        let apart = self.open.iter().enumerate().all(|(i, a)| self.open[..i].iter().all(|b| (a.1, a.2) != (b.1, b.2)));
        let tiles = self.covered.iter().map(|c| c.1 as usize).sum::<usize>() + self.open.len();
        let speeds = [self.first, self.normal, self.slow, self.fast];
        beside(self.start)
            && beside(self.goal)
            && self.start != self.goal
            && apart
            && self.open.iter().all(|o| along(o.1) && along(o.2))
            && tiles == (n * n) as usize
            && speeds.iter().all(|s| (0.05..=600.).contains(s))
    }

    /// Which side of the board an end of the liquid stands at.
    pub fn side(&self, (r, c): Cell) -> Way {
        if r < 0 {
            Way::Up
        } else if r >= self.size {
            Way::Down
        } else if c < 0 {
            Way::Left
        } else {
            Way::Right
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Win,
    /// It ran out where nothing leads on.
    Spill,
    Alarm,
    Short,
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub tile: Tile,
    pub shown: bool,
    /// How far it is filled, 0 to 1, and which way the liquid was going when it came in.
    pub fill: f32,
    pub came: Way,
}

pub struct Board {
    pub size: i32,
    pub spots: Vec<Spot>,
    pub start: Cell,
    pub goal: Cell,
    pub start_fill: f32,
    /// Where the liquid is now: the start until it reaches the first tile.
    pub flow: Cell,
    pub rushing: bool,
    /// The tile in hand; its place stays empty until it is put down.
    pub held: Option<Cell>,
    pub end: Option<End>,
    /// Two that have just changed places, the one that was in hand first.
    pub swapped: Option<(Cell, Cell)>,
    /// What there is to hear since these were last taken.
    pub cues: Vec<Cue>,
    /// A way through that its tiles can make.
    path: Vec<Cell>,
    way: Way,
    flip: f32,
    tile_secs: f32,
    normal: f32,
    slow: f32,
    fast: f32,
}

impl Board {
    /// `pace` stretches every time in the rules. None when they allow no board with a way through.
    pub fn new(rules: &Rules, pace: f32, rng: &mut Rng) -> Option<Self> {
        if !rules.sound() {
            return None;
        }
        let covered = Spot { tile: Tile::StraightH, shown: false, fill: 0., came: Way::Right };
        let mut b = Self {
            size: rules.size,
            spots: vec![covered; (rules.size * rules.size) as usize],
            start: rules.start,
            goal: rules.goal,
            start_fill: 0.,
            flow: rules.start,
            rushing: false,
            held: None,
            end: None,
            swapped: None,
            cues: vec![],
            path: vec![],
            way: Way::Right,
            flip: 0.,
            tile_secs: rules.first * pace,
            normal: rules.normal * pace,
            slow: rules.slow * pace,
            fast: rules.fast * pace,
        };
        b.way = b.inward(b.start);
        for _ in 0..DEALS {
            if b.lay_path(rules, rng) {
                b.deal(rules, rng);
                if b.solvable() {
                    return Some(b);
                }
            }
        }
        None
    }

    pub fn on(&self, (r, c): Cell) -> bool {
        (0..self.size).contains(&r) && (0..self.size).contains(&c)
    }

    /// Only for a cell that is [`Self::on`] the board.
    pub fn index(&self, (r, c): Cell) -> usize {
        (r * self.size + c) as usize
    }

    pub fn cell(&self, i: usize) -> Cell {
        (i as i32 / self.size, i as i32 % self.size)
    }

    pub fn spot(&self, c: Cell) -> Spot {
        self.spots[self.index(c)]
    }

    /// Into the board, from a spot just outside it.
    pub fn inward(&self, (r, c): Cell) -> Way {
        if r < 0 {
            Way::Down
        } else if r >= self.size {
            Way::Up
        } else if c < 0 {
            Way::Right
        } else {
            Way::Left
        }
    }

    /// Finds a way through: the cheapest, with a random price on every cell. False if it asks for
    /// tiles there aren't.
    fn lay_path(&mut self, rules: &Rules, rng: &mut Rng) -> bool {
        let n = self.spots.len();
        let price: Vec<u32> = (0..n).map(|_| 4 + rng.below(12) as u32).collect();
        let (mut best, mut from, mut done) = (vec![u32::MAX; n], vec![None; n], vec![false; n]);
        for &(tile, r, c) in &rules.open {
            done[self.index((r, c))] = tile.trap();
        }
        let first = step(self.start, self.inward(self.start));
        let last = step(self.goal, self.inward(self.goal));
        best[self.index(first)] = 0;
        loop {
            let Some(at) = (0..n).filter(|&i| !done[i] && best[i] < u32::MAX).min_by_key(|&i| best[i]) else { return false };
            done[at] = true;
            if self.cell(at) == last {
                break;
            }
            for way in Way::ALL {
                let to = step(self.cell(at), way);
                if !self.on(to) {
                    continue;
                }
                let i = self.index(to);
                let cost = best[at] + price[i];
                if !done[i] && cost < best[i] {
                    (best[i], from[i]) = (cost, Some(self.cell(at)));
                }
            }
        }
        let mut path = vec![last];
        let mut at = last;
        while let Some(back) = from[self.index(at)] {
            path.push(back);
            at = back;
        }
        path.reverse();
        self.path = path;
        let mut left = [0usize; 12];
        for &(tile, many) in &rules.covered {
            left[tile.plain() as usize] += many as usize;
        }
        for &(tile, ..) in &rules.open {
            left[tile.plain() as usize] += 1;
        }
        self.enough(left)
    }

    fn deal(&mut self, rules: &Rules, rng: &mut Rng) {
        for s in &mut self.spots {
            s.shown = false;
        }
        for &(tile, r, c) in &rules.open {
            let i = self.index((r, c));
            (self.spots[i].tile, self.spots[i].shown) = (tile, true);
        }
        let mut free: Vec<usize> = (0..self.spots.len()).filter(|&i| !self.spots[i].shown).collect();
        for i in (1..free.len()).rev() {
            free.swap(i, rng.below(i + 1));
        }
        let all = rules.covered.iter().flat_map(|&(tile, many)| std::iter::repeat_n(tile, many as usize));
        let (traps, rest): (Vec<Tile>, Vec<Tile>) = all.partition(|t| t.trap());
        // A trap can't be moved, so it stays off the way through.
        for tile in traps {
            let at = free.iter().position(|&i| !self.path.contains(&self.cell(i))).unwrap_or(0);
            let i = free.swap_remove(at);
            self.spots[i].tile = tile;
        }
        for (i, tile) in free.into_iter().zip(rest) {
            self.spots[i].tile = tile;
        }
    }

    /// The plain tile the way through takes at its `i`th cell.
    fn needed(&self, i: usize) -> Option<Tile> {
        let at = self.path[i];
        let before = if i == 0 { self.start } else { self.path[i - 1] };
        let after = self.path.get(i + 1).copied().unwrap_or(self.goal);
        let fits = |t: &Tile| t.route(toward(before, at)).is_some_and(|out| step(at, out) == after);
        Tile::ALL[..6].iter().copied().find(fits)
    }

    /// Whether these many of each plain tile are enough for the way through.
    fn enough(&self, mut left: [usize; 12]) -> bool {
        (0..self.path.len()).all(|i| {
            let Some(tile) = self.needed(i) else { return false };
            let n = &mut left[tile as usize];
            let some = *n > 0;
            *n = n.saturating_sub(1);
            some
        })
    }

    fn solvable(&self) -> bool {
        let mut left = [0usize; 12];
        for s in &self.spots {
            left[s.tile.plain() as usize] += 1;
        }
        self.enough(left) && self.path.iter().all(|c| !self.spot(*c).tile.trap())
    }

    /// Dry, and not where the liquid is.
    fn free(&self, c: Cell) -> bool {
        self.spot(c).fill <= 0. && self.flow != c
    }

    /// Turns a tile over, picks it up, or swaps it with the one in hand.
    pub fn click(&mut self, c: Cell) {
        if self.end.is_some() || self.rushing || self.turning() {
            return;
        }
        if !self.on(c) || self.held.is_some_and(|h| h == c || !self.spot(c).shown) {
            return self.put_back();
        }
        let i = self.index(c);
        let tile = self.spots[i].tile;
        if !self.spots[i].shown {
            self.spots[i].shown = true;
            self.flip = FLIP_SECS;
            return self.cues.push(match tile {
                Tile::Alarm => Cue::PipesAlarm,
                Tile::Short => Cue::PipesShort,
                _ => Cue::PipesFlip,
            });
        }
        if tile.trap() || !self.free(c) {
            return self.cues.push(Cue::PipesStuck);
        }
        let Some(held) = self.held.take() else {
            self.held = Some(c);
            return self.cues.push(Cue::PipesLift);
        };
        let other = self.index(held);
        self.spots[i].tile = self.spots[other].tile;
        self.spots[other].tile = tile;
        self.swapped = Some((held, c));
        self.cues.push(Cue::PipesSwap);
    }

    /// The tile in hand goes back where it was.
    pub fn put_back(&mut self) {
        self.held = None;
    }

    /// Lets the liquid rush through what is laid.
    pub fn rush(&mut self) {
        if self.end.is_none() {
            self.put_back();
            self.rushing = true;
            self.tile_secs = RUSH_SECS;
        }
    }

    /// Which tiles the liquid has filled, or will as things are laid.
    pub fn joined(&self) -> Vec<bool> {
        let mut on = vec![false; self.spots.len()];
        let (mut at, mut way) = (self.start, self.inward(self.start));
        loop {
            at = step(at, way);
            if !self.on(at) || on[self.index(at)] || !self.spot(at).shown || self.held == Some(at) {
                return on;
            }
            let Some(out) = self.spot(at).tile.route(way) else { return on };
            on[self.index(at)] = true;
            way = out;
        }
    }

    pub fn tick(&mut self, mut dt: f32) {
        self.flip = (self.flip - dt).max(0.);
        while self.end.is_none() && dt > 0. {
            let i = self.on(self.flow).then(|| self.index(self.flow));
            let secs = self.tile_secs;
            let fill = match i {
                Some(i) => &mut self.spots[i].fill,
                None => &mut self.start_fill,
            };
            let need = (1. - *fill) * secs;
            if dt < need {
                *fill += dt / secs;
                return;
            }
            *fill = 1.;
            dt -= need;
            self.enter(step(self.flow, self.way));
        }
    }

    fn finish(&mut self, end: End, cue: Cue) {
        self.end = Some(end);
        self.cues.push(cue);
    }

    fn enter(&mut self, c: Cell) {
        // In a rush they would run together.
        if !self.rushing {
            self.cues.push(Cue::PipesFill);
        }
        self.flow = c;
        if c == self.goal {
            return self.finish(End::Win, Cue::PipesWon);
        }
        if !self.on(c) || self.held == Some(c) {
            return self.finish(End::Spill, Cue::PipesLost);
        }
        let i = self.index(c);
        // One face down takes the liquid as it is.
        (self.spots[i].shown, self.spots[i].came) = (true, self.way);
        let tile = self.spots[i].tile;
        match tile {
            Tile::Alarm => return self.finish(End::Alarm, Cue::PipesHit),
            Tile::Short => return self.finish(End::Short, Cue::PipesHit),
            _ => {}
        }
        let Some(out) = tile.route(self.way) else { return self.finish(End::Spill, Cue::PipesLost) };
        self.way = out;
        if tile.fast() {
            self.normal = self.fast;
        }
        self.tile_secs = if self.rushing {
            RUSH_SECS
        } else if tile.slow() {
            self.slow
        } else {
            self.normal
        };
    }

    /// Nothing can be clicked while a tile turns over.
    pub fn turning(&self) -> bool {
        self.flip > 0.
    }

    /// The next click of someone who knows the way through; none once it is laid.
    pub fn hint(&self) -> Option<Cell> {
        for i in 0..self.path.len() {
            let at = self.path[i];
            let need = self.needed(i)?;
            if !self.free(at) {
                continue;
            }
            let (here, s) = (self.held == Some(at), self.spot(at));
            if s.tile.plain() == need && s.shown && !here {
                continue;
            }
            // Put this one back, turn it over, or swap the one in hand in.
            if here || !s.shown || self.held.is_some() {
                return Some(at);
            }
            // Fetch one that isn't in its place already: a plain one lying open, if there is one.
            let placed = |c: Cell| self.path.iter().position(|p| *p == c).is_some_and(|k| self.needed(k) == Some(need));
            let from = (0..self.spots.len())
                .map(|j| self.cell(j))
                .filter(|c| self.spot(*c).tile.plain() == need && self.free(*c) && !placed(*c))
                .min_by_key(|c| (self.spot(*c).tile != need, !self.spot(*c).shown));
            return Some(from.unwrap_or(at));
        }
        None
    }
}

/// What came of a moment of play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Ended,
    /// The short stings: `true` for the first time.
    Sting(bool),
    /// The end has shown long enough.
    Over(End),
}

/// A board being played, by hand or by itself.
pub struct Play {
    pub board: Board,
    /// It plays by itself.
    pub auto: bool,
    /// What it points at then.
    pub aim: Option<Cell>,
    /// Its pictures are there: it waits for them.
    pub ready: bool,
    /// How many pets its alarm calls in.
    pub alarm: usize,
    wait: f32,
    left: f32,
    stings: u8,
    sting_in: f32,
}

impl Play {
    pub fn new(board: Board, auto: bool, alarm: usize) -> Self {
        Self { board, auto, aim: None, ready: false, alarm, wait: 1.1, left: END_SECS, stings: 0, sting_in: 0.1 }
    }

    pub fn tick(&mut self, dt: f32) -> Option<Turn> {
        if !self.ready {
            return None;
        }
        let Some(end) = self.board.end else {
            if self.auto {
                self.play_itself(dt);
            }
            self.board.tick(dt);
            return self.board.end.map(|_| Turn::Ended);
        };
        self.left -= dt;
        if self.left <= 0. {
            return Some(Turn::Over(end));
        }
        self.sting_in -= dt;
        if end != End::Short || self.stings == STINGS || self.sting_in > 0. {
            return None;
        }
        self.sting_in = STING_SECS;
        self.stings += 1;
        Some(Turn::Sting(self.stings == 1))
    }

    fn play_itself(&mut self, dt: f32) {
        self.wait -= dt;
        if self.wait > 0. || self.board.turning() {
            return;
        }
        self.wait = MOVE_SECS;
        match self.board.hint() {
            // It moves there first.
            Some(c) if self.aim != Some(c) => self.aim = Some(c),
            Some(c) => self.board.click(c),
            None => {
                self.aim = None;
                self.board.rush();
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A board like those packs have: in at the left, out at the bottom.
    pub fn rules(size: i32) -> Rules {
        let elbows = [(Tile::ElbowTr, 5), (Tile::ElbowBr, 4), (Tile::ElbowTl, 4), (Tile::ElbowBl, 5)];
        let mut covered = elbows.to_vec();
        covered.extend([(Tile::Alarm, 2), (Tile::Short, 1)]);
        let straight = (size * size) as u16 - 21 - 2;
        covered.extend([(Tile::StraightH, straight / 2), (Tile::StraightV, straight - straight / 2)]);
        Rules {
            name: "one".into(),
            size,
            first: 8.,
            normal: 5.,
            slow: 9.,
            fast: 2.,
            start: (1, -1),
            goal: (size, size - 2),
            covered,
            open: vec![(Tile::SlowV, 0, 0), (Tile::Alarm, 2, 2)],
            alarm: 2,
        }
    }

    fn board(size: i32, seed: u64) -> (Board, Rng) {
        let mut rng = Rng::new(seed);
        (Board::new(&rules(size), 1., &mut rng).unwrap(), rng)
    }

    /// The board with this tile where the liquid comes in.
    fn meets(tile: Tile) -> Board {
        let (mut b, _) = board(6, 3);
        let first = step(b.start, b.inward(b.start));
        let i = b.index(first);
        b.spots[i].tile = tile;
        b.rush();
        b.tick(5.);
        b
    }

    #[test]
    fn whoever_knows_the_way_wins_every_board() {
        for seed in 1..300 {
            let (mut b, _) = board(if seed % 2 == 0 { 5 } else { 6 }, seed);
            let mut clicks = 0;
            while let Some(c) = b.hint() {
                b.click(c);
                b.tick(0.13);
                clicks += 1;
                assert!(clicks < 200 && b.end.is_none(), "seed {seed}");
            }
            assert!(b.path.iter().all(|c| b.joined()[b.index(*c)]), "seed {seed}");
            b.rush();
            b.tick(5.);
            assert_eq!(b.end, Some(End::Win), "seed {seed}");
        }
    }

    #[test]
    fn every_tile_is_dealt_and_the_traps_stay_off_the_way() {
        for seed in 1..60 {
            let (b, _) = board(6, seed);
            let r = rules(6);
            for t in Tile::ALL {
                let dealt = r.covered.iter().filter(|c| c.0 == t).map(|c| c.1 as usize).sum::<usize>();
                let open = r.open.iter().filter(|o| o.0 == t).count();
                assert_eq!(b.spots.iter().filter(|s| s.tile == t).count(), dealt + open, "{t:?}");
            }
            assert!(b.spot((2, 2)).shown && b.spot((2, 2)).tile == Tile::Alarm);
            assert_eq!(b.spots.iter().filter(|s| s.shown).count(), 2);
            assert!(b.path.iter().all(|c| !b.spot(*c).tile.trap()));
        }
    }

    #[test]
    fn each_way_to_lose() {
        // In from the left: an upright pipe leads nowhere.
        for (tile, end) in [(Tile::StraightV, End::Spill), (Tile::Alarm, End::Alarm), (Tile::Short, End::Short)] {
            let b = meets(tile);
            assert_eq!((b.end, b.flow), (Some(end), (1, 0)), "{tile:?}");
            assert_eq!(b.cues.len(), 1);
        }
    }

    #[test]
    fn tiles_turn_over_then_swap_and_traps_stay() {
        let (mut b, _) = board(6, 9);
        let plain: Vec<Cell> = (0..36).map(|i| b.cell(i)).filter(|c| !b.spot(*c).tile.trap() && !b.spot(*c).shown).take(3).collect();
        let (one, two, three) = (plain[0], plain[1], plain[2]);
        for c in [one, two] {
            b.click(c);
            assert!(b.spot(c).shown);
            b.click(c);
            assert!(b.held.is_none(), "still turning");
            b.tick(0.2);
        }
        let tiles = (b.spot(one).tile, b.spot(two).tile);
        b.click(one);
        assert_eq!(b.held, Some(one));
        b.click(two);
        assert_eq!((b.swapped.take(), b.held), (Some((one, two)), None));
        assert_eq!((b.spot(two).tile, b.spot(one).tile), tiles);
        // One face down can't be swapped with: the one in hand goes back.
        b.click(one);
        b.click(three);
        assert!(b.swapped.is_none() && b.held.is_none() && !b.spot(three).shown);
        b.cues.clear();
        b.click((2, 2));
        assert_eq!((b.held, b.cues.as_slice()), (None, &[Cue::PipesStuck][..]));
    }

    #[test]
    fn the_liquid_keeps_time() {
        let (mut b, _) = board(6, 4);
        for (c, tile) in [(0, Tile::StraightH), (1, Tile::SlowH), (2, Tile::FastH), (3, Tile::StraightH)] {
            let i = b.index((1, c));
            b.spots[i].tile = tile;
        }
        // The start, a tile, a slow one, and two after a fast one.
        for (secs, at) in [(8., 0), (5., 1), (9., 2), (2., 3), (2., 4)] {
            b.tick(secs - 0.05);
            assert_eq!(b.flow, if at == 0 { (1, -1) } else { (1, at - 1) });
            b.tick(0.1);
            assert_eq!(b.flow, (1, at));
            let i = b.index((1, at));
            b.spots[i].fill = 0.;
        }
    }

    #[test]
    fn it_can_play_by_itself_and_shows_how_it_ended() {
        let (b, _) = board(6, 11);
        let mut p = Play::new(b, true, 0);
        assert!(p.tick(100.).is_none() && p.board.start_fill == 0., "without its pictures");
        p.ready = true;
        let turns: Vec<Turn> = (0..60 * 40).filter_map(|_| p.tick(1. / 60.)).take(2).collect();
        assert_eq!(turns, [Turn::Ended, Turn::Over(End::Win)]);

        let mut p = Play::new(meets(Tile::Short), false, 0);
        p.ready = true;
        let turns: Vec<Turn> = (0..60 * 3).filter_map(|_| p.tick(1. / 60.)).take(4).collect();
        assert_eq!(turns, [Turn::Sting(true), Turn::Sting(false), Turn::Sting(false), Turn::Over(End::Short)]);
    }

    #[test]
    fn rules_that_make_no_board_are_refused() {
        assert!(rules(6).sound() && rules(5).sound());
        let bad: [fn(&mut Rules); 7] = [
            |r| r.size = 90,
            |r| r.covered.clear(),
            |r| r.start = (-1, -1),
            |r| r.goal = r.start,
            |r| r.open[1] = (Tile::Alarm, 0, 0),
            |r| r.open[0] = (Tile::SlowV, 6, 0),
            |r| r.normal = 0.,
        ];
        for (i, spoil) in bad.iter().enumerate() {
            let mut r = rules(6);
            spoil(&mut r);
            assert!(!r.sound(), "{i}");
        }
        // Walled in: sound, but no way through.
        let mut r = rules(6);
        r.open = vec![(Tile::Alarm, 1, 0), (Tile::SlowV, 0, 0)];
        assert!(r.sound() && Board::new(&r, 1., &mut Rng::new(1)).is_none());
    }

    #[test]
    fn liquid_leaves_a_tile_the_way_it_can_come_back() {
        let back = |w| match w {
            Way::Up => Way::Down,
            Way::Down => Way::Up,
            Way::Left => Way::Right,
            Way::Right => Way::Left,
        };
        for t in Tile::ALL {
            let ways: Vec<Way> = Way::ALL.into_iter().filter(|w| t.route(*w).is_some()).collect();
            assert_eq!(ways.len(), if t.trap() { 0 } else { 2 }, "{t:?}");
            for w in ways {
                assert_eq!(t.route(back(t.route(w).unwrap())), Some(back(w)), "{t:?}");
            }
        }
    }
}
