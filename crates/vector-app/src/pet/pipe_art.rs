//! The pictures of the game of pipes, read when a board comes up and let go of after it. They are
//! drawn for a screen of 1280 by 720 units, laid out as `table.rs` has it. In their folder:
//!
//! - `screen.png`, all of it, see-through where the film shows
//! - `grid_<tiles along a side>.png`, the empty board
//! - `tile_<tile>.png`, and for those liquid runs through `fill_<tile>_0.png` and `_1.png`: the
//!   liquid in all of it, come in from one side or the other
//! - `start_<side>.png`, with a `fill_`, and `goal_<side>.png`: the ends, by where they stand
//! - a `mask_` for each `fill_`: the later the liquid gets to a spot, the brighter
//! - `lid_0.png`, a tile face down, to `lid_6.png`, its lid tumbling off
//! - `glow.png` for a tile under the pointer, `glow_lost.png` for the one that lost the game
//! - `film/0.jpg` and so on, behind the board

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use gpui::{RenderImage, SharedString};
use image::{Rgba, RgbaImage};
use serde::Deserialize;

use super::pack::{Art, FULL, PLAIN, Reader, decode, picture, turned};
use super::pipes::{Rules, Tile, Way};

pub const LIDS: usize = 7;
/// The steps liquid fills a tile in.
const STEPS: f32 = 64.;
/// How soft its front is, of the mask's 255.
const SOFT: f32 = 10.;
/// Ready pictures of a tile partly filled kept: more than one tile's worth.
const KEPT: usize = 96;
/// Which fill is the start's: after two for each tile liquid runs through.
pub const START_FILL: usize = 20;

/// A pack's game of pipes, all but the pictures.
#[derive(Clone, Debug, Deserialize)]
pub struct Pipes {
    folder: String,
    /// How many pictures the film has, and milliseconds to each.
    #[serde(default)]
    film: usize,
    #[serde(default = "film_ms")]
    film_ms: f32,
    pub boards: Vec<Rules>,
    /// A heading and a text about what the pointer is on.
    #[serde(default)]
    texts: HashMap<String, (String, String)>,
}

fn film_ms() -> f32 {
    67.
}

impl Pipes {
    pub fn text(&self, about: &str) -> (SharedString, SharedString) {
        self.texts.get(about).map_or_else(Default::default, |(head, text)| (head.clone().into(), text.clone().into()))
    }
}

/// Where each picture is in the [`Art`].
#[derive(Clone, Copy)]
pub struct Ids {
    pub screen: u16,
    pub grid: u16,
    pub tiles: [u16; 12],
    pub lids: [u16; LIDS],
    pub start: u16,
    pub goal: u16,
    pub glow: u16,
    pub lost: u16,
}

pub struct PipeArt {
    pub art: Art,
    pub ids: Ids,
    pub fluid: Fluid,
    pub film: Film,
}

/// Reads what a board by these rules shows, so it suits a background thread.
pub fn load(dir: &Path, p: &Pipes, rules: &Rules) -> Result<PipeArt, String> {
    let mut from = Reader::new(dir);
    let mut art = Art::default();
    let file = |name: String| format!("{}/{name}.png", p.folder);
    let (start, goal) = (rules.side(rules.start).name(), rules.side(rules.goal).name());
    let mut tiles = [0; 12];
    for t in Tile::ALL {
        tiles[t as usize] = from.picture(&mut art, &file(format!("tile_{}", t.name())))?;
    }
    let mut lids = [0; LIDS];
    for (i, lid) in lids.iter_mut().enumerate() {
        *lid = from.picture(&mut art, &file(format!("lid_{i}")))?;
    }
    let ids = Ids {
        screen: from.picture(&mut art, &file("screen".into()))?,
        grid: from.picture(&mut art, &file(format!("grid_{}", rules.size)))?,
        tiles,
        lids,
        start: from.picture(&mut art, &file(format!("start_{start}")))?,
        goal: from.picture(&mut art, &file(format!("goal_{goal}")))?,
        glow: from.picture(&mut art, &file("glow".into()))?,
        lost: from.picture(&mut art, &file("glow_lost".into()))?,
    };
    let through = Tile::ALL.into_iter().filter(|t| !t.trap());
    let mut names: Vec<String> = through.flat_map(|t| [0, 1].map(|side| format!("{}_{side}", t.name()))).collect();
    names.push(format!("start_{start}"));
    let mut fills = vec![];
    for name in names {
        let (full, mask) = (from.read(&file(format!("fill_{name}")))?, from.read(&file(format!("mask_{name}")))?);
        let fill = Fill::new(&full, &mask).ok_or_else(|| format!("fill_{name}: its mask is another size"))?; // i18n-exempt: logged only
        fills.push((art.push(full), fill));
    }
    let film = (0..p.film).map(|i| from.read(&format!("{}/film/{i}.jpg", p.folder))).collect::<Result<Vec<_>, _>>()?;
    let film = Film::new(film, p.film_ms.clamp(10., 1000.) / 1000.);
    Ok(PipeArt { art, ids, fluid: Fluid { fills, poured: HashMap::new() }, film })
}

/// The liquid of one tile, come in from one side.
struct Fill {
    /// Premultiplied.
    full: RgbaImage,
    /// When it gets to each pixel, 0 first.
    when: Vec<u8>,
}

impl Fill {
    fn new(full: &[u8], mask: &[u8]) -> Option<Self> {
        let (full, mask) = (decode(full)?, picture(mask)?);
        (full.dimensions() == mask.dimensions()).then(|| Self { full, when: mask.pixels().map(|p| p.0[0]).collect() })
    }

    /// As far as it is in at `level`, 0 to 1.
    fn part(&self, level: f32) -> RgbaImage {
        let front = level * (255. + SOFT);
        let mut part = self.full.clone();
        for (Rgba(p), when) in part.pixels_mut().zip(&self.when) {
            let k = ((front - f32::from(*when)) / SOFT).clamp(0., 1.);
            *p = p.map(|v| (f32::from(v) * k) as u8);
        }
        part
    }
}

/// Which fill `tile` shows when the liquid came in going `came`.
pub fn tile_fill(tile: Tile, came: Way) -> usize {
    let first = match tile {
        Tile::ElbowTr | Tile::ElbowBl => !matches!(came, Way::Up | Way::Down),
        Tile::ElbowTl | Tile::ElbowBr => matches!(came, Way::Up | Way::Down),
        Tile::StraightV | Tile::SlowV | Tile::FastV => came == Way::Up,
        _ => came == Way::Right,
    };
    tile as usize * 2 + usize::from(!first)
}

pub struct Fluid {
    /// Each with its place in the [`Art`], where it is whole.
    fills: Vec<(u16, Fill)>,
    poured: HashMap<(usize, u8, u32), Arc<RenderImage>>,
}

impl Fluid {
    pub fn whole(&self, fill: usize) -> Option<u16> {
        self.fills.get(fill).map(|f| f.0)
    }

    /// One in at `level`, `side` device pixels wide or as many as it has.
    pub fn pour(&mut self, fill: usize, level: f32, side: u32) -> Option<Arc<RenderImage>> {
        let step = (level.clamp(0., 1.) * STEPS) as u8;
        if let Some(ready) = self.poured.get(&(fill, step, side)) {
            return Some(ready.clone());
        }
        let mut part = self.fills.get(fill)?.1.part(f32::from(step) / STEPS);
        if side < part.width() {
            part = image::imageops::resize(&part, side.max(1), side.max(1), image::imageops::FilterType::Triangle);
        }
        let ready = ready(turned(&part, 0, PLAIN, FULL));
        if self.poured.len() >= KEPT {
            self.poured.clear();
        }
        self.poured.insert((fill, step, side), ready.clone());
        Some(ready)
    }
}

fn ready(img: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(crate::media::to_bgra(img))]))
}

/// One picture of the film; for a background thread.
pub fn still(stills: &[Vec<u8>], i: usize) -> Option<Arc<RenderImage>> {
    picture(stills.get(i)?).map(ready)
}

/// The film behind the board, over and over. Only the picture that shows is kept ready.
pub struct Film {
    stills: Arc<[Vec<u8>]>,
    secs: f32,
    at: usize,
    busy: bool,
    pub shown: Option<Arc<RenderImage>>,
    /// Those shown before, for the window to let go of.
    pub old: Vec<Arc<RenderImage>>,
}

impl Film {
    fn new(stills: Vec<Vec<u8>>, secs: f32) -> Self {
        Self { stills: stills.into(), secs, at: usize::MAX, busy: false, shown: None, old: vec![] }
    }

    /// The picture to make ready for this moment, unless it is or one is on its way.
    pub fn due(&mut self, time: f32) -> Option<(Arc<[Vec<u8>]>, usize)> {
        if self.busy || self.stills.is_empty() {
            return None;
        }
        let i = (time / self.secs) as usize % self.stills.len();
        if i == self.at {
            return None;
        }
        (self.at, self.busy) = (i, true);
        Some((self.stills.clone(), i))
    }

    /// The one asked for; the last one stays when it can't be read.
    pub fn show(&mut self, still: Option<Arc<RenderImage>>) {
        self.busy = false;
        if still.is_some() {
            self.old.extend(std::mem::replace(&mut self.shown, still));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill() -> Fill {
        // The liquid comes in from the left.
        let full = RgbaImage::from_pixel(32, 32, Rgba([10, 20, 30, 255]));
        Fill { full, when: (0..32 * 32).map(|i| (i % 32 * 8) as u8).collect() }
    }

    #[test]
    fn liquid_comes_in_from_its_side() {
        let f = fill();
        let opaque = |level| f.part(level).pixels().filter(|p| p.0[3] == 255).count() / 32;
        assert_eq!((opaque(0.), opaque(1.)), (0, 32));
        let half = opaque(0.5);
        assert!((14..=18).contains(&half), "{half}");
        assert!(f.part(0.5).get_pixel(0, 9).0[3] == 255 && f.part(0.5).get_pixel(31, 9).0[3] == 0);
    }

    #[test]
    fn poured_pictures_are_shared_and_let_go_of() {
        let mut fluid = Fluid { fills: vec![(7, fill())], poured: HashMap::new() };
        let one = fluid.pour(0, 0.5, 16).unwrap();
        assert!(Arc::ptr_eq(&one, &fluid.pour(0, 0.501, 16).unwrap()));
        assert_eq!((fluid.whole(0), fluid.whole(1)), (Some(7), None));
        for side in 1..200 {
            fluid.pour(0, 0.3, side);
        }
        assert!(fluid.poured.len() <= KEPT && fluid.pour(3, 0.3, 16).is_none());
    }

    #[test]
    fn each_side_of_a_tile_has_liquid_of_its_own() {
        for t in Tile::ALL.into_iter().filter(|t| !t.trap()) {
            let mut of: Vec<usize> = Way::ALL.into_iter().filter(|w| t.route(*w).is_some()).map(|w| tile_fill(t, w)).collect();
            of.sort_unstable();
            assert_eq!(of, [t as usize * 2, t as usize * 2 + 1], "{t:?}");
            assert!(of[1] < START_FILL);
        }
    }

    #[test]
    fn a_film_asks_for_one_picture_at_a_time() {
        let mut film = Film::new(vec![vec![], vec![]], 0.1);
        assert_eq!(film.due(0.05).map(|(_, i)| i), Some(0));
        assert!(film.due(0.15).is_none());
        film.show(None);
        assert_eq!(film.due(0.15).map(|(_, i)| i), Some(1));
        film.show(Some(ready(RgbaImage::new(1, 1))));
        assert!(film.due(0.16).is_none() && film.old.is_empty());
        assert_eq!(film.due(0.25).map(|(_, i)| i), Some(0));
        film.show(Some(ready(RgbaImage::new(1, 1))));
        assert_eq!(film.old.len(), 1);
    }
}
