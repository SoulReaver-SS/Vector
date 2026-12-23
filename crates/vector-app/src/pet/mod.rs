//! A pet: a character from a pack in the data directory's `pets/` that flies about over Vector's
//! window. It looks at new messages, picks fights, and can be shot, thrown, or won over in a
//! small game. Off unless a pack is there; its options are this device's own.

mod demo;
mod edge;
mod fx;
mod game;
mod gauge;
mod options;
mod pack;
mod paint;
mod sim;
mod sound;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, DispatchPhase, FocusHandle, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Task, WeakEntity, Window, canvas, div, px, size,
};
use web_time::Instant;

use crate::backend::device;
use crate::ui::VectorApp;
pub use edge::{BOTTOM, LEFT, RIGHT, TOP};
use fx::{Ends, Stage};
pub use options::{Options, SIZES};
use pack::{Body, PLAIN, Pack, Skin};
use paint::{Beam, Brush, Draw, spot, steps, toward};
pub use sim::{Prey, Temper};
use sim::{At, Event, Rng, Sim, apart};
use sound::{Cue, Group, Sounds};

pub const ON_KEY: &str = "pet";
const PACK_KEY: &str = "pet_pack";
/// A press that moves this far picks it up.
const DRAG: f32 = 8.;
/// The projection slot the searchlight is laid out through; the badge card has the first six.
const BEAM_SLOT: u8 = gpui::PROJECTION_SLOTS as u8;
/// The gap between draws while nobody is at the window.
const IDLE_FRAME: Duration = Duration::from_millis(50);
/// By [`Options::lamps`]: how much of a beam shows, how wide it is, and how much of the lamp.
const LAMPS: [(f32, f32, f32); 4] = [(0., 0., 0.), (0.15, 95., 0.55), (0.3, 125., 0.9), (0.52, 165., 1.)];
/// By [`Options::reach`].
const REACH: [f32; 3] = [180., 330., 580.];
const GAUGE: [f32; 3] = [0.8, 1., 1.3];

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
    /// Start the demo, or end it.
    Demo,
    /// Win it over at once, or let it go.
    Side,
    Attack(Prey),
    /// Become this body, or any other.
    Change(Option<usize>),
    Destroy,
    Set(Box<Options>),
    Pack(String),
    Hide,
}

/// What its menu has to know of it.
pub struct State {
    pub name: String,
    pub demo: bool,
    pub ours: bool,
    /// It needs no winning over, or can't be won over now.
    pub settled: bool,
    pub up: bool,
    /// Whether the pointer and a spot are there for it to attack.
    pub can_attack: (bool, bool),
    /// Each body: its key, its name, and whether it is the one shown.
    pub bodies: Vec<(String, String, bool)>,
    /// One of them takes no harm unless it is made to.
    pub tough: bool,
    /// It has lamps to shine with.
    pub lights: bool,
}

struct Press {
    from: At,
    held: bool,
}

/// What its muzzle shows for a moment after a shot.
struct Flash {
    left: f32,
    star: Option<u16>,
    turn: i16,
}

struct Loaded {
    pack: Pack,
    skin: Option<Skin>,
    /// The body it is about to change to.
    next: Option<Skin>,
    sim: Sim,
    stage: Stage,
    sounds: Option<Sounds>,
}

pub struct Pet {
    app: WeakEntity<VectorApp>,
    loaded: Option<Loaded>,
    pub options: Options,
    /// Someone is on a call: it keeps quiet.
    pub hush: bool,
    rng: Rng,
    /// Where it is in the loop of its movement.
    phase: f32,
    flash: Option<Flash>,
    shake: f32,
    puff_in: f32,
    press: Option<Press>,
    /// Where the game's gauge is, while one is on.
    gauge: Option<At>,
    focus: FocusHandle,
    /// What had the keyboard before the game took it.
    before: Option<FocusHandle>,
    drawn_side: u16,
    /// The hum's level as last asked for; 0 when it is silent.
    hum: f32,
    /// The loops that would be heard now, for when it is quiet no longer.
    loops: Vec<Cue>,
    quiet: bool,
    last: Instant,
    fetching: Option<Task<()>>,
    wake: Option<Task<()>>,
    /// What keeps it going while Vector is hidden.
    unseen: Option<Task<()>>,
}

impl Pet {
    pub fn new(app: WeakEntity<VectorApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // device-clock: only seeds its wandering, never compared with a time.
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        let mut pet = Self {
            app,
            loaded: None,
            options: Options::stored(),
            hush: false,
            rng: Rng::new(seed),
            phase: 0.,
            flash: None,
            shake: 0.,
            puff_in: 0.,
            press: None,
            gauge: None,
            focus: cx.focus_handle(),
            before: None,
            drawn_side: 0,
            hum: 0.,
            loops: vec![],
            quiet: false,
            last: Instant::now(),
            fetching: None,
            wake: None,
            unseen: None,
        };
        pet.load(cx);
        // Hidden, it is never drawn, and what was playing would go on.
        cx.observe_window_activation(window, |pet, window, _| pet.keep_sound(window)).detach();
        cx.observe_window_visibility(window, |pet, _, window, cx| {
            pet.keep_sound(window);
            pet.keep_flying(window, cx);
        })
        .detach();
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
        let traits = pack.bodies.iter().map(|b| b.traits).collect();
        let rota = rota(&pack.bodies, &self.options);
        let seed = self.rng.between(1., 1e9) as u64;
        // Its room comes with the first draw.
        let sim = Sim::new((1200., 760.), pack.size, traits, rota, self.options.habits, seed);
        let stage = Stage::new(pack.strips.clone(), seed);
        (self.flash, self.press, self.gauge, self.fetching) = (None, None, None, None);
        (self.hum, self.drawn_side, self.phase) = (0., 0, 0.);
        self.loops.clear();
        self.last = Instant::now();
        self.loaded = Some(Loaded { pack, skin: None, next: None, sim, stage, sounds });
        cx.notify();
    }

    /// Reads a body's pictures, unless they are at hand.
    fn fetch(&mut self, body: usize, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        if l.skin.iter().chain(&l.next).any(|s| s.body == body) {
            return l.sim.fetched(body, true);
        }
        let Some(order) = l.pack.order(body) else { return l.sim.fetched(body, false) };
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let skin = cx.background_executor().spawn(async move { pack::skin(body, &order) }).await;
            this.update(cx, |pet, cx| {
                let Some(l) = &mut pet.loaded else { return };
                l.sim.fetched(body, skin.is_ok());
                match skin {
                    Ok(skin) => l.next = Some(skin),
                    Err(e) => log::warn!("pet body {body}: {e}"),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn wear(&mut self, body: usize, seen: bool) {
        let middle = self.middle();
        let Some(l) = &mut self.loaded else { return };
        if l.next.as_ref().is_some_and(|n| n.body == body) {
            l.skin = l.next.take();
        }
        if let Some(s) = &mut l.sounds {
            s.body = body;
        }
        if seen {
            l.stage.changed(middle);
        }
    }

    /// Something new at this part of the window: it goes to look.
    pub fn glance(&mut self, x: f32, y: f32, window: &Window) {
        let room = window.viewport_size();
        if let Some(l) = &mut self.loaded {
            l.sim.glance((f32::from(room.width) * x, f32::from(room.height) * y));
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

    pub fn state(&self) -> Option<State> {
        let l = self.loaded.as_ref()?;
        let bodies = &l.pack.bodies;
        Some(State {
            name: bodies.get(l.sim.body)?.name.clone(),
            demo: l.sim.in_demo(),
            ours: l.sim.ours,
            settled: l.sim.traits().ally || l.sim.game.is_some() || !l.sim.up(),
            up: l.sim.up(),
            can_attack: l.sim.can_attack(),
            bodies: bodies.iter().enumerate().map(|(i, b)| (b.key.clone(), b.name.clone(), i == l.sim.body)).collect(),
            tough: bodies.iter().any(|b| b.traits.tough),
            lights: l.pack.strips.beam.is_some() || l.pack.strips.flare.is_some(),
        })
    }

    pub fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Set(options) => {
                self.options = *options;
                self.options.store();
                self.heed();
            }
            Act::Pack(name) => {
                device::set(PACK_KEY, name);
                self.load(cx);
            }
            Act::Hide => {}
            act => {
                let Some(l) = &mut self.loaded else { return };
                match act {
                    Act::Demo if l.sim.in_demo() => l.sim.stop_demo(),
                    Act::Demo => l.sim.start_demo(),
                    Act::Side => l.sim.change_sides(),
                    Act::Attack(prey) => l.sim.attack(prey),
                    Act::Destroy => l.sim.destroy(),
                    Act::Change(to) => {
                        l.sim.change(to);
                        // One told to stay as it is stays as it is now told to be.
                        if let (Some(b), true) = (to.and_then(|i| l.pack.bodies.get(i)), self.options.only.is_some()) {
                            self.options.only = Some(b.key.clone());
                            self.options.store();
                            self.heed();
                        }
                    }
                    _ => {}
                }
            }
        }
        cx.notify();
    }

    /// Lives by its options from now on.
    fn heed(&mut self) {
        let o = &self.options;
        if let Some(l) = &mut self.loaded {
            let rota = rota(&l.pack.bodies, o);
            if l.sim.habits != o.habits || l.sim.rota != rota {
                (l.sim.habits, l.sim.rota) = (o.habits, rota);
                l.sim.rewind();
            }
        }
        for cue in self.loops.clone() {
            self.start(cue);
        }
    }

    fn side(&self) -> f32 {
        self.loaded.as_ref().map_or(0., |l| l.pack.size * self.options.size as f32 / 100.)
    }

    /// Its middle as it is drawn.
    fn middle(&self) -> At {
        self.loaded.as_ref().map_or((0., 0.), |l| (l.sim.at.0, l.sim.at.1 + l.sim.bob()))
    }

    /// Runs the time since the last draw.
    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let side = self.side();
        let room = window.viewport_size();
        let room = (f32::from(room.width), f32::from(room.height));
        let mouse = window.mouse_position();
        let mouse = window.is_window_hovered().then(|| (f32::from(mouse.x), f32::from(mouse.y)));
        let Some(l) = &mut self.loaded else { return };
        l.sim.resize(room, side);
        l.sim.scans = self.options.searchlight || l.sim.in_demo();
        for e in l.sim.tick(dt, mouse) {
            self.on_event(e, mouse, cx);
        }
        self.keep_gauge(room, window, cx);
        self.age(dt, room.1);
    }

    fn age(&mut self, dt: f32, floor: f32) {
        let ends = Ends {
            muzzle: self.anchor(|b| &b.muzzle),
            aim: self.loaded.as_ref().map_or((0., 0.), |l| l.sim.aim),
            laser: self.loaded.as_ref().filter(|l| l.sim.beam).map(|l| l.sim.burning()),
            floor,
            side: self.side(),
        };
        let (at, smokes) = (self.middle(), self.options.smoke);
        let Some(l) = &mut self.loaded else { return };
        let demo = l.sim.in_demo();
        l.stage.leaves_holes = self.options.holes || demo;
        l.stage.leaves_wreck = self.options.wreckage || demo;
        // Its rotor stutters once it is close to breaking down.
        let failing = l.sim.health <= 3;
        let pace = if failing { self.rng.between(0., 1.3) } else { 1. };
        self.phase = (self.phase + dt * l.pack.spin * pace) % l.pack.phases as f32;
        self.shake -= dt;
        self.flash.take_if(|f| {
            f.left -= dt;
            f.left <= 0.
        });
        self.puff_in -= dt;
        if (smokes || demo) && failing && l.sim.up() && self.puff_in <= 0. {
            self.puff_in = 0.12;
            let from = self.rng.near((at.0, at.1 - ends.side * 0.17), 10. * ends.side / sim::DRAWN);
            l.stage.puff(from);
        }
        for (cue, level) in l.stage.tick(dt, &ends) {
            self.play(cue, level);
        }
    }

    fn body(&self) -> Option<&Body> {
        let l = self.loaded.as_ref()?;
        l.pack.bodies.get(l.sim.body)
    }

    fn heading(&self) -> usize {
        self.loaded.as_ref().map_or(0, |l| ((l.sim.heading + 1.) / 2. * (l.pack.headings - 1) as f32).round() as usize)
    }

    /// Where a point on its pictures is in the window.
    fn placed(&self, [x, y]: [f32; 2]) -> At {
        let Some(l) = &self.loaded else { return (0., 0.) };
        let (k, half) = (self.side() / l.pack.cell, l.pack.cell / 2.);
        let (dx, dy) = ((x - half) * k, (y - half) * k);
        let (sin, cos) = (steps(l.sim.tilt, 3) as f32).to_radians().sin_cos();
        let (x, y) = self.middle();
        (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
    }

    fn anchor(&self, points: impl Fn(&Body) -> &Vec<[f32; 2]>) -> At {
        match self.body().and_then(|b| points(b).get(self.heading())) {
            Some(p) => self.placed(*p),
            None => self.middle(),
        }
    }

    fn play(&mut self, cue: Cue, level: f32) {
        let level = level * self.options.level(cue.group());
        if self.quiet || level <= 0. {
            return;
        }
        if let Some(s) = self.loaded.as_ref().and_then(|l| l.sounds.as_ref()) {
            s.play(cue, self.rng.below(s.takes(cue)), level);
        }
    }

    /// Starts a loop, or brings it to the level it should have now.
    fn start(&self, cue: Cue) {
        if !self.quiet
            && let Some(s) = self.loaded.as_ref().and_then(|l| l.sounds.as_ref())
        {
            s.play_loop(cue, self.options.level(cue.group()));
        }
    }

    fn stop(&self, cue: Cue) {
        if let Some(s) = self.loaded.as_ref().and_then(|l| l.sounds.as_ref()) {
            s.stop(cue);
        }
    }

    fn on_event(&mut self, e: Event, pointer: Option<At>, cx: &mut Context<Self>) {
        match e {
            Event::Cue(cue, level) => return self.play(cue, level),
            Event::Loop(cue) => {
                self.loops.push(cue);
                return self.start(cue);
            }
            Event::Stop(cue) => {
                self.loops.retain(|c| *c != cue);
                return self.stop(cue);
            }
            Event::Fetch(body) => return self.fetch(body, cx),
            Event::Wear(body, seen) => return self.wear(body, seen),
            Event::Round(_) => self.fired(0.06, 0.05),
            Event::Rocket(..) => self.fired(0.12, 0.12),
            Event::Zap(_) => self.shake = self.shake.max(0.08),
            Event::Struck(_, harmed) => self.shake = self.shake.max(if harmed { 0.25 } else { 0.15 }),
            _ => {}
        }
        let (muzzle, eye, at) = (self.anchor(|b| &b.muzzle), self.anchor(|b| &b.eye), self.middle());
        let (gauge, scale) = (self.gauge.unwrap_or(at), GAUGE[self.options.gauge as usize]);
        let side = self.side();
        let Some(l) = &mut self.loaded else { return };
        let (s, aim) = (&mut l.stage, l.sim.aim);
        match e {
            Event::Round(to) => s.round(muzzle, to),
            Event::Rocket(to, bend) => s.rocket(muzzle, to, bend),
            Event::Burn(to) => s.burn(to),
            Event::Zap(off) => s.zap(muzzle, (aim.0 + off.0, aim.1 + off.1), off),
            Event::Struck(p, harmed) => s.struck(p, harmed),
            Event::Bounced => s.bumped((at.0, at.1 - side * 0.27)),
            Event::Destroyed(p) => s.explode(p),
            Event::Sides(ours) => s.sides(eye, ours),
            Event::Friend => s.friend(eye),
            Event::Shock(needle) => s.shock(gauge::needle(gauge, scale, needle), pointer.unwrap_or(at)),
            _ => {}
        }
    }

    /// It shot: its muzzle lights up, and it jolts.
    fn fired(&mut self, flash: f32, shake: f32) {
        let Some(l) = &self.loaded else { return };
        let stars = &l.pack.strips.flash;
        let star = stars.get(self.rng.below(stars.len())).copied();
        self.flash = Some(Flash { left: flash, star, turn: self.rng.below(12) as i16 * 30 });
        self.shake = self.shake.max(shake);
    }

    /// Puts the gauge up when a game starts, with the keyboard on it, and gives that back after.
    fn keep_gauge(&mut self, room: At, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.side();
        let Some(l) = &self.loaded else { return };
        let game = l.sim.game.as_ref();
        if game.is_some() == self.gauge.is_some() {
            return;
        }
        let by_hand = game.is_some_and(|g| !g.auto);
        self.gauge = game.map(|_| gauge::place(l.sim.at, side / sim::DRAWN, GAUGE[self.options.gauge as usize], room));
        let to = if by_hand {
            self.before = window.focused(cx);
            Some(self.focus.clone())
        } else {
            self.before.take().filter(|_| self.focus.is_focused(window))
        };
        if let Some(to) = to {
            window.defer(cx, move |window, cx| window.focus(&to, cx));
        }
    }

    /// Goes on by a clock of its own while Vector is hidden, if it is to be heard then.
    fn keep_flying(&mut self, window: &Window, cx: &mut Context<Self>) {
        let unseen = self.options.away == 2 && !window.visibility().is_visible();
        self.unseen = unseen.then(|| {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(IDLE_FRAME).await;
                    let on = this.update_in(cx, |pet, window, cx| {
                        // A call or the lock screen may have come meanwhile.
                        pet.hush = pet.app.upgrade().is_none_or(|app| app.read(cx).pet_hushed());
                        pet.advance(window, cx);
                        pet.keep_sound(window);
                    });
                    if on.is_err() {
                        break;
                    }
                }
            })
        });
    }

    /// The steady sound of it flying, louder the faster it goes. Everything falls silent during a
    /// call, and while Vector isn't in front unless it is to play on.
    fn keep_sound(&mut self, window: &Window) {
        let away = match self.options.away {
            0 => !window.is_window_active(),
            1 => !window.visibility().is_visible(),
            _ => false,
        };
        let quiet = self.hush || away || self.options.muted;
        let Some(l) = &self.loaded else { return };
        let Some(s) = &l.sounds else { return };
        let turned = quiet != self.quiet;
        if turned {
            self.quiet = quiet;
            self.hum = 0.;
            if quiet {
                s.hush();
            }
        }
        let pace = (l.sim.v.0.hypot(l.sim.v.1) / 300.).min(1.);
        let level = if quiet || !l.sim.up() { 0. } else { (0.38 + 0.62 * pace) * self.options.level(Group::Hum) };
        if level == 0. && self.hum > 0. {
            s.stop(Cue::Hum);
            self.hum = 0.;
        } else if (level - self.hum).abs() > 0.02 || level > 0. && self.hum == 0. {
            s.play_loop(Cue::Hum, level);
            self.hum = level;
        }
        if turned && !quiet {
            self.loops.iter().for_each(|cue| self.start(*cue));
        }
    }

    /// Everything to paint this frame, back to front.
    fn draws(&mut self, window: &Window) -> Vec<Draw> {
        let scale = window.scale_factor();
        let side = self.side();
        let (eye, muzzle, middle, heading) = (self.anchor(|b| &b.eye), self.anchor(|b| &b.muzzle), self.middle(), self.heading());
        let lamps: Vec<(At, f32, f32, f32)> = self
            .body()
            .and_then(|b| b.lamps.get(heading))
            .into_iter()
            .flatten()
            .map(|&[x, y, dx, dy, long, seen]| (self.placed([x, y]), dy.atan2(dx), long, seen))
            .collect();
        let jolt = if self.shake > 0. { self.rng.near((0., 0.), 3. * side / sim::DRAWN) } else { (0., 0.) };
        let Some(Loaded { pack, skin, sim: s, stage, .. }) = &mut self.loaded else { return vec![] };
        let device = (side * scale).round() as u16;
        if device != self.drawn_side {
            self.drawn_side = device;
            pack.art.resized();
            skin.iter_mut().for_each(|skin| skin.art.resized());
        }
        let strips = pack.strips.clone();
        let k = side / pack.cell;
        let full = side / sim::DRAWN;
        let mut back = Brush { art: &mut pack.art, scale, out: vec![] };
        stage.draw_holes(&mut back);
        stage.draw(&mut back, side);
        let demo = s.in_demo();
        let lit = if demo { self.options.lamps.max(2) } else { self.options.lamps };
        let (beam, wide, glow) = LAMPS[lit as usize];
        let on = if s.up() && s.blink() { 1. } else { 0. };
        // Out of the way, it doesn't shine across the whole window either.
        let (dim, short) = if s.at_edges() { (0.55, 0.65) } else { (1., 1.) };
        let tilt = steps(s.tilt, 3);
        let turned = (tilt as f32).to_radians();
        for &(at, way, long, _) in &lamps {
            let much = beam * on * dim * (0.55 + 0.45 * long.min(1.));
            let long = REACH[self.options.reach as usize] * full * short * long.max(0.22);
            back.along(strips.beam, Beam { from: at, toward: way + turned, long, wide: wide * full }, [255, 179, 92], much);
        }
        if s.up() && s.lit > 0. && (self.options.searchlight || demo) {
            let long = apart(eye, s.aim).max(1.);
            let beam = Beam { from: eye, toward: toward(eye, s.aim), long: long * 1.15, wide: (long * 0.28).max(40.) };
            back.beam(BEAM_SLOT, strips.beam, beam, [255, 64, 51], 0.55 * s.lit);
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
        if let (Some(game), Some(at)) = (&s.game, self.gauge) {
            gauge::draw(game, at, GAUGE[self.options.gauge as usize], &mut front);
        }
        front.out
    }

    /// The part of it a click lands on, inside its rotor's sweep.
    fn reach(&self) -> Option<Bounds<Pixels>> {
        self.loaded.as_ref().filter(|l| l.sim.up())?;
        let (w, h) = (self.side() * 0.62, self.side() * 0.55);
        let (x, y) = self.middle();
        Some(Bounds::new(spot((x - w / 2., y - h / 2.)), size(px(w), px(h))))
    }

    fn dragged(&mut self, p: At) {
        let (Some(press), Some(l)) = (&mut self.press, &mut self.loaded) else { return };
        if !press.held && apart(press.from, p) > DRAG {
            press.held = true;
            l.sim.grab(press.from);
        }
        if press.held {
            l.sim.carry(p);
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if let (Some(press), Some(l)) = (self.press.take(), &mut self.loaded) {
            if press.held { l.sim.throw() } else { l.sim.click(press.from) }
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        match e.keystroke.key.as_str() {
            "space" | "enter" => l.sim.stop_needle(),
            "escape" => l.sim.quit_game(),
            _ => return,
        }
        cx.stop_propagation();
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

fn rota(bodies: &[Body], o: &Options) -> Vec<usize> {
    o.rota(&bodies.iter().map(|b| b.key.as_str()).collect::<Vec<_>>())
}

impl Render for Pet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.loaded.is_none() {
            return div().into_any_element();
        }
        self.advance(window, cx);
        self.keep_sound(window);
        let draws = self.draws(window);
        let reach = self.reach();
        self.pace(window, cx);
        let through = self.options.through;
        let behavior = if through { HitboxBehavior::Normal } else { HitboxBehavior::BlockMouseExceptScroll };
        let pet = cx.entity().downgrade();
        let layer = canvas(
            move |room, window, _| reach.map(|b| window.insert_hitbox(b + room.origin, behavior)),
            move |room, hit, window, cx| {
                for d in draws {
                    d.paint(room, window, cx);
                }
                let origin = room.origin;
                let at = move |p: gpui::Point<Pixels>| (f32::from(p.x - origin.x), f32::from(p.y - origin.y));
                let (moved, up) = (pet.clone(), pet.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    moved
                        .update(cx, |p, cx| match e.pressed_button {
                            _ if p.press.is_none() => {}
                            Some(MouseButton::Left) => p.dragged(at(e.position)),
                            // Let go of outside the window.
                            _ => p.released(cx),
                        })
                        .ok();
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        up.update(cx, |p, cx| {
                            if p.press.is_some() {
                                p.released(cx);
                            }
                        })
                        .ok();
                    }
                });
                let Some(hit) = hit else { return };
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || !hit.is_hovered(window) {
                        return;
                    }
                    match e.button {
                        MouseButton::Left if !through => {
                            let press = Press { from: at(e.position), held: false };
                            pet.update(cx, |p, _| p.press = Some(press)).ok();
                        }
                        MouseButton::Right => {
                            // Outside the pet's own update: the menu reads it.
                            let Ok(app) = pet.read_with(cx, |p, _| p.app.clone()) else { return };
                            app.update(cx, |app, cx| app.pet_menu(e.position, cx)).ok();
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                });
            },
        )
        .size_full();
        let by_hand = self.loaded.as_ref().and_then(|l| l.sim.game.as_ref()).is_some_and(|g| !g.auto);
        let gauge = self.gauge.filter(|_| by_hand).map(|(x, y)| {
            let k = GAUGE[self.options.gauge as usize];
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(gauge::SIZE.0 * k))
                .h(px(gauge::SIZE.1 * k))
                .occlude()
                .track_focus(&self.focus)
                // Keeps the app's own keys off it, as a menu does.
                .key_context("Menu") // i18n-exempt: key context
                .on_key_down(cx.listener(|p, e: &KeyDownEvent, _, cx| p.key(e, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _: &MouseDownEvent, window, cx| {
                        // A click elsewhere took the keys from it.
                        window.focus(&p.focus, cx);
                        if let Some(l) = &mut p.loaded {
                            l.sim.stop_needle();
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
        });
        div().size_full().relative().child(layer).children(gauge).into_any_element()
    }
}
