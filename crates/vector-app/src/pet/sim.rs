//! What a pet does: a state machine in window coordinates, fed the pointer and ticked by the
//! drawing. It draws and plays nothing and reads no clock, so tests can run it.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::demo::{self, Step};
use super::edge::{self, Track};
use super::game::{Game, Stop};
use super::pipes::{Board, End, Play, Rules, Turn};
use super::sound::Cue;

pub const HEALTH: u8 = 6;
/// Distances and speeds below are for a pet drawn this wide, and follow its size.
pub const DRAWN: f32 = 180.;
const STEP: f32 = 1. / 60.;
/// Two clicks this close together are shots; a single one asks to win it over.
const CLICK_SECS: f32 = 0.38;
/// For this long after a shot, every click is another.
const SHOTS_SECS: f32 = 1.3;
/// A busy chat calls it over this often at most.
const GLANCE_SECS: f32 = 15.;
/// A pointer left alone this long is no longer worth a visit.
const POINTER_SECS: f32 = 90.;
/// The smallest window a board of pipes can be played in.
const ROOMY: At = (560., 330.);
/// How often one called in comes for the pointer, how long it stays at most, and how long what it
/// did shows once it has left.
const VISITS: u8 = 2;
const STAY_SECS: f32 = 45.;
const TRACES_SECS: f32 = 10.;
/// How much faster everything goes in the demo.
const REEL: f32 = 1.8;

pub type At = (f32, f32);

pub fn apart(a: At, b: At) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Patrol,
    Hover,
    /// Beside its owner's pointer.
    Escort,
    /// Over to where something happened.
    Look,
    Alert,
    Approach,
    Attack,
    /// On its way somewhere, and not to be distracted.
    Leave,
    /// Out of the window to change bodies.
    Off,
    Held,
    Thrown,
    /// Gone until the next one comes.
    Down,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weapon {
    /// Its searchlight is all it has.
    #[default]
    None,
    Gun,
    Rockets,
    Laser,
    Arc,
}

/// What a body can do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Traits {
    pub weapon: Weapon,
    /// Never goes for the pointer, and needs no winning over.
    pub ally: bool,
    /// Can't be shot down, unless [`Habits::frail`].
    pub tough: bool,
    /// Harder to win over.
    pub hard: bool,
    /// Its pictures could not be read.
    pub broken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prey {
    Pointer,
    Spot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Play this, at this much of its own volume.
    Cue(Cue, f32),
    Loop(Cue),
    Stop(Cue),
    /// Get this body's pictures, then call [`Sim::fetched`].
    Fetch(usize),
    /// It has this body now; `true` when it changed in plain sight.
    Wear(usize, bool),
    /// A bullet, to there.
    Round(At),
    /// A rocket, to there, bending this far off the straight line.
    Rocket(At, f32),
    Burn(At),
    /// An arc, to this far from where it aims.
    Zap(At),
    /// It was shot there; `false` when that did it no harm.
    Struck(At, bool),
    Bounced,
    Destroyed(At),
    /// Won over, or let go.
    Sides(bool),
    /// An ally, asked to be won over.
    Friend,
    /// The game stings: from where its needle is.
    Shock(f32),
    /// Get the pictures of this one of the pack's boards, then call [`Sim::dealt`].
    Board(usize),
    /// The board stings, from the tile the liquid is in.
    Sting,
    /// So many more are called in: [`Sim::called`].
    Call(usize),
}

/// How often it picks a fight by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Temper {
    /// Not even when it is shot.
    Never,
    Calm,
    #[default]
    Normal,
    Fierce,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    pub temper: Temper,
    pub at_pointer: bool,
    pub at_spots: bool,
    /// Minutes between changes of body; at 0 it changes only when a new one comes.
    pub change_every: u32,
    pub on_the_spot: bool,
    /// It keeps just inside the window's edges, away from the pointer.
    pub edges: bool,
    /// Which of them: [`edge::TOP`] and the rest.
    pub sides: u8,
    /// How wide a berth it gives the pointer there, and how often it moves: 0 to 2.
    pub berth: u8,
    pub restless: u8,
    pub edge_attacks: bool,
    /// Winning it over takes a game.
    pub game: bool,
    /// Which one, where its pack has both: 0 the needle, 1 the pipes, 2 either.
    pub kind: u8,
    /// Which of the pack's boards; any when there is none here.
    pub board: Option<u8>,
    /// How fast its liquid flows: 0 to 2.
    pub flow: u8,
    /// What an alarm calls in: 0 none, 1 one, 2 as many as the board says.
    pub alarm: u8,
    /// Even a tough body can be shot down.
    pub frail: bool,
    /// Seconds its lights blink before the demo.
    pub countdown: u32,
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            temper: Temper::Normal,
            at_pointer: true,
            at_spots: true,
            change_every: 4,
            on_the_spot: false,
            edges: false,
            sides: edge::TOP | edge::BOTTOM | edge::LEFT | edge::RIGHT,
            berth: 1,
            restless: 1,
            edge_attacks: false,
            game: true,
            kind: 0,
            board: Some(3),
            flow: 1,
            alarm: 1,
            frail: false,
            countdown: 10,
        }
    }
}

/// xorshift64*: enough for wandering, and the same walk for the same seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (self.next() >> 40) as f32 / (1u64 << 24) as f32 * (b - a)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() >> 33) as usize % n }
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.between(0., 1.) < p
    }

    /// Somewhere within `r` of `p`.
    pub fn near(&mut self, p: At, r: f32) -> At {
        let (sin, cos) = self.between(0., std::f32::consts::TAU).sin_cos();
        let d = r * self.between(0., 1.).sqrt();
        (p.0 + cos * d, p.1 + sin * d)
    }
}

/// Why it looks for another place at the edges.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    Settle,
    /// Only for a clearly better one.
    Check,
    Flee,
    Wander,
}

/// Its way round the edges.
#[derive(Default)]
struct Perch {
    route: Vec<At>,
    at: usize,
    fleeing: bool,
    /// All on the sim's clock.
    until: f32,
    look_again: f32,
    replan: f32,
    caught: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Until {
    Time,
    Calm,
    There,
    Worn,
    Played,
}

struct Reel {
    steps: VecDeque<Step>,
    until: Until,
    left: f32,
    calm: f32,
    /// Its idle voice has been heard once, which is enough for a minute this full.
    said: bool,
    blink: f32,
}

/// What one called in is here for: it comes for the pointer a few times, then leaves for good.
#[derive(Default)]
struct Errand {
    visits: u8,
    next: f32,
    over: bool,
}

pub struct Sim {
    pub at: At,
    pub v: At,
    pub mode: Mode,
    pub health: u8,
    /// Won over: it follows its owner's pointer and leaves it alone.
    pub ours: bool,
    pub aim: At,
    /// How far its searchlight has come up, 0 to 1.
    pub lit: f32,
    /// Its laser is on.
    pub beam: bool,
    /// Which way it faces: -1 left, 0 the front, 1 right.
    pub heading: f32,
    /// Degrees clockwise.
    pub tilt: f32,
    pub game: Option<Game>,
    pub pipes: Option<Play>,
    /// Those its pack has.
    pub boards: Vec<Rules>,
    pub habits: Habits,
    pub rng: Rng,
    pub body: usize,
    /// The bodies it changes between by itself.
    pub rota: Vec<usize>,
    /// It has a searchlight to look with.
    pub scans: bool,
    pub clock: f32,
    bodies: Vec<Traits>,
    /// How it is drawn against [`DRAWN`].
    k: f32,
    room: At,
    goal: At,
    in_mode: f32,
    hover_for: f32,
    right: bool,
    front: bool,
    prey: Prey,
    /// How long the pointer it is after has been gone.
    lost: f32,
    shots: u32,
    shot_in: f32,
    burst_left: f32,
    burn_in: f32,
    jingle_in: f32,
    gun: bool,
    attack_in: f32,
    chatter_in: f32,
    change_in: f32,
    glance_from: f32,
    pointer: Option<At>,
    pointer_v: At,
    pointer_moved: f32,
    /// The body it changes to once its pictures are there.
    coming: Option<usize>,
    ready: bool,
    /// Change where it is as soon as they are.
    here: bool,
    /// How long it stays gone.
    down_for: f32,
    /// Still on its way in from outside.
    entering: bool,
    grab: At,
    hold: At,
    slow_for: f32,
    bumped: f32,
    clicked: Option<f32>,
    last_shot: f32,
    perch: Perch,
    reel: Option<Reel>,
    errand: Option<Errand>,
    left: f32,
    events: Vec<Event>,
}

impl Sim {
    /// Gone at first: it comes once the pictures of the body it picked are there.
    pub fn new(room: At, side: f32, bodies: Vec<Traits>, rota: Vec<usize>, habits: Habits, seed: u64) -> Self {
        let mut s = Self {
            at: (room.0 / 2., -side),
            v: (0., 0.),
            mode: Mode::Down,
            health: HEALTH,
            ours: false,
            aim: (0., 0.),
            lit: 0.,
            beam: false,
            heading: 0.,
            tilt: 0.,
            game: None,
            pipes: None,
            boards: vec![],
            habits,
            rng: Rng::new(seed),
            body: 0,
            rota,
            scans: true,
            clock: 0.,
            bodies,
            k: side / DRAWN,
            room,
            goal: (0., 0.),
            in_mode: 0.,
            hover_for: 2.,
            right: false,
            front: true,
            prey: Prey::Spot,
            lost: 0.,
            shots: 0,
            shot_in: 0.,
            burst_left: 0.,
            burn_in: 0.,
            jingle_in: 0.,
            gun: false,
            attack_in: 20.,
            chatter_in: 10.,
            change_in: 0.,
            glance_from: 0.,
            pointer: None,
            pointer_v: (0., 0.),
            pointer_moved: -POINTER_SECS,
            coming: None,
            ready: false,
            here: false,
            down_for: 0.,
            entering: false,
            grab: (0., 0.),
            hold: (0., 0.),
            slow_for: 0.,
            bumped: -1.,
            clicked: None,
            last_shot: -SHOTS_SECS,
            perch: Perch::default(),
            reel: None,
            errand: None,
            left: 0.,
            events: vec![],
        };
        s.change_in = s.change_wait();
        s.fetch_next();
        s
    }

    /// One an alarm calls in, with this body. It can be shot down, but not won over.
    pub fn called(room: At, side: f32, bodies: Vec<Traits>, body: usize, seed: u64) -> Self {
        let habits = Habits { temper: Temper::Never, change_every: 0, frail: true, ..Default::default() };
        let mut s = Self::new(room, side, bodies, vec![body], habits, seed);
        s.down_for = 0.1;
        s.errand = Some(Errand { next: 0.5, ..Default::default() });
        s
    }

    /// One called in comes for nobody any more.
    pub fn dismiss(&mut self) {
        if let Some(e) = &mut self.errand {
            e.visits = VISITS;
        }
    }

    /// One called in has left, and so has all it did here.
    pub fn gone(&self) -> bool {
        self.errand.as_ref().is_some_and(|e| e.over) && self.in_mode > TRACES_SECS
    }

    /// A game is on.
    pub fn playing(&self) -> bool {
        self.game.is_some() || self.pipes.is_some()
    }

    pub fn resize(&mut self, room: At, side: f32) {
        if room != self.room {
            self.perch.route.clear();
        }
        self.room = room;
        self.k = side / DRAWN;
    }

    pub fn traits(&self) -> Traits {
        self.bodies.get(self.body).copied().unwrap_or_default()
    }

    /// Whether it is about at all.
    pub fn up(&self) -> bool {
        self.mode != Mode::Down
    }

    pub fn attacking(&self) -> bool {
        matches!(self.mode, Mode::Alert | Mode::Approach | Mode::Attack)
    }

    /// Going about its own business.
    fn calm(&self) -> bool {
        matches!(self.mode, Mode::Patrol | Mode::Hover | Mode::Escort)
    }

    fn free(&self) -> bool {
        self.calm() || matches!(self.mode, Mode::Leave | Mode::Look)
    }

    /// Keeping to the edges, out of the way.
    pub fn at_edges(&self) -> bool {
        self.habits.edges && !self.ours && self.reel.is_none()
    }

    pub fn in_demo(&self) -> bool {
        self.reel.is_some()
    }

    /// Whether its lights are on: they blink before the demo, faster at the end.
    pub fn blink(&self) -> bool {
        let left = self.reel.as_ref().map_or(0., |r| r.blink);
        left <= 0. || (self.clock * if left > 2. { 4. } else { 10. }) as u32 % 2 == 0
    }

    pub fn bob(&self) -> f32 {
        if self.mode == Mode::Held { 0. } else { (self.clock * 2.3).sin() * 5. * self.k }
    }

    /// Where its laser lands: it wavers about its aim.
    pub fn burning(&self) -> At {
        let k = self.k;
        (self.aim.0 + (self.clock * 7.).sin() * 14. * k, self.aim.1 + (self.clock * 5.3).cos() * 9. * k)
    }

    /// Whether it can go for the pointer, or for a spot in the window, when told to.
    pub fn can_attack(&self) -> (bool, bool) {
        let t = self.traits();
        let armed = self.up() && (t.weapon != Weapon::None || self.scans);
        (armed && !t.ally && !self.ours, armed)
    }

    /// Runs `dt` seconds in fixed steps. `pointer` is where the mouse is, when it is about.
    pub fn tick(&mut self, dt: f32, pointer: Option<At>) -> Vec<Event> {
        let dt = dt.clamp(0., 0.25);
        if let (Some(was), Some(is)) = (self.pointer, pointer) {
            if was != is {
                self.pointer_moved = self.clock;
            }
            if dt > 0. {
                let k = (dt * 8.).min(1.);
                self.pointer_v.0 += ((is.0 - was.0) / dt - self.pointer_v.0) * k;
                self.pointer_v.1 += ((is.1 - was.1) / dt - self.pointer_v.1) * k;
            }
        } else {
            self.pointer_v = (0., 0.);
            if pointer.is_some() {
                self.pointer_moved = self.clock;
            }
        }
        self.pointer = pointer;
        self.left += dt;
        while self.left >= STEP {
            self.left -= STEP;
            self.step();
        }
        std::mem::take(&mut self.events)
    }

    fn step(&mut self) {
        self.clock += STEP;
        self.in_mode += STEP;
        if self.clicked.is_some_and(|at| self.clock - at > CLICK_SECS) {
            self.clicked = None;
            self.win_over();
        }
        if self.here && self.ready && self.up() {
            self.change_here();
        }
        self.direct();
        self.think();
        self.fly();
    }

    fn cue(&mut self, cue: Cue, level: f32) {
        self.events.push(Event::Cue(cue, level));
    }

    /// Its small talk, which the demo hears once.
    fn say(&mut self, cue: Cue) {
        if let Some(r) = &mut self.reel
            && std::mem::replace(&mut r.said, true)
        {
            return;
        }
        self.cue(cue, 1.);
    }

    fn go(&mut self, mode: Mode) {
        self.mode = mode;
        self.in_mode = 0.;
    }

    fn leave(&mut self, to: At) {
        self.goal = to;
        self.go(Mode::Leave);
    }

    /// Back to what it does when nothing else is going on.
    fn rest(&mut self) {
        let to = self.somewhere();
        if self.ours { self.go(Mode::Escort) } else { self.leave(to) }
    }

    fn pace(&self) -> f32 {
        if self.reel.as_ref().is_some_and(|r| r.blink <= 0.) { REEL } else { 1. }
    }

    /// `p` kept `margin` inside the window, or in its middle when that is too small.
    fn kept(&self, p: At, margin: f32) -> At {
        let one = |v: f32, room: f32| v.clamp(margin.min(room / 2.), (room - margin).max(room / 2.));
        (one(p.0, self.room.0.max(1.)), one(p.1, self.room.1.max(1.)))
    }

    fn somewhere(&mut self) -> At {
        if self.at_edges() {
            return self.best_perch();
        }
        let p = (self.rng.between(0., self.room.0), self.rng.between(0., self.room.1));
        self.kept(p, 110. * self.k)
    }

    // Changing bodies.

    fn change_wait(&mut self) -> f32 {
        match self.habits.change_every {
            0 => f32::MAX,
            m => m as f32 * 60. * self.rng.between(0.85, 1.15),
        }
    }

    /// One of its rota, another than `not` where there is one.
    fn pick(&mut self, not: Option<usize>) -> Option<usize> {
        let sound = |i: &usize| self.bodies.get(*i).is_some_and(|b| !b.broken);
        let mut all: Vec<usize> = self.rota.iter().copied().filter(sound).collect();
        if all.is_empty() {
            all = (0..self.bodies.len()).filter(sound).collect();
        }
        let others: Vec<usize> = all.iter().copied().filter(|i| Some(*i) != not).collect();
        let from = if others.is_empty() { all } else { others };
        let i = self.rng.below(from.len());
        from.get(i).copied()
    }

    fn fetch(&mut self, body: usize) {
        self.coming = Some(body);
        self.ready = false;
        self.here = false;
        self.events.push(Event::Fetch(body));
    }

    fn fetch_next(&mut self) {
        let next = if self.reel.is_some() { Some(0) } else { self.pick(None) };
        if let Some(next) = next {
            self.fetch(next);
        }
    }

    /// The pictures asked for came, or can't be read.
    pub fn fetched(&mut self, body: usize, fine: bool) {
        if !fine && let Some(b) = self.bodies.get_mut(body) {
            b.broken = true;
        }
        if self.coming != Some(body) {
            return;
        }
        if fine {
            self.ready = true;
            return;
        }
        self.coming = None;
        self.here = false;
        if self.mode == Mode::Down {
            self.fetch_next();
        }
    }

    /// Changes to `body` now, or to any other of its rota.
    pub fn change(&mut self, body: Option<usize>) {
        let Some(to) = body.or_else(|| self.pick(Some(self.body))) else { return };
        if to == self.body && self.coming.is_none() || self.mode == Mode::Off {
            return;
        }
        if self.attacking() {
            self.end_attack(false);
        }
        self.quit_game();
        self.fetch(to);
        if self.mode == Mode::Down {
            return;
        }
        if self.habits.on_the_spot || !self.free() {
            self.here = true;
        } else {
            self.fly_off();
        }
    }

    /// Out over the nearest edge, the bottom one aside.
    fn fly_off(&mut self) {
        let off = 320. * self.k;
        let (x, y) = self.at;
        let (left, right) = (x, self.room.0 - x);
        self.goal = if y <= left.min(right) {
            (x, -off)
        } else if left <= right {
            (-off, y)
        } else {
            (self.room.0 + off, y)
        };
        self.go(Mode::Off);
        self.cue(Cue::Go, 0.9);
    }

    fn wear(&mut self, seen: bool) {
        self.ready = false;
        self.here = false;
        if let Some(to) = self.coming.take() {
            self.body = to;
            self.events.push(Event::Wear(to, seen));
        }
    }

    fn change_here(&mut self) {
        self.wear(true);
        self.cue(Cue::Change, 1.);
        self.say(Cue::Chatter);
        if self.attacking() && self.reel.is_none() {
            self.end_attack(false);
        }
    }

    /// In from above the window.
    fn arrive(&mut self) {
        let first = self.down_for == 0.;
        self.wear(false);
        let (w, k) = (self.room.0, self.k);
        self.at = (self.rng.between(w * 0.25, w * 0.75), -160. * k);
        self.v = (0., 260. * k);
        (self.health, self.ours, self.tilt, self.entering) = (HEALTH, false, 0., true);
        let to = self.somewhere();
        self.leave(to);
        if !first {
            self.cue(Cue::Arrive, 1.);
        }
    }

    // Clicks, and what comes of them.

    pub fn click(&mut self, p: At) {
        if !self.up() || self.reel.is_some() {
            return;
        }
        if self.playing() {
            return self.stop_needle();
        }
        if self.errand.is_some() {
            return self.shoot_at(p);
        }
        if self.clock - self.last_shot < SHOTS_SECS {
            self.shoot_at(p);
        } else if self.clicked.take().is_some() {
            self.shoot_at(p);
            self.shoot_at(p);
        } else {
            self.clicked = Some(self.clock);
        }
    }

    fn shoot_at(&mut self, p: At) {
        if !self.up() {
            return;
        }
        self.last_shot = self.clock;
        self.cue(Cue::Hit, 1.);
        if self.traits().tough && !self.habits.frail {
            return self.events.push(Event::Struck(p, false));
        }
        self.health -= 1;
        self.events.push(Event::Struck(p, true));
        self.v.0 += if self.at.0 > p.0 { 170. } else { -170. } * self.k;
        self.v.1 -= 60. * self.k;
        match self.health {
            0 => return self.destroy(),
            4 => self.cue(Cue::Grab, 1.),
            1..=3 => self.cue(Cue::Sputter, 0.9),
            _ => {}
        }
        if self.habits.temper != Temper::Never && self.reel.is_none() {
            self.lock_on(Some(Prey::Pointer));
        }
    }

    pub fn destroy(&mut self) {
        if !self.up() {
            return;
        }
        self.weapons_down(false);
        self.quit_game();
        self.clicked = None;
        self.lit = 0.;
        self.events.push(Event::Destroyed((self.at.0, self.at.1 + self.bob())));
        self.cue(Cue::Explode, 1.);
        self.cue(Cue::Destroyed, 1.);
        self.down_for = if self.reel.is_some() { 2.2 } else { 7. };
        self.go(Mode::Down);
        match &mut self.errand {
            Some(e) => e.over = true,
            None => self.fetch_next(),
        }
    }

    /// What a single click asks for: the game, or its end of the deal at once.
    fn win_over(&mut self) {
        if matches!(self.mode, Mode::Down | Mode::Off) || self.playing() {
            return;
        }
        if self.traits().ally && !self.ours {
            self.say(Cue::Chatter);
            self.events.push(Event::Friend);
        } else if self.ours || !self.habits.game {
            self.switch_sides();
        } else {
            self.start_game(false);
        }
    }

    /// What its menu does: no game asked for.
    pub fn change_sides(&mut self) {
        let busy = matches!(self.mode, Mode::Down | Mode::Off) || self.reel.is_some() || self.playing();
        if !busy && !self.traits().ally {
            self.switch_sides();
        }
    }

    fn switch_sides(&mut self) {
        if self.attacking() {
            self.end_attack(false);
        }
        self.ours = !self.ours;
        self.events.push(Event::Sides(self.ours));
        if self.ours {
            self.cue(Cue::Tame, 1.);
            self.cue(Cue::Change, 0.8);
        } else {
            self.cue(Cue::Free, 1.);
        }
        if !matches!(self.mode, Mode::Held | Mode::Thrown) {
            self.rest();
        }
    }

    fn start_game(&mut self, auto: bool) {
        if self.attacking() {
            self.end_attack(false);
        }
        let pipes = match self.habits.kind {
            0 => false,
            1 => true,
            _ => self.rng.chance(0.5),
        };
        let roomy = self.room.0 >= ROOMY.0 && self.room.1 >= ROOMY.1;
        if !(pipes && roomy && self.start_pipes(auto)) {
            self.start_needle(auto);
        }
    }

    /// Lays one of the pack's boards; false when it has none.
    fn start_pipes(&mut self, auto: bool) -> bool {
        let many = self.boards.len();
        let i = match self.habits.board {
            Some(b) => (b as usize).min(many.saturating_sub(1)),
            None => self.rng.below(many),
        };
        let Some(rules) = self.boards.get(i) else { return false };
        // Seconds to a tile, so more is slower.
        let pace = [1.5, 1., 1. / 1.5][self.habits.flow.min(2) as usize];
        let Some(board) = Board::new(rules, pace, &mut self.rng) else { return false };
        let alarm = if self.habits.alarm < 2 { rules.alarm.min(self.habits.alarm as usize) } else { rules.alarm };
        self.pipes = Some(Play::new(board, auto, alarm));
        self.goal = self.at;
        self.cue(Cue::PipesOn, 1.);
        self.events.push(Event::Board(i));
        true
    }

    /// The board's pictures are there, and there is room for it at `beside`; or they can't be read.
    pub fn dealt(&mut self, beside: Option<At>) {
        let Some(p) = &mut self.pipes else { return };
        if let Some(at) = beside {
            p.ready = true;
            self.goal = at;
            return self.events.push(Event::Loop(Cue::PipesFlow));
        }
        let auto = p.auto;
        self.quit_game();
        self.start_needle(auto);
    }

    fn start_needle(&mut self, auto: bool) {
        self.game = Some(Game::new(self.traits().hard, auto, &mut self.rng));
        self.cue(Cue::GameOn, 1.);
        self.events.push(Event::Loop(Cue::Game));
    }

    /// The one key either game has: it stops the needle, or lets the liquid rush.
    pub fn press_on(&mut self) {
        match &mut self.pipes {
            Some(p) if p.ready && !p.auto => p.board.rush(),
            _ => self.stop_needle(),
        }
    }

    pub fn stop_needle(&mut self) {
        if let Some(g) = &mut self.game
            && let Some(stop) = g.stop(&mut self.rng)
        {
            self.stopped(stop);
        }
    }

    fn stopped(&mut self, stop: Stop) {
        self.cue(Cue::GameStop, 1.);
        if stop == Stop::Sting {
            let needle = self.game.as_ref().map_or(0.5, |g| g.needle);
            self.events.push(Event::Shock(needle));
            self.cue(Cue::ZapHit, 1.3);
            self.cue(Cue::Grab, 0.8);
        }
    }

    pub fn quit_game(&mut self) {
        if self.game.take().is_some() {
            self.events.push(Event::Stop(Cue::Game));
        }
        if self.pipes.take().is_some() {
            self.events.push(Event::Stop(Cue::PipesFlow));
        }
    }

    fn play_pipes(&mut self) {
        let k = self.k;
        let to = self.kept(self.goal, 60. * k);
        self.steer(to, 300. * k, 140. * k);
        self.front = self.speed() < 60. * k;
        let Some(p) = &mut self.pipes else { return };
        let turn = p.tick(STEP);
        let alarm = p.alarm;
        for cue in std::mem::take(&mut p.board.cues) {
            self.cue(cue, 1.);
        }
        match turn {
            None => {}
            Some(Turn::Ended) => {
                self.events.push(Event::Stop(Cue::PipesFlow));
                self.cue(Cue::PipesStop, 1.);
            }
            Some(Turn::Sting(first)) => {
                self.events.push(Event::Sting);
                self.cue(Cue::ZapHit, 1.);
                if first {
                    self.cue(Cue::Grab, 0.8);
                }
            }
            Some(Turn::Over(end)) => {
                self.quit_game();
                match end {
                    End::Win if !self.ours => self.switch_sides(),
                    End::Win | End::Short => {}
                    End::Alarm | End::Spill => {
                        if end == End::Alarm && alarm > 0 {
                            self.events.push(Event::Call(alarm));
                        }
                        self.come_for_it();
                    }
                }
            }
        }
    }

    /// A game was lost: it goes for the pointer, or at least says so.
    fn come_for_it(&mut self) {
        if !self.lock_on(Some(Prey::Pointer)) {
            self.cue(Cue::Lock, 0.85);
        }
    }

    fn play(&mut self) {
        if matches!(self.mode, Mode::Held | Mode::Thrown | Mode::Down) {
            return self.quit_game();
        }
        if self.pipes.is_some() {
            return self.play_pipes();
        }
        self.steer(self.at, 0., 1.);
        self.front = true;
        let Some(g) = &mut self.game else { return };
        match g.tick(STEP, &mut self.rng) {
            Err(None) => {}
            Err(Some(stop)) => self.stopped(stop),
            Ok(won) => {
                self.quit_game();
                if won {
                    self.cue(Cue::GameWon, 1.);
                    if !self.ours {
                        self.switch_sides();
                    }
                } else {
                    self.cue(Cue::GameLost, 1.);
                    self.come_for_it();
                }
            }
        }
    }

    /// Picked up at `p`.
    pub fn grab(&mut self, p: At) {
        if !self.up() || self.reel.is_some() {
            return;
        }
        self.clicked = None;
        if self.attacking() {
            self.end_attack(false);
        }
        self.here |= self.mode == Mode::Off;
        self.grab = (p.0 - self.at.0, p.1 - self.at.1);
        self.hold = p;
        self.entering = false;
        self.go(Mode::Held);
        self.cue(Cue::Grab, 1.);
    }

    pub fn carry(&mut self, p: At) {
        self.hold = (p.0.clamp(0., self.room.0.max(0.)), p.1.clamp(0., self.room.1.max(0.)));
    }

    /// Let go of: it flies on as it was moving.
    pub fn throw(&mut self) {
        if self.mode != Mode::Held {
            return;
        }
        let (speed, top) = (self.speed(), 1700. * self.k);
        if speed > top {
            self.v = (self.v.0 * top / speed, self.v.1 * top / speed);
        }
        self.slow_for = 0.;
        self.go(Mode::Thrown);
        if speed > 300. {
            self.cue(Cue::Sputter, 1.);
        }
    }

    /// Something happened at `p`: fly over and look, unless it is busy or keeping to itself.
    pub fn glance(&mut self, p: At) {
        let idle = matches!(self.mode, Mode::Patrol | Mode::Hover) && !self.playing();
        if idle && !self.habits.edges && self.reel.is_none() && self.clock >= self.glance_from {
            self.glance_from = self.clock + GLANCE_SECS;
            self.aim = p;
            self.go(Mode::Look);
        }
    }

    // Attacks.

    fn attack_wait(&mut self) -> f32 {
        let (a, b) = match self.habits.temper {
            Temper::Calm => (70., 140.),
            Temper::Fierce => (10., 25.),
            Temper::Normal | Temper::Never => (30., 75.),
        };
        self.rng.between(a, b)
    }

    pub fn attack(&mut self, prey: Prey) {
        self.attack_in = self.attack_wait();
        self.lock_on(Some(prey));
    }

    /// Goes for `want`, or for what its habits allow. Whether it found something.
    fn lock_on(&mut self, want: Option<Prey>) -> bool {
        let t = self.traits();
        if !self.free() || self.playing() || (t.weapon == Weapon::None && !self.scans) {
            return false;
        }
        let pointer = self.pointer.filter(|_| !self.ours && !t.ally);
        let pointer = match want {
            Some(Prey::Pointer) => pointer,
            Some(Prey::Spot) => None,
            None => pointer.filter(|_| self.habits.at_pointer && self.clock - self.pointer_moved < POINTER_SECS),
        };
        let spots = want == Some(Prey::Spot) || want.is_none() && self.habits.at_spots;
        let pointer = pointer.filter(|_| !spots || self.clock - self.pointer_moved < 5. && self.rng.chance(0.5));
        let (w, h) = self.room;
        (self.prey, self.aim) = match pointer {
            Some(p) => (Prey::Pointer, p),
            None if spots => (Prey::Spot, (self.rng.between(w * 0.1, w * 0.9), self.rng.between(h * 0.15, h * 0.9))),
            None => return false,
        };
        self.lit = 0.;
        self.lost = 0.;
        self.go(Mode::Alert);
        self.cue(if self.prey == Prey::Pointer { Cue::Lock } else { Cue::LockSpot }, 1.);
        true
    }

    /// Keeps its aim on what it is after; false once that is gone.
    fn track(&mut self) -> bool {
        if self.prey == Prey::Pointer {
            match self.pointer {
                Some(p) => {
                    self.lost = 0.;
                    let k = (STEP * 4.).min(1.);
                    self.aim.0 += (p.0 - self.aim.0) * k;
                    self.aim.1 += (p.1 - self.aim.1) * k;
                }
                None => self.lost += STEP,
            }
            if self.lost > 3. {
                self.end_attack(false);
                return false;
            }
        }
        self.right = self.aim.0 > self.at.0;
        self.front = (self.aim.0 - self.at.0).abs() < 40. * self.k;
        true
    }

    fn stand_off(&self) -> At {
        let d = self.k
            * match self.traits().weapon {
                Weapon::Rockets => 340.,
                Weapon::Arc => 150.,
                _ => 270.,
            };
        let side = if self.at.0 < self.aim.0 { -1. } else { 1. };
        self.kept((self.aim.0 + side * d, self.aim.1 - d * 0.6), 100. * self.k)
    }

    fn open_fire(&mut self) {
        self.go(Mode::Attack);
        let reel = self.reel.is_some();
        let more = self.habits.temper == Temper::Fierce;
        let rng = &mut self.rng;
        match self.bodies[self.body].weapon {
            Weapon::None => self.burst_left = if reel { 1.1 } else { rng.between(2., 3.2) },
            Weapon::Rockets => {
                self.shots = if reel { 1 } else { 2 + rng.below(if more { 4 } else { 3 }) as u32 };
                self.shot_in = 0.2;
            }
            Weapon::Laser => {
                self.shots = if reel { 1 } else { 1 + rng.below(2) as u32 };
                self.shot_in = 0.2;
            }
            Weapon::Arc => {
                self.shots = if reel { 2 } else { 3 + rng.below(3) as u32 };
                self.shot_in = 0.15;
            }
            Weapon::Gun => {
                self.shots = if reel { 16 } else { 14 + rng.below(if more { 26 } else { 14 }) as u32 };
                self.shot_in = 0.25;
            }
        }
    }

    fn recoil(&mut self, by: f32) {
        self.v.0 -= if self.aim.0 > self.at.0 { by } else { -by } * self.k;
    }

    fn fire(&mut self) {
        let reel = self.reel.is_some();
        let k = self.k;
        // How long after its last shot it is done.
        let mut after = 0.;
        self.shot_in -= STEP;
        let due = self.shot_in <= 0. && self.shots > 0;
        match self.traits().weapon {
            Weapon::None => {
                self.burst_left -= STEP;
                if self.burst_left > 0. {
                    return;
                }
                return self.end_attack(true);
            }
            Weapon::Gun => {
                after = if reel { 0.3 } else { 0.6 };
                if due {
                    if !self.gun {
                        self.gun = true;
                        self.jingle_in = 0.;
                        self.events.push(Event::Loop(Cue::Gun));
                    }
                    self.jingle_in -= 0.08;
                    if self.jingle_in <= 0. {
                        self.jingle_in = 0.75;
                        self.cue(Cue::Jingle, 1.);
                    }
                    let to = self.rng.near(self.aim, 28. * k);
                    self.events.push(Event::Round(to));
                    self.recoil(6.);
                    self.shots -= 1;
                    self.shot_in = (self.shot_in + 0.08).max(0.);
                    if self.shots == 0 {
                        self.stop_gun(true);
                    }
                }
            }
            Weapon::Rockets => {
                // Until the last one has landed.
                after = if reel { 0.7 } else { 1.2 };
                if due {
                    let to = self.rng.near(self.aim, 18. * k);
                    let bend = self.rng.between(-60., 60.) * k;
                    self.events.push(Event::Rocket(to, bend));
                    self.cue(Cue::Rocket, 1.);
                    self.recoil(40.);
                    self.shots -= 1;
                    self.shot_in = 0.85;
                }
            }
            Weapon::Laser if self.beam => {
                self.burst_left -= STEP;
                self.burn_in -= STEP;
                if self.burn_in <= 0. {
                    self.burn_in = 0.1;
                    self.events.push(Event::Burn(self.burning()));
                }
                if self.burst_left <= 0. {
                    self.stop_beam(true);
                    self.shot_in = if reel { 0.15 } else { self.rng.between(0.5, 0.9) };
                }
                return;
            }
            Weapon::Laser => {
                if due {
                    self.shots -= 1;
                    self.beam = true;
                    self.burn_in = 0.;
                    self.burst_left = if reel { 1.2 } else { self.rng.between(1.4, 2.4) };
                    self.cue(Cue::LaserOn, 1.);
                    self.events.push(Event::Loop(Cue::Laser));
                    return;
                }
            }
            Weapon::Arc => {
                after = if reel { 0.25 } else { 0.6 };
                if due {
                    let off = self.rng.near((0., 0.), 10. * k);
                    self.events.push(Event::Zap(off));
                    self.cue(Cue::Zap, 1.);
                    self.cue(Cue::ZapHit, 1.);
                    self.shots -= 1;
                    self.shot_in = if reel { 0.35 } else { self.rng.between(0.45, 0.7) };
                }
            }
        }
        if self.shots == 0 && self.shot_in < -after {
            self.end_attack(true);
        }
    }

    fn stop_gun(&mut self, tail: bool) {
        if std::mem::take(&mut self.gun) {
            self.events.push(Event::Stop(Cue::Gun));
            if tail {
                self.cue(Cue::GunEnd, 1.);
            }
        }
    }

    fn stop_beam(&mut self, tail: bool) {
        if std::mem::take(&mut self.beam) {
            self.events.push(Event::Stop(Cue::Laser));
            if tail {
                self.cue(Cue::LaserOff, 1.);
            }
        }
    }

    fn weapons_down(&mut self, tail: bool) {
        self.stop_beam(false);
        self.stop_gun(tail);
    }

    fn end_attack(&mut self, done: bool) {
        self.weapons_down(true);
        self.lit = 0.;
        if done {
            let near = |p: At| apart(self.aim, p) < 70. * self.k;
            let got = self.traits().weapon != Weapon::None && (self.prey == Prey::Spot || self.pointer.is_some_and(near));
            self.say(if got { Cue::GotIt } else { Cue::LostIt });
        }
        self.attack_in = self.attack_wait();
        self.rest();
    }

    // Moving.

    fn speed(&self) -> f32 {
        self.v.0.hypot(self.v.1)
    }

    fn steer(&mut self, to: At, top: f32, arrive: f32) {
        let pace = self.pace();
        let (dx, dy) = (to.0 - self.at.0, to.1 - self.at.1);
        let d = dx.hypot(dy);
        let want = if d < 0.5 { 0. } else { top * pace * (d / arrive).min(1.) / d };
        let (ax, ay) = (dx * want - self.v.0, dy * want - self.v.1);
        let a = ax.hypot(ay);
        let most = 900. * self.k * STEP * pace;
        let k = if a > most { most / a } else { 1. };
        self.v.0 += ax * k;
        self.v.1 += ay * k;
    }

    fn idle(&mut self) {
        let edges = self.at_edges();
        self.chatter_in -= STEP;
        if self.chatter_in <= 0. {
            let (a, b) = if edges { (60., 150.) } else { (18., 45.) };
            self.chatter_in = self.rng.between(a, b);
            self.cue(Cue::Chatter, if edges { 0.6 } else { 1. });
        }
        if self.habits.temper != Temper::Never && (!edges || self.habits.edge_attacks) {
            self.attack_in -= STEP;
            if self.attack_in <= 0. {
                self.attack_in = self.attack_wait();
                self.lock_on(None);
            }
        }
        self.change_in -= STEP;
        if self.change_in <= 0. {
            self.change_in = self.change_wait();
            if self.calm() && self.rota.len() > 1 {
                self.change(None);
            }
        }
    }

    /// Its wait for the next change starts over, for when how often that is was changed.
    pub fn rewind(&mut self) {
        self.change_in = self.change_wait();
        self.attack_in = self.attack_wait();
        self.perch = Perch::default();
        if self.calm() && !self.ours {
            self.go(Mode::Patrol);
            self.goal = self.somewhere();
        }
    }

    /// Flown out of the window.
    fn outside(&self) -> bool {
        let far = 110. * self.k;
        self.at.0 < -far || self.at.1 < -far || self.at.0 > self.room.0 + far
    }

    /// What one called in does besides flying. True once it is gone.
    fn run_errand(&mut self) -> bool {
        let Some(mut e) = self.errand.take() else { return false };
        let settled = self.calm() || self.mode == Mode::Leave && self.in_mode > 0.8;
        if self.mode == Mode::Off && (self.outside() || self.in_mode > 8.) {
            e.over = true;
            self.go(Mode::Down);
        } else if !settled {
            e.next = self.clock + 0.4;
        } else if self.clock >= e.next {
            let more = e.visits < VISITS && self.clock < STAY_SECS;
            if more && self.lock_on(Some(Prey::Pointer)) {
                e.visits += 1;
            } else if more && self.pointer.is_none() {
                e.next = self.clock + 0.5;
            } else {
                self.fly_off();
            }
        }
        let over = e.over;
        self.errand = Some(e);
        over
    }

    fn think(&mut self) {
        if self.playing() {
            return self.play();
        }
        if self.errand.is_some() && self.run_errand() {
            return;
        }
        if self.calm() && self.reel.is_none() {
            self.idle();
        }
        let k = self.k;
        match self.mode {
            Mode::Patrol if self.at_edges() => self.along_edges(),
            Mode::Patrol => {
                self.steer(self.goal, 210. * k, 140. * k);
                if apart(self.at, self.goal) < 30. * k {
                    self.go(Mode::Hover);
                    self.hover_for = self.rng.between(1.5, 5.);
                }
            }
            Mode::Hover if self.at_edges() => self.perched(),
            Mode::Hover => {
                self.goal = self.kept(self.goal, 60. * k);
                self.steer(self.goal, 40. * k, 60. * k);
                self.front |= self.in_mode > 1.2;
                if self.in_mode > self.hover_for {
                    self.goal = self.somewhere();
                    self.go(Mode::Patrol);
                    if self.rng.chance(0.4) {
                        self.cue(Cue::Go, 0.65);
                    }
                }
            }
            Mode::Escort => match self.pointer {
                Some(p) => {
                    let side = if self.at.0 < p.0 { -1. } else { 1. };
                    let to = self.kept((p.0 + side * 170. * k, p.1 - 150. * k), 100. * k);
                    self.steer(to, 360. * k, 160. * k);
                    self.front = self.v.0.abs() < 40. * k && self.clock - self.pointer_moved > 1.5;
                }
                None => self.steer(self.at, 0., 1.),
            },
            Mode::Look => {
                let to = self.kept((self.aim.0, self.aim.1 - 140. * k), 100. * k);
                self.steer(to, 270. * k, 140. * k);
                self.right = self.aim.0 > self.at.0;
                self.front = (self.aim.0 - self.at.0).abs() < 40. * k;
                if self.in_mode > 4.5 {
                    self.rest();
                }
            }
            Mode::Alert => {
                self.steer(self.at, 0., 1.);
                if self.track() {
                    self.lit = (self.in_mode / 0.4).min(1.);
                    if self.in_mode > 0.9 / self.pace() {
                        self.go(Mode::Approach);
                    }
                }
            }
            Mode::Approach => {
                if self.track() {
                    let to = self.stand_off();
                    self.steer(to, 400. * k, 120. * k);
                    if apart(self.at, to) < 60. * k || self.in_mode > 3.5 / self.pace() {
                        self.open_fire();
                    }
                }
            }
            Mode::Attack => {
                if self.track() {
                    let to = self.stand_off();
                    self.steer(to, 160. * k, 120. * k);
                    self.lit = 0.6;
                    self.fire();
                }
            }
            Mode::Leave => {
                self.goal = self.kept(self.goal, 60. * k);
                self.steer(self.goal, 270. * k, 140. * k);
                if apart(self.at, self.goal) < 40. * k {
                    self.go(if self.ours { Mode::Escort } else { Mode::Hover });
                    // In the demo it waits for its next cue.
                    self.hover_for = if self.reel.is_some() { 999. } else { self.rng.between(1., 3.) };
                }
            }
            Mode::Off => {
                self.steer(self.goal, 340. * k, 10.);
                // Its new body may still be on its way, or never come.
                if self.outside() && (self.ready || self.coming.is_none()) || self.in_mode > 8. {
                    if self.ready {
                        self.wear(false);
                        self.say(Cue::Chatter);
                    }
                    self.coming = None;
                    self.entering = true;
                    self.rest();
                }
            }
            Mode::Held => {
                let to = (self.hold.0 - self.grab.0, self.hold.1 - self.grab.1);
                let keep = 0.6f32.powf(STEP * 32.);
                self.v.0 = self.v.0 * keep + (to.0 - self.at.0) / STEP * (1. - keep);
                self.v.1 = self.v.1 * keep + (to.1 - self.at.1) / STEP * (1. - keep);
                self.at = to;
            }
            Mode::Thrown => {}
            Mode::Down => {
                if self.in_mode > self.down_for && self.ready {
                    self.arrive();
                }
            }
        }
    }

    fn fly(&mut self) {
        let k = self.k;
        if self.mode == Mode::Down {
            return;
        }
        if self.mode == Mode::Thrown {
            self.tumble();
        }
        if self.mode != Mode::Held {
            self.at.0 += self.v.0 * STEP;
            self.at.1 += self.v.1 * STEP;
        }
        let kept = self.kept(self.at, 60. * k);
        if self.entering {
            self.entering = kept != self.at;
        } else if !matches!(self.mode, Mode::Off | Mode::Held) {
            // The window can shrink from under it.
            self.at = kept;
        }
        // It turns through the front view toward where it goes, or what it aims at.
        if !self.attacking() && self.mode != Mode::Look && self.v.0.abs() > 60. * k && self.mode != Mode::Thrown && self.game.is_none() {
            self.right = self.v.0 > 0.;
            self.front = false;
        }
        let want = match (self.front, self.right) {
            (true, _) => 0.,
            (_, true) => 1.,
            _ => -1.,
        };
        self.heading += (want - self.heading).clamp(-4. * STEP, 4. * STEP);
        if self.mode == Mode::Thrown {
            self.tilt += self.v.0 * 0.25 * STEP;
        } else {
            self.tilt = (self.tilt + 180.).rem_euclid(360.) - 180.;
            let bank = (self.v.0 / (320. * k) * 16.).clamp(-18., 18.);
            self.tilt += (bank - self.tilt) * STEP * 5.;
        }
    }

    fn tumble(&mut self) {
        let k = self.k;
        self.v.1 += 600. * STEP;
        let drag = (-1.1 * STEP * self.pace()).exp();
        self.v = (self.v.0 * drag, self.v.1 * drag);
        let (lo, m) = (70. * k, (self.room.0 - 70. * k, self.room.1 - 70. * k));
        let mut hit = false;
        for (at, v, hi) in [(&mut self.at.0, &mut self.v.0, m.0), (&mut self.at.1, &mut self.v.1, m.1)] {
            if *at < lo && *v < 0. || *at > hi && *v > 0. {
                *at = if *v < 0. { lo } else { hi };
                *v *= -0.55;
                hit = true;
            }
        }
        if hit && self.speed() > 200. && self.clock - self.bumped > 0.15 {
            self.bumped = self.clock;
            self.events.push(Event::Bounced);
            self.cue(Cue::Bump, 1.);
        }
        self.slow_for = if self.speed() < 110. * k { self.slow_for + STEP } else { 0. };
        if self.slow_for > 0.35 / self.pace() || self.in_mode > 12. {
            self.cue(Cue::Go, 1.);
            self.rest();
        }
    }

    // Keeping to the edges.

    fn track_round(&self) -> Track {
        Track::new(self.room, 78. * self.k)
    }

    /// How near the pointer may come.
    fn berth(&self) -> f32 {
        let wide = [150., 240., 360.][self.habits.berth.min(2) as usize] + 60. * self.k;
        wide.min(self.room.0.min(self.room.1) * 0.35)
    }

    /// Where the pointer will be in about a third of a second.
    fn pointer_ahead(&self) -> Option<At> {
        let p = self.pointer?;
        let (x, y) = (self.pointer_v.0 * 0.35, self.pointer_v.1 * 0.35);
        let k = (350. / x.hypot(y).max(1.)).min(1.);
        Some((p.0 + x * k, p.1 + y * k))
    }

    /// The pointer is near, or heading here. One that is on it has caught it, and it holds still.
    fn threatened(&mut self) -> bool {
        let (Some(p), Some(ahead)) = (self.pointer, self.pointer_ahead()) else { return false };
        let body = (self.at.0, self.at.1 + self.bob());
        if apart(body, p) < 80. * self.k {
            self.perch.caught = self.clock + 1.5;
            return false;
        }
        self.clock >= self.perch.caught && (apart(body, p) < self.berth() || apart(body, ahead) < self.berth() * 0.85)
    }

    /// How much it would be in the way at `p`.
    fn bother(&self, p: At) -> f32 {
        self.pointer.map_or(0., |m| 0.8 * (1. - apart(p, m) / (self.berth() * 2.2)).max(0.))
    }

    fn perches(&self, track: &Track) -> Vec<f32> {
        let sides = if self.habits.sides == 0 { u8::MAX } else { self.habits.sides };
        track.spots(sides, 110. * self.k)
    }

    fn best_perch(&mut self) -> At {
        let track = self.track_round();
        let mut best = (f32::MAX, self.at);
        for u in self.perches(&track) {
            let p = track.at(u);
            let cost = self.bother(p) + self.rng.between(0., 0.05);
            if cost < best.0 {
                best = (cost, p);
            }
        }
        best.1
    }

    /// Picks a place and a way round to it that keeps clear of the pointer.
    fn plan(&mut self, why: Why) -> bool {
        let track = self.track_round();
        let from = track.nearest(self.at);
        let berth = self.berth();
        let pointers = self.pointer.zip(self.pointer_ahead());
        let mut best: Option<(f32, Vec<At>)> = None;
        for u in self.perches(&track) {
            let p = track.at(u);
            if why == Why::Wander && apart(p, self.at) < 260. * self.k {
                continue;
            }
            let mut spot = self.bother(p) + self.rng.between(0., if why == Why::Wander { 0.35 } else { 0.04 });
            if pointers.is_some_and(|(m, ahead)| apart(p, m) < berth * 1.3 || apart(p, ahead) < berth) {
                spot += 3.;
            }
            for clockwise in [true, false] {
                let (mut way, far) = track.route(from, u, clockwise);
                if apart(self.at, track.at(from)) > 30. * self.k {
                    way.insert(0, track.at(from));
                }
                let clear = pointers.map_or(f32::MAX, |(m, ahead)| {
                    edge::clearance(self.at, &way, m).min(edge::clearance(self.at, &way, ahead) * 1.15)
                });
                let cost = spot + 0.25 * far / track.length() + 1.4 * (1. - clear / berth.max(1.)).max(0.);
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, way));
                }
            }
        }
        let Some((cost, way)) = best else { return false };
        if why == Why::Check && self.bother(self.at) - 0.15 - cost < 0.3 {
            return false;
        }
        self.goal = way.last().copied().unwrap_or(self.at);
        (self.perch.route, self.perch.at, self.perch.fleeing) = (way, 0, why == Why::Flee);
        self.go(Mode::Patrol);
        true
    }

    fn along_edges(&mut self) {
        let k = self.k;
        let Some(&to) = self.perch.route.get(self.perch.at) else {
            if !self.plan(Why::Settle) {
                self.go(Mode::Hover);
            }
            return;
        };
        let last = self.perch.at + 1 == self.perch.route.len();
        let near = apart(self.at, to);
        self.steer(to, if self.perch.fleeing { 330. } else { 150. } * k, if last { 150. } else { 110. } * k);
        if last && near < 22. * k {
            self.goal = to;
            self.perch.route.clear();
            self.perch.fleeing = false;
            return self.go(Mode::Hover);
        }
        if !last && near < 45. * k {
            self.perch.at += 1;
        }
        if self.clock >= self.perch.replan && self.threatened() {
            let rest = &self.perch.route[self.perch.at..];
            if self.pointer.is_some_and(|p| edge::clearance(self.at, rest, p) < self.berth() * 0.9) {
                self.perch.replan = self.clock + 0.5;
                self.plan(Why::Flee);
            }
        }
    }

    fn perched(&mut self) {
        let k = self.k;
        self.steer(self.goal, 40. * k, 60. * k);
        self.front |= self.in_mode > 1.2;
        let track = self.track_round();
        let stray = apart(self.goal, track.at(track.nearest(self.goal))) > 40. * k;
        if stray && self.clock >= self.perch.caught {
            self.plan(Why::Settle);
        } else if self.threatened() {
            self.plan(Why::Flee);
        } else if self.clock >= self.perch.look_again {
            self.perch.look_again = self.clock + 1.5;
            if !self.plan(Why::Check) && self.clock >= self.perch.until {
                let (a, b) = [(100., 200.), (35., 80.), (12., 28.)][self.habits.restless.min(2) as usize];
                let first = self.perch.until == 0.;
                self.perch.until = self.clock + self.rng.between(a, b);
                if !first {
                    self.plan(Why::Wander);
                }
            }
        }
    }

    // The demo.

    pub fn start_demo(&mut self) {
        if self.reel.is_some() {
            return;
        }
        if self.attacking() {
            self.end_attack(false);
        }
        self.quit_game();
        (self.ours, self.health, self.clicked) = (false, HEALTH, None);
        self.reel = Some(Reel {
            steps: demo::reel(&self.bodies, self.habits.countdown as f32),
            until: Until::Calm,
            left: 25.,
            calm: 0.,
            said: false,
            blink: 0.,
        });
        if self.mode == Mode::Down {
            self.down_for = 0.;
        } else if matches!(self.mode, Mode::Held | Mode::Escort) {
            self.rest();
        }
    }

    pub fn stop_demo(&mut self) {
        if self.reel.take().is_none() {
            return;
        }
        self.quit_game();
        self.ours = false;
        if self.attacking() {
            self.end_attack(false);
        } else if matches!(self.mode, Mode::Hover | Mode::Escort) {
            self.rest();
        }
        self.change_in = self.change_wait();
        if !self.rota.contains(&self.body) {
            self.change(None);
        }
    }

    /// Runs the demo's script, when there is one.
    fn direct(&mut self) {
        let settled = self.coming.is_none() || self.mode == Mode::Off || self.mode == Mode::Down;
        let calm = settled && (self.calm() || self.mode == Mode::Leave && self.in_mode > 0.3);
        let there = matches!(self.mode, Mode::Hover | Mode::Escort);
        let (worn, played) = (self.coming.is_none(), !self.playing());
        let Some(r) = &mut self.reel else { return };
        r.left -= STEP;
        r.blink = (r.blink - STEP).max(0.);
        let met = match r.until {
            Until::Time => false,
            Until::Calm => calm,
            Until::There => there,
            Until::Worn => worn,
            Until::Played => played,
        };
        r.calm = if met { r.calm + STEP } else { 0. };
        if r.left > 0. && r.calm < 0.2 {
            return;
        }
        // Nothing takes longer than this, whatever goes wrong.
        (r.until, r.left, r.calm) = (Until::Time, 0., 0.);
        let Some(step) = r.steps.pop_front() else { return self.stop_demo() };
        let mut wait = |until: Until, left: f32| (r.until, r.left) = (until, left);
        match step {
            Step::Count(secs) => {
                wait(Until::Time, secs);
                r.blink = secs;
            }
            Step::Wait(secs) => wait(Until::Time, secs),
            Step::Calm => wait(Until::Calm, 25.),
            Step::There => wait(Until::There, 25.),
            Step::Game => wait(Until::Played, 40.),
            Step::Change(_) => wait(Until::Worn, 5.),
            _ => {}
        }
        self.perform(step);
    }

    fn perform(&mut self, step: Step) {
        let (w, h) = self.room;
        match step {
            Step::Go(x, y) => {
                let to = self.kept((w * x, h * y), 100. * self.k);
                self.leave(to);
            }
            Step::Front | Step::Count(_) => self.front = true,
            Step::Change(to) | Step::Fly(to)
                if to == self.body && self.coming.is_none() || self.bodies.get(to).is_none_or(|b| b.broken) => {}
            Step::Change(to) => {
                self.fetch(to);
                self.here = true;
            }
            Step::Fly(to) => {
                self.fetch(to);
                self.fly_off();
            }
            Step::Attack(prey) => {
                if !self.lock_on(Some(prey)) {
                    self.lock_on(Some(Prey::Spot));
                }
            }
            Step::Game => self.start_game(true),
            Step::Free if self.ours => self.switch_sides(),
            Step::Toss => {
                let way = if self.at.0 < w / 2. { 1. } else { -1. };
                self.v = (way * 1700. * self.k, -450. * self.k);
                self.slow_for = 0.;
                self.go(Mode::Thrown);
                self.cue(Cue::Sputter, 1.);
            }
            Step::Strike => {
                let p = self.rng.near((self.at.0, self.at.1 + self.bob()), 40. * self.k);
                self.shoot_at(p);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pipes::tests::rules;
    use super::super::pipes::{Tile, step};
    use super::*;

    const ROOM: At = (1200., 760.);

    fn body(weapon: Weapon) -> Traits {
        Traits { weapon, ..Default::default() }
    }

    fn all() -> Vec<Traits> {
        let ally = Traits { weapon: Weapon::Arc, ally: true, tough: true, ..Default::default() };
        vec![body(Weapon::Gun), body(Weapon::None), body(Weapon::Rockets), body(Weapon::Laser), body(Weapon::Arc), ally]
    }

    fn sim(bodies: Vec<Traits>, habits: Habits, seed: u64) -> Sim {
        Sim::new(ROOM, 150., bodies, vec![0], habits, seed)
    }

    /// Runs it, its pictures always at hand.
    fn run(s: &mut Sim, secs: f32, pointer: Option<At>) -> Vec<Event> {
        let mut seen = vec![];
        for _ in 0..(secs * 60.) as usize {
            for e in s.tick(1. / 60., pointer) {
                match e {
                    Event::Fetch(b) => s.fetched(b, true),
                    Event::Board(_) => s.dealt(Some((300., 380.))),
                    _ => {}
                }
                seen.push(e);
            }
        }
        seen
    }

    fn arrived(bodies: Vec<Traits>, habits: Habits, seed: u64) -> Sim {
        let mut s = sim(bodies, habits, seed);
        run(&mut s, 4., None);
        assert!(s.up(), "{:?}", s.mode);
        s
    }

    fn quiet() -> Habits {
        Habits { temper: Temper::Never, change_every: 0, ..Default::default() }
    }

    fn cues(seen: &[Event], cue: Cue) -> usize {
        seen.iter().filter(|e| matches!(e, Event::Cue(c, _) if *c == cue)).count()
    }

    fn with_pipes(seed: u64) -> Sim {
        let mut s = arrived(all(), Habits { kind: 1, alarm: 2, ..quiet() }, seed);
        s.boards = vec![rules(6)];
        s
    }

    /// A game by hand, in which the liquid rushes into this tile first.
    fn rushed(tile: Tile) -> (Sim, Vec<Event>) {
        let mut s = with_pipes(5);
        let at = s.at;
        s.click(at);
        run(&mut s, 1., None);
        let b = &mut s.pipes.as_mut().unwrap().board;
        let i = b.index(step(b.start, b.inward(b.start)));
        b.spots[i].tile = tile;
        s.press_on();
        let seen = run(&mut s, 3., Some((200., 200.)));
        assert!(s.pipes.is_none());
        (s, seen)
    }

    #[test]
    fn pipes_win_it_over_or_set_it_off() {
        let mut s = with_pipes(4);
        s.start_game(true);
        let seen = run(&mut s, 40., None);
        assert_eq!((cues(&seen, Cue::PipesWon), s.ours), (1, true));
        assert!(!s.playing() && seen.contains(&Event::Stop(Cue::PipesFlow)));

        let (s, seen) = rushed(Tile::Alarm);
        assert!(s.attacking() && seen.contains(&Event::Call(2)));
        let (s, seen) = rushed(Tile::Short);
        assert!(!s.attacking() && seen.iter().filter(|e| **e == Event::Sting).count() == 3);
        // In from the left, an upright pipe leads nowhere.
        let (s, seen) = rushed(Tile::StraightV);
        assert!(s.attacking() && !s.ours && !seen.contains(&Event::Call(2)));
    }

    #[test]
    fn without_its_board_there_is_the_needle() {
        let mut s = with_pipes(6);
        s.start_game(false);
        assert!(s.pipes.is_some());
        s.dealt(None);
        assert!(s.pipes.is_none() && s.game.is_some());
        s.quit_game();
        s.resize((400., 300.), 150.);
        s.start_game(false);
        assert!(s.pipes.is_none() && s.game.is_some());
    }

    #[test]
    fn one_called_in_comes_twice_and_leaves_for_good() {
        let mut s = Sim::called(ROOM, 150., all(), 0, 7);
        let seen = run(&mut s, 60., Some((600., 500.)));
        assert_eq!(cues(&seen, Cue::Lock), 2);
        assert!(!s.up());
        run(&mut s, TRACES_SECS + 1., None);
        assert!(s.gone());

        let mut s = Sim::called(ROOM, 150., all(), 0, 8);
        s.dismiss();
        let seen = run(&mut s, 30., Some((600., 500.)));
        assert!(cues(&seen, Cue::Lock) == 0 && !s.up());
    }

    #[test]
    fn one_called_in_is_shot_down_not_won_over() {
        let mut s = Sim::called(ROOM, 150., all(), 0, 9);
        run(&mut s, 4., None);
        for _ in 0..HEALTH {
            assert!(s.up() && !s.gone());
            let at = s.at;
            s.click(at);
        }
        assert!(!s.up() && !s.playing());
        let seen = run(&mut s, TRACES_SECS + 1., None);
        assert!(s.gone() && !seen.iter().any(|e| matches!(e, Event::Fetch(_))));
    }

    #[test]
    fn stays_inside_whatever_the_window_does() {
        for seed in 1..20 {
            let habits = Habits { temper: Temper::Fierce, change_every: 0, edges: seed % 3 == 0, edge_attacks: true, ..Default::default() };
            let mut s = arrived(all(), habits, seed);
            for room in [ROOM, (385., 650.), (300., 200.), (2560., 1400.)] {
                s.resize(room, 150.);
                run(&mut s, 0.1, None);
                for _ in 0..600 {
                    s.tick(1. / 60., Some((room.0 / 2., room.1 / 2.)));
                    assert!(s.at.0 >= 0. && s.at.0 <= room.0 && s.at.1 >= 0. && s.at.1 <= room.1, "{room:?} {:?} {:?}", s.at, s.mode);
                }
            }
        }
    }

    #[test]
    fn a_click_asks_for_the_game_and_quick_ones_shoot_it_down() {
        let mut s = arrived(all(), quiet(), 3);
        s.click(s.at);
        run(&mut s, 0.5, None);
        assert!(s.game.is_some() && s.health == HEALTH);
        s.quit_game();
        for _ in 0..HEALTH {
            s.click(s.at);
            run(&mut s, 0.1, None);
        }
        assert_eq!(s.mode, Mode::Down);
        let seen = run(&mut s, 12., None);
        assert!(cues(&seen, Cue::Arrive) == 1 && s.up() && s.health == HEALTH);
    }

    #[test]
    fn won_over_it_follows_the_pointer_and_leaves_it_alone() {
        let habits = Habits { temper: Temper::Fierce, at_spots: false, change_every: 0, game: false, ..Default::default() };
        let mut s = arrived(all(), habits, 9);
        s.win_over();
        assert!(s.ours);
        let p = (600., 500.);
        let seen = run(&mut s, 90., Some(p));
        assert_eq!(cues(&seen, Cue::Lock), 0);
        assert!(apart(s.at, p) < 420.);
        s.win_over();
        assert!(!s.ours);
    }

    #[test]
    fn it_answers_a_shot_unless_it_never_fights() {
        for (temper, fights) in [(Temper::Calm, true), (Temper::Never, false)] {
            let mut s = arrived(all(), Habits { temper, change_every: 0, ..Default::default() }, 5);
            run(&mut s, 1., Some((600., 400.)));
            s.shoot_at((s.at.0 + 5., s.at.1));
            let seen = run(&mut s, 0.5, Some((600., 400.)));
            assert_eq!(cues(&seen, Cue::Lock) == 1, fights, "{temper:?}");
        }
    }

    #[test]
    fn every_weapon_fires_and_lets_up() {
        for (i, b) in all().into_iter().enumerate() {
            let mut s = arrived(vec![b], quiet(), 7 + i as u64);
            s.attack(Prey::Spot);
            let seen = run(&mut s, 25., None);
            let fired = seen.iter().filter(|e| matches!(e, Event::Round(_) | Event::Rocket(..) | Event::Burn(_) | Event::Zap(_))).count();
            assert_eq!(fired > 0, b.weapon != Weapon::None, "{b:?}");
            assert!(!s.attacking() && !s.beam && !s.gun, "{b:?}");
            let of = |f: fn(&Event) -> bool| seen.iter().filter(|e| f(e)).count();
            assert_eq!(of(|e| matches!(e, Event::Loop(_))), of(|e| matches!(e, Event::Stop(_))), "{b:?}");
        }
    }

    #[test]
    fn an_ally_leaves_the_pointer_alone_and_a_tough_one_stands() {
        let mut s = arrived(vec![all()[5]], quiet(), 2);
        run(&mut s, 1., Some((600., 400.)));
        s.attack(Prey::Pointer);
        assert!(!s.attacking());
        for _ in 0..20 {
            s.shoot_at(s.at);
        }
        assert!(s.up());
        s.habits.frail = true;
        for _ in 0..HEALTH {
            s.shoot_at(s.at);
        }
        assert!(!s.up());
    }

    #[test]
    fn thrown_it_bounces_and_comes_to_rest() {
        let mut s = arrived(all(), quiet(), 4);
        s.grab(s.at);
        for i in 0..12 {
            s.carry((300. + 60. * i as f32, 300.));
            run(&mut s, 1. / 30., None);
        }
        s.throw();
        assert_eq!(s.mode, Mode::Thrown);
        let seen = run(&mut s, 14., None);
        assert!(seen.contains(&Event::Bounced) && s.mode != Mode::Thrown);
    }

    #[test]
    fn it_changes_bodies_off_the_window_or_in_place() {
        for here in [false, true] {
            let mut s = arrived(all(), Habits { on_the_spot: here, ..quiet() }, 6);
            s.change(Some(3));
            assert_eq!(s.mode == Mode::Off, !here);
            let seen = run(&mut s, 12., None);
            assert!(seen.contains(&Event::Wear(3, here)) && s.body == 3);
        }
    }

    #[test]
    fn a_body_that_cannot_be_read_is_passed_over() {
        let mut s = Sim::new(ROOM, 150., all(), vec![0, 1], quiet(), 8);
        for _ in 0..600 {
            for e in s.tick(1. / 60., None) {
                if let Event::Fetch(b) = e {
                    s.fetched(b, b != 0);
                }
            }
        }
        assert!(s.up() && s.body == 1);
    }

    #[test]
    fn at_the_edges_it_keeps_out_of_the_way() {
        let mut s = arrived(all(), Habits { edges: true, ..quiet() }, 12);
        run(&mut s, 12., Some((600., 380.)));
        let off = |s: &Sim| s.at.0.min(s.at.1).min(ROOM.0 - s.at.0).min(ROOM.1 - s.at.1);
        assert!(off(&s) < 100., "{:?}", s.at);
        // The pointer comes close: it moves on, and stays at the edge.
        let near = (s.at.0 + (600. - s.at.0) * 0.2, s.at.1 + (380. - s.at.1) * 0.2);
        run(&mut s, 8., Some(near));
        assert!(apart(s.at, near) > 150. && off(&s) < 110., "{:?} {near:?}", s.at);
    }

    #[test]
    fn the_demo_shows_every_body_and_ends() {
        for pointer in [None, Some((600., 400.))] {
            let mut s = arrived(all(), Habits { countdown: 2, ..quiet() }, 11);
            s.start_demo();
            let mut seen = vec![];
            for _ in 0..300 {
                seen.extend(run(&mut s, 1., pointer));
                if !s.in_demo() {
                    break;
                }
            }
            assert!(!s.in_demo() && s.up() && !s.ours);
            for b in 1..6 {
                assert!(seen.iter().any(|e| matches!(e, Event::Wear(w, _) if *w == b)), "{b}");
            }
            assert!(cues(&seen, Cue::GameWon) == 1 && cues(&seen, Cue::Explode) == 1);
        }
    }
}
