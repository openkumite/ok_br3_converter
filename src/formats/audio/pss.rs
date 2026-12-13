//! Minimal MPEG-PS walker for PS2 PSS files: extracts the audio carried in private stream 1.
//! PSS audio payload: 4-byte sub-header (ff a0 00 00), then an "SShd" header
//! (u32 size=0x18, u32 format (1 = PCM16LE, 0x10 = SPU ADPCM), u32 rate, u32 channels,
//! u32 interleave, 8 bytes 0xff) followed by "SSbd" + u32 data size + data.
use anyhow::{Result, bail, ensure};

pub struct PssAudio {
    pub rate: u32,
    pub channels: u32,
    /// Interleaved s16 samples
    pub pcm: Vec<i16>,
}

pub fn extract_audio(d: &[u8]) -> Result<Option<PssAudio>> {
    let mut i = 0usize;
    let mut payload = Vec::new();
    while i + 6 <= d.len() {
        ensure!(&d[i..i + 3] == b"\0\0\x01", "lost sync at {:#x}", i);
        let sid = d[i + 3];
        match sid {
            0xba => {
                // MPEG-2 pack header
                let st = (d.get(i + 13).copied().unwrap_or(0) & 7) as usize;
                i += 14 + st;
                continue;
            }
            0xb9 => break,
            _ => {}
        }
        let len = u16::from_be_bytes([d[i + 4], d[i + 5]]) as usize;
        if sid == 0xbd {
            let h = d[i + 8] as usize;
            let s = i + 9 + h + 4;
            let e = (i + 6 + len).min(d.len());
            if s < e {
                payload.extend_from_slice(&d[s..e]);
            }
        }
        i += 6 + len;
    }
    if payload.is_empty() {
        return Ok(None);
    }
    ensure!(&payload[0..4] == b"SShd", "no SShd header");
    let rd = |o: usize| u32::from_le_bytes(payload[o..o + 4].try_into().unwrap());
    let hsize = rd(4) as usize;
    let (fmt, rate, ch, il) = (rd(8), rd(12), rd(16), rd(20) as usize);
    let b = 8 + hsize;
    ensure!(payload.get(b..b + 4) == Some(b"SSbd"), "no SSbd");
    let size = rd(b + 4) as usize;
    let data = &payload[b + 8..(b + 8 + size).min(payload.len())];
    let pcm = match fmt {
        1 => deinterleave_pcm16(data, ch as usize, il),
        0x10 => {
            // SPU ADPCM, `il` bytes per channel round-robin
            let ch = ch as usize;
            let mut chans: Vec<Vec<u8>> = vec![Vec::new(); ch];
            for (k, blk) in data.chunks(il.max(16)).enumerate() {
                chans[k % ch].extend_from_slice(blk);
            }
            let dec: Vec<Vec<i16>> = chans.iter().map(|c| super::spu::decode(c).pcm).collect();
            let n = dec.iter().map(|v| v.len()).min().unwrap_or(0);
            (0..n).flat_map(|i| dec.iter().map(move |v| v[i])).collect()
        }
        _ => bail!("unknown PSS audio format {fmt:#x}"),
    };
    Ok(Some(PssAudio { rate, channels: ch, pcm }))
}

/// Blocks of `il` bytes per channel, round-robin, s16le -> interleaved samples.
pub fn deinterleave_pcm16(data: &[u8], ch: usize, il: usize) -> Vec<i16> {
    let frame = il * ch;
    let nblk = data.len() / frame;
    let per = il / 2;
    let mut out = vec![0i16; nblk * per * ch];
    for b in 0..nblk {
        for c in 0..ch {
            let base = b * frame + c * il;
            for s in 0..per {
                let o = base + s * 2;
                out[(b * per + s) * ch + c] = i16::from_le_bytes([data[o], data[o + 1]]);
            }
        }
    }
    out
}
