//! IMAGE00.TBL / IMAGE00.DAT archive.
//!
//! TBL layout (little endian):
//!   0x00 u32 version/magic (0x03EE0001)
//!   0x04 u32 entry count
//!   0x08 u32 offset of entry table
//!   0x0C u32 (unknown, usually end of first block)
//!   0x10 entry for the TBL itself? (name_off, size)
//!   entries: { u32 name_off, u32 dat_offset, u32 size } starting at the entry table offset
//!   names: NUL-terminated strings, offsets relative to TBL start.
use anyhow::{bail, Result};

#[derive(Debug, Clone, serde::Serialize)]
pub struct Entry {
    pub name: String,
    pub offset: u32,
    pub size: u32,
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn cstr(b: &[u8], o: usize) -> String {
    let end = b[o..].iter().position(|&c| c == 0).map(|p| o + p).unwrap_or(b.len());
    String::from_utf8_lossy(&b[o..end]).to_string()
}

pub fn parse_tbl(tbl: &[u8]) -> Result<Vec<Entry>> {
    if tbl.len() < 16 {
        bail!("TBL too small");
    }
    let count = u32le(tbl, 4) as usize;
    let start = u32le(tbl, 8) as usize;
    let mut out = Vec::with_capacity(count);
    let mut o = start;
    while o + 12 <= tbl.len() && out.len() < count {
        let name_off = u32le(tbl, o) as usize;
        let offset = u32le(tbl, o + 4);
        let size = u32le(tbl, o + 8);
        if name_off >= tbl.len() {
            break;
        }
        let name = cstr(tbl, name_off).replace('\\', "/");
        out.push(Entry { name, offset, size });
        o += 12;
    }
    Ok(out)
}
