//! The pet over the window (`pet/`): when it shows, what tells it something happened, its menu.

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, Context, Pixels, Point, SharedString, StyleRefinement, Window, deferred, div};

use super::{MenuAct, Screen, VectorApp};
use crate::kit::MenuItem;
use crate::pet::{self, Act, Options, Pet, Prey, SIZES, State, Temper};
use crate::t;

/// Over the chats and settings, under dialogs, menus and viewers.
const LAYER: usize = 7;

type Row = (MenuItem, MenuAct);

impl VectorApp {
    /// The pet's layer, a view of its own: its frames leave every other pane in place.
    pub(super) fn pet_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !pet::on() || !matches!(self.screen, Screen::Main) {
            self.pet = None;
            return None;
        }
        let app = cx.entity().downgrade();
        let hush = self.pet_hushed();
        let pet = self.pet.get_or_insert_with(|| cx.new(|cx| Pet::new(app, window, cx))).clone();
        pet.update(cx, |p, _| p.hush = hush);
        let layer = AnyView::from(pet).cached(StyleRefinement::default().size_full());
        Some(deferred(div().absolute().inset_0().child(layer)).with_priority(LAYER).into_any_element())
    }

    /// It keeps quiet during a call, and where it isn't shown.
    pub(crate) fn pet_hushed(&self) -> bool {
        !matches!(self.screen, Screen::Main) || self.call.live() || self.voice.session.is_some()
    }

    /// Someone else's message came in: the pet looks where it shows, the open chat or the list.
    /// It is told nothing else about it.
    pub(super) fn pet_notices(&self, open: bool, window: &Window, cx: &mut Context<Self>) {
        let (x, y) = if open { (0.55, 0.75) } else { (0.14, 0.35) };
        if let Some(pet) = &self.pet {
            pet.update(cx, |p, _| p.glance(x, y, window));
        }
    }

    pub(crate) fn pet_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pet) = &self.pet else { return };
        let pet = pet.read(cx);
        let Some(state) = pet.state() else { return };
        let (items, acts) = menu(&state, &pet.options, pet.choices()).into_iter().unzip();
        self.menu_trail.clear();
        self.menu = Some((at, items, acts));
        cx.notify();
    }

    pub(super) fn pet_act(&mut self, act: Act, cx: &mut Context<Self>) {
        if act == Act::Hide {
            crate::backend::device::set(pet::ON_KEY, "false");
            pet::set_on(false);
            self.pet = None;
            self.show_toast(&t::pet_hidden(&*t::settings_page_appearance()), cx);
            cx.notify();
        } else if let Some(pet) = &self.pet {
            pet.update(cx, |p, cx| p.act(act, cx));
        }
    }
}

fn pick(label: impl Into<SharedString>, checked: bool, act: Act) -> Row {
    (MenuItem::new(label, "").checked(checked), MenuAct::Pet(act))
}

/// One that can't be picked now.
fn unless(off: bool, (item, act): Row) -> Row {
    (item.disabled(off), act)
}

fn head(label: SharedString) -> Row {
    (MenuItem::header(label), MenuAct::Nothing)
}

fn line() -> Row {
    (MenuItem::divider(), MenuAct::Nothing)
}

fn sub(label: SharedString, rows: Vec<Row>) -> Row {
    let (items, acts) = rows.into_iter().unzip();
    (MenuItem::new(label.clone(), "").sub(), MenuAct::Sub(label, items, acts))
}

/// Its options with this one changed.
fn set(o: &Options, change: impl FnOnce(&mut Options)) -> Act {
    let mut o = o.clone();
    change(&mut o);
    Act::Set(Box::new(o))
}

/// Volumes to choose from, for the option `of` finds.
fn volumes(o: &Options, steps: [u32; 5], of: fn(&mut Options) -> &mut u32) -> Vec<Row> {
    let now = *of(&mut o.clone());
    steps.iter().map(|&v| pick(t::percent(v), now == v, set(o, |o| *of(o) = v))).collect()
}

/// Three steps to choose from, for the option `of` finds.
fn steps(o: &Options, labels: [SharedString; 3], of: fn(&mut Options) -> &mut u8) -> Vec<Row> {
    let now = *of(&mut o.clone());
    (0u8..).zip(labels).map(|(v, label)| pick(label, now == v, set(o, |o| *of(o) = v))).collect()
}

fn menu(pet: &State, o: &Options, packs: Vec<(String, bool)>) -> Vec<Row> {
    let mut rows = vec![head(pet.name.clone().into())];
    if pet.demo {
        rows.push(pick(t::pet_demo_stop(), false, Act::Demo));
    } else {
        rows.push(sub(t::pet_demo(), demo(o)));
        rows.push(unless(pet.settled, pick(t::pet_hacked(), pet.ours, Act::Side)));
        rows.push(sub(t::pet_attack(), attack(pet, o)));
        if pet.bodies.len() > 1 {
            rows.push(sub(t::pet_switch(), switch(pet, o)));
        }
        rows.push(sub(t::pet_edges(), edges(o)));
    }
    let sizes = SIZES.iter().map(|&v| pick(t::percent(v), o.size == v, set(o, |o| o.size = v)));
    rows.push(sub(t::pet_size(), sizes.collect()));
    rows.push(sub(t::pet_sound(), sound(o)));
    if pet.lights {
        rows.push(sub(t::pet_light(), light(o)));
    }
    rows.push(sub(
        t::pet_effects(),
        vec![
            pick(t::pet_effects_wreck(), o.wreckage, set(o, |o| o.wreckage ^= true)),
            pick(t::pet_effects_holes(), o.holes, set(o, |o| o.holes ^= true)),
            pick(t::pet_effects_smoke(), o.smoke, set(o, |o| o.smoke ^= true)),
        ],
    ));
    rows.push(sub(t::pet_game(), game(pet, o)));
    if !pet.demo {
        rows.push(unless(!pet.up, pick(t::pet_destroy(), false, Act::Destroy)));
    }
    rows.push(line());
    rows.push(pick(t::pet_through(), o.through, set(o, |o| o.through ^= true)));
    if !packs.is_empty() {
        let packs = packs.into_iter().map(|(name, shown)| pick(name.clone(), shown, Act::Pack(name)));
        rows.push(sub(t::pet_choose(), packs.collect()));
    }
    rows.push(pick(t::pet_hide(), false, Act::Hide));
    rows
}

fn demo(o: &Options) -> Vec<Row> {
    let mut rows = vec![pick(t::pet_demo_start(), false, Act::Demo), line(), head(t::pet_demo_countdown())];
    for secs in [0, 5, 10, 30] {
        let label = if secs == 0 { t::pet_demo_no_countdown() } else { t::time_seconds(u64::from(secs)) };
        rows.push(pick(label, o.habits.countdown == secs, set(o, |o| o.habits.countdown = secs)));
    }
    rows
}

fn attack(pet: &State, o: &Options) -> Vec<Row> {
    let (pointer, spot) = pet.can_attack;
    let mut rows = vec![
        unless(!pointer, pick(t::pet_attack_pointer(), false, Act::Attack(Prey::Pointer))),
        unless(!spot, pick(t::pet_attack_spot(), false, Act::Attack(Prey::Spot))),
        line(),
        head(t::pet_attack_often()),
    ];
    let tempers = [
        (t::pet_never(), Temper::Never),
        (t::pet_rarely(), Temper::Calm),
        (t::pet_normal(), Temper::Normal),
        (t::pet_often(), Temper::Fierce),
    ];
    rows.extend(tempers.into_iter().map(|(label, v)| pick(label, o.habits.temper == v, set(o, |o| o.habits.temper = v))));
    rows.extend([
        line(),
        head(t::pet_attack_targets()),
        pick(t::pet_attack_at_pointer(), o.habits.at_pointer, set(o, |o| o.habits.at_pointer ^= true)),
        pick(t::pet_attack_at_spots(), o.habits.at_spots, set(o, |o| o.habits.at_spots ^= true)),
    ]);
    if pet.tough {
        rows.extend([line(), pick(t::pet_attack_frail(), o.habits.frail, set(o, |o| o.habits.frail ^= true))]);
    }
    rows
}

fn switch(pet: &State, o: &Options) -> Vec<Row> {
    let keys: Vec<&str> = pet.bodies.iter().map(|(key, ..)| key.as_str()).collect();
    let rota = o.rota(&keys);
    let alone = !pet.up || rota.len() < 2;
    let mut rows = vec![unless(alone, pick(t::pet_switch_other(), false, Act::Change(None))), line()];
    let bodies = pet.bodies.iter().enumerate();
    rows.extend(bodies.map(|(i, (_, name, shown))| unless(!pet.up, pick(name.clone(), *shown, Act::Change(Some(i))))));
    let shown = pet.bodies.iter().find(|b| b.2).map(|b| b.0.clone());
    let keep = set(o, |o| o.only = if o.only.is_some() { None } else { shown });
    rows.extend([line(), pick(t::pet_switch_keep(), o.only.is_some(), keep)]);
    let every = [0, 1, 2, 4, 10, 30].map(|m| {
        let label = if m == 0 { t::pet_never() } else { t::time_minutes(u64::from(m)) };
        pick(label, o.habits.change_every == m, set(o, |o| o.habits.change_every = m))
    });
    rows.push(sub(t::pet_switch_every(), every.into()));
    let between = pet.bodies.iter().map(|(key, name, _)| {
        let out = o.skip.contains(key);
        let change = set(o, |o| {
            o.skip.retain(|k| k != key);
            if !out {
                o.skip.push(key.clone());
            }
        });
        // The last one left can't go too.
        let last = !out && pet.bodies.iter().filter(|b| !o.skip.contains(&b.0)).count() < 2;
        unless(last, pick(name.clone(), !out, change))
    });
    rows.push(sub(t::pet_switch_between(), between.collect()));
    rows.push(pick(t::pet_switch_here(), o.habits.on_the_spot, set(o, |o| o.habits.on_the_spot ^= true)));
    rows
}

fn edges(o: &Options) -> Vec<Row> {
    let mut rows = vec![pick(t::pet_on(), o.habits.edges, set(o, |o| o.habits.edges ^= true)), line(), head(t::pet_edges_which())];
    let sides = [
        (t::pet_edges_top(), pet::TOP),
        (t::pet_edges_bottom(), pet::BOTTOM),
        (t::pet_edges_left(), pet::LEFT),
        (t::pet_edges_right(), pet::RIGHT),
    ];
    rows.extend(sides.into_iter().map(|(label, side)| {
        // It needs one at least.
        unless(o.habits.sides == side, pick(label, o.habits.sides & side != 0, set(o, |o| o.habits.sides ^= side)))
    }));
    rows.push(head(t::pet_edges_berth()));
    rows.extend(steps(o, [t::pet_small(), t::pet_medium(), t::pet_large()], |o| &mut o.habits.berth));
    rows.push(head(t::pet_edges_restless()));
    rows.extend(steps(o, [t::pet_rarely(), t::pet_normal(), t::pet_often()], |o| &mut o.habits.restless));
    rows.extend([line(), pick(t::pet_edges_attacks(), o.habits.edge_attacks, set(o, |o| o.habits.edge_attacks ^= true))]);
    rows
}

fn game(pet: &State, o: &Options) -> Vec<Row> {
    let mut rows = vec![pick(t::pet_on(), o.habits.game, set(o, |o| o.habits.game ^= true)), line()];
    if !pet.boards.is_empty() {
        rows.extend(steps(o, [t::pet_game_needle(), t::pet_game_pipes(), t::pet_game_either()], |o| &mut o.habits.kind));
        rows.push(line());
        let board = |label: SharedString, b: Option<u8>| pick(label, o.habits.board == b, set(o, |o| o.habits.board = b));
        let mut boards: Vec<Row> = (0u8..).zip(&pet.boards).map(|(i, name)| board(name.clone().into(), Some(i))).collect();
        boards.extend([line(), board(t::pet_game_any(), None)]);
        rows.push(sub(t::pet_game_board(), boards));
        let flow = [t::pet_game_slow(), t::pet_normal(), t::pet_game_fast()];
        rows.push(sub(t::pet_game_flow(), steps(o, flow, |o| &mut o.habits.flow)));
        let alarm = [t::pet_game_alarm_none(), t::pet_game_alarm_one(), t::pet_game_alarm_all()];
        rows.extend([sub(t::pet_game_alarm(), steps(o, alarm, |o| &mut o.habits.alarm)), line()]);
    }
    rows.push(head(t::pet_game_size()));
    rows.extend(steps(o, [t::pet_small(), t::pet_medium(), t::pet_large()], |o| &mut o.gauge));
    rows
}

fn sound(o: &Options) -> Vec<Row> {
    let mut rows = vec![pick(t::pet_sound_mute(), o.muted, set(o, |o| o.muted ^= true)), line(), head(t::pet_sound_volume())];
    rows.extend(volumes(o, [20, 40, 60, 80, 100], |o| &mut o.volume));
    rows.push(line());
    let kinds: [(SharedString, fn(&mut Options) -> &mut u32); 4] = [
        (t::pet_sound_voice(), |o| &mut o.voice),
        (t::pet_sound_weapons(), |o| &mut o.weapons),
        (t::pet_sound_movement(), |o| &mut o.movement),
        (t::pet_sound_hum(), |o| &mut o.hum),
    ];
    rows.extend(kinds.into_iter().map(|(label, of)| sub(label, volumes(o, [0, 25, 50, 75, 100], of))));
    let away = [t::pet_sound_away_quiet(), t::pet_sound_away_hidden(), t::pet_sound_away_on()];
    rows.extend([line(), sub(t::pet_sound_away(), steps(o, away, |o| &mut o.away))]);
    rows
}

fn light(o: &Options) -> Vec<Row> {
    let mut rows = vec![head(t::pet_light_lamps())];
    let lamps = [t::pet_light_off(), t::pet_light_faint(), t::pet_normal(), t::pet_light_bright()];
    rows.extend((0u8..).zip(lamps).map(|(v, label)| pick(label, o.lamps == v, set(o, |o| o.lamps = v))));
    rows.push(head(t::pet_light_reach()));
    rows.extend(steps(o, [t::pet_light_short(), t::pet_normal(), t::pet_light_long()], |o| &mut o.reach));
    rows.extend([line(), pick(t::pet_light_search(), o.searchlight, set(o, |o| o.searchlight ^= true))]);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::MenuKind;

    fn check(rows: &[(MenuItem, MenuAct)]) -> usize {
        rows.iter()
            .map(|(item, act)| match (&item.kind, act) {
                (MenuKind::Sub, MenuAct::Sub(_, items, acts)) => {
                    assert_eq!(items.len(), acts.len());
                    let inner: Vec<_> = items.iter().cloned().zip(acts.iter().cloned()).collect();
                    check(&inner)
                }
                (MenuKind::Header | MenuKind::Divider, MenuAct::Nothing) => 0,
                (MenuKind::Item, MenuAct::Pet(_)) => 1,
                _ => panic!("{} does something else", item.label),
            })
            .sum()
    }

    #[test]
    fn every_row_does_what_it_looks_like() {
        let state = |demo| State {
            name: "One".into(),
            demo,
            ours: false,
            settled: false,
            up: true,
            can_attack: (true, true),
            bodies: vec![("a".into(), "One".into(), true), ("b".into(), "Two".into(), false)],
            tough: true,
            lights: true,
            boards: vec!["First".into(), "Second".into()],
        };
        let o = Options::default();
        let all = check(&menu(&state(false), &o, vec![("x".into(), true), ("y".into(), false)]));
        assert!(all > 70 && check(&menu(&state(true), &o, vec![])) < all);
    }

    #[test]
    fn the_last_body_and_the_last_edge_stay() {
        let mut o = Options { skip: vec!["b".into()], ..Default::default() };
        o.habits.sides = pet::LEFT;
        assert_eq!(edges(&o).iter().filter(|(i, _)| i.disabled).count(), 1);
        let bodies = vec![("a".into(), "One".into(), true), ("b".into(), "Two".into(), false)];
        let state = State {
            name: "One".into(),
            demo: false,
            ours: false,
            settled: false,
            up: true,
            can_attack: (true, true),
            bodies,
            tough: false,
            lights: true,
            boards: vec![],
        };
        let rows = switch(&state, &o);
        let off = rows.iter().find_map(|(_, act)| match act {
            MenuAct::Sub(_, items, _) if items.len() == 2 => Some(items.iter().map(|i| i.disabled).collect::<Vec<_>>()),
            _ => None,
        });
        assert_eq!(off, Some(vec![true, false]));
    }
}
