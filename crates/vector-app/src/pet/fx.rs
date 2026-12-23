//! What a fight leaves in the air: tracers, rockets, a laser, arcs, sparks, smoke, wreckage, and
//! the holes. Sizes are for a pet [`super::sim`] calls full size, and follow it.

use std::sync::Arc;

use gpui::Hsla;

use super::pack::{PLAIN, Strip, Strips};
use super::paint::{Beam, Brush, Draw, soft, steps, toward};
use super::sim::{At, Rng, apart};
use super::sound::Cue;
use crate::theme::ca;

const HOLE_SECS: f32 = 9.;
const MAX_HOLES: usize = 150;
/// How fast a bullet and a rocket fly, and how long a bullet's streak is.
const BULLET: f32 = 2600.;
const STREAK: f32 = 80.;
const ROCKET: f32 = 820.;
/// The projection slot the laser goes through; the searchlight has the last one and the badge card
/// the first six.
const LASER_SLOT: u8 = 7;

/// A jagged line: how far along it each point is, and how far to the side.
type Jag = Vec<(f32, f32)>;

struct Arcing {
    /// How far from the aim it strikes; `None` when both its ends stay put.
    off: Option<At>,
    to: At,
    main: Jag,
    strands: [Jag; 2],
    /// Where on `main` it leaves, at which angle, how long it is.
    forks: Vec<(usize, f32, f32, Jag)>,
    reshape: f32,
    flicker: f32,
}

enum Kind {
    Pop { art: Option<u16>, tint: [u8; 3], side: f32, grow: f32, turn: i16 },
    Explosion { side: f32 },
    Spark { v: At, fall: f32 },
    Smoke { v: At, side: f32, turn: f32, strength: f32 },
    Tracer { to: At },
    Rocket { by: At, to: At, puff_in: f32 },
    Arc(Box<Arcing>),
    Piece { turns: usize, v: At, frame: f32, spin: f32, bounces: u8 },
}

struct Fx {
    at: At,
    age: f32,
    life: f32,
    kind: Kind,
}

struct Hole {
    art: u16,
    at: At,
    side: f32,
    turn: i16,
    age: f32,
}

struct Laser {
    from: At,
    to: At,
    age: f32,
    /// How long ago it went out.
    out: Option<f32>,
}

pub struct Stage {
    strips: Arc<Strips>,
    rng: Rng,
    /// How the pet is drawn against full size.
    pub k: f32,
    pub leaves_holes: bool,
    pub leaves_wreck: bool,
    fx: Vec<Fx>,
    holes: Vec<Hole>,
    laser: Option<Laser>,
}

/// What moves with the pet, for the effects tied to it.
pub struct Ends {
    pub muzzle: At,
    pub aim: At,
    /// Where its laser lands, while it is on.
    pub laser: Option<At>,
    /// Where wreckage comes to rest.
    pub floor: f32,
    /// How wide the pet is.
    pub side: f32,
}

fn along(a: At, b: At, t: f32) -> At {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// A rocket's curve through the air.
fn curve(a: At, by: At, b: At, u: f32) -> At {
    let u = u.clamp(0., 1.);
    along(along(a, by, u), along(by, b, u), u)
}

fn jag(rng: &mut Rng, long: f32, high: f32, step: f32) -> Jag {
    let n = ((long / step) as usize).clamp(5, 200);
    let mut drift = 0.;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            // Jagged, but no mere noise.
            drift = drift * 0.55 + rng.between(-1., 1.);
            (t, drift * high * (t * std::f32::consts::PI).sin())
        })
        .collect()
}

fn placed(jag: &Jag, a: At, b: At) -> Vec<At> {
    let d = apart(a, b).max(1.);
    let (nx, ny) = (-(b.1 - a.1) / d, (b.0 - a.0) / d);
    jag.iter()
        .map(|(t, off)| {
            let p = along(a, b, *t);
            (p.0 + nx * off, p.1 + ny * off)
        })
        .collect()
}

impl Arcing {
    fn new(off: Option<At>, from: At, to: At, k: f32, rng: &mut Rng) -> Box<Self> {
        let mut a = Self { off, to, main: vec![], strands: [vec![], vec![]], forks: vec![], reshape: 0.04, flicker: 1. };
        a.shape(from, k, rng);
        Box::new(a)
    }

    fn shape(&mut self, from: At, k: f32, rng: &mut Rng) {
        let long = apart(from, self.to);
        self.main = jag(rng, long, 15. * k, 16.);
        self.strands = [jag(rng, long, 15. * k, 12.), jag(rng, long, 12. * k, 13.)];
        self.forks = (0..2 + rng.below(3))
            .map(|_| {
                let long = rng.between(20., 60.) * k;
                (1 + rng.below(self.main.len() - 2), rng.between(-1.3, 1.3), long, jag(rng, long, 7. * k, 7.))
            })
            .collect();
        self.flicker = rng.between(0.75, 1.);
    }
}

impl Stage {
    pub fn new(strips: Arc<Strips>, seed: u64) -> Self {
        Self { strips, rng: Rng::new(seed), k: 1., leaves_holes: true, leaves_wreck: true, fx: vec![], holes: vec![], laser: None }
    }

    fn add(&mut self, at: At, life: f32, kind: Kind) {
        self.fx.push(Fx { at, age: 0., life, kind });
    }

    fn pop(&mut self, art: Option<u16>, at: At, side: f32, life: f32, grow: f32, tint: [u8; 3]) {
        let turn = self.rng.below(12) as i16 * 30;
        let side = side * self.k;
        self.add(at, life, Kind::Pop { art, tint, side, grow, turn });
    }

    /// `n` sparks from `at`, each at up to `wide` sideways and between `up` and `down`.
    fn sparks(&mut self, at: At, n: usize, wide: f32, (up, down): At, (least, most): At, fall: f32) {
        for _ in 0..n {
            let v = (self.rng.between(-wide, wide), self.rng.between(-up, down));
            let life = self.rng.between(least, most);
            self.add(at, life, Kind::Spark { v, fall });
        }
    }

    fn smoke(&mut self, at: At, v: At, side: f32, life: f32, strength: f32) {
        let turn = self.rng.between(0., 360.);
        let side = side * self.k;
        self.add(at, life, Kind::Smoke { v, side, turn, strength });
    }

    fn hole(&mut self, art: Option<u16>, at: At, side: f32) {
        let Some(art) = art.filter(|_| self.leaves_holes) else { return };
        if self.holes.len() >= MAX_HOLES {
            self.holes.remove(0);
        }
        let turn = self.rng.below(24) as i16 * 15;
        self.holes.push(Hole { art, at, side: side * self.k, turn, age: 0. });
    }

    pub fn round(&mut self, from: At, to: At) {
        self.add(from, apart(from, to).max(1.) / BULLET + 0.02, Kind::Tracer { to });
    }

    pub fn rocket(&mut self, from: At, to: At, bend: f32) {
        let d = apart(from, to).max(1.);
        let mid = along(from, to, 0.5);
        let by = (mid.0 - (to.1 - from.1) / d * bend, mid.1 + (to.0 - from.0) / d * bend);
        self.add(from, d / ROCKET + 0.05, Kind::Rocket { by, to, puff_in: 0. });
    }

    fn bullet_hit(&mut self, at: At) -> Option<(Cue, f32)> {
        let side = self.rng.between(18., 26.);
        self.pop(self.strips.burst, at, side, 0.08, 0.5, [255, 217, 153]);
        self.sparks(at, 3, 240., (280., 40.), (0.15, 0.3), 900.);
        let one = self.strips.holes.get(self.rng.below(self.strips.holes.len())).copied();
        let side = self.rng.between(9., 13.);
        self.hole(one, at, side);
        self.rng.chance(0.2).then_some((Cue::Hit, 0.45))
    }

    fn rocket_hit(&mut self, at: At) -> (Cue, f32) {
        self.pop(self.strips.glow, at, 150., 0.3, 0.6, [255, 179, 102]);
        self.add(at, 0.75, Kind::Explosion { side: 120. * self.k });
        self.sparks(at, 10, 450., (500., 100.), (0.3, 0.6), 1000.);
        self.billow(at, 3, 15., (30., 50.), (1.2, 1.8), 0.5, (30., 60.));
        let side = self.rng.between(60., 80.);
        self.hole(self.strips.scorch, at, side);
        (Cue::RocketHit, 1.)
    }

    /// `n` puffs of smoke within `r` of `at`, drifting up.
    #[allow(clippy::too_many_arguments)]
    fn billow(&mut self, at: At, n: usize, r: f32, side: At, life: At, strength: f32, drift: At) {
        for _ in 0..n {
            let p = self.rng.near(at, r * self.k);
            let v = (self.rng.between(-drift.0, drift.0), self.rng.between(-drift.1, -drift.1 * 0.35));
            let (side, life) = (self.rng.between(side.0, side.1), self.rng.between(life.0, life.1));
            self.smoke(p, v, side, life, strength);
        }
    }

    pub fn burn(&mut self, at: At) {
        self.sparks(at, 2, 220., (300., -40.), (0.2, 0.4), 900.);
        let side = self.rng.between(14., 20.);
        self.hole(self.strips.scorch, at, side);
    }

    /// From the muzzle to `off` from the aim, now at `to`.
    pub fn zap(&mut self, from: At, to: At, off: At) {
        let arc = Arcing::new(Some(off), from, to, self.k, &mut self.rng);
        self.add(from, 0.45, Kind::Arc(arc));
        self.pop(self.strips.glow, to, 50., 0.25, 0.5, [153, 204, 255]);
        self.sparks(to, 5, 260., (300., 0.), (0.2, 0.4), 900.);
        let side = self.rng.between(18., 26.);
        self.hole(self.strips.scorch, to, side);
    }

    pub fn shock(&mut self, from: At, to: At) {
        let arc = Arcing::new(None, from, to, self.k, &mut self.rng);
        self.add(from, 0.45, Kind::Arc(arc));
    }

    /// It was shot there.
    pub fn struck(&mut self, at: At, harmed: bool) {
        let (side, life) = if harmed { (46., 0.14) } else { (40., 0.12) };
        self.pop(self.strips.burst, at, side, life, 0.6, PLAIN);
        self.sparks(at, 6, 300., (360., 60.), (0.25, 0.5), 900.);
    }

    /// It was thrown against an edge.
    pub fn bumped(&mut self, at: At) {
        self.pop(self.strips.burst, at, 40., 0.12, 0.6, PLAIN);
        self.sparks(at, 6, 300., (300., 100.), (0.2, 0.45), 900.);
    }

    pub fn explode(&mut self, at: At) {
        self.pop(self.strips.glow, at, 280., 0.35, 0.8, [255, 191, 115]);
        self.add(at, 0.75, Kind::Explosion { side: 210. * self.k });
        let strips = self.strips.clone();
        for &art in &strips.sparks {
            let (side, life) = (self.rng.between(200., 280.), self.rng.between(0.5, 0.8));
            self.pop(Some(art), at, side, life, 0.5, PLAIN);
        }
        self.sparks(at, 24, 700., (800., 200.), (0.4, 0.9), 1100.);
        self.billow(at, 5, 50., (45., 80.), (1.4, 2.2), 0.45, (50., 100.));
        if !self.leaves_wreck {
            return;
        }
        for turns in (0..strips.pieces.len()).filter(|i| !strips.pieces[*i].is_empty()) {
            let p = self.rng.near(at, 35. * self.k);
            let v = (self.rng.between(-520., 520.), self.rng.between(-950., -350.));
            let spin = self.rng.between(-1., 1.) * self.rng.between(14., 26.);
            self.add(p, 6., Kind::Piece { turns, v, frame: 0., spin, bounces: 0 });
        }
    }

    /// It became another body there.
    pub fn changed(&mut self, at: At) {
        self.pop(self.strips.glow, at, 220., 0.35, 0.7, [191, 230, 255]);
        self.pop(self.strips.arc, at, 160., 0.3, 0.5, PLAIN);
        self.sparks(at, 12, 380., (420., 120.), (0.25, 0.5), 900.);
    }

    pub fn sides(&mut self, eye: At, ours: bool) {
        self.pop(self.strips.glow, eye, 90., 0.4, 1.5, if ours { [77, 255, 102] } else { [255, 77, 51] });
    }

    pub fn friend(&mut self, eye: At) {
        self.pop(self.strips.glow, eye, 80., 0.4, 1.2, [128, 217, 255]);
    }

    /// Smoke from a body close to breaking down.
    pub fn puff(&mut self, at: At) {
        let v = (self.rng.between(-15., 15.), -45. * self.k);
        self.smoke(at, v, 30., 1.4, 0.6);
    }

    /// Runs `dt` seconds; says what is heard of it.
    pub fn tick(&mut self, dt: f32, e: &Ends) -> Vec<(Cue, f32)> {
        self.k = e.side / super::sim::DRAWN;
        let k = self.k;
        let mut heard = vec![];
        let (mut bullets, mut rockets, mut puffs) = (vec![], vec![], vec![]);
        let rest = e.floor - e.side * self.strips.piece_wide * 0.175;
        for f in &mut self.fx {
            let was = f.age;
            f.age += dt;
            match &mut f.kind {
                Kind::Spark { v, fall } => {
                    v.1 += *fall * dt;
                    f.at = (f.at.0 + v.0 * dt, f.at.1 + v.1 * dt);
                }
                Kind::Smoke { v, .. } => f.at = (f.at.0 + v.0 * dt, f.at.1 + v.1 * dt),
                Kind::Tracer { to } => {
                    let there = apart(f.at, *to).max(1.) / BULLET;
                    if was < there && f.age >= there {
                        bullets.push(*to);
                    }
                }
                Kind::Rocket { by, to, puff_in } => {
                    *puff_in -= dt;
                    if f.age >= f.life {
                        rockets.push(*to);
                    } else if *puff_in <= 0. {
                        *puff_in = 0.035;
                        puffs.push(curve(f.at, *by, *to, f.age / f.life));
                    }
                }
                Kind::Arc(a) => {
                    if let Some(off) = a.off {
                        f.at = e.muzzle;
                        a.to = (e.aim.0 + off.0, e.aim.1 + off.1);
                    }
                    a.reshape -= dt;
                    if a.reshape <= 0. {
                        a.reshape = 0.04;
                        a.shape(f.at, k, &mut self.rng);
                    }
                }
                Kind::Piece { turns, v, frame, spin, bounces } => {
                    v.1 += 1700. * dt;
                    f.at = (f.at.0 + v.0 * dt, f.at.1 + v.1 * dt);
                    *frame = (*frame + *spin * dt).rem_euclid(self.strips.pieces[*turns].len() as f32);
                    if f.at.1 > rest && v.1 > 0. {
                        f.at.1 = rest;
                        if *bounces < 3 && v.1 > 120. {
                            *v = (v.0 * 0.7, v.1 * -0.38);
                            *spin *= 0.6;
                            *bounces += 1;
                        } else {
                            let slide = 0.9f32.powf(dt * 32.);
                            *v = (v.0 * slide, 0.);
                            *spin *= slide;
                        }
                    }
                }
                Kind::Pop { .. } | Kind::Explosion { .. } => {}
            }
        }
        self.fx.retain(|f| f.age < f.life);
        self.holes.iter_mut().for_each(|h| h.age += dt);
        self.holes.retain(|h| h.age < HOLE_SECS);
        for at in bullets {
            heard.extend(self.bullet_hit(at));
        }
        for at in rockets {
            heard.push(self.rocket_hit(at));
        }
        for at in puffs {
            let v = (self.rng.between(-10., 10.), self.rng.between(-25., -5.));
            let life = self.rng.between(0.6, 1.);
            self.smoke(at, v, 14., life, 0.4);
        }
        self.shine(dt, e);
        heard
    }

    fn shine(&mut self, dt: f32, e: &Ends) {
        match (&mut self.laser, e.laser) {
            (Some(l), Some(to)) if l.out.is_none() => {
                (l.from, l.to) = (e.muzzle, to);
                l.age += dt;
            }
            (laser, Some(to)) => *laser = Some(Laser { from: e.muzzle, to, age: 0., out: None }),
            (Some(l), None) => l.out = Some(l.out.unwrap_or(0.) + dt),
            (None, None) => {}
        }
        self.laser.take_if(|l| l.out.is_some_and(|t| t > 0.08));
    }

    /// The holes: under everything of the pet's.
    pub fn draw_holes(&self, brush: &mut Brush) {
        for h in &self.holes {
            brush.picture(Some(h.art), h.at, h.side, h.side, h.turn, PLAIN, soft((HOLE_SECS - h.age) / 2.5));
        }
    }

    pub fn draw(&self, brush: &mut Brush, side: f32) {
        let k = self.k;
        // Sparks by how far gone they are, four steps to a colour.
        let mut sparks: [Vec<(At, At)>; 4] = Default::default();
        for f in &self.fx {
            let left = 1. - f.age / f.life;
            match &f.kind {
                Kind::Pop { art, tint, side, grow, turn } => {
                    brush.picture(*art, f.at, *side, side * (1. + grow * (1. - left)), *turn, *tint, soft(left));
                }
                Kind::Explosion { side } => {
                    let strip: &Strip = &self.strips.explosion;
                    let frame = strip.get(((1. - left) * strip.len() as f32) as usize).copied();
                    brush.picture(frame, f.at, *side, *side, 0, PLAIN, soft((f.life - f.age) / 0.2));
                }
                Kind::Spark { v, .. } => {
                    let tail = (f.at.0 - v.0 * 0.025, f.at.1 - v.1 * 0.025);
                    sparks[((left * 4.) as usize).min(3)].push((tail, f.at));
                }
                Kind::Smoke { side, turn, strength, .. } => {
                    let turn = steps(turn + f.age * 25., 15);
                    let art = self.strips.smoke;
                    brush.picture(art, f.at, side * 1.7, side * (1. + 1.4 * (1. - left)), turn, PLAIN, strength * soft(left));
                }
                Kind::Tracer { to } => {
                    let d = apart(f.at, *to).max(1.);
                    let gone = f.age * BULLET;
                    let tail = along(f.at, *to, ((gone - STREAK) / d).clamp(0., 1.));
                    let long = steps(gone.min(d) - apart(f.at, tail), 10) as f32;
                    if long < 1. {
                        continue;
                    }
                    let b = Beam { from: tail, toward: toward(f.at, *to), long, wide: 14. };
                    if self.strips.streak.is_some() {
                        brush.along(self.strips.streak, b, [255, 230, 153], 1.);
                    } else {
                        let (sin, cos) = b.toward.sin_cos();
                        brush.line(tail, (tail.0 + cos * long, tail.1 + sin * long), 2., ca(255, 233, 168, 0.9));
                    }
                }
                Kind::Rocket { by, to, .. } => {
                    let u = f.age / f.life;
                    let head = curve(f.at, *by, *to, u.max(0.04));
                    let back = toward(head, curve(f.at, *by, *to, u.max(0.04) - 0.04));
                    brush.along(self.strips.trail, Beam { from: head, toward: back, long: 60. * k, wide: 16. * k }, PLAIN, 0.95);
                    brush.picture(self.strips.glow, head, 28. * k, 28. * k, 0, [255, 191, 115], 0.9);
                    let (sin, cos) = back.sin_cos();
                    let end = |way: f32| (head.0 + cos * way * k, head.1 + sin * way * k);
                    brush.line(end(-7.), end(7.), 5. * k, ca(52, 48, 44, 0.92));
                }
                Kind::Arc(a) => a.draw(f.at, left, k, &self.strips, brush),
                Kind::Piece { turns, frame, .. } => {
                    let strip = &self.strips.pieces[*turns];
                    let wide = side * self.strips.piece_wide;
                    brush.picture(strip.get(*frame as usize).copied(), f.at, wide, wide, 0, PLAIN, soft((f.life - f.age) / 1.2));
                }
            }
        }
        for (i, lines) in sparks.into_iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let k = (i as f32 + 0.5) / 4.;
            brush.out.push(Draw::Lines(lines, 1.6, ca(255, (150. + 100. * k) as u8, (60. * k) as u8, k)));
        }
        if let Some(l) = &self.laser {
            l.draw(k, &self.strips, brush);
        }
    }
}

impl Laser {
    fn draw(&self, k: f32, strips: &Strips, brush: &mut Brush) {
        let left = self.out.map_or(1., |t| 1. - t / 0.08).clamp(0., 1.);
        let flicker = 0.85 + 0.15 * (self.age * 63.).sin();
        let beam = Beam { from: self.from, toward: toward(self.from, self.to), long: apart(self.from, self.to).max(1.), wide: 26. * k };
        brush.beam(LASER_SLOT, strips.beam, beam, [255, 107, 56], 0.75 * soft(left) * flicker);
        brush.line(self.from, self.to, 6. * k, ca(255, 90, 40, 0.47 * left));
        brush.line(self.from, self.to, 1.8 * k, ca(255, 230, 200, 0.94 * left));
        brush.picture(strips.glow, self.to, 52. * k, 52. * k * flicker, 0, [255, 153, 89], soft(left));
        brush.picture(strips.glow, self.from, 28. * k, 28. * k, 0, [255, 191, 140], soft(left));
    }
}

impl Arcing {
    /// A thick rope of blue light: a wide bloom, a bright band round a white core, two strands
    /// braided about it, forks crackling off, and both its ends blazing.
    fn draw(&self, from: At, left: f32, k: f32, strips: &Strips, brush: &mut Brush) {
        let to = self.to;
        let fade = (left / 0.35).min(1.) * self.flicker;
        let main = placed(&self.main, from, to);
        let [one, two] = [&self.strands[0], &self.strands[1]].map(|s| placed(s, from, to));
        let way = toward(from, to);
        let forks: Vec<Vec<At>> = self
            .forks
            .iter()
            .map(|(root, turn, long, jag)| {
                let root = main[(*root).min(main.len() - 1)];
                let (sin, cos) = (way + turn).sin_cos();
                placed(jag, root, (root.0 + cos * long, root.1 + sin * long))
            })
            .collect();
        let light = |r: u8, g: u8, b: u8, a: f32| -> Hsla { ca(r, g, b, a / 255. * fade) };
        let mut glow = |art: Option<u16>, at: At, side: f32, tint: [u8; 3], much: f32| {
            brush.picture(art, at, side * k, side * k, 0, tint, soft(much * fade));
        };
        glow(strips.glow, from, 210., [77, 166, 255], 1.);
        glow(strips.glow, from, 90., [217, 242, 255], 1.);
        glow(strips.glow, to, 190., [77, 153, 255], 0.9);
        // The bloom goes straight: so wide a line laid over its own corners would show them.
        brush.line(from, to, 64. * k, light(40, 110, 255, 28.));
        brush.line(from, to, 40. * k, light(50, 130, 255, 55.));
        let last = main.len() - 1;
        let eased: Vec<At> = main.iter().enumerate().filter(|(i, _)| i % 3 == 0 || *i == last).map(|(_, p)| *p).collect();
        let mut bolt = |points: &Vec<At>, wide: f32, color: Hsla| brush.out.push(Draw::Bolt(points.clone(), wide * k, color));
        bolt(&eased, 22., light(70, 155, 255, 95.));
        forks.iter().for_each(|f| bolt(f, 4., light(120, 190, 255, 120.)));
        bolt(&one, 3.2, light(120, 195, 255, 150.));
        bolt(&two, 2.4, light(150, 210, 255, 130.));
        bolt(&one, 1.1, light(215, 240, 255, 220.));
        bolt(&main, 10., light(110, 185, 255, 210.));
        bolt(&main, 5., light(190, 230, 255, 255.));
        bolt(&main, 2.4, light(245, 252, 255, 255.));
        forks.iter().for_each(|f| bolt(f, 1.2, light(220, 240, 255, 220.)));
        brush.picture(strips.arc, to, 80. * k, 80. * k, 0, PLAIN, soft(fade));
        brush.picture(strips.arc, from, 52. * k, 52. * k, 0, PLAIN, soft(fade * 0.9));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDS: Ends = Ends { muzzle: (100., 100.), aim: (500., 300.), laser: None, floor: 700., side: 180. };

    fn stage() -> Stage {
        let strips = Strips { holes: vec![0], scorch: Some(1), pieces: vec![vec![2, 3], vec![]], piece_wide: 0.7, ..Default::default() };
        Stage::new(Arc::new(strips), 5)
    }

    fn run(s: &mut Stage, secs: f32) -> Vec<Cue> {
        (0..(secs * 60.) as usize).flat_map(|_| s.tick(1. / 60., &ENDS)).map(|(c, _)| c).collect()
    }

    #[test]
    fn a_round_leaves_a_hole_where_it_lands_and_a_rocket_is_heard() {
        let mut s = stage();
        s.round((0., 0.), (400., 0.));
        s.rocket((0., 0.), (0., 400.), 30.);
        let heard = run(&mut s, 1.);
        assert!(heard.contains(&Cue::RocketHit));
        assert_eq!(s.holes.iter().map(|h| (h.at, h.art)).collect::<Vec<_>>(), [((400., 0.), 0), ((0., 400.), 1)]);
        run(&mut s, HOLE_SECS + 1.);
        assert!(s.holes.is_empty() && s.fx.is_empty());
    }

    #[test]
    fn wreckage_stays_above_the_floor_and_goes() {
        let mut s = stage();
        s.explode((300., 300.));
        assert_eq!(s.fx.iter().filter(|f| matches!(f.kind, Kind::Piece { .. })).count(), 1);
        for _ in 0..300 {
            run(&mut s, 1. / 60.);
            assert!(s.fx.iter().all(|f| !matches!(f.kind, Kind::Piece { .. }) || f.at.1 <= 700.));
        }
        run(&mut s, 3.);
        assert!(s.fx.is_empty());
        s.leaves_wreck = false;
        s.explode((300., 300.));
        assert!(!s.fx.iter().any(|f| matches!(f.kind, Kind::Piece { .. })));
    }

    #[test]
    fn the_laser_follows_and_goes_out() {
        let mut s = stage();
        s.tick(0.02, &Ends { laser: Some((400., 200.)), ..ENDS });
        s.tick(0.02, &Ends { laser: Some((420., 210.)), ..ENDS });
        assert_eq!(s.laser.as_ref().map(|l| l.to), Some((420., 210.)));
        run(&mut s, 0.2);
        assert!(s.laser.is_none());
    }

    #[test]
    fn an_arc_starts_and_ends_where_it_should() {
        let mut rng = Rng::new(3);
        let a = Arcing::new(None, (10., 20.), (300., 80.), 1., &mut rng);
        let line = placed(&a.main, (10., 20.), (300., 80.));
        assert!(apart(line[0], (10., 20.)) < 0.1 && apart(line[line.len() - 1], (300., 80.)) < 0.1);
        assert!(a.forks.iter().all(|f| f.0 < a.main.len()));
    }
}
