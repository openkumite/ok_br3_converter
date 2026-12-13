//! The disc: CD sectors from any source (`Sectors`: a raw 2352-byte `.bin`, MODE1 or MODE2, or a 2048-byte `.iso`)
//! and its ISO 9660 file system; `open_checked` makes sure it is a supported Bloody Roar 3 disc.
use anyhow::{Context, Result, bail};

/// The volume id of the game's disc.
pub const VOLUME_ID: &str = "BLOODY_ROAR_3";
/// The US executable (kept for existing callers).
pub const BOOT_EXE: &str = "SLUS_202.12";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Usa,
    Europe,
}

impl Region {
    pub const fn executable(self) -> &'static str {
        match self {
            Self::Usa => BOOT_EXE,
            Self::Europe => "SLES_502.03",
        }
    }

    pub const fn game(self) -> &'static str {
        match self {
            Self::Usa => "Bloody Roar 3 (USA) SLUS-20212",
            Self::Europe => "Bloody Roar 3 (Europe) SLES-50203",
        }
    }

    /// Match the actual BOOT2 target, never a serial elsewhere in SYSTEM.CNF.
    pub fn from_cnf(cnf: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(cnf);
        let mut boots = text.lines().filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            key.trim().eq_ignore_ascii_case("BOOT2").then(|| value.trim())
        });
        let path = boots.next()?.to_ascii_uppercase();
        if boots.next().is_some() {
            return None;
        }
        let name = path.strip_prefix("CDROM0:")?.trim_start_matches(['\\', '/']);
        let name = name.strip_suffix(";1").unwrap_or(name);
        [Self::Usa, Self::Europe].into_iter().find(|region| region.executable() == name)
    }
}

/// A raw sector.
pub const RAW_SECTOR: usize = 2352;

/// `Send` where threads exist, nothing on wasm32 (a reader there may hold JavaScript objects).
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// Where the sectors come from.
pub trait Sectors: MaybeSend {
    /// True when `read_sector` gives whole 2352-byte sectors (BIN, CHD); false for an ISO (2048 user bytes).
    fn raw(&self) -> bool;
    /// Number of sectors of the data track.
    fn sectors(&self) -> u32;
    /// Raw images: the whole 2352-byte sector `lba` into `out[..2352]`. ISO: the 2048 user bytes into `out[..2048]`.
    fn read_sector(&mut self, lba: u32, out: &mut [u8]) -> Result<()>;
    /// "bin", "iso" or "chd".
    fn source(&self) -> &'static str {
        if self.raw() { "bin" } else { "iso" }
    }
}

/// A file of the disc's file system.
#[derive(Debug, Clone)]
pub struct IsoEntry {
    pub path: String,
    pub lba: u32,
    pub size: u32,
}

pub struct Disc {
    src: Box<dyn Sectors>,
    buf: Vec<u8>,
    checked: Option<(Vec<IsoEntry>, Region)>,
}

impl Disc {
    pub fn new(src: Box<dyn Sectors>) -> Disc {
        Disc { src, buf: vec![0; RAW_SECTOR], checked: None }
    }

    /// An image file (`.bin` / `.iso`), its sector size told by the primary volume descriptor at sector 16.
    #[cfg(feature = "cli")]
    pub fn open(path: &std::path::Path) -> Result<Disc> {
        let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
        let len = file.metadata()?.len();
        for raw in [true, false] {
            let ss = if raw { RAW_SECTOR as u64 } else { 2048 };
            if len % ss != 0 {
                continue;
            }
            let mut d = Disc::new(Box::new(FileSectors { file: file.try_clone()?, raw, sectors: (len / ss) as u32 }));
            if d.read_sector(16).is_ok_and(|s| &s[1..6] == b"CD001") {
                return Ok(d);
            }
        }
        bail!("not a recognised CD/DVD image: {}", path.display())
    }

    /// Check the volume, boot configuration and corresponding executable.
    /// Err names what the disc is otherwise (`Error`'s `WrongDisc` in `runtime`).
    pub fn open_checked(src: Box<dyn Sectors>) -> std::result::Result<Disc, WrongDisc> {
        let mut disc = Disc::new(src);
        disc.checked = Some(disc.checked_index()?);
        Ok(disc)
    }

    pub(crate) fn checked_index(&mut self) -> std::result::Result<(Vec<IsoEntry>, Region), WrongDisc> {
        if let Some(index) = self.checked.take() {
            return Ok(index);
        }
        let pvd = self.read_sector(16).map_err(|e| WrongDisc::Unreadable(format!("{e:#}")))?;
        if &pvd[1..6] != b"CD001" {
            return Err(WrongDisc::Unreadable("no ISO 9660 file system".into()));
        }
        let system = String::from_utf8_lossy(&pvd[8..40]).trim().to_string();
        let volume = String::from_utf8_lossy(&pvd[40..72]).trim().to_string();
        if system != "PLAYSTATION" || volume != VOLUME_ID {
            return Err(WrongDisc::Other(format!("system \"{system}\", volume \"{volume}\" (Bloody Roar 3 says PLAYSTATION, {VOLUME_ID})")));
        }
        let iso = self.list().map_err(|e| WrongDisc::Unreadable(format!("{e:#}")))?;
        let cnf = iso.iter().find(|e| e.path.eq_ignore_ascii_case("SYSTEM.CNF") && e.size <= 65536)
            .ok_or_else(|| WrongDisc::Other("missing or invalid SYSTEM.CNF".into()))?;
        let data = self.read(cnf.lba, cnf.size).map_err(|e| WrongDisc::Unreadable(format!("{e:#}")))?;
        let region = Region::from_cnf(&data).ok_or_else(|| WrongDisc::Other(format!(
            "SYSTEM.CNF must boot {} or {}", Region::Usa.executable(), Region::Europe.executable()
        )))?;
        if !iso.iter().any(|e| e.path == region.executable() && e.size > 0) {
            return Err(WrongDisc::Other(format!("missing SYSTEM.CNF target {}", region.executable())));
        }
        Ok((iso, region))
    }

    pub fn raw(&self) -> bool {
        self.src.raw()
    }

    /// The sector source back (to check it with `open_checked`).
    pub fn into_sectors(self) -> Box<dyn Sectors> {
        self.src
    }

    pub fn source(&self) -> &'static str {
        self.src.source()
    }

    /// The 2048 user bytes of sector `lba` (MODE1: after the 16-byte header, MODE2 Form 1: after the subheader too).
    pub fn read_sector(&mut self, lba: u32) -> Result<[u8; 2048]> {
        if lba >= self.src.sectors() {
            bail!("sector {lba} past the end of the image ({} sectors)", self.src.sectors());
        }
        let mut out = [0u8; 2048];
        if self.src.raw() {
            self.src.read_sector(lba, &mut self.buf)?;
            let off = if self.buf[15] == 2 { 24 } else { 16 };
            out.copy_from_slice(&self.buf[off..off + 2048]);
        } else {
            self.src.read_sector(lba, &mut self.buf[..2048])?;
            out.copy_from_slice(&self.buf[..2048]);
        }
        Ok(out)
    }

    /// `size` bytes from the start of sector `lba`.
    pub fn read(&mut self, lba: u32, size: u32) -> Result<Vec<u8>> {
        self.read_at(lba, 0, size as usize)
    }

    /// `len` bytes from byte `offset` of the file starting at sector `lba`.
    pub fn read_at(&mut self, lba: u32, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        let mut sector = lba as u64 + offset / 2048;
        let mut skip = (offset % 2048) as usize;
        while out.len() < len {
            let s = self.read_sector(u32::try_from(sector).context("sector number")?)?;
            let take = (2048 - skip).min(len - out.len());
            out.extend_from_slice(&s[skip..skip + take]);
            skip = 0;
            sector += 1;
        }
        Ok(out)
    }

    /// Every file of the disc's file system.
    pub fn list(&mut self) -> Result<Vec<IsoEntry>> {
        let pvd = self.read_sector(16)?;
        let root = &pvd[156..190];
        let lba = u32::from_le_bytes(root[2..6].try_into()?);
        let size = u32::from_le_bytes(root[10..14].try_into()?);
        let mut out = Vec::new();
        self.walk(lba, size, "", &mut out, 0)?;
        Ok(out)
    }

    fn walk(&mut self, lba: u32, size: u32, prefix: &str, out: &mut Vec<IsoEntry>, depth: u32) -> Result<()> {
        if depth > 16 || size > 1 << 20 {
            return Ok(());
        }
        let data = self.read(lba, size)?;
        let mut i = 0;
        while i < data.len() {
            let l = data[i] as usize;
            if l == 0 {
                i = (i / 2048 + 1) * 2048;
                continue;
            }
            if i + l > data.len() || l < 34 {
                break;
            }
            let r = &data[i..i + l];
            let elba = u32::from_le_bytes(r[2..6].try_into()?);
            let esz = u32::from_le_bytes(r[10..14].try_into()?);
            let flags = r[25];
            let nl = r[32] as usize;
            let Some(name) = r.get(33..33 + nl) else { break };
            if name != [0] && name != [1] {
                let mut n = String::from_utf8_lossy(name).to_string();
                if let Some(p) = n.find(';') {
                    n.truncate(p);
                }
                let path = if prefix.is_empty() { n } else { format!("{prefix}/{n}") };
                if flags & 2 != 0 {
                    self.walk(elba, esz, &path, out, depth + 1)?;
                } else {
                    out.push(IsoEntry { path, lba: elba, size: esz });
                }
            }
            i += l;
        }
        Ok(())
    }
}

/// Why `open_checked` refused a disc.
#[derive(Debug, Clone)]
pub enum WrongDisc {
    /// Not a readable CD image.
    Unreadable(String),
    /// A readable disc, but another one; says what it is.
    Other(String),
}

/// An image file read with seeks.
#[cfg(feature = "cli")]
struct FileSectors {
    file: std::fs::File,
    raw: bool,
    sectors: u32,
}

#[cfg(feature = "cli")]
impl Sectors for FileSectors {
    fn raw(&self) -> bool {
        self.raw
    }
    fn sectors(&self) -> u32 {
        self.sectors
    }
    fn read_sector(&mut self, lba: u32, out: &mut [u8]) -> Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        let ss = if self.raw { RAW_SECTOR } else { 2048 };
        self.file.seek(SeekFrom::Start(lba as u64 * ss as u64))?;
        self.file.read_exact(&mut out[..ss])?;
        Ok(())
    }
}

/// An image held in memory (tests, small images).
pub struct MemorySectors {
    pub data: Vec<u8>,
    pub raw: bool,
}

impl Sectors for MemorySectors {
    fn raw(&self) -> bool {
        self.raw
    }
    fn sectors(&self) -> u32 {
        (self.data.len() / if self.raw { RAW_SECTOR } else { 2048 }) as u32
    }
    fn read_sector(&mut self, lba: u32, out: &mut [u8]) -> Result<()> {
        let ss = if self.raw { RAW_SECTOR } else { 2048 };
        let s = lba as usize * ss;
        out[..ss].copy_from_slice(self.data.get(s..s + ss).context("sector past the end")?);
        Ok(())
    }
}
