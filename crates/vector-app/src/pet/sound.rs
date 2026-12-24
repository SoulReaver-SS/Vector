//! A pet's sounds, mixed on a thread of their own that holds the audio output only while
//! something plays.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, StreamTrait};
use web_time::Instant;

use crate::backend::sound::{decode, device_rate, resample};

/// The moments a pack may give sounds to, by their names in `pet.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Hum,
    Lock,
    /// It goes for a spot in the window, not the pointer.
    LockSpot,
    Gun,
    GunEnd,
    Jingle,
    Rocket,
    RocketHit,
    LaserOn,
    Laser,
    LaserOff,
    Zap,
    ZapHit,
    /// The end of an attack that found its mark, and of one that did not.
    GotIt,
    LostIt,
    Hit,
    Explode,
    Destroyed,
    Arrive,
    /// It became another body.
    Change,
    Tame,
    Free,
    Chatter,
    /// Off at speed.
    Go,
    /// Thrown against an edge.
    Bump,
    /// Picked up, or shaken.
    Grab,
    /// Close to breaking down.
    Sputter,
    GameOn,
    Game,
    GameStop,
    GameWon,
    GameLost,
    /// The game of pipes comes up, and its liquid runs.
    PipesOn,
    PipesFlow,
    /// A tile is turned over: any, an alarm, or a short.
    PipesFlip,
    PipesAlarm,
    PipesShort,
    PipesLift,
    PipesSwap,
    /// One that can't be moved was asked to.
    PipesStuck,
    /// The liquid is through a tile.
    PipesFill,
    PipesWon,
    PipesLost,
    /// The liquid reached an alarm or a short.
    PipesHit,
    PipesStop,
}

/// The kinds of sound with a volume of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Voice,
    Weapons,
    Movement,
    Hum,
}

impl Cue {
    pub const ALL: [Cue; 45] = [
        Cue::Hum,
        Cue::Lock,
        Cue::LockSpot,
        Cue::Gun,
        Cue::GunEnd,
        Cue::Jingle,
        Cue::Rocket,
        Cue::RocketHit,
        Cue::LaserOn,
        Cue::Laser,
        Cue::LaserOff,
        Cue::Zap,
        Cue::ZapHit,
        Cue::GotIt,
        Cue::LostIt,
        Cue::Hit,
        Cue::Explode,
        Cue::Destroyed,
        Cue::Arrive,
        Cue::Change,
        Cue::Tame,
        Cue::Free,
        Cue::Chatter,
        Cue::Go,
        Cue::Bump,
        Cue::Grab,
        Cue::Sputter,
        Cue::GameOn,
        Cue::Game,
        Cue::GameStop,
        Cue::GameWon,
        Cue::GameLost,
        Cue::PipesOn,
        Cue::PipesFlow,
        Cue::PipesFlip,
        Cue::PipesAlarm,
        Cue::PipesShort,
        Cue::PipesLift,
        Cue::PipesSwap,
        Cue::PipesStuck,
        Cue::PipesFill,
        Cue::PipesWon,
        Cue::PipesLost,
        Cue::PipesHit,
        Cue::PipesStop,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cue::Hum => "hum",
            Cue::Lock => "lock",
            Cue::LockSpot => "lock-spot",
            Cue::Gun => "gun",
            Cue::GunEnd => "gun-end",
            Cue::Jingle => "jingle",
            Cue::Rocket => "rocket",
            Cue::RocketHit => "rocket-hit",
            Cue::LaserOn => "laser-on",
            Cue::Laser => "laser",
            Cue::LaserOff => "laser-off",
            Cue::Zap => "zap",
            Cue::ZapHit => "zap-hit",
            Cue::GotIt => "got-it",
            Cue::LostIt => "lost-it",
            Cue::Hit => "hit",
            Cue::Explode => "explode",
            Cue::Destroyed => "destroyed",
            Cue::Arrive => "arrive",
            Cue::Change => "change",
            Cue::Tame => "tame",
            Cue::Free => "free",
            Cue::Chatter => "chatter",
            Cue::Go => "go",
            Cue::Bump => "bump",
            Cue::Grab => "grab",
            Cue::Sputter => "sputter",
            Cue::GameOn => "game-on",
            Cue::Game => "game",
            Cue::GameStop => "game-stop",
            Cue::GameWon => "game-won",
            Cue::GameLost => "game-lost",
            Cue::PipesOn => "pipes-on",
            Cue::PipesFlow => "pipes-flow",
            Cue::PipesFlip => "pipes-flip",
            Cue::PipesAlarm => "pipes-alarm",
            Cue::PipesShort => "pipes-short",
            Cue::PipesLift => "pipes-lift",
            Cue::PipesSwap => "pipes-swap",
            Cue::PipesStuck => "pipes-stuck",
            Cue::PipesFill => "pipes-fill",
            Cue::PipesWon => "pipes-won",
            Cue::PipesLost => "pipes-lost",
            Cue::PipesHit => "pipes-hit",
            Cue::PipesStop => "pipes-stop",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Cue::Hum => Group::Hum,
            Cue::Go | Cue::Bump | Cue::Sputter => Group::Movement,
            Cue::Gun | Cue::GunEnd | Cue::Jingle | Cue::Rocket | Cue::RocketHit | Cue::LaserOn | Cue::Laser => Group::Weapons,
            Cue::LaserOff | Cue::Zap | Cue::ZapHit | Cue::Hit | Cue::Explode => Group::Weapons,
            _ => Group::Voice,
        }
    }
}

/// Each cue's files as stored, with how loud it plays: the pack's own, and what one of its bodies
/// has in their place.
pub type Clips = HashMap<(Option<usize>, Cue), (Vec<Vec<u8>>, f32)>;

/// A cue as one body has it.
type Key = (Option<usize>, Cue);

enum Cmd {
    Play(Key, usize, f32),
    /// Start this over and over, or bring one already going to this level.
    Loop(Key, f32),
    Stop(Cue),
    Hush,
}

struct Voice {
    cue: Cue,
    samples: Arc<Vec<f32>>,
    at: usize,
    gain: f32,
    goal: f32,
    looped: bool,
    ending: bool,
}

type Voices = Arc<Mutex<Vec<Voice>>>;

pub struct Sounds {
    tx: Sender<Cmd>,
    counts: HashMap<Key, usize>,
    /// Whose sounds to play, where it has its own.
    pub body: usize,
}

impl Sounds {
    pub fn new(clips: Clips) -> Self {
        let (tx, rx) = channel();
        let counts = clips.iter().map(|(c, (files, _))| (*c, files.len())).collect();
        // spawn-detached: plays the pack's own files on the audio device; owns no account state.
        crate::thread::spawn(move || run(rx, clips));
        Self { tx, counts, body: 0 }
    }

    fn key(&self, cue: Cue) -> Key {
        let own = (Some(self.body), cue);
        if self.counts.contains_key(&own) { own } else { (None, cue) }
    }

    /// How many takes a cue has, to pick one from.
    pub fn takes(&self, cue: Cue) -> usize {
        self.counts.get(&self.key(cue)).copied().unwrap_or(0)
    }

    /// `level` scales the cue's own volume, here and in a loop.
    pub fn play(&self, cue: Cue, take: usize, level: f32) {
        self.tx.send(Cmd::Play(self.key(cue), take, level)).ok();
    }

    pub fn play_loop(&self, cue: Cue, level: f32) {
        self.tx.send(Cmd::Loop(self.key(cue), level)).ok();
    }

    pub fn stop(&self, cue: Cue) {
        self.tx.send(Cmd::Stop(cue)).ok();
    }

    pub fn hush(&self) {
        self.tx.send(Cmd::Hush).ok();
    }
}

/// The wait before trying again for a device that would not open.
const RETRY: Duration = Duration::from_secs(10);

struct Output {
    _stream: cpal::Stream,
    rate: u32,
    lost: Arc<AtomicBool>,
}

fn run(rx: Receiver<Cmd>, clips: Clips) {
    let voices = Voices::default();
    let mut out: Option<Output> = None;
    let mut refused: Option<Instant> = None;
    let mut ready: HashMap<(Key, usize, u32), Arc<Vec<f32>>> = HashMap::new();
    loop {
        let cmd = match crate::thread::recv_timeout(&rx, Duration::from_secs(2)) {
            Ok(cmd) => cmd,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if lock(&voices).is_empty() {
                    out = None;
                }
                continue;
            }
        };
        if out.as_ref().is_some_and(|o| o.lost.load(Relaxed)) {
            out = None;
            lock(&voices).clear();
        }
        let (key, take, level, looped) = match cmd {
            Cmd::Play(key, take, level) => (key, take, level, false),
            Cmd::Loop(key, level) => {
                let volume = clips.get(&key).map_or(0., |c| c.1);
                if let Some(v) = lock(&voices).iter_mut().find(|v| v.cue == key.1 && v.looped && !v.ending) {
                    v.goal = volume * level;
                    continue;
                }
                (key, 0, level, true)
            }
            Cmd::Stop(cue) => {
                lock(&voices).iter_mut().filter(|v| v.cue == cue).for_each(Voice::end);
                continue;
            }
            Cmd::Hush => {
                lock(&voices).iter_mut().for_each(Voice::end);
                continue;
            }
        };
        let Some((files, volume)) = clips.get(&key) else { continue };
        let Some(bytes) = files.get(take) else { continue };
        if out.is_none() && refused.is_none_or(|at| at.elapsed() > RETRY) {
            match open(&voices) {
                Ok(o) => (out, refused) = (Some(o), None),
                Err(e) => {
                    log::warn!("pet sound: {e}");
                    refused = Some(Instant::now());
                }
            }
        }
        let Some(rate) = out.as_ref().map(|o| o.rate) else { continue };
        let samples = match ready.get(&(key, take, rate)) {
            Some(s) => s.clone(),
            None => match decode(bytes.clone(), None) {
                Ok((s, from)) if !s.is_empty() => {
                    let s = Arc::new(resample(s, from, rate));
                    ready.insert((key, take, rate), s.clone());
                    s
                }
                Ok(_) => continue,
                Err(e) => {
                    log::warn!("pet sound {}: {e}", key.1.name());
                    continue;
                }
            },
        };
        let goal = volume * level;
        // A loop swells in, so it never starts with a click.
        let gain = if looped { 0. } else { goal };
        lock(&voices).push(Voice { cue: key.1, samples, at: 0, gain, goal, looped, ending: false });
    }
}

fn lock(voices: &Voices) -> std::sync::MutexGuard<'_, Vec<Voice>> {
    voices.lock().unwrap_or_else(|e| e.into_inner())
}

impl Voice {
    fn end(&mut self) {
        self.goal = 0.;
        self.ending = true;
    }

    fn done(&self) -> bool {
        (self.ending && self.gain < 0.001) || (!self.looped && self.at >= self.samples.len())
    }
}

/// Adds every voice into `out`, interleaved over `channels`, and lets go of the finished ones.
fn mix(voices: &mut Vec<Voice>, out: &mut [f32], channels: usize) {
    out.fill(0.);
    for v in voices.iter_mut() {
        for frame in out.chunks_mut(channels.max(1)) {
            if v.at >= v.samples.len() {
                if !v.looped {
                    break;
                }
                v.at = 0;
            }
            // About 40 ms to a new level at 48 kHz.
            v.gain += (v.goal - v.gain) * 0.0005;
            let s = v.samples.get(v.at).copied().unwrap_or(0.) * v.gain;
            v.at += 1;
            for o in frame {
                *o += s;
            }
        }
    }
    voices.retain(|v| !v.done());
}

fn open(voices: &Voices) -> Result<Output, String> {
    let (device, config) = device_rate()?;
    let rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let stream_config: cpal::StreamConfig = config.config();
    let lost = Arc::new(AtomicBool::new(false));
    macro_rules! build {
        ($t:ty, $conv:expr) => {{
            let (voices, gone) = (voices.clone(), lost.clone());
            let mut sum: Vec<f32> = vec![];
            device.build_output_stream(
                &stream_config,
                move |out: &mut [$t], _| {
                    sum.resize(out.len(), 0.);
                    mix(&mut lock(&voices), &mut sum, channels);
                    for (o, s) in out.iter_mut().zip(&sum) {
                        *o = $conv(s.clamp(-1., 1.));
                    }
                },
                move |e| {
                    gone.store(true, Relaxed);
                    log::warn!("pet sound: {e}");
                },
                None,
            )
        }};
    }
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build!(f32, |s: f32| s),
        cpal::SampleFormat::I16 => build!(i16, |s: f32| (s * i16::MAX as f32) as i16),
        cpal::SampleFormat::U16 => build!(u16, |s: f32| ((s + 1.) * 0.5 * u16::MAX as f32) as u16),
        f => return Err(format!("sample format {f:?}")), // i18n-exempt: logged only
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output { _stream: stream, rate, lost })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(len: usize, looped: bool) -> Voice {
        Voice { cue: Cue::Hum, samples: Arc::new(vec![0.5; len]), at: 0, gain: 1., goal: 1., looped, ending: false }
    }

    #[test]
    fn voices_add_up_and_finished_ones_leave() {
        let mut voices = vec![voice(4, false), voice(4, true)];
        let mut out = vec![9.; 16];
        mix(&mut voices, &mut out, 2);
        assert_eq!(out[..8], [1.; 8]);
        assert_eq!(out[8..], [0.5; 8]);
        assert_eq!(voices.len(), 1);
        assert!(voices[0].looped);
    }

    #[test]
    fn a_body_plays_its_own_sounds_first() {
        let clips = Clips::from([((None, Cue::Lock), (vec![vec![]; 3], 1.)), ((Some(2), Cue::Lock), (vec![vec![]], 1.))]);
        let mut s = Sounds::new(clips);
        assert_eq!((s.takes(Cue::Lock), s.takes(Cue::Hum)), (3, 0));
        s.body = 2;
        assert_eq!(s.takes(Cue::Lock), 1);
    }

    #[test]
    fn a_stopped_loop_fades_out_and_goes() {
        let mut voices = vec![voice(100, true)];
        voices[0].end();
        let mut out = vec![0.; 48_000];
        mix(&mut voices, &mut out, 1);
        assert!(voices.is_empty());
        assert!(out[0] > 0.4 && out[47_999].abs() < 0.001);
    }
}
