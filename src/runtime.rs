//! The runtime data of Bloody Roar 3 for OpenKumiteBeast (feature `runtime`): a list of steps run one at a time
//! (`Converter::step`, for a caller that draws progress between them, e.g. a browser worker) or all at once
//! (`Converter::run`). Input is any `disc::Sectors` (the caller opens the image), output any `Sink`; no file system,
//! no external programs.
//!
//! Layout (paths under the output folder), all listed in `manifest.json` `files` with size and CRC-32:
//!
//! | path | from |
//! |---|---|
//! | `models/CHR/<XX>/<nnnn>.glb` | every model of a fighter folder; the main ones (`0c00` human, `0c10` beast, costume c) skinned, with the fighter's own and the common motions as clips |
//! | `models/STG/<nnn>/<nnnn>.glb`, `models/STG/<nnn>/stage.glb` | every stage part, and the stage's combined scene with its animated props |
//! | `audio/music/<Mnn>.adp` | each `STR/Mnn.PCM` (48 kHz stereo), SPU ADPCM, `.adp` v1 (`adpcm`) |
//! | `movies/<NAME>.PSS` | each `STR/*.PSS` (the movies: MPEG-2 video and PCM sound), verbatim (the engine decodes them) |
//! | `audio/se/<CHR\|CMN\|STG>/<BANK>.CFG`, `.WFP` | the sound banks (HD header in the CFG, SPU ADPCM body), verbatim |
//! | `game/<boot executable>`, `game/image00/<path>` | the data of the executable at its place, its code zeroed (`without_code`), and every file of the `IMAGE00` archive, verbatim (the game logic's inputs) |
//! | `data/names.json` | the fighters' and stages' names from the executable |
//!
//! `manifest.json`: `game`, `format`, `source` ("bin", "iso", "chd"), `fighters` (`code`, `name`, `full`, `models`:
//! the main models' stems), `stages` (`id`, `name`), `music` (track names), `files` (path → `{size, crc32}`).
//! Not converted: the textures as loose pictures (they are inside the models).

use crate::adpcm;
use crate::archive;
use crate::disc::{Disc, IsoEntry, Region, WrongDisc};
use crate::files::{self, Files, MemOut};
use crate::formats::misc::names;
use crate::formats::model::{self, mot};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;

/// The data format written (`manifest.json` `format`), for a reader to check.
/// 1: models, music, sound banks, scripts and motion banks; 2: every archive file verbatim (`game/image00/**`).
pub const FORMAT_VERSION: u32 = 2;
/// US manifest identity, retained for existing callers.
pub const GAME: &str = Region::Usa.game();
/// The music's sample rate and its channel interleave on the disc.
pub const MUSIC_RATE: u32 = 48_000;
pub const MUSIC_INTERLEAVE: usize = 0x200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The disc image could not be read.
    Io(String),
    /// Data that is not what the converter expects.
    Format(String),
    /// A readable disc, but not Bloody Roar 3 (USA or Europe); `found` says what it is.
    WrongDisc { found: String },
    /// The output sink refused a file.
    Sink(String),
    /// The caller's progress callback asked to stop.
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "read error: {e}"),
            Error::Format(e) => write!(f, "{e}"),
            Error::WrongDisc { found } => write!(f, "this is not Bloody Roar 3 (USA SLUS-20212 or Europe SLES-50203): {found}"),
            Error::Sink(e) => write!(f, "could not write: {e}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

fn format(e: anyhow::Error) -> Error {
    Error::Format(format!("{e:#}"))
}

/// Where the converted files go. `put` replaces an existing file of the same path.
pub trait Sink {
    fn put(&mut self, path: &str, data: &[u8]) -> std::result::Result<(), String>;
}

/// A sink that keeps everything in memory (tests).
#[derive(Default)]
pub struct MemorySink {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Sink for MemorySink {
    fn put(&mut self, path: &str, data: &[u8]) -> std::result::Result<(), String> {
        self.files.insert(path.to_string(), data.to_vec());
        Ok(())
    }
}

/// Progress: the step being done and how many are done of how many.
#[derive(Clone, Debug)]
pub struct Progress {
    pub step: String,
    pub done: usize,
    pub total: usize,
}

/// What a finished conversion wrote.
#[derive(Clone, Debug)]
pub struct Summary {
    /// path → (size, CRC-32), manifest.json not included
    pub files: BTreeMap<String, (u64, u32)>,
    /// "bin", "chd" or "iso"
    pub source: &'static str,
}

/// CRC-32 (IEEE, the zlib one) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    let mut c = !0u32;
    for &b in data {
        c = TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// The disc on `src`, checked to be Bloody Roar 3 (USA or Europe).
pub fn open(src: Box<dyn crate::disc::Sectors>) -> Result<Disc> {
    Disc::open_checked(src).map_err(disc_error)
}

fn disc_error(e: WrongDisc) -> Error {
    match e {
        WrongDisc::Unreadable(e) => Error::Format(e),
        WrongDisc::Other(found) => Error::WrongDisc { found },
    }
}

enum Task {
    /// the archive and the executable into memory
    Load,
    /// the verbatim files (executable, scripts, motions, sound banks) and the names
    Game,
    Fighter(String),
    Stage(String),
    Music(IsoEntry),
    /// a movie (`STR/*.PSS`) copied
    Movie(IsoEntry),
    Finish,
}

impl Task {
    fn label(&self) -> String {
        match self {
            Task::Load => "reading the disc".into(),
            Task::Game => "game files".into(),
            Task::Fighter(c) => format!("fighter {c}"),
            Task::Stage(s) => format!("stage {s}"),
            Task::Music(e) => format!("music {}", files::stem(&e.path)),
            Task::Movie(e) => format!("movie {}", files::stem(&e.path)),
            Task::Finish => "manifest".into(),
        }
    }
}

pub struct Converter {
    disc: Disc,
    region: Region,
    iso: Vec<IsoEntry>,
    archive: Vec<archive::Entry>,
    dat: IsoEntry,
    files: Files,
    cmn: Vec<mot::Motion>,
    tasks: Vec<Task>,
    next: usize,
    written: BTreeMap<String, (u64, u32)>,
    names: Value,
    fighters: Vec<Value>,
    stages: Vec<Value>,
    music: Vec<String>,
}

impl Converter {
    /// Reads the disc's file system and the archive's table: the steps are known from here.
    pub fn new(mut disc: Disc) -> Result<Converter> {
        let (iso, region) = disc.checked_index().map_err(disc_error)?;
        let find = |name: &str| iso.iter().find(|e| e.path.eq_ignore_ascii_case(name)).cloned();
        let tbl = find("IMAGE00.TBL").ok_or_else(|| Error::Format("IMAGE00.TBL missing".into()))?;
        let dat = find("IMAGE00.DAT").ok_or_else(|| Error::Format("IMAGE00.DAT missing".into()))?;
        let tbl = disc.read(tbl.lba, tbl.size).map_err(|e| Error::Io(format!("{e:#}")))?;
        let archive = archive::parse_tbl(&tbl).map_err(format)?;
        let dirs = |top: &str| {
            let mut v: Vec<String> = archive.iter().filter_map(|e| e.name.strip_prefix(top)?.split_once('/').map(|(d, _)| d.to_string())).collect();
            v.sort();
            v.dedup();
            v
        };
        let mut tasks = vec![Task::Load, Task::Game];
        tasks.extend(dirs("CHR/").into_iter().map(Task::Fighter));
        tasks.extend(dirs("STG/").into_iter().map(Task::Stage));
        let mut music: Vec<IsoEntry> = iso.iter().filter(|e| e.path.starts_with("STR/") && files::extension(&e.path).eq_ignore_ascii_case("PCM")).cloned().collect();
        music.sort_by(|a, b| a.path.cmp(&b.path));
        tasks.extend(music.into_iter().map(Task::Music));
        let mut movies: Vec<IsoEntry> = iso.iter().filter(|e| e.path.starts_with("STR/") && files::extension(&e.path).eq_ignore_ascii_case("PSS")).cloned().collect();
        movies.sort_by(|a, b| a.path.cmp(&b.path));
        tasks.extend(movies.into_iter().map(Task::Movie));
        tasks.push(Task::Finish);
        Ok(Converter {
            disc,
            region,
            iso,
            archive,
            dat,
            files: Files::new(),
            cmn: Vec::new(),
            tasks,
            next: 0,
            written: BTreeMap::new(),
            names: Value::Null,
            fighters: Vec::new(),
            stages: Vec::new(),
            music: Vec::new(),
        })
    }

    pub fn total(&self) -> usize {
        self.tasks.len()
    }

    pub fn progress(&self) -> Progress {
        let step = self.tasks.get(self.next).map(Task::label).unwrap_or_else(|| "done".into());
        Progress { step, done: self.next, total: self.tasks.len() }
    }

    fn put(&mut self, sink: &mut dyn Sink, path: &str, data: &[u8]) -> Result<()> {
        sink.put(path, data).map_err(Error::Sink)?;
        if path != "manifest.json" {
            self.written.insert(path.to_string(), (data.len() as u64, crc32(data)));
        }
        Ok(())
    }

    fn flush(&mut self, sink: &mut dyn Sink, out: MemOut) -> Result<()> {
        for (path, data) in out.take() {
            self.put(sink, &path, &data)?;
        }
        Ok(())
    }

    /// Does the next step; false when every step is done.
    pub fn step(&mut self, sink: &mut dyn Sink) -> Result<bool> {
        let Some(task) = self.tasks.get(self.next) else { return Ok(false) };
        match task {
            Task::Load => self.load()?,
            Task::Game => self.game(sink)?,
            Task::Fighter(c) => {
                let c = c.clone();
                let out = MemOut::default();
                let assets = model::convert_chr_dir(&self.files, &out, &c, &self.cmn);
                if c != "CMN" {
                    let main: Vec<String> = assets
                        .iter()
                        .filter_map(|a| {
                            let stem = files::stem(&a.file);
                            let b = stem.as_bytes();
                            (stem.len() == 4 && b[0] == b'0' && matches!(b[2], b'0' | b'1') && b[3] == b'0').then(|| stem.to_string())
                        })
                        .collect();
                    let key = format!("CHR/{c}");
                    self.fighters.push(json!({
                        "code": c,
                        "name": self.names["characters"][&key],
                        "full": self.names["characters_full"][&key],
                        "models": main,
                    }));
                }
                self.flush(sink, out)?;
            }
            Task::Stage(s) => {
                let s = s.clone();
                let out = MemOut::default();
                let assets = model::convert_stg_dir(&self.files, &out, &s);
                if assets.iter().any(|a| a.file.ends_with("/stage.glb")) {
                    self.stages.push(json!({"id": s, "name": self.names["stages"][format!("STG/{s}")]}));
                }
                self.flush(sink, out)?;
            }
            Task::Music(e) => {
                let e = e.clone();
                let pcm = self.disc.read(e.lba, e.size).map_err(|e| Error::Io(format!("{e:#}")))?;
                let ch = adpcm::deinterleave(&pcm, 2, MUSIC_INTERLEAVE);
                drop(pcm);
                let name = files::stem(&e.path).to_string();
                let adp = adpcm::adp_file(&ch, MUSIC_RATE, None);
                self.put(sink, &format!("audio/music/{name}.adp"), &adp)?;
                self.music.push(name);
            }
            Task::Movie(e) => {
                let e = e.clone();
                let data = self.disc.read(e.lba, e.size).map_err(|e| Error::Io(format!("{e:#}")))?;
                let name = files::stem(&e.path).to_string();
                self.put(sink, &format!("movies/{name}.PSS"), &data)?;
            }
            Task::Finish => {
                self.files = Files::new();
                let m = json!({
                    "game": self.region.game(),
                    "format": FORMAT_VERSION,
                    "source": self.disc.source(),
                    "fighters": self.fighters,
                    "stages": self.stages,
                    "music": self.music,
                    "files": self.written.iter().map(|(p, (s, c))| (p.clone(), json!({"size": s, "crc32": c}))).collect::<serde_json::Map<_, _>>(),
                });
                let text = serde_json::to_string_pretty(&m).map_err(|e| Error::Format(e.to_string()))?;
                self.put(sink, "manifest.json", text.as_bytes())?;
            }
        }
        self.next += 1;
        Ok(self.next < self.tasks.len())
    }

    /// Every step; `progress` is called before each and stops the run (`Error::Cancelled`) by returning false.
    pub fn run(mut self, sink: &mut dyn Sink, progress: &mut dyn FnMut(&Progress) -> bool) -> Result<Summary> {
        loop {
            if !progress(&self.progress()) {
                return Err(Error::Cancelled);
            }
            if !self.step(sink)? {
                break;
            }
        }
        progress(&self.progress());
        Ok(self.summary())
    }

    pub fn summary(&self) -> Summary {
        Summary { files: self.written.clone(), source: self.disc.source() }
    }

    fn load(&mut self) -> Result<()> {
        let io = |e: anyhow::Error| Error::Io(format!("{e:#}"));
        for name in [self.region.executable(), "SYSTEM.CNF"] {
            if let Some(e) = self.iso.iter().find(|e| e.path == name).cloned() {
                let d = self.disc.read(e.lba, e.size).map_err(io)?;
                self.files.insert(format!("disc/{name}"), d);
            }
        }
        let (lba, size) = (self.dat.lba, self.dat.size as u64);
        for e in &self.archive {
            if e.size == 0 {
                continue;
            }
            if e.offset as u64 + e.size as u64 > size {
                return Err(Error::Format(format!("IMAGE00.DAT: {} past the end of the archive", e.name)));
            }
            let d = self.disc.read_at(lba, e.offset as u64, e.size as usize).map_err(io)?;
            self.files.insert(format!("image00/{}", e.name), d);
        }
        self.cmn = model::common_motions(&self.files);
        Ok(())
    }

    fn game(&mut self, sink: &mut dyn Sink) -> Result<()> {
        let mut copies: Vec<(String, String)> = Vec::new();
        for p in self.files.paths() {
            let ext = files::extension(p).to_ascii_uppercase();
            if let Some(r) = p.strip_prefix("image00/SE/") {
                if ext == "CFG" || ext == "WFP" {
                    copies.push((p.to_string(), format!("audio/se/{r}")));
                }
            }
            // every archive file, verbatim: the game's own loads (format 2: the front end runs the game's scripts)
            if p.starts_with("image00/") {
                copies.push((p.to_string(), format!("game/{p}")));
            }
        }
        let exe = self.region.executable();
        let data = without_code(self.files.read(&format!("disc/{exe}")).map_err(format)?)?;
        self.put(sink, &format!("game/{exe}"), &data)?;
        for (from, to) in copies {
            let data = self.files.read(&from).map_err(format)?.to_vec();
            self.put(sink, &to, &data)?;
        }
        self.names = names::extract_for(self.files.read(&format!("disc/{exe}")).map_err(format)?, self.region);
        let text = serde_json::to_string_pretty(&self.names).map_err(|e| Error::Format(e.to_string()))?;
        self.put(sink, "data/names.json", text.as_bytes())
    }
}

/// An ELF file with every section that is run zeroed: the game's tables stay where they are, its program goes.
fn without_code(exe: &[u8]) -> Result<Vec<u8>> {
    let bad = || Error::Format("the executable has no sections".into());
    let word = |at: usize| exe.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);
    let (table, count) = (word(32)?, word(48)? & 0xffff);
    if !exe.starts_with(b"\x7fELF") || table == 0 || count == 0 {
        return Err(bad());
    }
    let mut out = exe.to_vec();
    for section in (0..count).map(|n| table + n * 40) {
        // (type 8 has no bytes in the file, flag 4 is code)
        if word(section + 4)? != 8 && word(section + 8)? & 4 != 0 {
            let at = word(section + 16)?;
            out.get_mut(at..at + word(section + 20)?).ok_or_else(bad)?.fill(0);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disc::MemorySectors;

    /// A 2048-byte-sector ISO whose primary volume descriptor names `volume`, its root directory empty.
    fn tiny_iso(system: &str, volume: &str) -> Vec<u8> {
        let mut iso = vec![0u8; 2048 * 19];
        let pvd = &mut iso[16 * 2048..17 * 2048];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 1;
        pvd[8..40].copy_from_slice(format!("{system:<32}").as_bytes());
        pvd[40..72].copy_from_slice(format!("{volume:<32}").as_bytes());
        let root = &mut pvd[156..190];
        root[0] = 34;
        root[2..6].copy_from_slice(&17u32.to_le_bytes());
        root[10..14].copy_from_slice(&2048u32.to_le_bytes());
        root[25] = 2;
        root[32] = 1;
        iso
    }

    /// An ELF file of two sections, "code" and "data".
    fn program() -> Vec<u8> {
        let mut exe = vec![0; 60];
        exe[..4].copy_from_slice(b"\x7fELF");
        exe[32] = 60;
        exe[48] = 2;
        for (flags, at) in [(6, 140), (3, 144)] {
            exe.extend([0, 1, flags, 0, at, 4, 0, 0, 0, 0].iter().flat_map(|w: &u32| w.to_le_bytes()));
        }
        exe.extend(b"codedata");
        exe
    }

    #[test]
    fn a_program_loses_its_code() {
        let (from, to) = (program(), without_code(&program()).unwrap());
        assert_eq!(to[..140], from[..140]);
        assert_eq!(&to[140..], b"\0\0\0\0data");
        assert!(without_code(b"fixture").is_err() && without_code(&from[..100]).is_err());
    }

    // A minimal file system with an empty archive. No original disc data is needed.
    fn fixture(cnf: &str, exe: &str) -> Box<MemorySectors> {
        let mut iso = tiny_iso("PLAYSTATION", crate::disc::VOLUME_ID);
        iso.resize(22 * 2048, 0);
        let mut offset = 17 * 2048;
        for (i, (name, data)) in [
            ("SYSTEM.CNF", cnf.as_bytes()),
            (exe, &program()),
            ("IMAGE00.TBL", &[0; 16]),
            ("IMAGE00.DAT", &[0]),
        ].iter().enumerate() {
            let lba = 18 + i;
            let name = format!("{name};1");
            let len = (33 + name.len()).next_multiple_of(2);
            let record = &mut iso[offset..offset + len];
            record[0] = len as u8;
            record[2..6].copy_from_slice(&(lba as u32).to_le_bytes());
            record[10..14].copy_from_slice(&(data.len() as u32).to_le_bytes());
            record[32] = name.len() as u8;
            record[33..33 + name.len()].copy_from_slice(name.as_bytes());
            iso[lba * 2048..lba * 2048 + data.len()].copy_from_slice(data);
            offset += len;
        }
        Box::new(MemorySectors { data: iso, raw: false })
    }

    #[test]
    fn exports_keep_the_boot_region() {
        for (cnf, exe, game) in [
            ("BOOT2 = cdrom0:\\SLUS_202.12;1\r\n", "SLUS_202.12", "Bloody Roar 3 (USA) SLUS-20212"),
            ("BOOT2 = cdrom0:\\SLES_502.03;1\r\nVMODE = PAL\r\n", "SLES_502.03", "Bloody Roar 3 (Europe) SLES-50203"),
        ] {
            let mut sink = MemorySink::default();
            let disc = open(fixture(cnf, exe)).unwrap();
            Converter::new(disc).unwrap().run(&mut sink, &mut |_| true).unwrap();
            let manifest: Value = serde_json::from_slice(&sink.files["manifest.json"]).unwrap();
            let names: Value = serde_json::from_slice(&sink.files["data/names.json"]).unwrap();
            assert_eq!(manifest["game"], game);
            assert_eq!(manifest["format"], 2);
            assert_eq!(names["source"], exe);
            assert_eq!(sink.files[&format!("game/{exe}")], without_code(&program()).unwrap());
            assert_eq!(sink.files.keys().filter(|p| p.starts_with("game/")).count(), 1);
        }
    }

    #[test]
    fn reject_mismatched_or_ambiguous_boot_targets() {
        for cnf in [
            "BOOT2 = cdrom0:\\SLUS_202.12;1",
            "BOOT2 = cdrom0:\\SLES_502.031;1",
            "BOOT2 = cdrom0:\\OTHER;1\nNOTE = SLES_502.03",
            "BOOT2 = cdrom0:\\SLES_502.03;1\nBOOT2 = cdrom0:\\OTHER;1",
        ] {
            assert!(matches!(open(fixture(cnf, "SLES_502.03")), Err(Error::WrongDisc { .. })));
        }
    }

    #[test]
    fn other_discs_are_refused_by_name() {
        let e = open(Box::new(MemorySectors { data: tiny_iso("PLAYSTATION", "SCUS_941.99"), raw: false })).err().unwrap();
        assert!(matches!(&e, Error::WrongDisc { found } if found.contains("SCUS_941.99")), "{e}");
        // the right volume, but no SYSTEM.CNF booting the executable
        let e = open(Box::new(MemorySectors { data: tiny_iso("PLAYSTATION", crate::disc::VOLUME_ID), raw: false })).err().unwrap();
        assert!(matches!(&e, Error::WrongDisc { found } if found.contains("SYSTEM.CNF")), "{e}");
        assert!(matches!(open(Box::new(MemorySectors { data: vec![0; 2048 * 20], raw: false })), Err(Error::Format(_))));
    }

    #[test]
    fn crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
