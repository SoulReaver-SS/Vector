//! What a pet does: a small state machine in window coordinates, fed the pointer and ticked by
//! the drawing. It draws and plays nothing and reads no clock, so tests can run it.

pub const HEALTH: u8 = 6;
pub const TAMED_SECS: f32 = 30.;
const BURST_SECS: f32 = 1.8;
/// A busy chat calls it over this often at most.
const GLANCE_SECS: f32 = 15.;
const STEP: f32 = 1. / 60.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Enter,
    Patrol,
    Look,
    Lock,
    Fire,
    Cool,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Entered,
    Locked,
    /// A burst that lasts this many seconds.
    Firing(f32),
    Hit(f32, f32),
    Destroyed(f32, f32),
    Tamed,
    Freed,
    Chatter,
}

/// How often it picks a fight by itself. One that is hit always answers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Temper {
    Calm,
    #[default]
    Normal,
    Fierce,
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
}

pub struct Sim {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub mode: Mode,
    pub health: u8,
    /// Seconds left on its owner's side; 0 is wild.
    pub tamed: f32,
    pub aim: (f32, f32),
    pub temper: Temper,
    pub rng: Rng,
    chasing: bool,
    way: (f32, f32),
    clock: f32,
    in_mode: f32,
    attack_in: f32,
    chatter_in: f32,
    /// On `clock`: when it may next be called over.
    glance_from: f32,
    room: (f32, f32),
    half: f32,
    armed: bool,
    left: f32,
    events: Vec<Event>,
}

impl Sim {
    /// `half` is half its drawn size; one that isn't `armed` looks at what it would shoot.
    pub fn new(room: (f32, f32), half: f32, armed: bool, temper: Temper, seed: u64) -> Self {
        let mut s = Self {
            x: 0.,
            y: 0.,
            vx: 0.,
            vy: 0.,
            mode: Mode::Enter,
            health: HEALTH,
            tamed: 0.,
            aim: (0., 0.),
            temper,
            rng: Rng::new(seed),
            chasing: false,
            way: (0., 0.),
            clock: 0.,
            in_mode: 0.,
            attack_in: 12.,
            chatter_in: 14.,
            glance_from: 0.,
            room,
            half,
            armed,
            left: 0.,
            events: vec![],
        };
        s.arrive();
        s
    }

    pub fn resize(&mut self, room: (f32, f32), half: f32) {
        self.room = room;
        self.half = half;
    }

    /// Flying about: neither on its way in nor destroyed.
    pub fn up(&self) -> bool {
        !matches!(self.mode, Mode::Enter | Mode::Down)
    }

    pub fn attacking(&self) -> bool {
        matches!(self.mode, Mode::Lock | Mode::Fire)
    }

    pub fn aiming(&self) -> bool {
        self.attacking() || self.mode == Mode::Look
    }

    /// Runs `dt` seconds in fixed steps. `pointer` is where the mouse is, when it is about.
    pub fn tick(&mut self, dt: f32, pointer: Option<(f32, f32)>) -> Vec<Event> {
        self.left += dt.clamp(0., 0.25);
        while self.left >= STEP {
            self.left -= STEP;
            self.step(pointer);
        }
        std::mem::take(&mut self.events)
    }

    /// A click on it: knocked away from the blow, and it turns on whoever dealt it.
    pub fn hit(&mut self, x: f32, y: f32) {
        if !self.up() {
            return;
        }
        let (dx, dy) = (self.x - x, self.y - y);
        let d = dx.hypot(dy).max(1.);
        self.vx += dx / d * 200.;
        self.vy += dy / d * 200.;
        self.health -= 1;
        self.events.push(Event::Hit(x, y));
        if self.health == 0 {
            self.tamed = 0.;
            self.chasing = false;
            self.events.push(Event::Destroyed(self.x, self.y));
            self.go(Mode::Down);
        } else if self.tamed <= 0. && !self.attacking() {
            self.attack((x, y), true);
        }
    }

    pub fn tame(&mut self) {
        if !self.up() {
            return;
        }
        if self.tamed <= 0. {
            self.events.push(Event::Tamed);
        }
        self.tamed = TAMED_SECS;
        self.attack_in = self.rng.between(6., 10.);
        self.chasing = false;
        if self.aiming() {
            self.go(Mode::Patrol);
        }
    }

    /// Something happened at `(x, y)`: fly over and look, unless it is busy.
    pub fn glance(&mut self, x: f32, y: f32) {
        if matches!(self.mode, Mode::Patrol | Mode::Cool) && self.clock >= self.glance_from {
            self.glance_from = self.clock + GLANCE_SECS;
            self.way = (x, y);
            self.go(Mode::Look);
        }
    }

    fn go(&mut self, mode: Mode) {
        self.mode = mode;
        self.in_mode = 0.;
    }

    /// In from above the window.
    fn arrive(&mut self) {
        let (w, _) = self.room;
        self.x = self.rng.between(w * 0.25, w * 0.75);
        self.y = -self.half * 1.6;
        (self.vx, self.vy) = (0., 260.);
        self.health = HEALTH;
        self.way = (self.x, self.height(0.3));
        self.aim = self.way;
        self.go(Mode::Enter);
    }

    /// `part` of the way down, clear of the top edge.
    fn height(&self, part: f32) -> f32 {
        (self.room.1 * part).max(self.half)
    }

    fn attack(&mut self, at: (f32, f32), chasing: bool) {
        if !self.armed {
            self.way = at;
            return self.go(Mode::Look);
        }
        self.aim = at;
        self.chasing = chasing;
        self.go(Mode::Lock);
        self.events.push(Event::Locked);
    }

    fn seek(&mut self, to: (f32, f32), top: f32) -> f32 {
        let (dx, dy) = (to.0 - self.x, to.1 - self.y);
        let d = dx.hypot(dy).max(1.);
        let want = top.min(d * 1.6);
        let (ax, ay) = (dx / d * want - self.vx, dy / d * want - self.vy);
        let a = ax.hypot(ay).max(1.);
        let push = (320. * STEP).min(a);
        self.vx += ax / a * push;
        self.vy += ay / a * push;
        d
    }

    fn brake(&mut self) {
        let k = 1. - 4. * STEP;
        self.vx *= k;
        self.vy *= k;
    }

    fn step(&mut self, pointer: Option<(f32, f32)>) {
        self.clock += STEP;
        self.in_mode += STEP;
        let (w, h) = self.room;
        if self.tamed > 0. && self.up() {
            self.tamed -= STEP;
            if self.tamed <= 0. {
                self.tamed = 0.;
                self.events.push(Event::Freed);
                if self.attacking() {
                    self.go(Mode::Patrol);
                }
            }
        }
        if self.mode == Mode::Patrol {
            self.wander(pointer);
        }
        if self.chasing
            && self.attacking()
            && let Some(p) = pointer
        {
            let k = (STEP * 3.).min(1.);
            self.aim.0 += (p.0 - self.aim.0) * k;
            self.aim.1 += (p.1 - self.aim.1) * k;
        }
        match self.mode {
            Mode::Patrol => {
                match pointer.filter(|_| self.tamed > 0.) {
                    // Escorting: it circles a little above its owner's pointer.
                    Some(p) => {
                        let at = (p.0 + (self.clock * 0.8).cos() * 80., p.1 - 120. + (self.clock * 1.1).sin() * 25.);
                        self.seek(at, 240.);
                    }
                    None => {
                        let near = (self.way.0 - self.x).hypot(self.way.1 - self.y) < 40.;
                        if near || self.in_mode > 9. {
                            let x = self.rng.between(self.half, (w - self.half).max(self.half));
                            let y = self.rng.between(self.half, self.height(0.6));
                            self.way = (x, y);
                            self.in_mode = 0.;
                        }
                        self.seek(self.way, 120.);
                    }
                }
                self.aim = (self.x + self.vx, self.y + 200.);
            }
            Mode::Look => {
                let d = self.seek((self.way.0, self.way.1 - 140.), 200.);
                self.aim = self.way;
                if d < 40. {
                    self.brake();
                }
                if self.in_mode > 4.5 {
                    self.go(Mode::Patrol);
                }
            }
            Mode::Lock | Mode::Fire => {
                let side = if self.x < self.aim.0 { -1. } else { 1. };
                self.seek((self.aim.0 + side * 230., self.aim.1 - 150.), 260.);
                if self.mode == Mode::Lock && self.in_mode > 1.3 {
                    self.go(Mode::Fire);
                    self.events.push(Event::Firing(BURST_SECS));
                } else if self.mode == Mode::Fire && self.in_mode > BURST_SECS {
                    self.chasing = false;
                    self.go(Mode::Cool);
                }
            }
            Mode::Cool => {
                self.brake();
                if self.in_mode > 0.8 {
                    self.go(Mode::Patrol);
                }
            }
            Mode::Down => {
                if self.in_mode > 4. {
                    self.arrive();
                    self.events.push(Event::Entered);
                }
                return;
            }
            Mode::Enter => {
                self.seek(self.way, 260.);
                if self.in_mode > 1.6 {
                    self.go(Mode::Patrol);
                }
            }
        }
        let drag = 1. - 0.6 * STEP;
        self.vx *= drag;
        self.vy *= drag;
        self.x += self.vx * STEP;
        self.y += self.vy * STEP;
        if self.mode != Mode::Enter {
            (self.x, self.vx) = bounce(self.x, self.vx, self.half * 0.8, w - self.half * 0.8);
            (self.y, self.vy) = bounce(self.y, self.vy, self.half * 0.8, h - self.half);
        }
    }

    fn wander(&mut self, pointer: Option<(f32, f32)>) {
        self.attack_in -= STEP;
        self.chatter_in -= STEP;
        if self.chatter_in <= 0. {
            self.chatter_in = self.rng.between(25., 60.);
            self.events.push(Event::Chatter);
        }
        if self.attack_in > 0. {
            return;
        }
        let tame = self.tamed > 0.;
        self.attack_in = match self.temper {
            _ if tame => self.rng.between(8., 16.),
            Temper::Fierce => self.rng.between(15., 35.),
            Temper::Normal | Temper::Calm => self.rng.between(40., 90.),
        };
        if self.temper == Temper::Calm {
            return;
        }
        let (w, h) = self.room;
        let spot = (self.rng.between(w * 0.1, w * 0.9), self.rng.between(h * 0.35, h * 0.9));
        match pointer.filter(|_| !tame && self.rng.below(10) < 7) {
            Some(p) => self.attack(p, true),
            None => self.attack(spot, false),
        }
    }
}

/// `at` kept within `lo..hi`, its speed turned back at either end.
fn bounce(at: f32, speed: f32, lo: f32, hi: f32) -> (f32, f32) {
    let hi = hi.max(lo);
    if at < lo {
        (lo, speed.abs() * 0.5)
    } else if at > hi {
        (hi, -speed.abs() * 0.5)
    } else {
        (at, speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: (f32, f32) = (1200., 760.);

    fn run(s: &mut Sim, secs: f32, pointer: Option<(f32, f32)>) -> Vec<Event> {
        (0..(secs * 60.) as usize).flat_map(|_| s.tick(1. / 60., pointer)).collect()
    }

    #[test]
    fn stays_inside_whatever_the_window_does() {
        for seed in 1..20 {
            let mut s = Sim::new(ROOM, 75., true, Temper::Fierce, seed);
            run(&mut s, 3., None);
            for room in [ROOM, (385., 650.), (300., 200.), (2560., 1400.)] {
                s.resize(room, 75.);
                run(&mut s, 0.1, None);
                for _ in 0..600 {
                    s.tick(1. / 60., Some((room.0 / 2., room.1 / 2.)));
                    assert!(s.x >= 0. && s.x <= room.0 && s.y >= 0. && s.y <= room.1.max(75.), "{room:?} {} {}", s.x, s.y);
                }
            }
        }
    }

    #[test]
    fn six_hits_destroy_it_and_a_new_one_arrives() {
        let mut s = Sim::new(ROOM, 75., true, Temper::Calm, 3);
        run(&mut s, 3., None);
        for _ in 0..HEALTH {
            s.hit(s.x + 5., s.y);
        }
        s.hit(s.x, s.y);
        assert_eq!(s.mode, Mode::Down);
        let seen = run(&mut s, 8., None);
        assert!(seen.contains(&Event::Entered) && seen.iter().any(|e| matches!(e, Event::Destroyed(..))));
        assert!(s.up() && s.health == HEALTH);
    }

    #[test]
    fn a_hit_is_answered_even_when_calm() {
        let mut s = Sim::new(ROOM, 75., true, Temper::Calm, 3);
        assert!(!run(&mut s, 200., Some((600., 400.))).contains(&Event::Locked));
        s.hit(s.x + 5., s.y);
        let seen = run(&mut s, 2., Some((600., 400.)));
        assert!(seen.contains(&Event::Locked) && seen.contains(&Event::Firing(BURST_SECS)));
    }

    #[test]
    fn tamed_it_leaves_the_pointer_alone_until_it_wears_off() {
        let mut s = Sim::new(ROOM, 75., true, Temper::Fierce, 9);
        run(&mut s, 3., None);
        s.tame();
        let mut freed = false;
        for _ in 0..(TAMED_SECS as usize * 60 + 60) {
            freed |= s.tick(1. / 60., Some((600., 400.))).contains(&Event::Freed);
            assert!(freed || !s.chasing);
        }
        assert!(freed);
    }

    #[test]
    fn without_a_weapon_it_only_looks() {
        let mut s = Sim::new(ROOM, 75., false, Temper::Fierce, 5);
        let seen = run(&mut s, 300., Some((600., 400.)));
        assert!(!seen.iter().any(|e| matches!(e, Event::Locked | Event::Firing(_))));
    }
}
