//! The way round just inside the window's edges, for a pet that keeps to them: a rectangle walked
//! clockwise from its top left corner.

use super::sim::{At, apart};

pub const TOP: u8 = 1;
pub const BOTTOM: u8 = 2;
pub const LEFT: u8 = 4;
pub const RIGHT: u8 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Track {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Track {
    pub fn new(room: At, inset: f32) -> Self {
        Self { x: inset, y: inset, w: (room.0 - 2. * inset).max(1.), h: (room.1 - 2. * inset).max(1.) }
    }

    pub fn length(&self) -> f32 {
        2. * (self.w + self.h)
    }

    /// The place `u` along it.
    pub fn at(&self, u: f32) -> At {
        let (w, h) = (self.w, self.h);
        let u = u.rem_euclid(self.length());
        if u < w {
            (self.x + u, self.y)
        } else if u < w + h {
            (self.x + w, self.y + u - w)
        } else if u < 2. * w + h {
            (self.x + w - (u - w - h), self.y + h)
        } else {
            (self.x, self.y + h - (u - 2. * w - h))
        }
    }

    /// How far along it the nearest place to `p` is.
    pub fn nearest(&self, p: At) -> f32 {
        let (w, h) = (self.w, self.h);
        let (x, y) = (p.0.clamp(self.x, self.x + w) - self.x, p.1.clamp(self.y, self.y + h) - self.y);
        let (top, bottom) = ((p.1 - self.y).abs(), (p.1 - self.y - h).abs());
        let (left, right) = ((p.0 - self.x).abs(), (p.0 - self.x - w).abs());
        let least = top.min(bottom).min(left).min(right);
        if least == top {
            x
        } else if least == right {
            w + y
        } else if least == bottom {
            w + h + (w - x)
        } else {
            2. * w + h + (h - y)
        }
    }

    /// Places to perch about `step` apart along the `edges` allowed.
    pub fn spots(&self, edges: u8, step: f32) -> Vec<f32> {
        let (w, h) = (self.w, self.h);
        [(TOP, 0., w), (RIGHT, w, h), (BOTTOM, w + h, w), (LEFT, 2. * w + h, h)]
            .into_iter()
            .filter(|(edge, ..)| edges & edge != 0)
            .flat_map(|(_, from, long)| {
                let n = ((long / step.max(1.)) as usize).clamp(1, 60);
                (0..=n).map(move |i| from + long * i as f32 / n as f32)
            })
            .collect()
    }

    /// The corners passed from `a` to `b` one way round, then `b`; and how far it is.
    pub fn route(&self, a: f32, b: f32, clockwise: bool) -> (Vec<At>, f32) {
        let way = if clockwise { 1. } else { -1. };
        let all = self.length();
        let far = ((b - a) * way).rem_euclid(all);
        let (w, h) = (self.w, self.h);
        let mut turns: Vec<f32> = [0., w, w + h, 2. * w + h]
            .into_iter()
            .map(|c| ((c - a) * way).rem_euclid(all))
            .filter(|d| *d > 1. && *d < far - 1.)
            .collect();
        turns.sort_by(f32::total_cmp);
        let mut points: Vec<At> = turns.into_iter().map(|d| self.at(a + d * way)).collect();
        points.push(self.at(b));
        (points, far)
    }
}

/// How close the way from `start` through `points` comes to `p`.
pub fn clearance(start: At, points: &[At], p: At) -> f32 {
    let mut a = start;
    let mut best = f32::MAX;
    for &b in points {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = dx * dx + dy * dy;
        let k = if long < 1e-3 { 0. } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0., 1.) };
        best = best.min(apart((a.0 + dx * k, a.1 + dy * k), p));
        a = b;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_distances_along_it_agree() {
        let t = Track::new((1200., 760.), 70.);
        for u in (0..t.length() as usize).step_by(37) {
            let u = u as f32;
            let p = t.at(u);
            let back = t.at(t.nearest(p));
            assert!(apart(p, back) < 0.5, "{u}: {p:?} {back:?}");
        }
    }

    #[test]
    fn it_perches_only_on_the_edges_allowed() {
        let t = Track::new((1200., 760.), 70.);
        assert!(t.spots(TOP, 90.).iter().all(|u| t.at(*u).1 == 70.));
        assert!(t.spots(LEFT, 90.).iter().all(|u| (t.at(*u).0 - 70.).abs() < 0.5));
        assert!(t.spots(0, 90.).is_empty());
    }

    #[test]
    fn a_route_goes_round_the_corners() {
        let t = Track::new((1200., 760.), 70.);
        let (from, to) = (100., t.length() - 100.);
        let (there, far) = t.route(from, to, true);
        let (back, near) = t.route(from, to, false);
        assert_eq!((there.len(), back.len()), (4, 2));
        assert!((far + near - t.length()).abs() < 0.5 && near < far);
        assert!(clearance(t.at(from), &back, (70., 70.)) < 0.5);
    }
}
