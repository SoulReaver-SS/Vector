//! The gauge of the game that wins a pet over (`game.rs`), as it stands above or below it.

use gpui::Hsla;

use super::game::{Game, Stop};
use super::paint::{Brush, Draw, Panel, Text, spot};
use super::sim::At;
use crate::t;
use crate::theme::ca;

pub const SIZE: At = (360., 104.);
/// Where the needle runs, on the panel.
const TRACK: (f32, f32, f32, f32) = (18., 38., SIZE.0 - 36., 26.);

fn brass() -> Hsla {
    ca(214, 172, 82, 1.)
}

fn color(kind: Stop) -> Hsla {
    match kind {
        Stop::Miss => ca(240, 236, 220, 1.),
        Stop::Pass => ca(64, 196, 92, 1.),
        Stop::Bonus => ca(60, 146, 232, 1.),
        Stop::Sting => ca(214, 64, 48, 1.),
    }
}

/// Its top left corner by a pet at `pet`, `s` times full size: above it, or below where there is
/// no room.
pub fn place(pet: At, s: f32, k: f32, room: At) -> At {
    let (w, h) = (SIZE.0 * k, SIZE.1 * k);
    let above = pet.1 - 120. * s - h;
    let y = if above < 4. { pet.1 + 110. * s } else { above };
    let kept = |v: f32, most: f32| v.min(most).max(4.);
    (kept(pet.0 - w / 2., room.0 - w - 4.), kept(y, room.1 - h - 4.))
}

/// Where the needle is in the window.
pub fn needle(at: At, k: f32, needle: f32) -> At {
    (at.0 + (TRACK.0 + needle * TRACK.2) * k, at.1 + (TRACK.1 + TRACK.3 / 2.) * k)
}

pub fn draw(g: &Game, at: At, k: f32, brush: &mut Brush) {
    let on = |x: f32, y: f32| (at.0 + x * k, at.1 + y * k);
    let clear = ca(0, 0, 0, 0.);
    let mut panel = |x: f32, y: f32, w: f32, h: f32, radius: f32, color: Hsla, border: f32| {
        let p = Panel { at: on(x, y), size: (w * k, h * k), radius: radius * k, color, border: border * k, edge: brass() };
        brush.out.push(Draw::Panel(p));
    };
    let (x, y, w, h) = TRACK;
    panel(0., 0., SIZE.0, SIZE.1, 10., ca(20, 19, 22, 0.93), 2.);
    for i in 0..g.rounds {
        let left = SIZE.0 - 22. - (g.rounds - i) as f32 * 16.;
        panel(left, 14., 10., 10., 5., if i < g.round { brass() } else { clear }, 1.5);
    }
    panel(x, y, w, h, 0., ca(232, 226, 210, 1.), 0.);
    for z in &g.zones {
        panel(x + z.from * w, y, (z.to - z.from) * w, h, 0., color(z.kind), 0.);
    }
    for i in 1..20 {
        let long = if i % 5 == 0 { 9. } else { 5. };
        panel(x + w * i as f32 / 20., y + h - long, 1., long, 0., ca(0, 0, 0, 0.47), 0.);
    }
    panel(x - 1., y - 1., w + 2., h + 2., 0., clear, 2.);
    let nx = x + g.needle * w;
    panel(nx - 1.5, y - 4., 3., h + 8., 0., ca(20, 20, 20, 1.), 0.);
    let head = [on(nx - 7., y - 12.), on(nx + 7., y - 12.), on(nx, y - 2.)].map(spot);
    brush.out.push(Draw::Shape(head.to_vec(), brass()));
    let mut text = |text, at: At, size: f32, bold: bool, color: Hsla, card: Option<Hsla>, most: f32| {
        brush.out.push(Draw::Text(Text { at, text, size: size * k, bold, color, card, most: most * k }));
    };
    text(t::pet_game_title(), on(14., 10.), 12.7, true, brass(), None, 220.);
    let hint = if g.auto { t::pet_game_auto() } else { t::pet_game_hint() };
    text(hint, on(14., SIZE.1 - 24.), 10.7, false, ca(225, 215, 190, 0.67), None, SIZE.0 - 28.);
    if let Some((stop, _)) = g.shown {
        let says = match stop {
            Stop::Miss => t::pet_game_miss(),
            Stop::Pass => t::pet_game_pass(),
            Stop::Bonus => t::pet_game_bonus(),
            Stop::Sting => t::pet_game_sting(),
        };
        text(says, on(x + w / 2., y + h / 2.), 17.3, true, color(stop), Some(ca(10, 10, 12, 0.86)), w - 20.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_in_the_window() {
        let room = (1000., 700.);
        assert_eq!(place((500., 400.), 1., 1., room), (320., 176.));
        for pet in [(0., 0.), (990., 20.), (10., 690.)] {
            let (x, y) = place(pet, 1., 1., room);
            assert!(x >= 4. && y >= 4. && x + SIZE.0 <= 996. && y + SIZE.1 <= 696., "{pet:?}");
        }
    }
}
