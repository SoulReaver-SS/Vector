//! A pet: a character from a pack in the data directory's `pets/` that flies about over Vector's
//! window. It looks at new messages, picks fights with the pointer, and can be hit (a click) or
//! won over (a long press). Off unless a pack is there; its options are this device's own.

mod pack;
mod sim;
mod sound;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, DispatchPhase, HitboxBehavior, Hsla, MouseButton, MouseDownEvent, MouseUpEvent, PathBuilder, Pixels,
    Point, RenderImage, Task, WeakEntity, Window, canvas, div, fill, point, px, size,
};
use web_time::Instant;

use crate::backend::device;
use crate::theme::ca;
use crate::ui::VectorApp;
use pack::{OPAQUE, Pack, Strip};
pub use sim::Temper;
use sim::{Event, Mode, Sim, TAMED_SECS};
use sound::{Cue, Sounds};

pub const ON_KEY: &str = "pet";
const PACK_KEY: &str = "pet_pack";
const SIZE_KEY: &str = "pet_size";
const SOUND_KEY: &str = "pet_sound";
const TEMPER_KEY: &str = "pet_temper";
const THROUGH_KEY: &str = "pet_through";
const LIGHT_KEY: &str = "pet_light";
/// Sizes offered, in percent of the pack's own.
pub const SIZES: [u32; 5] = [50, 75, 100, 125, 150];

const HOLD_SECS: f32 = 0.65;
const HOLE_SECS: f32 = 25.;
const SHOT_EVERY: f32 = 0.095;
/// A pointer left alone this long is no longer worth a visit.
const POINTER_SECS: f32 = 90.;
/// The searchlight comes up over this long.
const LIT_SECS: f32 = 0.4;
/// The projection slot the searchlight is laid out through; the badge card has the first six.
const BEAM_SLOT: u8 = gpui::PROJECTION_SLOTS as u8;
/// The searchlight's side before it is laid out, which has to fit in the window.
const BEAM_FLAT: f32 = 128.;
/// The gap between draws while nobody is at the window.
const IDLE_FRAME: Duration = Duration::from_millis(50);

static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
static ON: OnceLock<AtomicBool> = OnceLock::new();

/// The folder packs are looked for in; `VECTOR_PETS` names another.
pub fn init(dir: Option<PathBuf>) {
    let root = std::env::var_os("VECTOR_PETS").map(PathBuf::from).or(dir);
    ROOT.set(root.filter(|r| !pack::list(r).is_empty())).ok();
}

/// Read when first asked for: the device's settings open after `init`.
fn switch() -> &'static AtomicBool {
    ON.get_or_init(|| AtomicBool::new(device::get(ON_KEY).is_none_or(|v| v == "true")))
}

/// A pack is there to show.
pub fn available() -> bool {
    ROOT.get().is_some_and(Option::is_some)
}

/// Reduce Motion chosen by hand hides it; the system's own wish doesn't, as a pet is only ever
/// here because someone put it here.
pub fn on() -> bool {
    available() && switch().load(Relaxed) && crate::motion::choice_value() != "on"
}

pub fn set_on(on: bool) {
    switch().store(on, Relaxed);
}

fn packs() -> Vec<(String, PathBuf)> {
    ROOT.get().and_then(Option::as_deref).map(pack::list).unwrap_or_default()
}

/// What its menu can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tame,
    Size(u32),
    Sound(Loudness),
    Light(Light),
    Mood(Temper),
    Through,
    Pack(String),
    Hide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Loudness {
    #[default]
    All,
    /// Everything but the steady hum.
    NoHum,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Light {
    Bright,
    #[default]
    Normal,
    Faint,
    Off,
}

impl Light {
    /// How strong its beams and its lamps are, in steps of [`OPAQUE`].
    fn steps(self) -> (u8, u8) {
        match self {
            Light::Bright => (OPAQUE, OPAQUE),
            Light::Normal => (4, 5),
            Light::Faint => (2, 3),
            Light::Off => (0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub size: u32,
    pub sound: Loudness,
    pub light: Light,
    pub temper: Temper,
    /// Clicks go to what is under it; the right button still opens its menu.
    pub through: bool,
}

impl Options {
    fn stored() -> Self {
        Self {
            size: device::get(SIZE_KEY).and_then(|v| v.parse().ok()).filter(|v| SIZES.contains(v)).unwrap_or(100),
            sound: match device::get(SOUND_KEY).as_deref() {
                Some("no-hum") => Loudness::NoHum,
                Some("off") => Loudness::Off,
                _ => Loudness::All,
            },
            light: match device::get(LIGHT_KEY).as_deref() {
                Some("bright") => Light::Bright,
                Some("faint") => Light::Faint,
                Some("off") => Light::Off,
                _ => Light::Normal,
            },
            temper: match device::get(TEMPER_KEY).as_deref() {
                Some("calm") => Temper::Calm,
                Some("fierce") => Temper::Fierce,
                _ => Temper::Normal,
            },
            through: device::get(THROUGH_KEY).as_deref() == Some("true"),
        }
    }

    fn store(&self) {
        device::set(SIZE_KEY, self.size.to_string());
        device::set(SOUND_KEY, match self.sound {
            Loudness::All => "all",
            Loudness::NoHum => "no-hum",
            Loudness::Off => "off",
        });
        device::set(LIGHT_KEY, match self.light {
            Light::Bright => "bright",
            Light::Normal => "normal",
            Light::Faint => "faint",
            Light::Off => "off",
        });
        device::set(TEMPER_KEY, match self.temper {
            Temper::Calm => "calm",
            Temper::Normal => "normal",
            Temper::Fierce => "fierce",
        });
        device::set(THROUGH_KEY, self.through.to_string());
    }
}

enum Kind {
    /// One picture, fading out; `grow`ing as it goes.
    Still { art: u16, turn: i16, grow: bool },
    /// A strip played once.
    Played(Strip),
    Piece { turns: Strip, at: f32, spin: f32 },
    Tracer { to: (f32, f32) },
    Ring,
}

struct Fx {
    kind: Kind,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    side: f32,
    age: f32,
    life: f32,
}

struct Hole {
    art: u16,
    x: f32,
    y: f32,
    side: f32,
    turn: i16,
    age: f32,
}

struct Burst {
    left: f32,
    shot_in: f32,
    jingle_in: f32,
}

struct Press {
    x: f32,
    y: f32,
    held: f32,
    spent: bool,
}

/// The sim's state eased for drawing.
#[derive(Default)]
struct View {
    heading: f32,
    tilt: f32,
    phase: f32,
    bob: f32,
    aim: (f32, f32),
    health_for: f32,
    /// How far the searchlight has come up.
    lit: f32,
}

/// One thing to paint, ready worked out: painting only places it.
enum Draw {
    Picture(Bounds<Pixels>, Arc<RenderImage>),
    Bar(Bounds<Pixels>, Hsla),
    Beam(Beam, Arc<RenderImage>),
    Shape(Vec<Point<Pixels>>, Hsla),
}

/// Where a beam starts, which way it points (radians), and how long and wide it is.
#[derive(Clone, Copy)]
struct Beam {
    from: (f32, f32),
    toward: f32,
    long: f32,
    wide: f32,
}

struct Loaded {
    pack: Pack,
    sim: Sim,
    sounds: Option<Sounds>,
}

pub struct Pet {
    app: WeakEntity<VectorApp>,
    loaded: Option<Loaded>,
    pub options: Options,
    /// Someone is on a call: it keeps quiet.
    pub hush: bool,
    view: View,
    fx: Vec<Fx>,
    holes: Vec<Hole>,
    burst: Option<Burst>,
    press: Option<Press>,
    pointer: Option<(f32, f32)>,
    pointer_still: f32,
    drawn_side: u16,
    /// The hum's level as last asked for; 0 when it is silent.
    hum: f32,
    quiet: bool,
    last: Instant,
    clock: f32,
    wake: Option<Task<()>>,
}

impl Pet {
    pub fn new(app: WeakEntity<VectorApp>, cx: &mut Context<Self>) -> Self {
        let mut pet = Self {
            app,
            loaded: None,
            options: Options::stored(),
            hush: false,
            view: View::default(),
            fx: vec![],
            holes: vec![],
            burst: None,
            press: None,
            pointer: None,
            pointer_still: 0.,
            drawn_side: 0,
            hum: 0.,
            quiet: false,
            last: Instant::now(),
            clock: 0.,
            wake: None,
        };
        pet.load(cx);
        pet
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let packs = packs();
        let chosen = device::get(PACK_KEY);
        let Some((name, dir)) = packs.iter().find(|(n, _)| Some(n) == chosen.as_ref()).or(packs.first()).cloned() else { return };
        cx.spawn(async move |this, cx| {
            let pack = cx.background_executor().spawn(async move { pack::load(&dir) }).await;
            this.update(cx, |pet, cx| match pack {
                Ok(pack) => pet.show(pack, cx),
                Err(e) => log::warn!("pet {name}: {e}"),
            })
            .ok();
        })
        .detach();
    }

    fn show(&mut self, mut pack: Pack, cx: &mut Context<Self>) {
        let sounds = pack.clips.take().map(Sounds::new);
        // device-clock: only seeds its wandering, never compared with a time.
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        // Its room comes with the first draw.
        let sim = Sim::new((1200., 760.), pack.size / 2., !pack.muzzle.is_empty(), self.options.temper, seed);
        self.view = View { heading: (pack.headings - 1) as f32 / 2., aim: sim.aim, ..Default::default() };
        self.fx.clear();
        self.holes.clear();
        (self.burst, self.press, self.hum, self.drawn_side) = (None, None, 0., 0);
        self.last = Instant::now();
        self.loaded = Some(Loaded { pack, sim, sounds });
        cx.notify();
    }

    /// Something new at this part of the window: it goes to look.
    pub fn glance(&mut self, x: f32, y: f32, window: &Window) {
        let room = window.viewport_size();
        if let Some(l) = &mut self.loaded {
            l.sim.glance(f32::from(room.width) * x, f32::from(room.height) * y);
        }
    }

    /// The packs to choose from, when there is more than one, and the one shown.
    pub fn choices(&self) -> Vec<(String, bool)> {
        let packs = packs();
        if packs.len() < 2 {
            return vec![];
        }
        let chosen = device::get(PACK_KEY).filter(|c| packs.iter().any(|(n, _)| n == c)).unwrap_or_else(|| packs[0].0.clone());
        packs.into_iter().map(|(n, _)| (n.clone(), n == chosen)).collect()
    }

    pub fn name(&self) -> Option<&str> {
        self.loaded.as_ref().map(|l| l.pack.name.as_str())
    }

    /// Whether its pack gives it any light to turn down.
    pub fn has_light(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| {
            let s = &l.pack.strips;
            !s.light.is_empty() || !s.lamps.is_empty() || s.searchlight.is_some()
        })
    }

    pub fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Tame => {
                if let Some(l) = &mut self.loaded {
                    l.sim.tame();
                }
            }
            Act::Size(v) => self.options.size = v,
            Act::Sound(v) => self.options.sound = v,
            Act::Light(v) => self.options.light = v,
            Act::Mood(v) => {
                self.options.temper = v;
                if let Some(l) = &mut self.loaded {
                    l.sim.temper = v;
                }
            }
            Act::Through => self.options.through = !self.options.through,
            Act::Pack(name) => {
                device::set(PACK_KEY, name);
                self.load(cx);
            }
            Act::Hide => return,
        }
        self.options.store();
        cx.notify();
    }

    fn side(&self) -> f32 {
        self.loaded.as_ref().map_or(0., |l| l.pack.size * self.options.size as f32 / 100.)
    }

    /// Runs the time since the last draw.
    fn advance(&mut self, window: &Window) {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        self.clock += dt;
        let side = self.side();
        let room = window.viewport_size();
        let room = (f32::from(room.width), f32::from(room.height));
        let mouse = window.mouse_position();
        let mouse = window.is_window_hovered().then(|| (f32::from(mouse.x), f32::from(mouse.y)));
        self.pointer_still = if mouse == self.pointer { self.pointer_still + dt } else { 0. };
        self.pointer = mouse;
        let about = mouse.filter(|_| self.pointer_still < POINTER_SECS);
        let Some(l) = &mut self.loaded else { return };
        l.sim.resize(room, side / 2.);
        if let Some(p) = &mut self.press
            && !p.spent
        {
            p.held += dt;
            if p.held >= HOLD_SECS {
                p.spent = true;
                l.sim.tame();
            }
        }
        let events = l.sim.tick(dt, about);
        self.ease(dt);
        for e in events {
            self.on_event(e);
        }
        self.shoot(dt);
        self.age(dt, room);
    }

    fn ease(&mut self, dt: f32) {
        let Some(l) = &self.loaded else { return };
        let (s, v) = (&l.sim, &mut self.view);
        let k = (dt * 7.).min(1.);
        v.aim.0 += (s.aim.0 - v.aim.0) * k;
        v.aim.1 += (s.aim.1 - v.aim.1) * k;
        // It turns through the front view toward where it goes, or what it aims at.
        let toward = if s.aiming() { v.aim.0 - s.x } else { s.vx * 0.9 };
        let half = (l.pack.headings - 1) as f32 / 2.;
        let want = half + half * (toward / 150.).clamp(-1., 1.);
        v.heading += (want - v.heading) * (dt * 5.).min(1.);
        v.tilt += ((s.vx / 500.).clamp(-0.22, 0.22) - v.tilt) * k;
        v.phase = (v.phase + dt * l.pack.spin) % l.pack.phases as f32;
        v.bob = (self.clock * 2.4).sin() * 5.;
        v.health_for = (v.health_for - dt).max(0.);
        let full = if s.mode == Mode::Fire { 0.6 } else { 1. };
        v.lit = if s.attacking() { (v.lit + dt / LIT_SECS).min(full) } else { 0. };
    }

    /// A place on the pack's pictures, in the window.
    fn anchor(&self, points: impl Fn(&Pack) -> &Vec<[f32; 2]>) -> (f32, f32) {
        let Some(l) = &self.loaded else { return (0., 0.) };
        let (x, y) = (l.sim.x, l.sim.y + self.view.bob);
        let Some([px, py]) = points(&l.pack).get(self.view.heading.round() as usize) else { return (x, y) };
        let (k, half) = (self.side() / l.pack.cell, l.pack.cell / 2.);
        let (dx, dy) = ((px - half) * k, (py - half) * k);
        let (sin, cos) = (tilt_degrees(self.view.tilt) as f32).to_radians().sin_cos();
        (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
    }

    fn play(&mut self, cue: Cue) {
        if self.quiet {
            return;
        }
        let Some(l) = &mut self.loaded else { return };
        if let Some(s) = &l.sounds {
            s.play(cue, l.sim.rng.below(s.takes(cue)));
        }
    }

    fn stop(&self, cue: Cue) {
        if let Some(s) = self.loaded.as_ref().and_then(|l| l.sounds.as_ref()) {
            s.stop(cue);
        }
    }

    fn on_event(&mut self, e: Event) {
        let Some(l) = &mut self.loaded else { return };
        let k = self.options.size as f32 / 100.;
        match e {
            Event::Entered => self.play(Cue::Arrive),
            Event::Locked => self.play(Cue::Lock),
            Event::Firing(secs) => {
                self.burst = Some(Burst { left: secs, shot_in: 0., jingle_in: 0. });
                if !self.quiet
                    && let Some(s) = &l.sounds
                {
                    s.play_loop(Cue::Gun, 1.);
                }
            }
            Event::Hit(x, y) => {
                self.view.health_for = 1.6;
                let sparks = one_of(&l.pack.strips.sparks, &mut l.sim);
                let turn = quarter(&mut l.sim);
                self.fx.extend(sparks.map(|art| Fx::still(art, turn, x, y, 90. * k, 0.25)));
                self.play(Cue::Hit);
            }
            Event::Destroyed(x, y) => {
                self.explode(x, y, k);
                self.play(Cue::Explode);
                self.play(Cue::Destroyed);
            }
            Event::Tamed => {
                let (x, y) = (l.sim.x, l.sim.y);
                self.fx.push(Fx { kind: Kind::Ring, x, y, vx: 0., vy: 0., side: 150. * k, age: 0., life: 0.6 });
                self.play(Cue::Tame);
            }
            Event::Freed => self.play(Cue::Free),
            Event::Chatter => self.play(Cue::Chatter),
        }
    }

    fn explode(&mut self, x: f32, y: f32, k: f32) {
        let Some(l) = &mut self.loaded else { return };
        let (strips, rng) = (&l.pack.strips, &mut l.sim.rng);
        if !strips.explosion.is_empty() {
            self.fx.push(Fx { kind: Kind::Played(strips.explosion.clone()), x, y, vx: 0., vy: 0., side: 300. * k, age: 0., life: 0.75 });
        }
        for &art in &strips.sparks {
            let turn = rng.below(12) as i16 * 30;
            self.fx.push(Fx::still(art, turn, x, y, 300. * k, rng.between(0.5, 0.8)).growing());
        }
        if let Some(&art) = strips.smoke.first() {
            for _ in 0..6 {
                let mut f = Fx::still(art, 0, x + rng.between(-40., 40.) * k, y + rng.between(-30., 30.) * k, 90. * k, rng.between(1.4, 2.2)).growing();
                (f.vx, f.vy) = (rng.between(-40., 40.), rng.between(-90., -40.));
                self.fx.push(f);
            }
        }
        for turns in &strips.pieces {
            if turns.is_empty() {
                continue;
            }
            let way = if rng.below(2) == 0 { -1. } else { 1. };
            self.fx.push(Fx {
                kind: Kind::Piece { turns: turns.clone(), at: rng.between(0., turns.len() as f32), spin: way * rng.between(6., 20.) },
                x: x + rng.between(-30., 30.) * k,
                y: y + rng.between(-30., 30.) * k,
                vx: rng.between(-420., 420.),
                vy: rng.between(-760., -280.),
                side: l.pack.size * 0.69 * k,
                age: 0.,
                life: 7.,
            });
        }
    }

    fn shoot(&mut self, dt: f32) {
        let Some(mut b) = self.burst.take() else { return };
        b.left -= dt;
        let up = self.loaded.as_ref().is_some_and(|l| l.sim.up());
        if b.left <= 0. || !up {
            self.stop(Cue::Gun);
            if up {
                self.play(Cue::GunEnd);
            }
            return;
        }
        b.shot_in -= dt;
        while b.shot_in <= 0. {
            b.shot_in += SHOT_EVERY;
            self.shot();
        }
        b.jingle_in -= dt;
        if b.jingle_in <= 0. {
            b.jingle_in = 0.75;
            self.play(Cue::Jingle);
        }
        self.burst = Some(b);
    }

    fn shot(&mut self) {
        let (x, y) = self.anchor(|p| &p.muzzle);
        let aim = self.view.aim;
        let k = self.options.size as f32 / 100.;
        let Some(l) = &mut self.loaded else { return };
        let to = (aim.0 + l.sim.rng.between(-26., 26.), aim.1 + l.sim.rng.between(-20., 20.));
        let flash = one_of(&l.pack.strips.flash, &mut l.sim);
        let sparks = one_of(&l.pack.strips.sparks, &mut l.sim);
        let hole = one_of(&l.pack.strips.holes, &mut l.sim);
        let turn = quarter(&mut l.sim);
        self.fx.push(Fx { kind: Kind::Tracer { to }, x, y, vx: 0., vy: 0., side: 0., age: 0., life: 0.05 });
        self.fx.extend(flash.map(|art| Fx::still(art, turn, x, y, 52. * k, 0.06)));
        self.fx.extend(sparks.map(|art| Fx::still(art, turn, to.0, to.1, 46. * k, 0.14)));
        if let Some(art) = hole {
            if self.holes.len() >= 150 {
                self.holes.remove(0);
            }
            self.holes.push(Hole { art, x: to.0, y: to.1, side: l.sim.rng.between(12., 17.), turn, age: 0. });
        }
    }

    fn age(&mut self, dt: f32, room: (f32, f32)) {
        for f in &mut self.fx {
            f.age += dt;
            f.x += f.vx * dt;
            f.y += f.vy * dt;
            if let Kind::Piece { turns, at, spin } = &mut f.kind {
                f.vy += 1100. * dt;
                *at = (*at + *spin * dt).rem_euclid(turns.len() as f32);
                if f.y > room.1 - 20. {
                    f.y = room.1 - 20.;
                    f.vy = if f.vy < 60. { 0. } else { -f.vy * 0.35 };
                    f.vx *= 0.6;
                    *spin *= 0.5;
                }
                if f.x < 20. || f.x > room.0 - 20. {
                    f.vx *= -0.5;
                    f.x = f.x.min(room.0 - 20.).max(20.);
                }
            }
        }
        self.fx.retain(|f| f.age < f.life);
        self.holes.iter_mut().for_each(|h| h.age += dt);
        self.holes.retain(|h| h.age < HOLE_SECS);
    }

    /// The steady sound of it flying, louder the faster it goes. Everything falls silent while
    /// Vector isn't the window in use, or during a call.
    fn keep_sound(&mut self, window: &Window) {
        let quiet = self.hush || !window.is_window_active() || self.options.sound == Loudness::Off;
        let Some(l) = &self.loaded else { return };
        let Some(s) = &l.sounds else { return };
        if quiet != self.quiet {
            self.quiet = quiet;
            self.hum = 0.;
            if quiet {
                s.hush();
            }
        }
        let wanted = !quiet && self.options.sound == Loudness::All && l.sim.mode != Mode::Down;
        let level = if wanted { 0.4 + 0.6 * (l.sim.vx.hypot(l.sim.vy) / 300.).min(1.) } else { 0. };
        if level == 0. && self.hum > 0. {
            s.stop(Cue::Hum);
            self.hum = 0.;
        } else if (level - self.hum).abs() > 0.05 {
            s.play_loop(Cue::Hum, level);
            self.hum = level;
        }
    }

    /// Everything to paint this frame, back to front.
    fn draws(&mut self, window: &Window) -> Vec<Draw> {
        let scale = window.scale_factor();
        let side = self.side();
        let eye = self.anchor(|p| &p.eye);
        let Some(Loaded { pack, sim: s, .. }) = &mut self.loaded else { return vec![] };
        let v = &self.view;
        let device = (side * scale).round() as u16;
        if device != self.drawn_side {
            pack.art.resized();
            self.drawn_side = device;
        }
        let look = if s.tamed > 0. { 2 } else { s.attacking() as usize };
        let heading = v.heading.round() as usize;
        let body = pack.body(look, heading, v.phase as usize);
        let light = pack.strips.light.get(heading).copied();
        let lamps = pack.strips.lamps.get(heading).copied();
        let searchlight = pack.strips.searchlight;
        let light_side = side * pack.light_wide;
        let (beams, glow) = self.options.light.steps();
        let art = &mut pack.art;
        // `side` is the size it is made at, `shown` the one it is drawn at.
        let mut picture = |id: u16, (x, y): (f32, f32), side: f32, shown: f32, turn: i16, fade: u8| {
            let made = (fade > 0).then(|| art.get(id, (side * scale).round() as u16, turn, fade)).flatten();
            made.map(|image| Draw::Picture(square(x, y, shown), image))
        };
        let mut out = vec![];
        for h in &self.holes {
            out.extend(picture(h.art, (h.x, h.y), h.side, h.side, h.turn, faded((HOLE_SECS - h.age) / 3.)));
        }
        let place = (s.x, s.y + v.bob);
        if s.mode != Mode::Down {
            let turn = tilt_degrees(v.tilt);
            // Light has no detail to lose, so it is made at half the size it is drawn at.
            let made = (light_side / 2.).min(pack::MAX_SIDE as f32 / scale);
            out.extend(light.and_then(|id| picture(id, place, made, light_side, turn, beams)));
            if s.attacking() && beams > 0 {
                let image = searchlight.and_then(|id| picture(id, eye, BEAM_FLAT / scale, BEAM_FLAT, 0, faded(v.lit)));
                let long = (v.aim.0 - eye.0).hypot(v.aim.1 - eye.1);
                if let Some(Draw::Picture(_, image)) = image {
                    let toward = (v.aim.1 - eye.1).atan2(v.aim.0 - eye.0);
                    let beam = Beam { from: eye, toward, long: (long * 1.15).max(1.), wide: (long * 0.28).max(40.) };
                    out.push(Draw::Beam(beam, image));
                }
            }
            out.extend(picture(body, place, side, side, turn, OPAQUE));
            out.extend(lamps.and_then(|id| picture(id, place, side, side, turn, glow)));
        }
        for f in &self.fx {
            let gone = f.age / f.life;
            let at = (f.x, f.y);
            match &f.kind {
                Kind::Still { art, turn, grow } => {
                    let shown = f.side * if *grow { 0.7 + 0.5 * gone } else { 1. };
                    out.extend(picture(*art, at, f.side, shown, *turn, faded(1. - gone)));
                }
                Kind::Played(strip) => {
                    let frame = ((gone * strip.len() as f32) as usize).min(strip.len() - 1);
                    out.extend(picture(strip[frame], at, f.side, f.side, 0, OPAQUE));
                }
                Kind::Piece { turns, at: turn, .. } => {
                    let id = turns[(*turn as usize).min(turns.len() - 1)];
                    out.extend(picture(id, at, f.side, f.side, 0, faded(f.life - f.age)));
                }
                Kind::Tracer { to } => out.push(Draw::Shape(line(at, *to, 1.), ca(255, 233, 168, 0.9))),
                Kind::Ring => {
                    let r = f.side * (0.33 + 0.67 * gone);
                    out.push(Draw::Shape(ring(at, r, 2., 1.), ca(120, 255, 150, 1. - gone)));
                }
            }
        }
        if !s.up() {
            return out;
        }
        let half = side / 2.;
        if v.health_for > 0. {
            let wide = side * 0.48;
            let step = wide / sim::HEALTH as f32;
            for i in 0..sim::HEALTH {
                let color = if i < s.health { ca(255, 106, 77, 1.) } else { ca(255, 255, 255, 0.15) };
                let left = s.x - wide / 2. + i as f32 * step;
                out.push(Draw::Bar(Bounds::new(spot((left, s.y + half)), size(px(step - 2.5), px(5.))), color));
            }
        }
        if s.tamed > 0. {
            let wide = side * 0.45;
            let from = spot((s.x - wide / 2., s.y - half));
            out.push(Draw::Bar(Bounds::new(from, size(px(wide), px(4.))), ca(255, 255, 255, 0.15)));
            out.push(Draw::Bar(Bounds::new(from, size(px(wide * s.tamed / TAMED_SECS), px(4.))), ca(120, 255, 150, 1.)));
        }
        if let Some(p) = &self.press
            && !p.spent
            && p.held > 0.1
        {
            out.push(Draw::Shape(ring(place, half * 1.2, 4., (p.held / HOLD_SECS).min(1.)), ca(120, 255, 150, 0.9)));
        }
        out
    }

    /// The part of it a click lands on, inside its rotor's sweep.
    fn body(&self) -> Option<Bounds<Pixels>> {
        let s = &self.loaded.as_ref().filter(|l| l.sim.up())?.sim;
        let (w, h) = (self.side() * 0.62, self.side() * 0.55);
        Some(Bounds::new(spot((s.x - w / 2., s.y + self.view.bob - h / 2.)), size(px(w), px(h))))
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.press.take()
            && !p.spent
            && let Some(l) = &mut self.loaded
        {
            l.sim.hit(p.x, p.y);
        }
        cx.notify();
    }

    /// The next frame: at the display's pace in front, fewer behind other windows or left alone.
    fn pace(&mut self, window: &Window, cx: &mut Context<Self>) {
        if window.animations_run() {
            self.wake = None;
            window.request_animation_frame();
        } else {
            self.wake = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(IDLE_FRAME).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
    }
}

impl Fx {
    fn still(art: u16, turn: i16, x: f32, y: f32, side: f32, life: f32) -> Self {
        Self { kind: Kind::Still { art, turn, grow: false }, x, y, vx: 0., vy: 0., side, age: 0., life }
    }

    fn growing(mut self) -> Self {
        if let Kind::Still { grow, .. } = &mut self.kind {
            *grow = true;
        }
        self
    }
}

fn one_of(strip: &Strip, sim: &mut Sim) -> Option<u16> {
    strip.get(sim.rng.below(strip.len())).copied()
}

/// A turn that makes one picture look like several.
fn quarter(sim: &mut Sim) -> i16 {
    sim.rng.below(8) as i16 * 45
}

fn tilt_degrees(tilt: f32) -> i16 {
    (tilt.to_degrees() / 3.).round() as i16 * 3
}

fn faded(left: f32) -> u8 {
    (left.clamp(0., 1.) * OPAQUE as f32).ceil() as u8
}

fn spot((x, y): (f32, f32)) -> Point<Pixels> {
    point(px(x), px(y))
}

fn square(x: f32, y: f32, side: f32) -> Bounds<Pixels> {
    Bounds::new(spot((x - side / 2., y - side / 2.)), size(px(side), px(side)))
}

/// Lays a picture at `flat` out as `beam`: its bottom edge's middle where the beam starts, its top
/// where it ends.
fn laid_out(flat: Bounds<Pixels>, beam: Beam, scale: f32) -> gpui::Projection {
    let (w, h) = (f32::from(flat.size.width), f32::from(flat.size.height));
    let (x, y) = (f32::from(flat.origin.x) + w / 2., f32::from(flat.origin.y) + h);
    let (sin, cos) = beam.toward.sin_cos();
    // What a step right, then a step down, on the picture comes to in the window.
    let (right, down) = ((-sin * beam.wide / w, cos * beam.wide / w), (-cos * beam.long / h, -sin * beam.long / h));
    let row = |right: f32, down: f32, from: f32| [right, down, (from - right * x - down * y) * scale];
    gpui::Projection::new(
        [row(right.0, down.0, beam.from.0), row(right.1, down.1, beam.from.1), [0., 0., 1.]],
        [0.; 6],
    )
}

/// A line `half` pixels either side of its middle.
fn line(a: (f32, f32), b: (f32, f32), half: f32) -> Vec<Point<Pixels>> {
    let d = (b.0 - a.0).hypot(b.1 - a.1).max(0.01);
    let (nx, ny) = ((b.1 - a.1) / d * half, (a.0 - b.0) / d * half);
    vec![spot((a.0 + nx, a.1 + ny)), spot((b.0 + nx, b.1 + ny)), spot((b.0 - nx, b.1 - ny)), spot((a.0 - nx, a.1 - ny))]
}

/// `part` of a circle, clockwise from the top.
fn ring(middle: (f32, f32), radius: f32, thick: f32, part: f32) -> Vec<Point<Pixels>> {
    let steps = (64. * part).ceil().max(2.) as usize;
    let on = |r: f32, i: usize| {
        let a = std::f32::consts::TAU * part * i as f32 / steps as f32;
        spot((middle.0 + r * a.sin(), middle.1 - r * a.cos()))
    };
    (0..=steps).map(|i| on(radius, i)).chain((0..=steps).rev().map(|i| on(radius - thick, i))).collect()
}

impl Render for Pet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.loaded.is_none() {
            return div().into_any_element();
        }
        self.advance(window);
        self.keep_sound(window);
        let draws = self.draws(window);
        let body = self.body();
        self.pace(window, cx);
        let through = self.options.through;
        let behavior = if through { HitboxBehavior::Normal } else { HitboxBehavior::BlockMouseExceptScroll };
        let pet = cx.entity().downgrade();
        canvas(
            move |room, window, _| body.map(|b| window.insert_hitbox(b + room.origin, behavior)),
            move |room, hit, window, _| {
                for d in draws {
                    match d {
                        Draw::Picture(at, image) => {
                            let at = at + room.origin;
                            window.paint_image(at, at, Default::default(), image, 0, false).ok();
                        }
                        Draw::Bar(at, color) => window.paint_quad(fill(at + room.origin, color)),
                        Draw::Beam(beam, image) => {
                            let flat = Bounds::new(room.origin, size(px(BEAM_FLAT), px(BEAM_FLAT)));
                            let from = (beam.from.0 + f32::from(room.origin.x), beam.from.1 + f32::from(room.origin.y));
                            window.set_projection(BEAM_SLOT, laid_out(flat, Beam { from, ..beam }, window.scale_factor()));
                            // A layer over all of it: what is drawn above what goes by where a
                            // picture lies flat.
                            window.paint_layer(room, |window| {
                                window.with_projection(BEAM_SLOT, |window| {
                                    window.paint_image(flat, flat, Default::default(), image, 0, false).ok();
                                });
                            });
                        }
                        Draw::Shape(pts, color) => {
                            let pts: Vec<_> = pts.into_iter().map(|p| p + room.origin).collect();
                            let mut b = PathBuilder::fill();
                            b.add_polygon(&pts, true);
                            if let Ok(path) = b.build() {
                                window.paint_path(path, color);
                            }
                        }
                    }
                }
                let Some(hit) = hit else { return };
                let (down, origin) = (pet.clone(), room.origin);
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || !hit.is_hovered(window) {
                        return;
                    }
                    match e.button {
                        MouseButton::Left if !through => {
                            let at = e.position - origin;
                            let press = Press { x: f32::from(at.x), y: f32::from(at.y), held: 0., spent: false };
                            down.update(cx, |p, _| p.press = Some(press)).ok();
                        }
                        MouseButton::Right => {
                            // Outside the pet's own update: the menu reads it.
                            let Ok(app) = down.read_with(cx, |p, _| p.app.clone()) else { return };
                            app.update(cx, |app, cx| app.pet_menu(e.position, cx)).ok();
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        pet.update(cx, |p, cx| {
                            if p.press.is_some() {
                                p.released(cx);
                            }
                        })
                        .ok();
                    }
                });
            },
        )
        .size_full()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_closes_on_itself_and_part_of_one_does_not() {
        let whole = ring((0., 0.), 10., 2., 1.);
        let (a, b) = (whole[0], whole[whole.len() / 2 - 1]);
        assert!((f32::from(a.x) - f32::from(b.x)).abs() < 0.01 && (f32::from(a.y) - f32::from(b.y)).abs() < 0.01);
        let half = ring((0., 0.), 10., 2., 0.5);
        assert!((f32::from(half[half.len() / 2 - 1].y) - 10.).abs() < 0.01);
    }

    #[test]
    fn a_beam_runs_from_the_eye_to_past_its_target() {
        let flat = Bounds::new(spot((10., 20.)), size(px(128.), px(128.)));
        let down = Beam { from: (300., 200.), toward: std::f32::consts::FRAC_PI_2, long: 400., wide: 100. };
        let p = laid_out(flat, down, 2.);
        // On device pixels, as the shader reads it.
        let at = |x: f32, y: f32| [0usize, 1].map(|i| (p.rows[i][0] * x * 2. + p.rows[i][1] * y * 2. + p.rows[i][2]).round());
        assert_eq!(at(74., 148.), [600., 400.]);
        assert_eq!(at(74., 20.), [600., 1200.]);
        assert_eq!((at(10., 20.), at(138., 20.)), ([700., 1200.], [500., 1200.]));
    }

    #[test]
    fn fading_and_tilting_go_in_steps() {
        assert_eq!((faded(1.), faded(5.), faded(0.01), faded(0.), faded(-1.)), (OPAQUE, OPAQUE, 1, 0, 0));
        assert_eq!((tilt_degrees(0.01), tilt_degrees(0.22), tilt_degrees(-0.22)), (0, 12, -12));
    }
}
