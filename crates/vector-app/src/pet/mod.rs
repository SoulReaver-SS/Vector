//! A pet: a character from a pack in the data directory's `pets/` that flies about over Vector's
//! window. It looks at new messages, picks fights, and can be shot, thrown, or won over in one of
//! two small games. Off unless a pack is there; its options are this device's own.

mod demo;
mod edge;
mod flyer;
mod fx;
mod game;
mod gauge;
mod options;
mod pack;
mod paint;
mod pipe_art;
mod pipes;
mod sim;
mod sound;
mod table;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, DispatchPhase, FocusHandle, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Task, WeakEntity, Window, canvas, div, px,
};
use web_time::Instant;

use crate::backend::device;
use crate::ui::VectorApp;
pub use edge::{BOTTOM, LEFT, RIGHT, TOP};
use flyer::Flyer;
pub use options::{Options, SIZES};
use pack::{Body, Pack, Skin};
use paint::{Brush, Draw};
pub use sim::{Prey, Temper};
use sim::{At, Event, Rng, Sim, Traits, Weapon, apart};
use sound::{Cue, Group, Sounds};
use table::Table;

pub const ON_KEY: &str = "pet";
const PACK_KEY: &str = "pet_pack";
/// A press that moves this far picks it up.
const DRAG: f32 = 8.;
/// How many an alarm calls in at most.
const CALLED: usize = 3;
/// The gap between draws while nobody is at the window.
const IDLE_FRAME: Duration = Duration::from_millis(50);
/// How large either game is, by [`Options::gauge`].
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
    /// The names of its pack's boards of pipes.
    pub boards: Vec<String>,
}

struct Press {
    /// Which one: [`Flyer::id`].
    who: u32,
    from: At,
    held: bool,
}

struct Loaded {
    pack: Pack,
    skin: Option<Skin>,
    /// The body it is about to change to.
    next: Option<Skin>,
    me: Flyer,
    /// Those an alarm called in, and what they look like.
    guests: Vec<Flyer>,
    theirs: Option<Skin>,
    /// The board of pipes, while one is up.
    table: Option<Table>,
    sounds: Option<Sounds>,
}

impl Loaded {
    fn flyer(&mut self, id: u32) -> Option<&mut Flyer> {
        std::iter::once(&mut self.me).chain(&mut self.guests).find(|f| f.id == id)
    }
}

pub struct Pet {
    app: WeakEntity<VectorApp>,
    loaded: Option<Loaded>,
    pub options: Options,
    /// Someone is on a call: it keeps quiet.
    pub hush: bool,
    rng: Rng,
    press: Option<Press>,
    /// Where the game's gauge is, while one is on.
    gauge: Option<At>,
    /// A game is on that takes clicks and keys.
    by_hand: bool,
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
    /// The pictures of the board, and of those called in, being read.
    dealing: Option<Task<()>>,
    calling: Option<Task<()>>,
    /// How many have been called in so far.
    calls: u32,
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
            press: None,
            gauge: None,
            by_hand: false,
            focus: cx.focus_handle(),
            before: None,
            drawn_side: 0,
            hum: 0.,
            loops: vec![],
            quiet: false,
            last: Instant::now(),
            fetching: None,
            dealing: None,
            calling: None,
            calls: 0,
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
        let mut sim = Sim::new((1200., 760.), pack.size, traits, rota, self.options.habits, seed);
        sim.boards = pack.pipes.as_ref().map(|p| p.boards.clone()).unwrap_or_default();
        let me = Flyer::new(0, sim, &pack, seed);
        (self.press, self.gauge, self.fetching, self.dealing, self.calling) = (None, None, None, None, None);
        (self.hum, self.drawn_side) = (0., 0);
        self.loops.clear();
        self.last = Instant::now();
        self.loaded = Some(Loaded { pack, skin: None, next: None, me, guests: vec![], theirs: None, table: None, sounds });
        cx.notify();
    }

    /// Reads a body's pictures, unless they are at hand.
    fn fetch(&mut self, body: usize, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        if l.skin.iter().chain(&l.next).any(|s| s.body == body) {
            return l.me.sim.fetched(body, true);
        }
        let Some(order) = l.pack.order(body) else { return l.me.sim.fetched(body, false) };
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let skin = cx.background_executor().spawn(async move { pack::skin(body, &order) }).await;
            this.update(cx, |pet, cx| {
                let Some(l) = &mut pet.loaded else { return };
                l.me.sim.fetched(body, skin.is_ok());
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
        let Some(l) = &mut self.loaded else { return };
        if l.next.as_ref().is_some_and(|n| n.body == body) {
            l.skin = l.next.take();
        }
        if let Some(s) = &mut l.sounds {
            s.body = body;
        }
        if seen {
            l.me.changed();
        }
    }

    /// An alarm: up to `many` more come to its help, armed with a gun where the pack has one.
    fn call(&mut self, many: usize, room: At) {
        let side = self.side();
        let Some(l) = &mut self.loaded else { return };
        let traits: Vec<Traits> = l.pack.bodies.iter().map(|b| b.traits).collect();
        let body = traits.iter().position(|t| t.weapon == Weapon::Gun && !t.ally).unwrap_or(0);
        let here = l.guests.iter().filter(|g| g.sim.up()).count();
        for _ in here..(here + many).min(CALLED) {
            let seed = self.rng.between(1., 1e9) as u64;
            self.calls += 1;
            let sim = Sim::called(room, side, traits.clone(), body, seed);
            l.guests.push(Flyer::new(self.calls, sim, &l.pack, seed));
        }
    }

    /// Reads what those called in look like, once for all of them.
    fn fetch_theirs(&mut self, body: usize, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        if l.theirs.is_some() {
            return l.guests.iter_mut().for_each(|g| g.sim.fetched(body, true));
        }
        if self.calling.is_some() {
            return;
        }
        let Some(order) = l.pack.order(body) else { return };
        self.calling = Some(cx.spawn(async move |this, cx| {
            let skin = cx.background_executor().spawn(async move { pack::skin(body, &order) }).await;
            this.update(cx, |pet, _| {
                pet.calling = None;
                let Some(l) = &mut pet.loaded else { return };
                match skin {
                    Ok(skin) => {
                        l.theirs = Some(skin);
                        l.guests.iter_mut().for_each(|g| g.sim.fetched(body, true));
                    }
                    Err(e) => {
                        log::warn!("pet body {body}: {e}");
                        l.guests.clear();
                    }
                }
            })
            .ok();
        }));
    }

    /// Reads the pictures of one of the pack's boards; [`Self::keep_board`] puts it up.
    fn deal(&mut self, which: usize, room: At, scale: f32, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        l.table = None;
        let Some(told) = l.pack.pipes.clone() else { return l.me.sim.dealt(None) };
        let (dir, k) = (l.pack.dir.clone(), table::fit(room, GAUGE[self.options.gauge as usize]));
        self.dealing = Some(cx.spawn(async move |this, cx| {
            let table = cx.background_executor().spawn(async move { Table::new(&dir, told, which, k, scale) }).await;
            this.update(cx, |pet, _| {
                let Some(l) = &mut pet.loaded else { return };
                match table {
                    Ok(table) => l.table = Some(table),
                    Err(e) => {
                        log::warn!("pet board {which}: {e}");
                        l.me.sim.dealt(None);
                    }
                }
            })
            .ok();
        }));
    }

    /// Something new at this part of the window: it goes to look.
    pub fn glance(&mut self, x: f32, y: f32, window: &Window) {
        let room = window.viewport_size();
        if let Some(l) = &mut self.loaded {
            l.me.sim.glance((f32::from(room.width) * x, f32::from(room.height) * y));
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
            name: bodies.get(l.me.sim.body)?.name.clone(),
            demo: l.me.sim.in_demo(),
            ours: l.me.sim.ours,
            settled: l.me.sim.traits().ally || l.me.sim.playing() || !l.me.sim.up(),
            up: l.me.sim.up(),
            can_attack: l.me.sim.can_attack(),
            bodies: bodies.iter().enumerate().map(|(i, b)| (b.key.clone(), b.name.clone(), i == l.me.sim.body)).collect(),
            tough: bodies.iter().any(|b| b.traits.tough),
            lights: l.pack.strips.beam.is_some() || l.pack.strips.flare.is_some(),
            boards: l.pack.pipes.iter().flat_map(|p| &p.boards).map(|b| b.name.clone()).collect(),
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
                    Act::Demo if l.me.sim.in_demo() => l.me.sim.stop_demo(),
                    Act::Demo => l.me.sim.start_demo(),
                    Act::Side => l.me.sim.change_sides(),
                    Act::Attack(prey) => l.me.sim.attack(prey),
                    Act::Destroy => l.me.sim.destroy(),
                    Act::Change(to) => {
                        l.me.sim.change(to);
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
            if l.me.sim.habits != o.habits || l.me.sim.rota != rota {
                (l.me.sim.habits, l.me.sim.rota) = (o.habits, rota);
                l.me.sim.rewind();
            }
        }
        for cue in self.loops.clone() {
            self.start(cue);
        }
    }

    fn side(&self) -> f32 {
        self.loaded.as_ref().map_or(0., |l| l.pack.size * self.options.size as f32 / 100.)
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
        l.me.sim.resize(room, side);
        l.me.sim.scans = self.options.searchlight || l.me.sim.in_demo();
        let mut events: Vec<(u32, Event)> = l.me.sim.tick(dt, mouse).into_iter().map(|e| (0, e)).collect();
        let over = l.me.sim.ours || l.me.sim.in_demo();
        for g in &mut l.guests {
            g.sim.resize(room, side);
            g.sim.scans = self.options.searchlight;
            if over {
                g.sim.dismiss();
            }
            let id = g.id;
            events.extend(g.sim.tick(dt, mouse).into_iter().map(|e| (id, e)));
        }
        l.guests.retain(|g| !g.sim.gone());
        if l.guests.is_empty() {
            l.theirs = None;
        }
        let scale = window.scale_factor();
        for (who, e) in events {
            match e {
                Event::Board(which) => self.deal(which, room, scale, cx),
                Event::Call(many) => self.call(many, room),
                e => self.on_event(who, e, mouse, cx),
            }
        }
        self.keep_board(dt, mouse, room, window, cx);
        self.keep_gauge(room, window, cx);
        self.age(dt, room.1);
    }

    fn age(&mut self, dt: f32, floor: f32) {
        let (side, o) = (self.side(), &self.options);
        let Some(l) = &mut self.loaded else { return };
        let mut heard = vec![];
        for f in std::iter::once(&mut l.me).chain(&mut l.guests) {
            let id = f.id;
            heard.extend(f.age(&l.pack, side, dt, floor, o).into_iter().map(|(cue, level)| (id, cue, level)));
        }
        for (who, cue, level) in heard {
            self.play(who, cue, level);
        }
    }

    fn play(&mut self, who: u32, cue: Cue, level: f32) {
        let level = level * self.options.level(cue.group());
        if self.quiet || level <= 0. {
            return;
        }
        let Some(l) = &mut self.loaded else { return };
        let theirs = l.guests.iter().find(|g| g.id == who).map(|g| g.sim.body);
        if let Some(s) = &mut l.sounds {
            let own = s.body;
            s.body = theirs.unwrap_or(own);
            s.play(cue, self.rng.below(s.takes(cue)), level);
            s.body = own;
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

    fn on_event(&mut self, who: u32, e: Event, pointer: Option<At>, cx: &mut Context<Self>) {
        match e {
            Event::Cue(cue, level) => return self.play(who, cue, level),
            Event::Loop(cue) => {
                self.loops.push(cue);
                return self.start(cue);
            }
            Event::Stop(cue) => {
                if let Some(i) = self.loops.iter().position(|c| *c == cue) {
                    self.loops.remove(i);
                }
                // Another may still be at it.
                if !self.loops.contains(&cue) {
                    self.stop(cue);
                }
                return;
            }
            Event::Fetch(body) if who == 0 => return self.fetch(body, cx),
            Event::Fetch(body) => return self.fetch_theirs(body, cx),
            Event::Wear(body, seen) if who == 0 => return self.wear(body, seen),
            _ => {}
        }
        let (side, scale) = (self.side(), GAUGE[self.options.gauge as usize]);
        let Some(l) = &mut self.loaded else { return };
        let at = l.me.middle();
        let from = match e {
            Event::Shock(needle) => gauge::needle(self.gauge.unwrap_or(at), scale, needle),
            Event::Sting => match (&l.table, &l.me.sim.pipes) {
                (Some(table), Some(play)) => table.flow(&play.board),
                _ => return,
            },
            e => {
                let Loaded { pack, me, guests, .. } = l;
                if let Some(f) = std::iter::once(me).chain(guests).find(|f| f.id == who) {
                    f.show(e, pack, side);
                }
                return;
            }
        };
        l.me.shock(from, pointer.unwrap_or(at));
    }

    /// Puts the board up beside it once its pictures are there, and takes it down with its game.
    fn keep_board(&mut self, dt: f32, mouse: Option<At>, room: At, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.side();
        let Some(l) = &mut self.loaded else { return };
        let sim = &mut l.me.sim;
        let Some(table) = &mut l.table else { return };
        if sim.pipes.as_ref().is_some_and(|p| !p.ready) {
            let (at, beside) = table::place(sim.at, 120. * side / sim::DRAWN, table.k, room);
            table.at = at;
            sim.dealt(Some(beside));
        }
        for old in std::mem::take(&mut table.film().old) {
            window.drop_image(old).ok();
        }
        let Some(play) = &mut sim.pipes else {
            l.table = None;
            return;
        };
        table.point(mouse, room);
        table.tick(play, dt);
        if let Some((stills, i)) = table.film_due() {
            cx.spawn(async move |this, cx| {
                let still = cx.background_executor().spawn(async move { pipe_art::still(&stills, i) }).await;
                this.update(cx, |pet, _| {
                    if let Some(table) = pet.loaded.as_mut().and_then(|l| l.table.as_mut()) {
                        table.film().show(still);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Puts the gauge up when its game starts. Either game has the keyboard while it is played by
    /// hand, and gives it back after.
    fn keep_gauge(&mut self, room: At, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.side();
        let Some(l) = &self.loaded else { return };
        let sim = &l.me.sim;
        self.gauge = sim.game.as_ref().map(|_| {
            self.gauge.unwrap_or_else(|| gauge::place(sim.at, side / sim::DRAWN, GAUGE[self.options.gauge as usize], room))
        });
        let board = l.table.is_some() && sim.pipes.as_ref().is_some_and(|p| !p.auto);
        let by_hand = board || sim.game.as_ref().is_some_and(|g| !g.auto);
        if by_hand == self.by_hand {
            return;
        }
        self.by_hand = by_hand;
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
        let pace = (l.me.sim.v.0.hypot(l.me.sim.v.1) / 300.).min(1.);
        let level = if quiet || !l.me.sim.up() { 0. } else { (0.38 + 0.62 * pace) * self.options.level(Group::Hum) };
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
        let (side, o) = (self.side(), &self.options);
        let Some(Loaded { pack, skin, me, guests, theirs, table, .. }) = &mut self.loaded else { return vec![] };
        let device = (side * scale).round() as u16;
        if device != self.drawn_side {
            self.drawn_side = device;
            pack.art.resized();
            skin.iter_mut().chain(&mut *theirs).for_each(|skin| skin.art.resized());
        }
        let mut out = vec![];
        for g in guests {
            out = g.draw(pack, theirs.as_mut(), side, scale, o, out);
        }
        out = me.draw(pack, skin.as_mut(), side, scale, o, out);
        if let (Some(game), Some(at)) = (&me.sim.game, self.gauge) {
            let mut brush = Brush { art: &mut pack.art, scale, out };
            gauge::draw(game, at, GAUGE[o.gauge as usize], &mut brush);
            out = brush.out;
        }
        if let (Some(table), Some(play)) = (table, &me.sim.pipes) {
            out = table.draw(play, scale, out);
        }
        out
    }

    fn dragged(&mut self, p: At) {
        let (Some(press), Some(l)) = (&mut self.press, &mut self.loaded) else { return };
        let Some(f) = l.flyer(press.who) else { return };
        if !press.held && apart(press.from, p) > DRAG {
            press.held = true;
            f.sim.grab(press.from);
        }
        if press.held {
            f.sim.carry(p);
        }
    }

    /// Something is held down: one that flies, or part of the board.
    fn pressed(&self) -> bool {
        self.press.is_some() || self.loaded.as_ref().and_then(|l| l.table.as_ref()).is_some_and(Table::dragging)
    }

    fn released(&mut self, at: At, cx: &mut Context<Self>) {
        let press = self.press.take();
        let Some(l) = &mut self.loaded else { return };
        if let (Some(table), Some(play)) = (&mut l.table, &mut l.me.sim.pipes) {
            table.release(&mut play.board, at);
        }
        if let Some(press) = press
            && let Some(f) = l.flyer(press.who)
        {
            if press.held { f.sim.throw() } else { f.sim.click(press.from) }
        }
        cx.notify();
    }

    /// A press on the game that is on.
    fn handle(&mut self, at: At) {
        let Some(l) = &mut self.loaded else { return };
        if let (Some(table), Some(play)) = (&mut l.table, &mut l.me.sim.pipes) {
            return table.press(&mut play.board, at);
        }
        l.me.sim.stop_needle();
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(l) = &mut self.loaded else { return };
        match e.keystroke.key.as_str() {
            "space" | "enter" => l.me.sim.press_on(),
            "escape" => l.me.sim.quit_game(),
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

    /// What takes the mouse and the keys where the game stands.
    fn hand_on(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let table = self.loaded.as_ref().and_then(|l| l.table.as_ref());
        let k = GAUGE[self.options.gauge as usize];
        let ((x, y), (w, h)) = match table {
            Some(table) => (table.at, table.extent()),
            None => (self.gauge.unwrap_or_default(), (gauge::SIZE.0 * k, gauge::SIZE.1 * k)),
        };
        let play = self.loaded.as_ref().and_then(|l| l.me.sim.pipes.as_ref());
        let pointing = table.zip(play).is_some_and(|(table, play)| table.pointing(&play.board));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .occlude()
            .when(pointing, |d| d.cursor_pointer())
            .track_focus(&self.focus)
            // Keeps the app's own keys off it, as a menu does.
            .key_context("Menu") // i18n-exempt: key context
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, _, cx| p.key(e, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, e: &MouseDownEvent, window, cx| {
                    // A click elsewhere took the keys from it.
                    window.focus(&p.focus, cx);
                    p.handle((f32::from(e.position.x), f32::from(e.position.y)));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|p, _: &MouseDownEvent, _, cx| {
                    // What is in hand goes back.
                    if let Some(play) = p.loaded.as_mut().and_then(|l| l.me.sim.pipes.as_mut()) {
                        play.board.put_back();
                    }
                    cx.stop_propagation();
                }),
            )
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
        let side = self.side();
        let flyers = self.loaded.iter().flat_map(|l| l.guests.iter().chain([&l.me]));
        let reach: Vec<_> = flyers.filter_map(|f| f.reach(side).map(|b| (f.id, b))).collect();
        self.pace(window, cx);
        let through = self.options.through;
        let behavior = if through { HitboxBehavior::Normal } else { HitboxBehavior::BlockMouseExceptScroll };
        let pet = cx.entity().downgrade();
        let layer = canvas(
            move |room, window, _| {
                let hits = reach.into_iter().map(|(who, b)| (who, window.insert_hitbox(b + room.origin, behavior)));
                hits.collect::<Vec<_>>()
            },
            move |room, hits, window, cx| {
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
                            _ if !p.pressed() => {}
                            Some(MouseButton::Left) => p.dragged(at(e.position)),
                            // Let go of outside the window.
                            _ => p.released(at(e.position), cx),
                        })
                        .ok();
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        up.update(cx, |p, cx| {
                            if p.pressed() {
                                p.released(at(e.position), cx);
                            }
                        })
                        .ok();
                    }
                });
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let Some(who) = hits.iter().rev().find(|(_, hit)| hit.is_hovered(window)).map(|h| h.0) else { return };
                    match e.button {
                        MouseButton::Left if !through => {
                            let press = Press { who, from: at(e.position), held: false };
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
        let game = self.by_hand.then(|| self.hand_on(cx));
        div().size_full().relative().child(layer).children(game).into_any_element()
    }
}
