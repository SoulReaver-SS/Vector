//! The game that wins a pet over: a needle sweeps a gauge and is stopped by hand. Green passes the
//! round, blue skips one more, red stings, and anywhere else fails it all.

use super::sim::Rng;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    Miss,
    Pass,
    Bonus,
    Sting,
}

#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub from: f32,
    pub to: f32,
    pub kind: Stop,
}

pub struct Game {
    pub zones: Vec<Zone>,
    pub round: u8,
    pub rounds: u8,
    /// Where the needle is, 0 to 1.
    pub needle: f32,
    /// What the last stop was, for as long as it shows.
    pub shown: Option<(Stop, f32)>,
    /// It plays by itself.
    pub auto: bool,
    hard: bool,
    back: bool,
    pause: f32,
    end: Option<(f32, bool)>,
}

const SHOWN_SECS: f32 = 0.45;

impl Game {
    pub fn new(hard: bool, auto: bool, rng: &mut Rng) -> Self {
        let mut g = Self {
            zones: vec![],
            round: 0,
            rounds: if hard { 4 } else { 3 },
            needle: 0.,
            shown: None,
            auto,
            hard,
            back: false,
            pause: 0.,
            end: None,
        };
        g.deal(rng);
        g
    }

    fn deal(&mut self, rng: &mut Rng) {
        self.zones.clear();
        let less = if self.hard { 0.02 } else { 0. };
        let green = (0.17 - 0.03 * self.round as f32 - less).max(0.07);
        let from = rng.between(0.06, 0.94 - green);
        self.zones.push(Zone { from, to: from + green, kind: Stop::Pass });
        if rng.chance(0.6) {
            let wide = 0.035;
            let at = if rng.chance(0.5) { from - wide } else { from + green };
            if at > 0.02 && at + wide < 0.98 {
                self.zones.push(Zone { from: at, to: at + wide, kind: Stop::Bonus });
            }
        }
        let mut reds = if self.round == 0 { 1 } else { 2 };
        for _ in 0..40 {
            if reds == 0 {
                break;
            }
            let wide = rng.between(0.07, 0.11);
            let at = rng.between(0.02, 0.98 - wide);
            if self.zones.iter().all(|z| at >= z.to + 0.03 || at + wide <= z.from - 0.03) {
                self.zones.push(Zone { from: at, to: at + wide, kind: Stop::Sting });
                reds -= 1;
            }
        }
    }

    fn under(&self) -> Stop {
        self.zones.iter().find(|z| (z.from..=z.to).contains(&self.needle)).map_or(Stop::Miss, |z| z.kind)
    }

    /// Runs `dt` seconds; says how it ended once it has. `Err` is still going, with a stop it made
    /// by itself.
    pub fn tick(&mut self, dt: f32, rng: &mut Rng) -> Result<bool, Option<Stop>> {
        if let Some((_, left)) = &mut self.shown {
            *left -= dt;
            if *left <= 0. {
                self.shown = None;
            }
        }
        if let Some((left, won)) = &mut self.end {
            *left -= dt;
            return if *left <= 0. { Ok(*won) } else { Err(None) };
        }
        if self.pause > 0. {
            self.pause -= dt;
            return Err(None);
        }
        // Gauge widths a second.
        let speed = 0.5 + 0.2 * self.round as f32 + if self.hard { 0.1 } else { 0. };
        self.needle += if self.back { -speed } else { speed } * dt;
        if self.needle >= 1. {
            (self.needle, self.back) = (1., true);
        } else if self.needle <= 0. {
            (self.needle, self.back) = (0., false);
        }
        let mid = |z: &Zone| z.kind == Stop::Pass && (self.needle - (z.from + z.to) / 2.).abs() < 0.02;
        if self.auto && self.zones.iter().any(mid) {
            return Err(self.stop(rng));
        }
        Err(None)
    }

    /// Stops the needle, unless it is stopped.
    pub fn stop(&mut self, rng: &mut Rng) -> Option<Stop> {
        if self.pause > 0. || self.end.is_some() {
            return None;
        }
        let kind = self.under();
        self.pause = SHOWN_SECS;
        self.shown = Some((kind, SHOWN_SECS));
        match kind {
            Stop::Pass | Stop::Bonus => {
                self.round = (self.round + if kind == Stop::Bonus { 2 } else { 1 }).min(self.rounds);
                if self.round == self.rounds {
                    self.end = Some((SHOWN_SECS, true));
                } else {
                    self.deal(rng);
                }
            }
            Stop::Sting => {}
            Stop::Miss => self.end = Some((0.5, false)),
        }
        Some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn played_by_itself_it_wins() {
        for seed in 1..40 {
            let mut rng = Rng::new(seed);
            let mut g = Game::new(seed % 2 == 0, true, &mut rng);
            let won = (0..60 * 60).find_map(|_| g.tick(1. / 60., &mut rng).ok());
            assert_eq!(won, Some(true), "seed {seed}");
        }
    }

    #[test]
    fn a_stop_on_nothing_ends_it_and_a_sting_does_not() {
        let mut rng = Rng::new(7);
        let mut g = Game::new(false, false, &mut rng);
        g.zones = vec![Zone { from: 0.4, to: 0.6, kind: Stop::Sting }];
        g.needle = 0.5;
        assert_eq!(g.stop(&mut rng), Some(Stop::Sting));
        assert_eq!(g.stop(&mut rng), None, "one stop at a time");
        for _ in 0..40 {
            assert!(g.tick(1. / 60., &mut rng).is_err());
        }
        g.needle = 0.1;
        assert_eq!(g.stop(&mut rng), Some(Stop::Miss));
        let end = (0..60).find_map(|_| g.tick(1. / 60., &mut rng).ok());
        assert_eq!(end, Some(false));
    }

    #[test]
    fn zones_stay_on_the_gauge_and_apart() {
        for seed in 1..200 {
            let mut rng = Rng::new(seed);
            let mut g = Game::new(true, false, &mut rng);
            for round in 0..4 {
                g.round = round;
                g.deal(&mut rng);
                for (i, a) in g.zones.iter().enumerate() {
                    assert!(a.from >= 0. && a.to <= 1. && a.from < a.to);
                    assert!(g.zones[i + 1..].iter().all(|b| a.to <= b.from + 0.001 || b.to <= a.from + 0.001));
                }
            }
        }
    }
}
