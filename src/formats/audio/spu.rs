//! PS2 SPU / SPU2 ADPCM ("VAG") decoder and Sony HD/BD sound bank parser.

/// One decoded sample from a BD bank.
pub struct Decoded {
    pub pcm: Vec<i16>,
    /// Loop start in samples (from the first frame flagged "loop start" when the sample loops).
    pub loop_start: Option<usize>,
    pub looped: bool,
}

const COEF: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

/// Decode SPU ADPCM starting at `data[0]`, stopping at an end flag or at the end of `data`.
pub fn decode(data: &[u8]) -> Decoded {
    let mut pcm = Vec::with_capacity(data.len() / 16 * 28);
    let (mut s1, mut s2) = (0i32, 0i32);
    let mut loop_start = None;
    let mut looped = false;
    for (fi, fr) in data.chunks_exact(16).enumerate() {
        let shift = (fr[0] & 0x0f) as i32;
        let filt = ((fr[0] >> 4) as usize).min(4);
        let flags = fr[1];
        if flags == 0x07 {
            break; // "end, no data" marker
        }
        if flags & 0x04 != 0 && loop_start.is_none() {
            loop_start = Some(fi * 28);
        }
        let (c1, c2) = COEF[filt];
        let shift = if shift > 12 { 9 } else { shift };
        for b in &fr[2..16] {
            for nib in [b & 0x0f, b >> 4] {
                let n = ((nib as i32) << 28) >> 16; // sign-extended, scaled by 1<<12
                let mut s = (n >> shift) + ((s1 * c1 + s2 * c2 + 32) >> 6);
                s = s.clamp(-32768, 32767);
                s2 = s1;
                s1 = s;
                pcm.push(s as i16);
            }
        }
        if flags & 0x01 != 0 {
            looped = flags & 0x02 != 0;
            break;
        }
    }
    if !looped {
        loop_start = None;
    }
    Decoded { pcm, loop_start, looped }
}

pub struct VagInfo {
    pub offset: usize,
    pub rate: u32,
    pub loop_flag: bool,
}

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn find(d: &[u8], pat: &[u8]) -> Option<usize> {
    d.windows(pat.len()).position(|w| w == pat)
}

/// Parse the VAG info table of the Sony HD bank embedded in a BR3 `.CFG` (chunk `WVHD`,
/// stored byte-reversed as `DHVW`; the HD itself starts with `IECSsreV` = "SCEIVers").
pub fn parse_cfg(cfg: &[u8]) -> anyhow::Result<Vec<VagInfo>> {
    use anyhow::Context;
    let hd = find(cfg, b"IECSsreV").context("no SCEI HD in CFG")?;
    let head = hd + find(&cfg[hd..], b"IECSdaeH").context("no SCEIHead")?;
    // Head: magic(8) chunk_size hd_size bd_size prog sset smpl vagi
    let vagi_off = u32le(cfg, head + 0x20).context("short head")? as usize;
    let v = hd + vagi_off;
    anyhow::ensure!(cfg.get(v..v + 8) == Some(b"IECSigaV"), "VAGI chunk not at {:#x}", v);
    let max = u32le(cfg, v + 12).context("short vagi")? as usize;
    let mut out = Vec::new();
    for k in 0..=max {
        let eo = u32le(cfg, v + 16 + 4 * k).context("short vagi table")? as usize;
        let e = v + eo;
        let e8 = cfg.get(e..e + 8).context("vagi entry out of range")?;
        out.push(VagInfo {
            offset: u32::from_le_bytes(e8[0..4].try_into().unwrap()) as usize,
            rate: u16::from_le_bytes([e8[4], e8[5]]) as u32,
            loop_flag: e8[6] != 0,
        });
    }
    Ok(out)
}
