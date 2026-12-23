//! A pet's look and voice, read from a folder the user put in `pets/` in the data directory: a
//! `pet.json` naming its pictures and sounds. Pictures stay as stored and are made ready at the
//! size and turn they are drawn at, the most recent ones kept.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use image::{Rgba, RgbaImage};
use serde::Deserialize;

use super::sound::{Clips, Cue};

pub const MANIFEST: &str = "pet.json";
/// A pack may come from anyone, so what it can make the app read and hold has bounds.
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const MAX_TOTAL: usize = 96 * 1024 * 1024;
pub const MAX_SIDE: u32 = 1024;
/// Ready pictures kept: a few turns of the rotor at every nearby tilt.
const KEPT: usize = 160;
/// Steps a fading picture goes through.
pub const OPAQUE: u8 = 6;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Looks {
    pub calm: String,
    /// While it attacks; `calm` when not given.
    #[serde(default)]
    pub alert: Option<String>,
    /// While it is on your side; `calm` when not given.
    #[serde(default)]
    pub tamed: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub explosion: Vec<String>,
    pub flash: Vec<String>,
    pub sparks: Vec<String>,
    pub holes: Vec<String>,
    pub smoke: Vec<String>,
    /// What it breaks into: each piece's pictures, one per turn.
    pub pieces: Vec<Vec<String>>,
    /// The light it throws, drawn behind it: a picture per heading, with `{heading}` filled in.
    pub light: Option<String>,
    /// How far the `light` pictures reach across, in the same pixels as `cell`.
    pub light_size: f32,
    /// Its lamps' own glow, drawn over it: a picture per heading, the size of `frames`.
    pub lamps: Option<String>,
    /// A beam pointing up from the middle of its bottom edge, laid from `eye` to what it aims at.
    pub searchlight: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Sound {
    pub files: Vec<String>,
    #[serde(default = "one")]
    pub volume: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub name: String,
    /// How wide it is drawn at 100%.
    #[serde(default = "width")]
    pub size: f32,
    /// The pictures' side in pixels, which `eye` and `muzzle` are measured in.
    pub cell: f32,
    /// A picture's path, with `{look}`, `{heading}` and `{phase}` filled in. Headings run from
    /// facing left to facing right, phases through one loop of its movement.
    pub frames: String,
    pub looks: Looks,
    pub headings: usize,
    pub phases: usize,
    /// Phases a second.
    #[serde(default = "spin")]
    pub spin: f32,
    /// Where it looks from, per heading.
    #[serde(default)]
    pub eye: Vec<[f32; 2]>,
    /// Where it shoots from, per heading. Without it, it never does.
    #[serde(default)]
    pub muzzle: Vec<[f32; 2]>,
    #[serde(default)]
    pub effects: Effects,
    #[serde(default)]
    pub sounds: HashMap<String, Sound>,
}

fn one() -> f32 {
    1.
}

fn width() -> f32 {
    150.
}

fn spin() -> f32 {
    24.
}

/// Pictures of one effect, as indices into [`Art`].
pub type Strip = Vec<u16>;

#[derive(Default)]
pub struct Strips {
    pub explosion: Strip,
    pub flash: Strip,
    pub sparks: Strip,
    pub holes: Strip,
    pub smoke: Strip,
    pub pieces: Vec<Strip>,
    /// One per heading, or none.
    pub light: Strip,
    pub lamps: Strip,
    pub searchlight: Option<u16>,
}

pub struct Pack {
    pub name: String,
    pub size: f32,
    pub cell: f32,
    pub headings: usize,
    pub phases: usize,
    pub spin: f32,
    /// How many times the body's width its light is.
    pub light_wide: f32,
    pub eye: Vec<[f32; 2]>,
    pub muzzle: Vec<[f32; 2]>,
    /// Calm, alert, tamed: where each look's pictures start.
    looks: [u16; 3],
    pub strips: Strips,
    pub art: Art,
    pub clips: Option<Clips>,
}

impl Pack {
    pub fn body(&self, look: usize, heading: usize, phase: usize) -> u16 {
        let h = heading.min(self.headings - 1);
        self.looks[look.min(2)] + (h * self.phases + phase % self.phases) as u16
    }
}

/// `name` inside `dir`, refusing one that would lead out of it.
fn inside(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    let plain = !name.is_empty() && !name.contains(':') && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if plain { Ok(dir.join(rel)) } else { Err(format!("{name:?} is not a path in the pack")) } // i18n-exempt: logged only
}

struct Reader<'a> {
    dir: &'a Path,
    files: usize,
    total: usize,
}

impl Reader<'_> {
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let path = inside(self.dir, name)?;
        let len = std::fs::metadata(&path).map_err(|e| format!("{name}: {e}"))?.len();
        self.files += 1;
        self.total += len as usize;
        if len > MAX_FILE || self.files > MAX_FILES || self.total > MAX_TOTAL {
            return Err(format!("{name}: the pack is too large")); // i18n-exempt: logged only
        }
        std::fs::read(&path).map_err(|e| format!("{name}: {e}"))
    }

    fn picture(&mut self, art: &mut Art, name: &str) -> Result<u16, String> {
        let bytes = self.read(name)?;
        art.files.push(bytes);
        Ok((art.files.len() - 1) as u16)
    }

    fn strip(&mut self, art: &mut Art, names: &[String]) -> Result<Strip, String> {
        names.iter().map(|n| self.picture(art, n)).collect()
    }
}

/// The packs in `root`, by folder name.
pub fn list(root: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<_> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(MANIFEST).is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    found.sort();
    found
}

/// Reads every file the pack names, so it suits a background thread.
pub fn load(dir: &Path) -> Result<Pack, String> {
    let mut from = Reader { dir, files: 0, total: 0 };
    let m: Manifest = serde_json::from_slice(&from.read(MANIFEST)?).map_err(|e| format!("{MANIFEST}: {e}"))?;
    if m.headings == 0 || m.phases == 0 || m.headings.saturating_mul(m.phases) > MAX_FILES || m.cell.is_nan() || m.cell < 1. {
        return Err(format!("{MANIFEST}: headings, phases and cell must be at least 1")); // i18n-exempt: logged only
    }
    let mut art = Art::default();
    let mut look = |art: &mut Art, look: &str| -> Result<u16, String> {
        let start = art.files.len() as u16;
        for heading in 0..m.headings {
            for phase in 0..m.phases {
                let name = m
                    .frames
                    .replace("{look}", look)
                    .replace("{heading}", &heading.to_string())
                    .replace("{phase}", &phase.to_string());
                from.picture(art, &name)?;
            }
        }
        Ok(start)
    };
    let calm = look(&mut art, &m.looks.calm)?;
    let mut other = |name: &Option<String>| match name {
        Some(name) => look(&mut art, name),
        None => Ok(calm),
    };
    let looks = [calm, other(&m.looks.alert)?, other(&m.looks.tamed)?];
    let e = &m.effects;
    let each_heading = |name: &Option<String>| -> Vec<String> {
        name.iter().flat_map(|n| (0..m.headings).map(move |h| n.replace("{heading}", &h.to_string()))).collect()
    };
    let strips = Strips {
        explosion: from.strip(&mut art, &e.explosion)?,
        flash: from.strip(&mut art, &e.flash)?,
        sparks: from.strip(&mut art, &e.sparks)?,
        holes: from.strip(&mut art, &e.holes)?,
        smoke: from.strip(&mut art, &e.smoke)?,
        pieces: e.pieces.iter().map(|p| from.strip(&mut art, p)).collect::<Result<_, _>>()?,
        light: from.strip(&mut art, &each_heading(&e.light))?,
        lamps: from.strip(&mut art, &each_heading(&e.lamps))?,
        searchlight: e.searchlight.as_ref().map(|n| from.picture(&mut art, n)).transpose()?,
    };
    let mut clips = Clips::new();
    for cue in Cue::ALL {
        if let Some(s) = m.sounds.get(cue.name()) {
            let files = s.files.iter().map(|f| from.read(f)).collect::<Result<_, _>>()?;
            clips.insert(cue, (files, s.volume.clamp(0., 1.)));
        }
    }
    let per_heading = |v: Vec<[f32; 2]>| if v.len() == m.headings { v } else { vec![] };
    Ok(Pack {
        name: m.name,
        size: m.size.clamp(24., 600.),
        cell: m.cell,
        headings: m.headings,
        phases: m.phases,
        spin: m.spin.clamp(0., 120.),
        light_wide: (m.effects.light_size / m.cell).clamp(1., 6.),
        eye: per_heading(m.eye),
        muzzle: per_heading(m.muzzle),
        looks,
        strips,
        art,
        clips: Some(clips),
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Ready {
    art: u16,
    side: u16,
    turn: i16,
    fade: u8,
}

/// The pack's pictures: stored, at their drawn size, and ready to paint.
#[derive(Default)]
pub struct Art {
    files: Vec<Vec<u8>>,
    /// Premultiplied, so scaling and turning never mix a transparent pixel's colour in.
    sized: HashMap<(u16, u16), Option<Arc<RgbaImage>>>,
    ready: HashMap<Ready, (Arc<RenderImage>, u64)>,
    uses: u64,
}

impl Art {
    /// Forget what was made for another drawn size.
    pub fn resized(&mut self) {
        self.sized.clear();
        self.ready.clear();
    }

    /// Picture `art`, `side` device pixels wide, turned by `turn` degrees clockwise and at
    /// `fade` of [`OPAQUE`]. None for a file that isn't a picture.
    pub fn get(&mut self, art: u16, side: u16, turn: i16, fade: u8) -> Option<Arc<RenderImage>> {
        let key = Ready { art, side: side.max(1), turn: turn.rem_euclid(360), fade: fade.min(OPAQUE) };
        self.uses += 1;
        if let Some((image, used)) = self.ready.get_mut(&key) {
            *used = self.uses;
            return Some(image.clone());
        }
        let files = &self.files;
        let sized = self
            .sized
            .entry((art, key.side))
            .or_insert_with(|| files.get(art as usize).and_then(|b| at_size(b, key.side as u32)).map(Arc::new))
            .clone()?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(crate::media::to_bgra(turned(&sized, key.turn, key.fade)))]));
        if self.ready.len() >= KEPT
            && let Some(oldest) = self.ready.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| *k)
        {
            self.ready.remove(&oldest);
        }
        self.ready.insert(key, (image.clone(), self.uses));
        Some(image)
    }
}

/// Decodes `bytes` to `side` pixels wide, premultiplied.
fn at_size(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let mut img = reader.decode().ok()?.into_rgba8();
    for Rgba([r, g, b, a]) in img.pixels_mut() {
        let k = |v: u8| ((v as u32 * *a as u32 + 127) / 255) as u8;
        (*r, *g, *b) = (k(*r), k(*g), k(*b));
    }
    let high = (img.height() * side / img.width().max(1)).max(1);
    Some(image::imageops::resize(&img, side, high, image::imageops::FilterType::Triangle))
}

/// `src` (premultiplied) turned about its middle and faded, as the straight alpha GPUI takes.
fn turned(src: &RgbaImage, turn: i16, fade: u8) -> RgbaImage {
    let (w, h) = src.dimensions();
    let fade = fade as f32 / OPAQUE as f32;
    let straight = |p: [f32; 4]| {
        let a = p[3];
        if a < 0.5 {
            return Rgba([0; 4]);
        }
        let k = |v: f32| (v * 255. / a).round().clamp(0., 255.) as u8;
        Rgba([k(p[0]), k(p[1]), k(p[2]), (a * fade).round() as u8])
    };
    if turn == 0 {
        return RgbaImage::from_fn(w, h, |x, y| straight(src.get_pixel(x, y).0.map(f32::from)));
    }
    let (sin, cos) = (turn as f32).to_radians().sin_cos();
    let (mx, my) = (w as f32 / 2., h as f32 / 2.);
    let at = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { [0.; 4] } else { src.get_pixel(x as u32, y as u32).0.map(f32::from) }
    };
    RgbaImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - mx, y as f32 + 0.5 - my);
        let (sx, sy) = (dx * cos + dy * sin + mx - 0.5, dy * cos - dx * sin + my - 0.5);
        let (x0, y0) = (sx.floor(), sy.floor());
        let (fx, fy) = (sx - x0, sy - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        straight(std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let low = c[i] + (d[i] - c[i]) * fx;
            top + (low - top) * fy
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(side: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_fn(side, side, |x, y| Rgba(paint(x, y)));
        let mut out = std::io::Cursor::new(vec![]);
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_pack_cannot_reach_outside_its_folder() {
        let dir = Path::new("pets");
        for bad in ["../x.png", "/etc/passwd", "a/../../b.png", "C:/x.png", "c:x.png", "", "./x.png"] {
            assert!(inside(dir, bad).is_err(), "{bad}");
        }
        assert!(inside(dir, "bot/n_0_0.png").is_ok());
    }

    #[test]
    fn a_missing_look_and_missing_effects_are_fine() {
        let dir = tempfile_dir("looks");
        std::fs::write(dir.join("a_0_0.png"), png(8, |_, _| [9, 9, 9, 255])).unwrap();
        std::fs::write(
            dir.join(MANIFEST),
            r#"{"name":"Dot","cell":8,"frames":"{look}_{heading}_{phase}.png","looks":{"calm":"a"},"headings":1,"phases":1}"#,
        )
        .unwrap();
        let mut pack = load(&dir).unwrap();
        assert_eq!((pack.body(0, 0, 0), pack.body(1, 5, 7), pack.body(2, 0, 0)), (0, 0, 0));
        assert!(pack.muzzle.is_empty() && pack.strips.explosion.is_empty());
        assert!(pack.art.get(0, 16, 30, 3).is_some() && pack.art.get(7, 16, 0, OPAQUE).is_none());
        assert_eq!(list(dir.parent().unwrap()).iter().filter(|(n, _)| dir.ends_with(n)).count(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn light_comes_one_picture_a_heading() {
        let dir = tempfile_dir("lights");
        for name in ["a_0_0", "a_1_0", "l0", "l1", "s"] {
            std::fs::write(dir.join(format!("{name}.png")), png(8, |_, _| [255, 200, 90, 128])).unwrap();
        }
        std::fs::write(
            dir.join(MANIFEST),
            r#"{"name":"Lamp","cell":8,"frames":"{look}_{heading}_{phase}.png","looks":{"calm":"a"},"headings":2,"phases":1,
                "effects":{"light":"l{heading}.png","light_size":24,"searchlight":"s.png"}}"#,
        )
        .unwrap();
        let pack = load(&dir).unwrap();
        assert_eq!((pack.strips.light.len(), pack.strips.lamps.len()), (2, 0));
        assert!(pack.strips.searchlight.is_some() && pack.light_wide == 3.);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn turning_moves_pixels_clockwise_and_keeps_edge_colour() {
        // White, with its right edge the only opaque part.
        let src = at_size(&png(32, |x, _| [255, 255, 255, if x >= 24 { 255 } else { 0 }]), 32).unwrap();
        let out = turned(&src, 90, OPAQUE);
        assert!(out.get_pixel(16, 28).0[3] > 250 && out.get_pixel(28, 16).0[3] < 5);
        assert!(out.pixels().filter(|p| p.0[3] > 0).all(|p| p.0[0] > 250));
        assert_eq!(turned(&src, 0, OPAQUE / 2).get_pixel(30, 5).0[3], 128);
    }

    #[test]
    fn only_the_latest_pictures_are_kept() {
        let mut art = Art { files: vec![png(8, |_, _| [1, 2, 3, 255])], ..Default::default() };
        for turn in 0..300 {
            art.get(0, 8, turn, OPAQUE).unwrap();
        }
        assert_eq!(art.ready.len(), KEPT);
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vector-pet-{}-{name}", std::process::id())).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
