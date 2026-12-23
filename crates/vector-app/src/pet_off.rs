//! Pets fly on the desktop only: a phone's screen has no room for one, and a page no folder of packs.

pub const ON_KEY: &str = "pet";

#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub fn init(_: Option<std::path::PathBuf>) {}

pub fn available() -> bool {
    false
}

pub fn set_on(_: bool) {}
