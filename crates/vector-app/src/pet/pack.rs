//! A pet's looks and voice, read from a folder the user put in `pets/` in the data directory: a
//! `pet.json` naming its pictures and sounds. It may come as several bodies to change between,
//! each read when it is wanted. Pictures stay as stored and are made ready at the size, turn and
//! colour they are drawn at, the most recent ones kept.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use image::{Rgba, RgbaImage};
use serde::Deserialize;

use super::pipe_art::Pipes;
use super::sim::{Traits, Weapon};
use super::sound::{Clips, Cue};

pub const MANIFEST: &str = "pet.json";
/// A pack may come from anyone, so what it can make the app read and hold has bounds.
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const MAX_TOTAL: usize = 96 * 1024 * 1024;
const MAX_BODIES: usize = 32;
const MAX_SIDE: u32 = 2048;
/// Ready pictures kept: a few turns of the rotor at every nearby tilt, and a fight's effects.
const KEPT: usize = 240;
/// The steps a picture's strength goes in.
pub const FULL: u8 = 32;
/// A picture's own colours.
pub const PLAIN: [u8; 3] = [255; 3];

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

/// Its effects' pictures, all of them optional. Those one picture stands for are drawn in the
/// colour their moment calls for, so they are best white.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub explosion: Vec<String>,
    /// At the muzzle: a star, and a cone pointing up from the middle of its bottom edge.
    pub flash: Vec<String>,
    pub cone: Option<String>,
    pub sparks: Vec<String>,
    pub holes: Vec<String>,
    pub scorch: Option<String>,
    pub smoke: Option<String>,
    /// What it breaks into: each piece's pictures, one per turn.
    pub pieces: Vec<Vec<String>>,
    /// The side of those, in the pixels `cell` counts; `cell` itself when not given.
    pub piece_size: Option<f32>,
    pub glow: Option<String>,
    pub burst: Option<String>,
    /// A bullet, a rocket's fire and a beam of light, pointing up like `cone`.
    pub streak: Option<String>,
    pub trail: Option<String>,
    pub beam: Option<String>,
    /// Where an arc strikes.
    pub arc: Option<String>,
    /// A lamp, seen from the front.
    pub flare: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Sound {
    pub files: Vec<String>,
    #[serde(default = "one")]
    pub volume: f32,
}

/// A lamp: where it is, the way it shines, how far of its full reach, and how much of it shows.
pub type Lamp = [f32; 6];

/// One of a pack's bodies. What it leaves out is the pack's own.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Form {
    key: String,
    name: Option<String>,
    /// A picture's path, with `{look}`, `{heading}` and `{phase}` filled in. Headings run from
    /// facing left to facing right, phases through one loop of its movement.
    frames: Option<String>,
    looks: Option<Looks>,
    /// Where it looks from, per heading.
    eye: Option<Vec<[f32; 2]>>,
    /// Where it shoots from, per heading; its eye when not given.
    muzzle: Option<Vec<[f32; 2]>>,
    lamps: Option<Vec<Vec<Lamp>>>,
    weapon: Option<Weapon>,
    ally: bool,
    tough: bool,
    hard: bool,
    /// By the names in [`Cue::name`].
    sounds: HashMap<String, Sound>,
}

#[derive(Clone, Debug, Deserialize)]
struct Manifest {
    name: String,
    /// How wide it is drawn at 100%.
    #[serde(default = "width")]
    size: f32,
    /// The pictures' side in pixels, which every place on them is measured in.
    cell: f32,
    headings: usize,
    phases: usize,
    /// Phases a second.
    #[serde(default = "spin")]
    spin: f32,
    #[serde(default)]
    effects: Effects,
    #[serde(default)]
    pipes: Option<Pipes>,
    /// The pack's own answer to everything a body can say.
    #[serde(flatten)]
    own: Form,
    #[serde(default)]
    bodies: Vec<Form>,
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
    pub cone: Option<u16>,
    pub sparks: Strip,
    pub holes: Strip,
    pub scorch: Option<u16>,
    pub smoke: Option<u16>,
    pub pieces: Vec<Strip>,
    /// How wide a piece is against a body.
    pub piece_wide: f32,
    pub glow: Option<u16>,
    pub burst: Option<u16>,
    pub streak: Option<u16>,
    pub trail: Option<u16>,
    pub beam: Option<u16>,
    pub arc: Option<u16>,
    pub flare: Option<u16>,
}

pub struct Body {
    pub key: String,
    pub name: String,
    pub traits: Traits,
    pub eye: Vec<[f32; 2]>,
    pub muzzle: Vec<[f32; 2]>,
    pub lamps: Vec<Vec<Lamp>>,
    frames: String,
    looks: Looks,
}

pub struct Pack {
    pub dir: PathBuf,
    pub size: f32,
    pub cell: f32,
    pub headings: usize,
    pub phases: usize,
    pub spin: f32,
    /// At least one.
    pub bodies: Vec<Body>,
    pub strips: Arc<Strips>,
    /// With a board at least, when it has the game.
    pub pipes: Option<Arc<Pipes>>,
    /// The effects' pictures.
    pub art: Art,
    pub clips: Option<Clips>,
}

/// What reading a body's pictures needs, for a background thread.
pub struct Order {
    dir: PathBuf,
    frames: String,
    looks: Looks,
    headings: usize,
    phases: usize,
}

/// A body's pictures.
pub struct Skin {
    pub body: usize,
    headings: usize,
    phases: usize,
    /// Calm, alert, tamed: where each look's pictures start.
    looks: [u16; 3],
    pub art: Art,
}

impl Skin {
    pub fn picture(&self, look: usize, heading: usize, phase: usize) -> u16 {
        let h = heading.min(self.headings - 1);
        self.looks[look.min(2)] + (h * self.phases + phase % self.phases) as u16
    }
}

impl Pack {
    pub fn order(&self, body: usize) -> Option<Order> {
        let b = self.bodies.get(body)?;
        let (headings, phases) = (self.headings, self.phases);
        Some(Order { dir: self.dir.clone(), frames: b.frames.clone(), looks: b.looks.clone(), headings, phases })
    }
}

/// Reads a body's pictures, so it suits a background thread.
pub fn skin(body: usize, o: &Order) -> Result<Skin, String> {
    let mut from = Reader::new(&o.dir);
    let mut art = Art::default();
    let mut look = |look: &str| -> Result<u16, String> {
        let start = art.files.len() as u16;
        for heading in 0..o.headings {
            for phase in 0..o.phases {
                let name = o.frames.replace("{look}", look).replace("{heading}", &heading.to_string());
                from.picture(&mut art, &name.replace("{phase}", &phase.to_string()))?;
            }
        }
        Ok(start)
    };
    let calm = look(&o.looks.calm)?;
    let mut other = |name: &Option<String>| match name {
        Some(name) => look(name),
        None => Ok(calm),
    };
    let looks = [calm, other(&o.looks.alert)?, other(&o.looks.tamed)?];
    Ok(Skin { body, headings: o.headings, phases: o.phases, looks, art })
}

/// `name` inside `dir`, refusing one that would lead out of it.
fn inside(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    let plain = !name.is_empty() && !name.contains(':') && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if plain { Ok(dir.join(rel)) } else { Err(format!("{name:?} is not a path in the pack")) } // i18n-exempt: logged only
}

pub struct Reader<'a> {
    dir: &'a Path,
    files: usize,
    total: usize,
}

impl<'a> Reader<'a> {
    pub fn new(dir: &'a Path) -> Self {
        Self { dir, files: 0, total: 0 }
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let path = inside(self.dir, name)?;
        let len = std::fs::metadata(&path).map_err(|e| format!("{name}: {e}"))?.len();
        self.files += 1;
        self.total += len as usize;
        if len > MAX_FILE || self.files > MAX_FILES || self.total > MAX_TOTAL {
            return Err(format!("{name}: the pack is too large")); // i18n-exempt: logged only
        }
        std::fs::read(&path).map_err(|e| format!("{name}: {e}"))
    }

    pub fn picture(&mut self, art: &mut Art, name: &str) -> Result<u16, String> {
        Ok(art.push(self.read(name)?))
    }

    fn maybe(&mut self, art: &mut Art, name: &Option<String>) -> Result<Option<u16>, String> {
        name.as_ref().map(|n| self.picture(art, n)).transpose()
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

/// Reads all of the pack but its bodies' pictures, so it suits a background thread.
pub fn load(dir: &Path) -> Result<Pack, String> {
    let mut from = Reader::new(dir);
    let m: Manifest = serde_json::from_slice(&from.read(MANIFEST)?).map_err(|e| format!("{MANIFEST}: {e}"))?;
    if m.headings == 0 || m.phases == 0 || m.headings.saturating_mul(m.phases) > MAX_FILES || m.cell.is_nan() || m.cell < 1. {
        return Err(format!("{MANIFEST}: headings, phases and cell must be at least 1")); // i18n-exempt: logged only
    }
    let mut art = Art::default();
    let e = &m.effects;
    let strips = Strips {
        explosion: from.strip(&mut art, &e.explosion)?,
        flash: from.strip(&mut art, &e.flash)?,
        cone: from.maybe(&mut art, &e.cone)?,
        sparks: from.strip(&mut art, &e.sparks)?,
        holes: from.strip(&mut art, &e.holes)?,
        scorch: from.maybe(&mut art, &e.scorch)?,
        smoke: from.maybe(&mut art, &e.smoke)?,
        pieces: e.pieces.iter().map(|p| from.strip(&mut art, p)).collect::<Result<_, _>>()?,
        piece_wide: (e.piece_size.unwrap_or(m.cell) / m.cell).clamp(0.01, 2.),
        glow: from.maybe(&mut art, &e.glow)?,
        burst: from.maybe(&mut art, &e.burst)?,
        streak: from.maybe(&mut art, &e.streak)?,
        trail: from.maybe(&mut art, &e.trail)?,
        beam: from.maybe(&mut art, &e.beam)?,
        arc: from.maybe(&mut art, &e.arc)?,
        flare: from.maybe(&mut art, &e.flare)?,
    };
    let forms = if m.bodies.is_empty() { vec![Form { sounds: HashMap::new(), ..m.own.clone() }] } else { m.bodies };
    let mut clips = Clips::new();
    let mut voices = |body: Option<usize>, sounds: &HashMap<String, Sound>| -> Result<(), String> {
        for cue in Cue::ALL {
            if let Some(s) = sounds.get(cue.name()) {
                let files = s.files.iter().map(|f| from.read(f)).collect::<Result<_, _>>()?;
                clips.insert((body, cue), (files, s.volume.clamp(0., 1.)));
            }
        }
        Ok(())
    };
    voices(None, &m.own.sounds)?;
    let mut bodies = vec![];
    for (i, f) in forms.into_iter().take(MAX_BODIES).enumerate() {
        voices(Some(i), &f.sounds)?;
        let own = &m.own;
        let (Some(frames), Some(looks)) = (f.frames.or(own.frames.clone()), f.looks.or(own.looks.clone())) else {
            return Err(format!("{MANIFEST}: no frames or looks for body {i}")); // i18n-exempt: logged only
        };
        let eye = per_heading(f.eye.or(own.eye.clone()), m.headings);
        let mut muzzle = per_heading(f.muzzle.or(own.muzzle.clone()), m.headings);
        // One that says where its gun is has one.
        let armed = if muzzle.is_empty() { Weapon::None } else { Weapon::Gun };
        if muzzle.is_empty() {
            muzzle.clone_from(&eye);
        }
        bodies.push(Body {
            name: f.name.unwrap_or_else(|| m.name.clone()),
            traits: Traits { weapon: f.weapon.or(own.weapon).unwrap_or(armed), ally: f.ally, tough: f.tough, hard: f.hard, broken: false },
            eye,
            muzzle,
            lamps: per_heading(f.lamps.or(own.lamps.clone()), m.headings),
            key: f.key,
            frames,
            looks,
        });
    }
    let mut pipes = m.pipes;
    if let Some(p) = &mut pipes {
        p.boards.retain(|b| {
            let sound = b.sound();
            if !sound {
                log::warn!("pet: no board can be laid by {:?}", b.name);
            }
            sound
        });
    }
    Ok(Pack {
        dir: dir.to_path_buf(),
        size: m.size.clamp(24., 600.),
        cell: m.cell,
        headings: m.headings,
        phases: m.phases,
        spin: m.spin.clamp(0., 120.),
        bodies,
        strips: Arc::new(strips),
        pipes: pipes.filter(|p| !p.boards.is_empty()).map(Arc::new),
        art,
        clips: Some(clips),
    })
}

/// One for each heading, or none at all.
fn per_heading<T>(v: Option<Vec<T>>, headings: usize) -> Vec<T> {
    v.filter(|v| v.len() == headings).unwrap_or_default()
}

/// A picture as it is wanted: `wide` by `high` device pixels, turned clockwise about its middle,
/// in this colour, at this much of [`FULL`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ask {
    pub art: u16,
    pub wide: u16,
    pub high: u16,
    pub turn: i16,
    pub tint: [u8; 3],
    pub strength: u8,
}

/// One made ready. It has `scale` pixels for each asked for: none is ever made larger than it is
/// stored, as the graphics card scales just as well.
#[derive(Clone)]
pub struct Made {
    pub image: Arc<RenderImage>,
    pub wide: u32,
    pub high: u32,
    pub scale: f32,
}

type Scaled = Option<(Arc<RgbaImage>, f32)>;

/// Pictures: stored, at their drawn size, and ready to paint.
#[derive(Default)]
pub struct Art {
    files: Vec<Vec<u8>>,
    /// Premultiplied, so scaling and turning never mix a transparent pixel's colour in.
    sized: HashMap<(u16, u16, u16), Scaled>,
    ready: HashMap<Ask, (Made, u64)>,
    uses: u64,
}

impl Art {
    pub fn push(&mut self, file: Vec<u8>) -> u16 {
        self.files.push(file);
        (self.files.len() - 1) as u16
    }

    /// Forget what was made for another drawn size.
    pub fn resized(&mut self) {
        self.sized.clear();
        self.ready.clear();
    }

    /// None for a file that isn't a picture, or one asked for at no strength.
    pub fn get(&mut self, ask: Ask) -> Option<Made> {
        let (wide, high) = (ask.wide.max(1), ask.high.max(1));
        let ask = Ask { turn: ask.turn.rem_euclid(360), strength: ask.strength.min(FULL), wide, high, ..ask };
        if ask.strength == 0 {
            return None;
        }
        self.uses += 1;
        if let Some((made, used)) = self.ready.get_mut(&ask) {
            *used = self.uses;
            return Some(made.clone());
        }
        let files = &self.files;
        let (sized, scale) = self
            .sized
            .entry((ask.art, ask.wide, ask.high))
            .or_insert_with(|| {
                let stored = files.get(ask.art as usize)?;
                at_size(stored, ask.wide as u32, ask.high as u32).map(|(img, k)| (Arc::new(img), k))
            })
            .clone()?;
        let img = turned(&sized, ask.turn, ask.tint, ask.strength);
        let (wide, high) = img.dimensions();
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(crate::media::to_bgra(img))]));
        let made = Made { image, wide, high, scale };
        if self.ready.len() >= KEPT
            && let Some(oldest) = self.ready.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| *k)
        {
            self.ready.remove(&oldest);
        }
        // Many sizes are only passed through, as a tracer's.
        if self.sized.len() > KEPT * 2 {
            self.sized.clear();
        }
        self.ready.insert(ask, (made.clone(), self.uses));
        Some(made)
    }
}

/// The picture in a file, unless it is larger than any should be.
pub fn picture(bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

/// The same, premultiplied.
pub fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let mut img = picture(bytes)?;
    for Rgba([r, g, b, a]) in img.pixels_mut() {
        let k = |v: u8| ((v as u32 * *a as u32 + 127) / 255) as u8;
        (*r, *g, *b) = (k(*r), k(*g), k(*b));
    }
    Some(img)
}

/// Decodes `bytes` to `wide` by `high` pixels, or as near as they reach, premultiplied; and how
/// much of what was asked that is.
fn at_size(bytes: &[u8], wide: u32, high: u32) -> Option<(RgbaImage, f32)> {
    let img = decode(bytes)?;
    let scale = (img.width() as f32 / wide as f32).min(img.height() as f32 / high as f32).min(1.);
    let to = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    Some((image::imageops::resize(&img, to(wide), to(high), image::imageops::FilterType::Triangle), scale))
}

/// `src` (premultiplied) turned about its middle, tinted and faded, as the straight alpha GPUI
/// takes. A square one keeps its size, as what it shows is round; any other gets room to turn.
pub fn turned(src: &RgbaImage, turn: i16, tint: [u8; 3], strength: u8) -> RgbaImage {
    let (w, h) = src.dimensions();
    let fade = strength as f32 / FULL as f32;
    let tint = tint.map(f32::from);
    let straight = |p: [f32; 4]| {
        let a = p[3];
        if a < 0.5 {
            return Rgba([0; 4]);
        }
        let k = |i: usize| (p[i] * tint[i] / a).round().clamp(0., 255.) as u8;
        Rgba([k(0), k(1), k(2), (a * fade).round() as u8])
    };
    if turn == 0 {
        return RgbaImage::from_fn(w, h, |x, y| straight(src.get_pixel(x, y).0.map(f32::from)));
    }
    let (wide, high) = if w == h {
        (w, h)
    } else {
        let side = (w as f32).hypot(h as f32).ceil() as u32;
        (side, side)
    };
    let (sin, cos) = (turn as f32).to_radians().sin_cos();
    let (mx, my) = (w as f32 / 2., h as f32 / 2.);
    let at = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { [0.; 4] } else { src.get_pixel(x as u32, y as u32).0.map(f32::from) }
    };
    RgbaImage::from_fn(wide, high, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - wide as f32 / 2., y as f32 + 0.5 - high as f32 / 2.);
        let (sx, sy) = (dx * cos + dy * sin + mx - 0.5, dy * cos - dx * sin + my - 0.5);
        if sx < -1. || sy < -1. || sx > w as f32 || sy > h as f32 {
            return Rgba([0; 4]);
        }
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

    fn ask(art: u16, side: u16, turn: i16) -> Ask {
        Ask { art, wide: side, high: side, turn, tint: PLAIN, strength: FULL }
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
        let pack = load(&dir).unwrap();
        assert_eq!((pack.bodies.len(), pack.bodies[0].name.as_str(), pack.bodies[0].traits.weapon), (1, "Dot", Weapon::None));
        let mut skin = skin(0, &pack.order(0).unwrap()).unwrap();
        assert_eq!((skin.picture(0, 0, 0), skin.picture(1, 5, 7), skin.picture(2, 0, 0)), (0, 0, 0));
        assert!(pack.bodies[0].muzzle.is_empty() && pack.strips.explosion.is_empty() && pack.order(1).is_none());
        assert!(skin.art.get(ask(0, 16, 30)).is_some() && skin.art.get(ask(7, 16, 0)).is_none());
        assert_eq!(list(dir.parent().unwrap()).iter().filter(|(n, _)| dir.ends_with(n)).count(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_body_takes_what_it_leaves_out_from_the_pack() {
        let dir = tempfile_dir("bodies");
        std::fs::write(dir.join("hey.wav"), b"RIFF").unwrap();
        std::fs::write(
            dir.join(MANIFEST),
            r#"{"name":"Two","cell":8,"looks":{"calm":"a"},"headings":1,"phases":1,"eye":[[4,2]],"muzzle":[[4,6]],
                "sounds":{"lock":{"files":["hey.wav"]}},
                "bodies":[{"key":"one","frames":"one/{look}.png"},
                          {"key":"two","name":"Other","frames":"two/{look}.png","muzzle":[],"weapon":"arc","ally":true,
                           "lamps":[[[1,2,0,1,1,1]]],"sounds":{"lock":{"files":[]}}}]}"#,
        )
        .unwrap();
        let pack = load(&dir).unwrap();
        let (one, two) = (&pack.bodies[0], &pack.bodies[1]);
        assert_eq!((one.name.as_str(), one.traits.weapon, one.muzzle[0]), ("Two", Weapon::Gun, [4., 6.]));
        assert_eq!((two.name.as_str(), two.traits.weapon, two.muzzle[0]), ("Other", Weapon::Arc, [4., 2.]));
        assert!(two.traits.ally && two.lamps[0].len() == 1 && one.lamps.is_empty());
        let clips = pack.clips.as_ref().unwrap();
        assert_eq!((clips[&(None, Cue::Lock)].0.len(), clips[&(Some(1), Cue::Lock)].0.len()), (1, 0));
        // Its pictures are missing: only that body can't be shown.
        assert!(skin(0, &pack.order(0).unwrap()).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn turning_moves_pixels_clockwise_and_keeps_edge_colour() {
        // White, with its right edge the only opaque part.
        let (src, _) = at_size(&png(32, |x, _| [255, 255, 255, if x >= 24 { 255 } else { 0 }]), 32, 32).unwrap();
        let out = turned(&src, 90, PLAIN, FULL);
        assert!(out.get_pixel(16, 28).0[3] > 250 && out.get_pixel(28, 16).0[3] < 5);
        assert!(out.pixels().filter(|p| p.0[3] > 0).all(|p| p.0[0] > 250));
        assert_eq!(turned(&src, 0, [255, 51, 0], FULL / 2).get_pixel(30, 5).0, [255, 51, 0, 128]);
    }

    #[test]
    fn a_long_picture_gets_room_to_turn_and_none_grows() {
        let mut art = Art { files: vec![png(64, |_, _| [255; 4])], ..Default::default() };
        let long = art.get(Ask { wide: 10, high: 60, ..ask(0, 0, 90) }).unwrap();
        assert_eq!((long.wide, long.high, long.scale), (61, 61, 1.));
        let big = art.get(ask(0, 128, 0)).unwrap();
        assert_eq!((big.wide, big.high, big.scale), (64, 64, 0.5));
    }

    #[test]
    fn only_the_latest_pictures_are_kept() {
        let mut art = Art { files: vec![png(8, |_, _| [1, 2, 3, 255])], ..Default::default() };
        for turn in 0..300 {
            art.get(ask(0, 8, turn)).unwrap();
        }
        assert_eq!(art.ready.len(), KEPT);
        art.resized();
        assert!(art.ready.is_empty() && art.sized.is_empty());
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vector-pet-{}-{name}", std::process::id())).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
