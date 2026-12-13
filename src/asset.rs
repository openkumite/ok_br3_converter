//! Shared types every format converter uses. Do not change without coordinating.
use serde::Serialize;
#[cfg(feature = "cli")]
use std::path::PathBuf;

#[cfg(feature = "cli")]
pub struct Ctx {
    /// output/raw  (contains disc/ and image00/ trees produced by `extract`)
    pub raw: PathBuf,
    /// output root; converted files go under out/<category>/...
    pub out: PathBuf,
}

#[cfg(feature = "cli")]
impl Ctx {
    pub fn image00(&self) -> PathBuf { self.raw.join("image00") }
    pub fn disc(&self) -> PathBuf { self.raw.join("disc") }
}

/// One gallery entry. Paths are relative to `Ctx::out`, using '/' separators.
#[derive(Debug, Clone, Serialize)]
pub struct Asset {
    /// "image" | "model" | "level" | "animation" | "music" | "sfx" | "video" | "other"
    pub kind: String,
    /// Display name
    pub name: String,
    /// Grouping, e.g. "CHR/URA", "STG/003", "Music"
    pub group: String,
    /// Main converted file (png / glb / ogg / wav / mp4 / json)
    pub file: String,
    /// Optional preview image
    pub thumb: Option<String>,
    /// Original source file inside the game (e.g. "image00/CHR/URA/0210.TTM")
    pub source: String,
    /// Free-form details (dimensions, vertex count, duration, clip names ...)
    pub meta: serde_json::Value,
}
