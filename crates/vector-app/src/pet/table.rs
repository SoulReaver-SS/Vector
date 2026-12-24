//! The game of pipes as it stands beside a pet: the hands on it, what moves on it, and how it is
//! drawn. The rules are in `pipes.rs`, the pictures in `pipe_art.rs`.

use std::path::Path;
use std::sync::Arc;

use gpui::{Hsla, SharedString};

use super::paint::{Brush, Column, Draw, Panel, Text, Words};
use super::pipe_art::{self, Fluid, LIDS, PipeArt, Pipes, START_FILL, tile_fill};
use super::pipes::{Board, Cell, End, Play, Tile};
use super::sim::At;
use crate::t;
use crate::theme::ca;

/// Its screen in units, which all that follows is in, and how many pixels one is at full size.
pub const SCREEN: At = (1280., 720.);
const UNIT: f32 = 0.7;

/// Left, top, width and height.
type Area = (f32, f32, f32, f32);
/// Where the film shows, behind the board; anywhere else is the frame.
const FILM: Area = (446., 66., 600., 594.);
const TITLE: Area = (192., 43., 200., 50.);
const TOLD: Area = (196., 126., 186., 344.);
/// The plaque that lets the liquid rush.
const RUSH: Area = (195., 562., 177., 155.);
/// The middle and side of the empty board's picture.
const GRID: (At, f32) = ((742., 362.), 524.);
const PITCH: f32 = 82.4;
/// The sides of a tile's picture and of a lid's, which has room to tumble in.
const TILE: f32 = 142. / 1.5;
const LID: f32 = 230. / 1.5;
/// How large a tile is that no liquid will reach as things are laid.
const SMALL: f32 = 0.75;
const LID_SECS: f32 = 7. / 24.;
const GROW_SECS: f32 = 10. / 24.;
const SLIDE_SECS: f32 = 0.16;

fn within(a: Area, p: At) -> bool {
    p.0 >= a.0 && p.0 < a.0 + a.2 && p.1 >= a.1 && p.1 < a.1 + a.3
}

/// Pixels to a unit at `size` times its full size, in a window that may have less room.
pub fn fit(room: At, size: f32) -> f32 {
    (UNIT * size).min((room.0 - 16.) / SCREEN.0).min((room.1 - 16.) / SCREEN.1)
}

fn kept(at: At, k: f32, room: At) -> At {
    let one = |v: f32, long: f32, room: f32| v.min(room - long * k - 8.).max(8.);
    (one(at.0, SCREEN.0, room.0), one(at.1, SCREEN.1, room.1))
}

/// Its corner by a pet at `pet`, on the side with more room, and where the pet makes way to.
pub fn place(pet: At, gap: f32, k: f32, room: At) -> (At, At) {
    let (w, h) = (SCREEN.0 * k, SCREEN.1 * k);
    let right = pet.0 < room.0 / 2.;
    let at = kept((if right { pet.0 + gap } else { pet.0 - gap - w }, pet.1 - h / 2.), k, room);
    let beside = if right { at.0 - gap } else { at.0 + w + gap };
    (at, (beside, pet.1.clamp(at.1 + h * 0.15, at.1 + h * 0.85)))
}

/// The middle of a tile on a board of `size` a side.
fn middle(size: i32, (r, c): Cell) -> At {
    let first = match size {
        5 => (574.3, 199.3),
        _ => (741.9 - (size - 1) as f32 * PITCH / 2., 363.6 - (size - 1) as f32 * PITCH / 2.),
    };
    (first.0 + c as f32 * PITCH, first.1 + r as f32 * PITCH)
}

fn cell(size: i32, p: At) -> Cell {
    let first = middle(size, (0, 0));
    let along = |v: f32| (v / PITCH + 0.5).floor() as i32;
    (along(p.1 - first.1), along(p.0 - first.0))
}

/// What a tile is in the middle of.
#[derive(Clone, Copy, Default)]
struct Motion {
    shown: bool,
    /// Seconds its lid has been tumbling off.
    lid: Option<f32>,
    /// From [`SMALL`] to its full size, 0 to 1.
    grown: f32,
    /// How far it still is from its place, 1 to 0, and from where.
    away: f32,
    from: At,
}

pub struct Table {
    art: PipeArt,
    told: Arc<Pipes>,
    name: SharedString,
    size: i32,
    /// Its top left corner in the window, and pixels to a unit.
    pub at: At,
    pub k: f32,
    tiles: Vec<Motion>,
    time: f32,
    /// The pointer, in units; the tile in hand follows it.
    mouse: At,
    hand: At,
    holding: bool,
    /// What the pointer is on.
    over: Option<Cell>,
    on_rush: bool,
    /// Where on it the pointer drags it by its frame.
    grip: Option<At>,
    /// The tile a press has just picked up: let go of over another, they swap.
    lifted: Option<Cell>,
}

impl Table {
    /// Reads and sizes the pictures, so it suits a background thread.
    pub fn new(dir: &Path, told: Arc<Pipes>, which: usize, k: f32, scale: f32) -> Result<Self, String> {
        let rules = told.boards.get(which).ok_or("no such board")?; // i18n-exempt: logged only
        let (name, size) = (SharedString::from(rules.name.clone()), rules.size);
        let mut art = pipe_art::load(dir, &told, rules)?;
        warm(&mut art, k, scale);
        let tiles = vec![Motion::default(); (size * size) as usize];
        Ok(Self {
            art,
            told,
            name,
            size,
            at: (0., 0.),
            k,
            tiles,
            time: 0.,
            mouse: (0., 0.),
            hand: (0., 0.),
            holding: false,
            over: None,
            on_rush: false,
            grip: None,
            lifted: None,
        })
    }

    fn units(&self, p: At) -> At {
        ((p.0 - self.at.0) / self.k, (p.1 - self.at.1) / self.k)
    }

    pub fn extent(&self) -> At {
        (SCREEN.0 * self.k, SCREEN.1 * self.k)
    }

    /// Where in the window the liquid is.
    pub fn flow(&self, board: &Board) -> At {
        let p = middle(self.size, board.flow);
        (self.at.0 + p.0 * self.k, self.at.1 + p.1 * self.k)
    }

    /// The pointer is on something it can press.
    pub fn pointing(&self, board: &Board) -> bool {
        board.end.is_none() && !board.rushing && (self.on_rush || self.over.is_some_and(|c| board.on(c)))
    }

    /// Something here is being dragged.
    pub fn dragging(&self) -> bool {
        self.grip.is_some() || self.lifted.is_some()
    }

    /// Where the pointer is now; none outside the window.
    pub fn point(&mut self, p: Option<At>, room: At) {
        if let (Some(p), Some(grip)) = (p, self.grip) {
            self.at = (p.0 - grip.0, p.1 - grip.1);
        }
        self.at = kept(self.at, self.k, room);
        if let Some(p) = p {
            self.mouse = self.units(p);
        }
        self.over = p.map(|_| cell(self.size, self.mouse));
        self.on_rush = p.is_some() && within(RUSH, self.mouse);
    }

    /// A press on the plaque, on a tile, or on the frame, which moves it all.
    pub fn press(&mut self, board: &mut Board, p: At) {
        self.mouse = self.units(p);
        if within(RUSH, self.mouse) {
            board.rush();
        } else if within(FILM, self.mouse) {
            let had = board.held.is_some();
            board.click(cell(self.size, self.mouse));
            self.lifted = board.held.filter(|_| !had);
        } else {
            self.grip = Some((p.0 - self.at.0, p.1 - self.at.1));
        }
    }

    /// Let go of at `p`: a tile dragged onto another swaps with it.
    pub fn release(&mut self, board: &mut Board, p: At) {
        self.grip = None;
        let onto = cell(self.size, self.units(p));
        let dragged = self.lifted.take().is_some_and(|from| board.held == Some(from) && from != onto);
        if dragged && board.on(onto) && board.spot(onto).shown {
            board.click(onto);
        }
    }

    pub fn tick(&mut self, play: &mut Play, dt: f32) {
        // Those that lie open from the start never had a lid.
        let first = self.time == 0.;
        self.time += dt;
        let (size, board) = (self.size, &mut play.board);
        if let Some((held, other)) = board.swapped.take() {
            let (here, there) = (board.index(held), board.index(other));
            (self.tiles[here].away, self.tiles[here].from) = (1., middle(size, other));
            (self.tiles[there].away, self.tiles[there].from, self.tiles[there].grown) = (1., self.hand, 1.);
            self.holding = false;
        }
        if let Some(held) = board.held {
            if !self.holding {
                self.hand = middle(size, held);
            }
            let (to, pace) = match play.aim {
                Some(aim) if play.auto => (middle(size, aim), 14.),
                _ => (self.mouse, 40.),
            };
            // Over the frame it would look lost.
            let half = TILE / 2.;
            let to = (to.0.clamp(FILM.0 + half, FILM.0 + FILM.2 - half), to.1.clamp(FILM.1 + half, FILM.1 + FILM.3 - half));
            let k = (dt * pace).min(1.);
            self.hand = (self.hand.0 + (to.0 - self.hand.0) * k, self.hand.1 + (to.1 - self.hand.1) * k);
        }
        self.holding = board.held.is_some();
        let joined = board.joined();
        for (i, tile) in self.tiles.iter_mut().enumerate() {
            let spot = board.spots[i];
            if spot.shown && !std::mem::replace(&mut tile.shown, spot.shown) {
                tile.lid = (!first).then_some(0.);
            }
            tile.lid = tile.lid.map(|t| t + dt).filter(|t| *t < LID_SECS);
            let large = joined[i] || spot.fill > 0. || board.end.is_some() && board.flow == board.cell(i);
            let more = if large { dt } else { -dt };
            tile.grown = (tile.grown + more / GROW_SECS).clamp(0., 1.);
            tile.away = (tile.away - dt / SLIDE_SECS).max(0.);
        }
    }

    /// The picture of the film to make ready now, if any.
    pub fn film_due(&mut self) -> Option<(Arc<[Vec<u8>]>, usize)> {
        self.art.film.due(self.time)
    }

    pub fn film(&mut self) -> &mut pipe_art::Film {
        &mut self.art.film
    }

    /// Everything of it, back to front, onto `out`.
    pub fn draw(&mut self, play: &Play, scale: f32, out: Vec<Draw>) -> Vec<Draw> {
        let (corner, k, size, board) = (self.at, self.k, self.size, &play.board);
        let on = |p: At| (corner.0 + p.0 * k, corner.1 + p.1 * k);
        let large = |a: Area| (a.2 * k, a.3 * k);
        let ids = self.art.ids;
        let (fluid, film) = (&mut self.art.fluid, &self.art.film);
        let mut brush = Brush { art: &mut self.art.art, scale, out };

        let clear = ca(0, 0, 0, 0.);
        let back = Panel { at: on((FILM.0, FILM.1)), size: large(FILM), radius: 0., color: ca(8, 7, 7, 1.), border: 0., edge: clear };
        brush.out.push(Draw::Panel(back));
        let middle_of = |a: Area| on((a.0 + a.2 / 2., a.1 + a.3 / 2.));
        if let Some(still) = &film.shown {
            brush.put(still.clone(), middle_of(FILM), large(FILM));
        }
        brush.still(ids.grid, on(GRID.0), (GRID.1 * k, GRID.1 * k), 1.);
        brush.still(ids.screen, on((SCREEN.0 / 2., SCREEN.1 / 2.)), (SCREEN.0 * k, SCREEN.1 * k), 1.);

        let side = TILE * k;
        let start = on(middle(size, board.start));
        brush.still(ids.start, start, (side, side), 1.);
        pour(&mut brush, fluid, START_FILL, board.start_fill, start, side);
        brush.still(ids.goal, on(middle(size, board.goal)), (side, side), 1.);

        let lost = board.end.is_some_and(|e| e != End::Win);
        let over = if play.auto { play.aim } else { self.over };
        let over = over.filter(|c| board.on(*c));
        let pointed = over.filter(|_| board.end.is_none() && !board.rushing);
        // The lids that tumble off go over the rest.
        for tumbling in [false, true] {
            for (i, tile) in self.tiles.iter().enumerate().filter(|(_, t)| t.lid.is_some() == tumbling) {
                let (at, spot) = (board.cell(i), board.spots[i]);
                let place = on(middle(size, at));
                let here = pointed == Some(at);
                if lost && board.flow == at {
                    brush.still(ids.lost, place, (side, side), 0.6 + 0.4 * (self.time * 14.).sin());
                } else if here {
                    brush.still(ids.glow, place, (side, side), 0.35);
                }
                let lid = (LID * k, LID * k);
                if !spot.shown {
                    brush.still(ids.lids[0], place, lid, 1.);
                    if here {
                        brush.still(ids.glow, place, (side, side), 0.16);
                    }
                    continue;
                }
                if board.held != Some(at) {
                    let far = tile.away * tile.away;
                    let from = on(tile.from);
                    let place = (place.0 + (from.0 - place.0) * far, place.1 + (from.1 - place.1) * far);
                    let art = ids.tiles[spot.tile as usize];
                    if tile.grown <= 0. {
                        brush.still(art, place, (side * SMALL, side * SMALL), 1.);
                    } else if tile.grown >= 1. {
                        brush.still(art, place, (side, side), 1.);
                    } else {
                        let shown = side * (SMALL + (1. - SMALL) * tile.grown);
                        brush.picture(Some(art), place, side, shown, 0, super::pack::PLAIN, 1.);
                    }
                    if !spot.tile.trap() {
                        pour(&mut brush, fluid, tile_fill(spot.tile, spot.came), spot.fill, place, side);
                    }
                }
                if let Some(t) = tile.lid {
                    let i = (t / LID_SECS * LIDS as f32) as usize;
                    brush.still(ids.lids[i.min(LIDS - 1)], place, lid, 1.);
                }
            }
        }
        if let Some(held) = board.held {
            brush.still(ids.tiles[board.spot(held).tile as usize], on(self.hand), (side, side), 1.);
        }

        let brass = ca(222, 184, 104, 1.);
        let lit = board.rushing || self.on_rush && !play.auto && board.end.is_none();
        let big = (22. * k).max(13.);
        let label = |text: SharedString, a: Area, color: Hsla| {
            let most = a.2 * k * 0.94;
            Draw::Text(Text { at: middle_of(a), text, size: big, bold: true, color, card: Some(clear), most })
        };
        brush.out.push(label(self.name.clone(), TITLE, brass));
        brush.out.push(label(t::pet_pipes_rush(), RUSH, if lit { ca(255, 226, 140, 1.) } else { brass }));
        let (head, text) = self.told.text(about(board, over));
        let small = (16. * k).max(11.);
        brush.out.push(Draw::Column(Column {
            at: on((TOLD.0, TOLD.1)),
            size: large(TOLD),
            head: Words { text: head, size: (19. * k).max(12.), bold: true, color: brass },
            text: Words { text, size: small, bold: false, color: ca(214, 208, 192, 1.) },
            foot: Words {
                text: if play.auto { t::pet_game_auto() } else { t::pet_pipes_keys() },
                size: small,
                bold: false,
                color: ca(150, 148, 140, 1.),
            },
        }));
        brush.out
    }
}

/// Makes ready what it will show: too much to do between two frames.
fn warm(art: &mut PipeArt, k: f32, scale: f32) {
    let ids = art.ids;
    let mut brush = Brush { art: &mut art.art, scale, out: vec![] };
    let mut size = |id: u16, w: f32, h: f32| brush.still(id, (0., 0.), (w * k, h * k), 1.);
    size(ids.screen, SCREEN.0, SCREEN.1);
    size(ids.grid, GRID.1, GRID.1);
    for id in ids.tiles {
        size(id, TILE, TILE);
        size(id, TILE * SMALL, TILE * SMALL);
    }
    let whole = (0..=START_FILL).filter_map(|fill| art.fluid.whole(fill));
    for id in whole.chain([ids.start, ids.goal]) {
        size(id, TILE, TILE);
    }
    for id in ids.lids {
        size(id, LID, LID);
    }
}

/// The liquid in a tile at `at`, filled as far as `level`.
fn pour(brush: &mut Brush, fluid: &mut Fluid, fill: usize, level: f32, at: At, side: f32) {
    if level >= 1. {
        if let Some(id) = fluid.whole(fill) {
            brush.still(id, at, (side, side), 1.);
        }
    } else if level > 0.
        && let Some(image) = fluid.pour(fill, level, (side * brush.scale).round() as u32)
    {
        brush.put(image, at, (side, side));
    }
}

/// What the pack is asked to say: about how it ended, or the tile in hand or pointed at.
fn about(board: &Board, over: Option<Cell>) -> &'static str {
    match board.end {
        Some(End::Win) => return "won",
        Some(End::Spill) => return "spilled",
        Some(End::Alarm) => return "alarmed",
        Some(End::Short) => return "shorted",
        None => {}
    }
    let Some(spot) = board.held.or(over).map(|c| board.spot(c)) else { return "start" };
    match spot.tile {
        _ if !spot.shown => "hidden",
        Tile::Alarm => "alarm",
        Tile::Short => "short",
        t if t.fast() => "fast",
        t if t.slow() => "slow",
        t if t.elbow() => "elbow",
        _ => "straight",
    }
}

#[cfg(test)]
mod tests {
    use super::super::pipes::tests::rules;
    use super::super::sim::Rng;
    use super::*;

    #[test]
    fn a_point_finds_the_tile_it_is_on() {
        for size in 3..=6 {
            for c in [(0, 0), (1, 2), (size - 1, size - 1), (-1, 1), (size, 0)] {
                let p = middle(size, c);
                assert_eq!(cell(size, p), c);
                assert_eq!(cell(size, (p.0 + 40., p.1 - 40.)), c);
            }
            let last = middle(size, (size - 1, size - 1));
            assert!(within(FILM, middle(size, (0, 0))) && within(FILM, last));
        }
    }

    #[test]
    fn it_stands_beside_the_pet_and_inside_the_window() {
        for room in [(1920., 1080.), (900., 600.), (560., 330.)] {
            for pet in [(80., 80.), (room.0 - 80., room.1 / 2.)] {
                let k = fit(room, 1.);
                let (at, beside) = place(pet, 80., k, room);
                assert!(at.0 >= 7.9 && at.1 >= 7.9, "{room:?}");
                assert!(at.0 + SCREEN.0 * k <= room.0 - 7.9 && at.1 + SCREEN.1 * k <= room.1 - 7.9, "{room:?}");
                assert!(beside.0 < at.0 || beside.0 > at.0 + SCREEN.0 * k);
            }
        }
        assert_eq!(fit((1920., 1080.), 1.), UNIT);
    }

    #[test]
    fn it_tells_of_what_is_in_hand_first() {
        let mut b = Board::new(&rules(6), 1., &mut Rng::new(2)).unwrap();
        assert_eq!((about(&b, None), about(&b, Some((2, 2))), about(&b, Some((0, 1)))), ("start", "alarm", "hidden"));
        b.held = Some((0, 0));
        assert_eq!(about(&b, Some((2, 2))), "slow");
        b.end = Some(End::Spill);
        assert_eq!(about(&b, None), "spilled");
    }

    #[test]
    fn units_follow_the_corner() {
        assert_eq!(kept((-50., 900.), 0.5, (800., 600.)), (8., 600. - 360. - 8.));
    }
}
