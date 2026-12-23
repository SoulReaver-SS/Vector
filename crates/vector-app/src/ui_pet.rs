//! The pet over the window (`pet/`): when it shows, what tells it something happened, its menu.

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, Context, Pixels, Point, StyleRefinement, Window, deferred, div};

use super::{MenuAct, Screen, VectorApp};
use crate::kit::{MenuItem, MenuKind};
use crate::pet::{self, Act, Light, Loudness, Pet, SIZES, Temper};
use crate::t;

/// Over the chats and settings, under dialogs, menus and viewers.
const LAYER: usize = 7;

impl VectorApp {
    /// The pet's layer, a view of its own: its frames leave every other pane in place.
    pub(super) fn pet_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !pet::on() || !matches!(self.screen, Screen::Main) {
            self.pet = None;
            return None;
        }
        let app = cx.entity().downgrade();
        let hush = self.call.live() || self.voice.session.is_some();
        let pet = self.pet.get_or_insert_with(|| cx.new(|cx| Pet::new(app, cx))).clone();
        pet.update(cx, |p, _| p.hush = hush);
        let layer = AnyView::from(pet).cached(StyleRefinement::default().size_full());
        Some(deferred(div().absolute().inset_0().child(layer)).with_priority(LAYER).into_any_element())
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
        let o = &pet.options;
        let pick = |label: gpui::SharedString, checked: bool, act: Act| (MenuItem { label, checked, ..Default::default() }, MenuAct::Pet(act));
        let sub = |label: gpui::SharedString, rows: Vec<(MenuItem, MenuAct)>| {
            let (items, acts) = rows.into_iter().unzip();
            (MenuItem { label: label.clone(), kind: MenuKind::Sub, ..Default::default() }, MenuAct::Sub(label, items, acts))
        };
        let sizes = SIZES.iter().map(|&v| pick(format!("{v}%").into(), o.size == v, Act::Size(v))).collect();
        let sounds = [
            (t::pet_sound_all(), Loudness::All),
            (t::pet_sound_no_hum(), Loudness::NoHum),
            (t::pet_sound_off(), Loudness::Off),
        ];
        let lights = [
            (t::pet_light_bright(), Light::Bright),
            (t::pet_light_normal(), Light::Normal),
            (t::pet_light_faint(), Light::Faint),
            (t::pet_light_off(), Light::Off),
        ];
        let moods = [
            (t::pet_mood_calm(), Temper::Calm),
            (t::pet_mood_normal(), Temper::Normal),
            (t::pet_mood_fierce(), Temper::Fierce),
        ];
        let mut rows = vec![];
        if let Some(name) = pet.name() {
            rows.push((MenuItem::header(name.to_string()), MenuAct::Nothing));
        }
        rows.push(pick(t::pet_tame(), false, Act::Tame));
        rows.push(sub(t::pet_size(), sizes));
        rows.push(sub(t::pet_sound(), sounds.into_iter().map(|(l, v)| pick(l, o.sound == v, Act::Sound(v))).collect()));
        if pet.has_light() {
            rows.push(sub(t::pet_light(), lights.into_iter().map(|(l, v)| pick(l, o.light == v, Act::Light(v))).collect()));
        }
        rows.push(sub(t::pet_mood(), moods.into_iter().map(|(l, v)| pick(l, o.temper == v, Act::Mood(v))).collect()));
        rows.push(pick(t::pet_through(), o.through, Act::Through));
        let packs = pet.choices();
        if !packs.is_empty() {
            rows.push(sub(
                t::pet_choose(),
                packs.into_iter().map(|(name, shown)| pick(name.clone().into(), shown, Act::Pack(name))).collect(),
            ));
        }
        rows.push(pick(t::pet_hide(), false, Act::Hide));
        let (items, acts) = rows.into_iter().unzip();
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
