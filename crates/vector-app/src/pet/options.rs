//! How its owner likes a pet: this device's own, under one key.

use serde::{Deserialize, Serialize};

use super::sim::Habits;
use super::sound::Group;
use crate::backend::device;

const KEY: &str = "pet_options";
/// Sizes offered, in percent of the pack's own.
pub const SIZES: [u32; 7] = [50, 75, 100, 125, 150, 175, 200];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub size: u32,
    /// Clicks go to what is under it; the right button still opens its menu.
    pub through: bool,
    pub muted: bool,
    /// In percent, of everything and then of each kind of sound.
    pub volume: u32,
    pub voice: u32,
    pub weapons: u32,
    pub movement: u32,
    pub hum: u32,
    /// Its sound while Vector isn't in front: 0 none, 1 until Vector is hidden, 2 all of it.
    pub away: u8,
    /// Off, faint, normal, bright.
    pub lamps: u8,
    /// How far they reach: 0 to 2.
    pub reach: u8,
    pub searchlight: bool,
    pub wreckage: bool,
    pub holes: bool,
    /// It smokes when it is close to breaking down.
    pub smoke: bool,
    /// How large either game is: 0 to 2.
    pub gauge: u8,
    /// The key of the one body it keeps.
    pub only: Option<String>,
    /// The keys of those it never turns into by itself.
    pub skip: Vec<String>,
    pub habits: Habits,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: 100,
            through: false,
            muted: false,
            volume: 80,
            voice: 100,
            weapons: 100,
            movement: 100,
            hum: 100,
            away: 0,
            lamps: 2,
            reach: 1,
            searchlight: true,
            wreckage: true,
            holes: true,
            smoke: true,
            gauge: 1,
            only: None,
            skip: vec![],
            habits: Habits::default(),
        }
    }
}

impl Options {
    pub fn stored() -> Self {
        Self::read(device::get(KEY).as_deref().unwrap_or_default())
    }

    fn read(text: &str) -> Self {
        let mut o: Self = serde_json::from_str(text).unwrap_or_default();
        if !SIZES.contains(&o.size) {
            o.size = 100;
        }
        for v in [&mut o.volume, &mut o.voice, &mut o.weapons, &mut o.movement, &mut o.hum] {
            *v = (*v).min(100);
        }
        (o.lamps, o.reach, o.gauge, o.away) = (o.lamps.min(3), o.reach.min(2), o.gauge.min(2), o.away.min(2));
        o.habits.countdown = o.habits.countdown.min(120);
        let h = &mut o.habits;
        (h.berth, h.restless, h.kind, h.flow, h.alarm) = (h.berth.min(2), h.restless.min(2), h.kind.min(2), h.flow.min(2), h.alarm.min(2));
        o
    }

    pub fn store(&self) {
        if let Ok(text) = serde_json::to_string(self) {
            device::set(KEY, text);
        }
    }

    /// Which of the bodies with these keys it changes between.
    pub fn rota(&self, keys: &[&str]) -> Vec<usize> {
        if let Some(only) = self.only.as_ref().and_then(|only| keys.iter().position(|k| *k == only.as_str())) {
            return vec![only];
        }
        let left: Vec<usize> = (0..keys.len()).filter(|i| !self.skip.iter().any(|s| s.as_str() == keys[*i])).collect();
        if left.is_empty() { (0..keys.len()).collect() } else { left }
    }

    /// How loud sounds of this kind are, 0 to 1.
    pub fn level(&self, group: Group) -> f32 {
        let own = match group {
            Group::Voice => self.voice,
            Group::Weapons => self.weapons,
            Group::Movement => self.movement,
            Group::Hum => self.hum,
        };
        if self.muted { 0. } else { (self.volume * own) as f32 / 10_000. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_changes_between_the_bodies_left_to_it() {
        let of = |only: Option<&str>, skip: &[&str]| {
            let skip = skip.iter().map(|s| s.to_string()).collect();
            Options { only: only.map(Into::into), skip, ..Default::default() }.rota(&["a", "b", "c"])
        };
        assert_eq!((of(None, &[]), of(None, &["b"])), (vec![0, 1, 2], vec![0, 2]));
        assert_eq!((of(Some("b"), &["b"]), of(Some("gone"), &["a", "b", "c"])), (vec![1], vec![0, 1, 2]));
    }

    #[test]
    fn what_is_stored_comes_back_and_nonsense_does_not() {
        let mut o = Options { size: 150, only: Some("b".into()), ..Default::default() };
        o.habits.edges = true;
        assert_eq!(Options::read(&serde_json::to_string(&o).unwrap()), o);
        assert_eq!(Options::read("{"), Options::default());
        let odd = Options::read(r#"{"size":7,"lamps":9,"away":9,"volume":400,"habits":{"temper":"calm"}}"#);
        assert_eq!((odd.size, odd.lamps, odd.away, odd.volume), (100, 3, 2, 100));
        assert_eq!(odd.habits.temper, crate::pet::Temper::Calm);
    }
}
