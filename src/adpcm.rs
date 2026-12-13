//! SPU ADPCM ("VAG") encoding in pure Rust, and the `.adp` music file the runtime data carries.
//!
//! The game streams its music as raw 16-bit PCM (`STR/Mxx.PCM`, 48 kHz stereo, ~18 MB a track); the runtime data
//! stores it as SPU ADPCM instead (3.5:1, the PlayStation sound chip's own 4-bit format), which the engine decodes with
//! the same SPU ADPCM decoder it uses for sound banks. No external encoder is involved.
//!
//! Block (16 bytes, 28 samples): byte 0 = shift (low nibble) | filter << 4, byte 1 = flags (1 = end, 2 = repeat,
//! 4 = loop start), 14 bytes of 4-bit residuals, low nibble first. Decoding (exact integer arithmetic):
//! `v = clamp(((n << 12) >> shift) + ((s1 * k0 + s2 * k1 + 32) >> 6))`, `(k0, k1)` = `COEF[filter]`.
//!
//! `.adp` (version 1): `b"OKBADP\0"`, u8 version 1, u32 LE sample rate, u16 LE channels, u16 0, u32 LE frames N,
//! u32 LE loop start frame (`u32::MAX` = none), 24 bytes; then each channel's blocks in turn (planar), each channel
//! `ceil(N / 28)` blocks, its last block flagged end (1).

pub const COEF: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];
pub const BLOCK: usize = 16;
pub const SAMPLES: usize = 28;

pub const ADP_MAGIC: &[u8; 7] = b"OKBADP\0";
pub const ADP_HEADER: usize = 24;

/// Encodes mono 16-bit PCM; the last block gets `last_flags` (1 = end). The decoder state starts at zero.
pub fn encode(pcm: &[i16], last_flags: u8) -> Vec<u8> {
    let blocks = pcm.len().div_ceil(SAMPLES).max(1);
    let mut out = Vec::with_capacity(blocks * BLOCK);
    let (mut s1, mut s2) = (0i32, 0i32);
    let mut x = [0i32; SAMPLES];
    for b in 0..blocks {
        for (i, v) in x.iter_mut().enumerate() {
            *v = pcm.get(b * SAMPLES + i).copied().unwrap_or(0) as i32;
        }
        let mut best: Option<(u64, u8, u8, [i8; SAMPLES], i32, i32)> = None;
        for (f, &(k0, k1)) in COEF.iter().enumerate() {
            // the residual's peak with the ideal history picks the shift; the real (decoded) history is used below
            let (mut p1, mut p2, mut peak) = (s1, s2, 0i32);
            for &v in &x {
                let r = v - ((p1 * k0 + p2 * k1 + 32) >> 6);
                peak = peak.max(r.abs());
                p2 = p1;
                p1 = v;
            }
            let shift = shift_for(peak);
            for sh in [shift, shift.saturating_sub(1)] {
                let (err, n, e1, e2) = quantize(&x, s1, s2, k0, k1, sh);
                if best.as_ref().is_none_or(|b| err < b.0) {
                    best = Some((err, f as u8, sh, n, e1, e2));
                }
            }
        }
        let (_, f, sh, n, e1, e2) = best.expect("five filters tried");
        s1 = e1;
        s2 = e2;
        out.push(sh | f << 4);
        out.push(if b + 1 == blocks { last_flags } else { 0 });
        for pair in n.chunks_exact(2) {
            out.push((pair[0] as u8 & 0xF) | ((pair[1] as u8 & 0xF) << 4));
        }
    }
    out
}

/// The finest shift (0..=12, larger = finer steps) whose nibble range still holds `peak`.
fn shift_for(peak: i32) -> u8 {
    for sh in (0..=12u8).rev() {
        let step = 1i32 << (12 - sh);
        if peak <= 7 * step + step / 2 {
            return sh;
        }
    }
    0
}

/// One block quantized with the decoder in the loop: (squared error, nibbles, the history after it).
fn quantize(x: &[i32; SAMPLES], mut s1: i32, mut s2: i32, k0: i32, k1: i32, sh: u8) -> (u64, [i8; SAMPLES], i32, i32) {
    let step = 1i32 << (12 - sh as i32);
    let mut n = [0i8; SAMPLES];
    let mut err = 0u64;
    for (i, &v) in x.iter().enumerate() {
        let pred = (s1 * k0 + s2 * k1 + 32) >> 6;
        let r = v - pred;
        let q = ((r + if r >= 0 { step / 2 } else { -(step / 2) }) / step).clamp(-8, 7);
        let d = (((q << 28) >> 16) >> sh as i32) + pred;
        let d = d.clamp(-32768, 32767);
        err += ((v - d) as i64 * (v - d) as i64) as u64;
        n[i] = q as i8;
        s2 = s1;
        s1 = d;
    }
    (err, n, s1, s2)
}

/// Decodes SPU ADPCM up to the end flag (the engine's decoder; tests and round trips).
pub fn decode(data: &[u8]) -> Vec<i16> {
    let mut pcm = Vec::with_capacity(data.len() / BLOCK * SAMPLES);
    let (mut s1, mut s2) = (0i32, 0i32);
    for (bi, b) in data.chunks_exact(BLOCK).enumerate() {
        let shift = (b[0] & 0xF) as i32;
        let (k0, k1) = COEF[((b[0] >> 4) & 7).min(4) as usize];
        for &byte in &b[2..16] {
            for n in [byte & 0xF, byte >> 4] {
                let n = ((n as i32) << 28) >> 28;
                let v = if shift <= 12 { (n << 12) >> shift } else { 0 };
                let v = (v + ((s1 * k0 + s2 * k1 + 32) >> 6)).clamp(-32768, 32767);
                pcm.push(v as i16);
                s2 = s1;
                s1 = v;
            }
        }
        if b[1] & 1 != 0 && bi > 0 {
            break;
        }
    }
    pcm
}

/// Planar channels (each `frames` samples) → an `.adp` file.
pub fn adp_file(channels: &[Vec<i16>], rate: u32, loop_start: Option<u32>) -> Vec<u8> {
    let frames = channels.first().map_or(0, Vec::len) as u32;
    let mut out = Vec::with_capacity(ADP_HEADER + channels.len() * (frames as usize).div_ceil(SAMPLES) * BLOCK);
    out.extend_from_slice(ADP_MAGIC);
    out.push(1);
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(channels.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(&loop_start.unwrap_or(u32::MAX).to_le_bytes());
    for ch in channels {
        out.extend(encode(ch, 1));
    }
    out
}

/// Stereo PCM interleaved in `block`-byte runs per channel (L block, R block, …) → planar channels.
pub fn deinterleave(data: &[u8], channels: usize, block: usize) -> Vec<Vec<i16>> {
    let per = block / 2;
    let rows = data.len() / (block * channels);
    let mut out = vec![Vec::with_capacity(rows * per); channels];
    for r in 0..rows {
        for (c, ch) in out.iter_mut().enumerate() {
            let s = (r * channels + c) * block;
            ch.extend(data[s..s + block].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_round_trips_closely() {
        let pcm: Vec<i16> = (0..48_000).map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 20_000.0) as i16).collect();
        let enc = encode(&pcm, 1);
        assert_eq!(enc.len(), pcm.len().div_ceil(SAMPLES) * BLOCK);
        let dec = decode(&enc);
        assert!(dec.len() >= pcm.len());
        let err: f64 = pcm.iter().zip(&dec).map(|(a, b)| ((*a as f64) - (*b as f64)).powi(2)).sum::<f64>() / pcm.len() as f64;
        let sig: f64 = pcm.iter().map(|a| (*a as f64).powi(2)).sum::<f64>() / pcm.len() as f64;
        let snr = 10.0 * (sig / err).log10();
        assert!(snr > 30.0, "SNR {snr:.1} dB");
    }

    #[test]
    fn silence_and_extremes() {
        assert!(decode(&encode(&[0; 100], 1)).iter().all(|&s| s == 0));
        let loud: Vec<i16> = (0..280).map(|i| if i % 2 == 0 { i16::MAX } else { i16::MIN }).collect();
        let dec = decode(&encode(&loud, 1));
        assert_eq!(dec.len(), 280);
    }

    #[test]
    fn adp_header_and_deinterleave() {
        let data: Vec<u8> = [[1u8, 0, 2, 0], [3, 0, 4, 0]].concat();
        assert_eq!(deinterleave(&data, 2, 4), vec![vec![1, 2], vec![3, 4]]);
        let f = adp_file(&[vec![0; 30], vec![0; 30]], 48_000, None);
        assert_eq!(&f[..7], ADP_MAGIC);
        assert_eq!(f.len(), ADP_HEADER + 2 * 2 * BLOCK);
        assert_eq!(u32::from_le_bytes(f[16..20].try_into().unwrap()), 30);
    }
}
