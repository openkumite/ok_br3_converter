//! `.MOT` motion bank parser (Bloody Roar 3, PS2).
//!
//! ```text
//! file header
//!   0x00 u32 0, u16 0, u16 motion_count
//!   0x08 u32 table_off (0x10), u32 file_size
//!   table_off: u32 motion_offset[motion_count]   (absolute, 0 = empty slot)
//! motion (offsets below are relative to the motion start)
//!   u16 0, u16 track_count, u32 track_table_off (0x10), f32 event_time, f32 duration (seconds)
//! track (0x20 bytes)
//!   u8 kind, u8 0, u8 0, u8 2 (0 for kind 0x40), i16 slot, u16 key_count, f32 duration, u32 0,
//!   u32 times_off (f32[key_count], seconds), u32 values_off (f32[4][key_count]), u32 0, u32 0
//!   kind 0x40: master key times only (slot -1)
//!   kind 0x21: translation offset (x, y, z, 0) added in the bone's bind frame
//!   kind 0x22: scale (x, y, z, 0)
//!   kind 0x28: rotation as (dir.x, dir.y, dir.z, twist_degrees): the bone's local +Y axis is
//!              swung onto `dir` after a twist about +Y; applied before the bind rotation.
//! slot = motion skeleton slot, mapped to TTM bones through the TTM slot map.
//! ```
use anyhow::{Result, bail};

pub struct Track {
    pub kind: u8,
    pub slot: i16,
    pub times: Vec<f32>,
    pub vals: Vec<[f32; 4]>,
}

pub struct Motion {
    pub index: usize,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

fn u16_(d: &[u8], o: usize) -> Result<u16> {
    match d.get(o..o + 2) {
        Some(b) => Ok(u16::from_le_bytes([b[0], b[1]])),
        None => bail!("truncated MOT at {o:#x}"),
    }
}
fn u32_(d: &[u8], o: usize) -> Result<u32> {
    match d.get(o..o + 4) {
        Some(b) => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        None => bail!("truncated MOT at {o:#x}"),
    }
}
fn f32_(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_(d, o)?))
}

pub fn parse(d: &[u8]) -> Result<Vec<Motion>> {
    let count = u16_(d, 6)? as usize;
    let tab = u32_(d, 8)? as usize;
    let mut out = Vec::new();
    for i in 0..count {
        let o = u32_(d, tab + 4 * i)? as usize;
        if o == 0 || o >= d.len() {
            continue;
        }
        match parse_motion(d, o, i) {
            Ok(m) => out.push(m),
            Err(e) => eprintln!("[model] motion {i}: {e:#}"),
        }
    }
    Ok(out)
}

fn parse_motion(d: &[u8], o: usize, index: usize) -> Result<Motion> {
    let nt = u16_(d, o + 2)? as usize;
    let to = u32_(d, o + 4)? as usize;
    let duration = f32_(d, o + 12)?;
    let mut tracks = Vec::with_capacity(nt);
    for k in 0..nt {
        let q = o + to + 32 * k;
        let kind = d[q.min(d.len() - 1)];
        let slot = u16_(d, q + 4)? as i16;
        let nk = u16_(d, q + 6)? as usize;
        let t_off = u32_(d, q + 16)? as usize;
        let v_off = u32_(d, q + 20)? as usize;
        if !matches!(kind, 0x21 | 0x22 | 0x28) || nk == 0 || v_off == 0 {
            continue;
        }
        let mut times = Vec::with_capacity(nk);
        let mut vals = Vec::with_capacity(nk);
        for j in 0..nk {
            times.push(f32_(d, o + t_off + 4 * j)?);
            let b = o + v_off + 16 * j;
            vals.push([f32_(d, b)?, f32_(d, b + 4)?, f32_(d, b + 8)?, f32_(d, b + 12)?]);
        }
        if times.iter().chain(vals.iter().flatten()).any(|x| !x.is_finite()) {
            continue;
        }
        tracks.push(Track { kind, slot, times, vals });
    }
    if !duration.is_finite() {
        bail!("bad duration");
    }
    Ok(Motion { index, duration, tracks })
}
