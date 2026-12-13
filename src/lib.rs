//! Bloody Roar 3 (PS2, NTSC-U, SLUS_202.12) converter.
//!
//! The library holds the disc reader (`disc`), the `IMAGE00` archive (`archive`), the format decoders (`formats`) and,
//! with the feature `runtime`, `runtime::Converter`: the game's runtime data for OpenKumiteBeast from a disc image,
//! without a file system or external programs. The `okconv-br3` command line tool (feature `cli`) writes the browsable
//! gallery (ffmpeg for Opus music and H.264 video).

/// The error type of `disc::Sectors` (re-exported: a caller implementing it needs no dependency of its own).
pub use anyhow;

pub mod adpcm;
pub mod archive;
pub mod asset;
pub mod disc;
pub mod files;
pub mod formats;
#[cfg(feature = "cli")]
pub mod gallery;
#[cfg(feature = "cli")]
pub mod gsdump;
#[cfg(feature = "runtime")]
pub mod runtime;
