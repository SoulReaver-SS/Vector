//! What a frame of a pet is made of, worked out first and then put on the window.

use std::sync::Arc;

use gpui::{
    App, Bounds, FontWeight, Hsla, PathBuilder, PathStyle, Pixels, Point, RenderImage, SharedString, StrokeOptions, TextAlign,
    TextRun, Window, WrappedLine, point, px, quad, size,
};

use super::pack::{Art, Ask, FULL, PLAIN};
use super::sim::{At, apart};

/// A beam's side before it is laid out, which has to fit in the window.
const FLAT: f32 = 128.;

pub enum Draw {
    Picture(Bounds<Pixels>, Arc<RenderImage>),
    /// Through this projection slot, which can lay out one a frame.
    Beam(u8, Beam, Arc<RenderImage>),
    Panel(Panel),
    Shape(Vec<Point<Pixels>>, Hsla),
    /// Lines of one width and colour, each on its own.
    Lines(Vec<(At, At)>, f32, Hsla),
    /// One line through all of these.
    Bolt(Vec<At>, f32, Hsla),
    Text(Text),
    Column(Column),
}

/// Where a beam starts, which way it points (radians), and how long and wide it is.
#[derive(Clone, Copy)]
pub struct Beam {
    pub from: At,
    pub toward: f32,
    pub long: f32,
    pub wide: f32,
}

pub struct Panel {
    pub at: At,
    pub size: At,
    pub radius: f32,
    pub color: Hsla,
    pub border: f32,
    pub edge: Hsla,
}

pub struct Text {
    /// Its top left corner, or its middle when it stands on a `card`.
    pub at: At,
    pub text: SharedString,
    pub size: f32,
    pub bold: bool,
    pub color: Hsla,
    pub card: Option<Hsla>,
    /// It shrinks to fit in this.
    pub most: f32,
}

/// A heading and a text under it, wrapped to `size`'s width, and one more text at the foot.
pub struct Column {
    pub at: At,
    pub size: At,
    pub head: Words,
    pub text: Words,
    pub foot: Words,
}

pub struct Words {
    pub text: SharedString,
    pub size: f32,
    pub bold: bool,
    pub color: Hsla,
}

/// Turns what is to be drawn into [`Draw`]s, back to front.
pub struct Brush<'a> {
    pub art: &'a mut Art,
    /// Device pixels in a pixel.
    pub scale: f32,
    pub out: Vec<Draw>,
}

impl Brush<'_> {
    fn made(&mut self, art: Option<u16>, wide: f32, high: f32, turn: i16, tint: [u8; 3], strength: f32) -> Option<super::pack::Made> {
        let to = |v: f32| (v * self.scale).round().clamp(1., 4096.) as u16;
        let strength = (strength.clamp(0., 1.) * FULL as f32).round() as u8;
        self.art.get(Ask { art: art?, wide: to(wide), high: to(high), turn, tint, strength })
    }

    /// A square picture made `side` wide and drawn `shown` wide, turned by `turn` degrees.
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&mut self, art: Option<u16>, at: At, side: f32, shown: f32, turn: i16, tint: [u8; 3], strength: f32) {
        if let Some(made) = self.made(art, side, side, turn, tint, strength) {
            self.out.push(Draw::Picture(square(at, shown), made.image));
        }
    }

    /// A picture that rests, `size` large with its middle at `at`: dot for dot, so it stays sharp.
    pub fn still(&mut self, art: u16, at: At, size: At, strength: f32) {
        if let Some(made) = self.made(Some(art), size.0, size.1, 0, PLAIN, strength) {
            self.put(made.image, at, size);
        }
    }

    pub fn put(&mut self, image: Arc<RenderImage>, at: At, (w, h): At) {
        let scale = self.scale;
        let dots = |v: f32| (v * scale).round() / scale;
        let corner = spot((dots(at.0 - w / 2.), dots(at.1 - h / 2.)));
        self.out.push(Draw::Picture(Bounds::new(corner, size(px(dots(w)), px(dots(h)))), image));
    }

    /// A picture pointing up, laid from its bottom edge's middle at `from` along `toward`.
    pub fn along(&mut self, art: Option<u16>, b: Beam, tint: [u8; 3], strength: f32) {
        let turn = steps(b.toward.to_degrees() + 90., 3);
        if let Some(made) = self.made(art, b.wide, b.long, turn, tint, strength) {
            let (sin, cos) = (turn as f32 - 90.).to_radians().sin_cos();
            let middle = (b.from.0 + cos * b.long / 2., b.from.1 + sin * b.long / 2.);
            let k = made.scale * self.scale;
            let (w, h) = (made.wide as f32 / k, made.high as f32 / k);
            let corner = spot((middle.0 - w / 2., middle.1 - h / 2.));
            self.out.push(Draw::Picture(Bounds::new(corner, size(px(w), px(h))), made.image));
        }
    }

    /// The same for one that never rests: it needs no picture of its own for every angle.
    pub fn beam(&mut self, slot: u8, art: Option<u16>, beam: Beam, tint: [u8; 3], strength: f32) {
        let side = FLAT / self.scale;
        if let Some(made) = self.made(art, side, side, 0, tint, strength) {
            self.out.push(Draw::Beam(slot, beam, made.image));
        }
    }

    pub fn line(&mut self, from: At, to: At, wide: f32, color: Hsla) {
        self.out.push(Draw::Shape(line(from, to, wide / 2.), color));
    }
}

/// `v` to the nearest multiple of `step`, so that near ones share a picture.
pub fn steps(v: f32, step: i16) -> i16 {
    (v / step as f32).round() as i16 * step
}

/// A fade in few enough steps to share pictures.
pub fn soft(k: f32) -> f32 {
    (k.clamp(0., 1.) * 8.).ceil() / 8.
}

pub fn toward(from: At, to: At) -> f32 {
    (to.1 - from.1).atan2(to.0 - from.0)
}

pub fn spot((x, y): At) -> Point<Pixels> {
    point(px(x), px(y))
}

pub fn square((x, y): At, side: f32) -> Bounds<Pixels> {
    Bounds::new(spot((x - side / 2., y - side / 2.)), size(px(side), px(side)))
}

/// A line `half` pixels either side of its middle.
fn line(a: At, b: At, half: f32) -> Vec<Point<Pixels>> {
    let d = apart(a, b).max(0.01);
    let (nx, ny) = ((b.1 - a.1) / d * half, (a.0 - b.0) / d * half);
    vec![spot((a.0 + nx, a.1 + ny)), spot((b.0 + nx, b.1 + ny)), spot((b.0 - nx, b.1 - ny)), spot((a.0 - nx, a.1 - ny))]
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

impl Draw {
    /// `room` is where the pet's whole layer is.
    pub fn paint(self, room: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let o = room.origin;
        match self {
            Draw::Picture(at, image) => {
                window.paint_image(at + o, at + o, Default::default(), image, 0, false).ok();
            }
            Draw::Beam(slot, beam, image) => {
                let flat = Bounds::new(o, size(px(FLAT), px(FLAT)));
                let from = (beam.from.0 + f32::from(o.x), beam.from.1 + f32::from(o.y));
                window.set_projection(slot, laid_out(flat, Beam { from, ..beam }, window.scale_factor()));
                // A layer over all of it: what is drawn above what goes by where a picture lies
                // flat.
                window.paint_layer(room, |window| {
                    window.with_projection(slot, |window| {
                        window.paint_image(flat, flat, Default::default(), image, 0, false).ok();
                    });
                });
            }
            Draw::Panel(p) => {
                let at = Bounds::new(spot(p.at) + o, size(px(p.size.0), px(p.size.1)));
                window.paint_quad(quad(at, px(p.radius), p.color, px(p.border), p.edge, Default::default()));
            }
            Draw::Shape(points, color) => {
                let points: Vec<_> = points.into_iter().map(|p| p + o).collect();
                let mut b = PathBuilder::fill();
                b.add_polygon(&points, true);
                if let Ok(path) = b.build() {
                    window.paint_path(path, color);
                }
            }
            Draw::Lines(lines, wide, color) => {
                let mut b = PathBuilder::stroke(px(wide));
                for (from, to) in lines {
                    b.move_to(spot(from) + o);
                    b.line_to(spot(to) + o);
                }
                if let Ok(path) = b.build() {
                    window.paint_path(path, color);
                }
            }
            Draw::Bolt(points, wide, color) => {
                let mut b = PathBuilder::stroke(px(wide));
                // Its corners are sharp enough to grow spikes.
                let mut style = StrokeOptions::default().with_line_width(wide);
                style.miter_limit = 1.;
                b.style = PathStyle::Stroke(style);
                let mut points = points.into_iter().map(|p| spot(p) + o);
                if let Some(first) = points.next() {
                    b.move_to(first);
                }
                points.for_each(|p| b.line_to(p));
                if let Ok(path) = b.build() {
                    window.paint_path(path, color);
                }
            }
            Draw::Text(t) => t.paint(o, window, cx),
            Draw::Column(c) => c.paint(o, window, cx),
        }
    }
}

fn run(text: &str, bold: bool, color: Hsla, window: &Window) -> TextRun {
    let mut run = window.text_style().to_run(text.len());
    run.color = color;
    run.font.weight = if bold { FontWeight::BOLD } else { FontWeight::NORMAL };
    run
}

impl Words {
    /// Its lines, how far apart they are, and how high they stand together.
    fn lines(&self, wide: f32, window: &Window) -> (Vec<WrappedLine>, Pixels, f32) {
        let high = px(self.size * 1.35);
        let run = run(&self.text, self.bold, self.color, window);
        let shaped = window.text_system().shape_text(self.text.clone(), px(self.size), &[run], Some(px(wide)), None);
        let lines: Vec<WrappedLine> = shaped.map(|l| l.into_iter().collect()).unwrap_or_default();
        let all = lines.iter().map(|l| f32::from(l.size(high).height)).sum();
        (lines, high, all)
    }
}

impl Column {
    fn paint(self, o: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let parts = [&self.head, &self.text, &self.foot].map(|w| w.lines(self.size.0, window));
        let tops = [0., parts[0].2 + self.text.size * 0.25, self.size.1 - parts[2].2];
        for ((lines, high, _), mut down) in parts.into_iter().zip(tops) {
            for line in lines {
                line.paint(spot((self.at.0, self.at.1 + down)) + o, high, TextAlign::Left, None, window, cx).ok();
                down += f32::from(line.size(high).height);
            }
        }
    }
}

impl Text {
    fn paint(self, o: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let run = run(&self.text, self.bold, self.color, window);
        let shape = |size: f32| window.text_system().shape_line(self.text.clone(), px(size), std::slice::from_ref(&run), None);
        let mut size_now = self.size;
        let mut line = shape(size_now);
        if f32::from(line.width()) > self.most {
            size_now *= self.most / f32::from(line.width());
            line = shape(size_now);
        }
        let (wide, high) = (f32::from(line.width()), size_now * 1.35);
        let mut at = self.at;
        if let Some(color) = self.card {
            at = (at.0 - wide / 2., at.1 - high / 2.);
            let card = Bounds::new(spot((at.0 - 6., at.1)) + o, size(px(wide + 12.), px(high)));
            window.paint_quad(gpui::fill(card, color));
        }
        line.paint(spot(at) + o, px(high), TextAlign::Left, None, window, cx).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn fading_and_turning_go_in_steps() {
        assert_eq!((soft(1.), soft(5.), soft(0.01), soft(0.), soft(-1.)), (1., 1., 0.125, 0., 0.));
        assert_eq!((steps(0.4, 3), steps(12.6, 3), steps(-12.6, 3)), (0, 12, -12));
    }

    #[test]
    fn a_line_is_as_wide_as_asked() {
        let l = line((0., 0.), (10., 0.), 2.);
        assert_eq!((f32::from(l[0].y) - f32::from(l[3].y)).abs(), 4.);
    }
}
