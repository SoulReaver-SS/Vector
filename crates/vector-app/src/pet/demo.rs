//! The show a pet puts on when asked: every body, weapon and trick it has, one after another.

use std::collections::VecDeque;

use super::sim::{Prey, Traits, Weapon};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Blink the lights this long before it starts, so there is time to start a recording.
    Count(f32),
    Wait(f32),
    /// Until what it is doing is over.
    Calm,
    /// Until it is where it was sent.
    There,
    /// Send it to this part of the window.
    Go(f32, f32),
    Front,
    /// Become this body on the spot, or by flying off and coming back.
    Change(usize),
    Fly(usize),
    Attack(Prey),
    /// The game, which plays itself.
    Game,
    Free,
    Toss,
    Strike,
}

const MIDDLE: Step = Step::Go(0.5, 0.38);

pub fn reel(bodies: &[Traits], countdown: f32) -> VecDeque<Step> {
    use Step::*;
    let Some(first) = bodies.first() else { return VecDeque::new() };
    let mut steps = vec![Change(0), MIDDLE, Count(countdown), There, Go(0.82, 0.32), There, Front, Wait(0.6), Attack(Prey::Spot), Calm];
    // Each weapon once, on the first body that carries it.
    let (mut weapons, mut rest) = (vec![first.weapon], vec![]);
    for (i, b) in bodies.iter().enumerate().skip(1) {
        if b.ally || weapons.contains(&b.weapon) {
            rest.push(i);
            continue;
        }
        weapons.push(b.weapon);
        if weapons.len() == 3 {
            steps.extend([Fly(i), Calm]);
        } else {
            steps.extend([Change(i), Wait(0.5)]);
        }
        steps.extend([Attack(if b.weapon == Weapon::Arc { Prey::Pointer } else { Prey::Spot }), Calm]);
    }
    if !first.ally {
        steps.extend([Change(0), Wait(0.5), Game, Wait(1.8), Free, Wait(0.4)]);
    }
    steps.extend([MIDDLE, There]);
    for &i in &rest {
        steps.extend([Change(i), Front, Wait(1.1)]);
    }
    if rest.last().is_some_and(|&i| bodies[i].ally && bodies[i].weapon != Weapon::None) {
        steps.extend([Wait(0.3), Attack(Prey::Spot), Calm]);
    }
    steps.extend([Change(0), Toss, Calm]);
    if !first.tough {
        steps.extend([MIDDLE, There]);
        steps.extend([Strike, Wait(0.16)].repeat(super::sim::HEALTH as usize));
        steps.push(Calm);
    }
    steps.extend([Change(0), MIDDLE, There, Front, Wait(1.4)]);
    steps.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_every_body() {
        let armed = |weapon| Traits { weapon, ..Default::default() };
        let ally = Traits { weapon: Weapon::Arc, ally: true, tough: true, ..Default::default() };
        let bodies = [armed(Weapon::Gun), armed(Weapon::None), armed(Weapon::Rockets), armed(Weapon::Gun), ally];
        let steps = reel(&bodies, 0.);
        for i in 0..bodies.len() {
            assert!(steps.iter().any(|s| matches!(s, Step::Change(b) | Step::Fly(b) if *b == i)), "{i}");
        }
        assert_eq!(steps.iter().filter(|s| matches!(s, Step::Attack(_))).count(), 4);
        assert!(reel(&[], 5.).is_empty());
    }
}
