//! One that flies over the window, the pet itself or one an alarm called in: what it does, what
//! its fights leave in the air, and how both are drawn.

use gpui::{Bounds, Pixels, px, size};

use super::fx::{Ends, Stage};
use super::options::Options;
use super::pack::{Body, PLAIN, Pack, Skin};
use super::paint::{Beam, Brush, Draw, spot, steps, toward};
use super::sim::{self, At, Event, Rng, Sim, apart};
use super::sound::Cue;

/// The projection slot the pet's searchlight is laid out through; the badge card has the first six.
const BEAM_SLOT: u8 = gpui::PROJECTION_SLOTS as u8;
/// By [`Options::lamps`]: how much of a beam shows, how wide it is, and how much of the lamp.
const LAMPS: [(f32, f32, f32); 4] = [(0., 0., 0.), (0.15, 95., 0.55), (0.3, 125., 0.9), (0.52, 165., 1.)];
/// By [`Options::reach`].
const REACH: [f32; 3] = [180., 330., 580.];

/// What its muzzle shows for a moment after a shot.
struct Flash {
    left: f32,
    star: Option<u16>,
    turn: i16,
}

pub struct Flyer {
    /// Tells those called in apart; the pet itself is 0.
    pub id: u32,
    pub sim: Sim,
    stage: Stage,
    rng: Rng,
    /// Where it is in the loop of its movement.
    phase: f32,
    flash: Option<Flash>,
    shake: f32,
    puff_in: f32,
}

impl Flyer {
    pub fn new(id: u32, sim: Sim, pack: &Pack, seed: u64) -> Self {
        let stage = Stage::new(pack.strips.clone(), seed);
        Self { id, sim, stage, rng: Rng::new(seed), phase: 0., flash: None, shake: 0., puff_in: 0. }
    }

    /// Its middle as it is drawn.
    pub fn middle(&self) -> At {
        (self.sim.at.0, self.sim.at.1 + self.sim.bob())
    }

    fn heading(&self, pack: &Pack) -> usize {
        ((self.sim.heading + 1.) / 2. * (pack.headings - 1) as f32).round() as usize
    }

    /// Where a point on its pictures is in the window.
    fn placed(&self, pack: &Pack, side: f32, [x, y]: [f32; 2]) -> At {
        let (k, half) = (side / pack.cell, pack.cell / 2.);
        let (dx, dy) = ((x - half) * k, (y - half) * k);
        let (sin, cos) = (steps(self.sim.tilt, 3) as f32).to_radians().sin_cos();
        let (x, y) = self.middle();
        (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
    }

    fn anchor(&self, pack: &Pack, side: f32, points: impl Fn(&Body) -> &Vec<[f32; 2]>) -> At {
        match pack.bodies.get(self.sim.body).and_then(|b| points(b).get(self.heading(pack))) {
            Some(p) => self.placed(pack, side, *p),
            None => self.middle(),
        }
    }

    /// The part of it a click lands on, inside its rotor's sweep.
    pub fn reach(&self, side: f32) -> Option<Bounds<Pixels>> {
        let (w, h) = (side * 0.62, side * 0.55);
        let (x, y) = self.middle();
        self.sim.up().then(|| Bounds::new(spot((x - w / 2., y - h / 2.)), size(px(w), px(h))))
    }

    /// It has just changed its body in plain sight.
    pub fn changed(&mut self) {
        self.stage.changed(self.middle());
    }

    /// A game stings, from there to there.
    pub fn shock(&mut self, from: At, to: At) {
        self.stage.shock(from, to);
    }

    /// Shows what there is to see of an event.
    pub fn show(&mut self, e: Event, pack: &Pack, side: f32) {
        let (muzzle, eye, at) = (self.anchor(pack, side, |b| &b.muzzle), self.anchor(pack, side, |b| &b.eye), self.middle());
        let aim = self.sim.aim;
        match e {
            Event::Round(to) => {
                self.fired(pack, 0.06, 0.05);
                self.stage.round(muzzle, to);
            }
            Event::Rocket(to, bend) => {
                self.fired(pack, 0.12, 0.12);
                self.stage.rocket(muzzle, to, bend);
            }
            Event::Burn(to) => self.stage.burn(to),
            Event::Zap(off) => {
                self.shake = self.shake.max(0.08);
                self.stage.zap(muzzle, (aim.0 + off.0, aim.1 + off.1), off);
            }
            Event::Struck(p, harmed) => {
                self.shake = self.shake.max(if harmed { 0.25 } else { 0.15 });
                self.stage.struck(p, harmed);
            }
            Event::Bounced => self.stage.bumped((at.0, at.1 - side * 0.27)),
            Event::Destroyed(p) => self.stage.explode(p),
            Event::Sides(ours) => self.stage.sides(eye, ours),
            Event::Friend => self.stage.friend(eye),
            _ => {}
        }
    }

    /// It shot: its muzzle lights up, and it jolts.
    fn fired(&mut self, pack: &Pack, flash: f32, shake: f32) {
        let stars = &pack.strips.flash;
        let star = stars.get(self.rng.below(stars.len())).copied();
        self.flash = Some(Flash { left: flash, star, turn: self.rng.below(12) as i16 * 30 });
        self.shake = self.shake.max(shake);
    }

    /// Moves what is in the air along; what comes back is to be heard.
    pub fn age(&mut self, pack: &Pack, side: f32, dt: f32, floor: f32, o: &Options) -> Vec<(Cue, f32)> {
        let ends = Ends {
            muzzle: self.anchor(pack, side, |b| &b.muzzle),
            aim: self.sim.aim,
            laser: self.sim.beam.then(|| self.sim.burning()),
            floor,
            side,
        };
        let demo = self.sim.in_demo();
        self.stage.leaves_holes = o.holes || demo;
        self.stage.leaves_wreck = o.wreckage || demo;
        // Its rotor stutters once it is close to breaking down.
        let failing = self.sim.health <= 3;
        let pace = if failing { self.rng.between(0., 1.3) } else { 1. };
        self.phase = (self.phase + dt * pack.spin * pace) % pack.phases as f32;
        self.shake -= dt;
        self.flash.take_if(|f| {
            f.left -= dt;
            f.left <= 0.
        });
        self.puff_in -= dt;
        if (o.smoke || demo) && failing && self.sim.up() && self.puff_in <= 0. {
            self.puff_in = 0.12;
            let at = self.middle();
            let from = self.rng.near((at.0, at.1 - side * 0.17), 10. * side / sim::DRAWN);
            self.stage.puff(from);
        }
        self.stage.tick(dt, &ends)
    }

    /// Everything of it to paint this frame, back to front, onto `out`.
    pub fn draw(&mut self, pack: &mut Pack, skin: Option<&mut Skin>, side: f32, scale: f32, o: &Options, out: Vec<Draw>) -> Vec<Draw> {
        let (eye, muzzle) = (self.anchor(pack, side, |b| &b.eye), self.anchor(pack, side, |b| &b.muzzle));
        let (middle, heading) = (self.middle(), self.heading(pack));
        let lamps: Vec<(At, f32, f32, f32)> = pack
            .bodies
            .get(self.sim.body)
            .and_then(|b| b.lamps.get(heading))
            .into_iter()
            .flatten()
            .map(|&[x, y, dx, dy, long, seen]| (self.placed(pack, side, [x, y]), dy.atan2(dx), long, seen))
            .collect();
        let jolt = if self.shake > 0. { self.rng.near((0., 0.), 3. * side / sim::DRAWN) } else { (0., 0.) };
        let s = &self.sim;
        let strips = pack.strips.clone();
        let k = side / pack.cell;
        let full = side / sim::DRAWN;
        let mut back = Brush { art: &mut pack.art, scale, out };
        self.stage.draw_holes(&mut back);
        self.stage.draw(&mut back, side);
        let demo = s.in_demo();
        let lit = if demo { o.lamps.max(2) } else { o.lamps };
        let (beam, wide, glow) = LAMPS[lit as usize];
        let on = if s.up() && s.blink() { 1. } else { 0. };
        // Out of the way, it doesn't shine across the whole window either.
        let (dim, short) = if s.at_edges() { (0.55, 0.65) } else { (1., 1.) };
        let tilt = steps(s.tilt, 3);
        let turned = (tilt as f32).to_radians();
        for &(at, way, long, _) in &lamps {
            let much = beam * on * dim * (0.55 + 0.45 * long.min(1.));
            let long = REACH[o.reach as usize] * full * short * long.max(0.22);
            back.along(strips.beam, Beam { from: at, toward: way + turned, long, wide: wide * full }, [255, 179, 92], much);
        }
        if s.up() && s.lit > 0. && (o.searchlight || demo) {
            let long = apart(eye, s.aim).max(1.);
            let (tint, much) = ([255, 64, 51], 0.55 * s.lit);
            if self.id == 0 {
                let beam = Beam { from: eye, toward: toward(eye, s.aim), long: long * 1.15, wide: (long * 0.28).max(40.) };
                back.beam(BEAM_SLOT, strips.beam, beam, tint, much);
            } else {
                // Only one goes through the slot: these come in lengths that share pictures.
                let long = steps(long * 1.15, 30).max(30) as f32;
                let beam = Beam { from: eye, toward: toward(eye, s.aim), long, wide: (long * 0.24).max(40.) };
                back.along(strips.beam, beam, tint, much);
            }
        }
        let mut out = back.out;
        if !s.up() {
            return out;
        }
        if let Some(skin) = skin {
            let look = if s.ours { 2 } else { s.attacking() as usize };
            let id = skin.picture(look, heading, self.phase as usize);
            // Scorched, once it is close to breaking down.
            let tint = if s.health < 3 { [191; 3] } else { PLAIN };
            let mut body = Brush { art: &mut skin.art, scale, out };
            body.picture(Some(id), (middle.0 + jolt.0, middle.1 + jolt.1), side, side, tilt, tint, 1.);
            out = body.out;
        }
        let mut front = Brush { art: &mut pack.art, scale, out };
        for &(at, _, _, seen) in &lamps {
            front.picture(strips.flare, at, 32. * k, 32. * k, 0, [255, 217, 140], glow * seen * on);
        }
        if let Some(f) = &self.flash {
            let much = (f.left / 0.12).min(1.);
            let cone = Beam { from: muzzle, toward: toward(muzzle, s.aim), long: 80. * k, wide: 46. * k };
            front.along(strips.cone, cone, PLAIN, 0.9 * much);
            front.picture(f.star, muzzle, 68. * k, 68. * k, f.turn, PLAIN, much);
        }
        front.out
    }
}
