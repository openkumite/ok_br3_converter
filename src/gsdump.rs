//! PCSX2 GS dumps (`.gs.zst`, feature `cli`): the reference frames of the running game, read back as the primitives
//! the GS drew, for comparing a rebuilt screen with the original.
//!
//! File (decompressed with `zstd`): u32 0xFFFFFFFF, u32 header size, header {u32 state version, state size, serial
//! offset, serial size, CRC, screenshot width, height, screenshot offset, screenshot size} (offsets from the header's
//! start), then the GS state (`state size` bytes: registers and the 4 MiB of local memory), 8192 bytes of privileged
//! registers, then packets: 0 transfer (u8 path, u32 size, GIF data), 1 vsync (u8 field), 2 FIFO read (u32 size),
//! 3 privileged registers (8192 bytes).
//!
//! GIF data: GIFtags (NLOOP, EOP, PRE, PRIM, FLG = PACKED / REGLIST / IMAGE, NREG, REGS) and their registers, played
//! into a small register file; every vertex kick (XYZ2 / XYZF2) assembles the current primitive type (point, line,
//! strip, triangle, strip, fan, sprite) into `Draw`s with the context they were drawn with (TEX0, ALPHA, TEST,
//! XYOFFSET, SCISSOR, FRAME). IMAGE transfers are kept as `Upload`s (destination, size, pixel bytes).

use anyhow::{Context, Result, bail};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default)]
pub struct Vtx {
    /// screen pixels (XYOFFSET removed)
    pub x: f32,
    pub y: f32,
    pub z: u32,
    /// UV in texels, or ST / Q
    pub u: f32,
    pub v: f32,
    pub rgba: [u8; 4],
}

#[derive(Clone, Debug)]
pub struct Draw {
    /// 0 point, 1 line, 2 line strip, 3 triangle, 4 strip, 5 fan, 6 sprite
    pub prim: u8,
    pub prim_reg: u64,
    pub v: Vec<Vtx>,
    pub tex0: u64,
    pub alpha: u64,
    pub test: u64,
    pub frame: u64,
    pub scissor: u64,
    pub tex1: u64,
    pub clamp: u64,
}

impl Draw {
    pub fn textured(&self) -> bool {
        self.prim_reg & 0x10 != 0
    }
    pub fn blended(&self) -> bool {
        self.prim_reg & 0x40 != 0
    }
    pub fn tbp(&self) -> u32 {
        (self.tex0 & 0x3FFF) as u32
    }
    pub fn psm(&self) -> u32 {
        ((self.tex0 >> 20) & 0x3F) as u32
    }
    pub fn tex_size(&self) -> (u32, u32) {
        (1 << ((self.tex0 >> 26) & 0xF), 1 << ((self.tex0 >> 30) & 0xF))
    }
    pub fn cbp(&self) -> u32 {
        ((self.tex0 >> 37) & 0x3FFF) as u32
    }
    pub fn fbp(&self) -> u32 {
        (self.frame & 0x1FF) as u32
    }
}

#[derive(Clone, Debug)]
pub struct Upload {
    pub dbp: u32,
    pub dbw: u32,
    pub dpsm: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

pub struct Dump {
    pub serial: String,
    pub crc: u32,
    pub draws: Vec<Draw>,
    pub uploads: Vec<Upload>,
    pub vsyncs: u32,
    /// the screenshot PCSX2 stored (RGBA, width, height)
    pub shot: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Default)]
struct Gs {
    prim: u64,
    rgbaq: [u8; 4],
    q: f32,
    st: (f32, f32),
    uv: (f32, f32),
    ctx: [[u64; 8]; 2], // TEX0 TEX1 CLAMP XYOFFSET SCISSOR ALPHA TEST FRAME
    bitbltbuf: u64,
    trxpos: u64,
    trxreg: u64,
    queue: Vec<Vtx>,
    draws: Vec<Draw>,
    uploads: Vec<Upload>,
}

const TEX0: usize = 0;
const TEX1: usize = 1;
const CLAMP: usize = 2;
const XYOFF: usize = 3;
const SCISSOR: usize = 4;
const ALPHA: usize = 5;
const TEST: usize = 6;
const FRAME: usize = 7;

impl Gs {
    fn ctx(&self) -> usize {
        ((self.prim >> 9) & 1) as usize
    }

    fn set_prim(&mut self, p: u64) {
        self.prim = p;
        self.queue.clear();
    }

    fn vertex(&mut self, x: u32, y: u32, z: u32, kick: bool) {
        let c = self.ctx();
        let off = self.ctx[c][XYOFF];
        let (ox, oy) = ((off & 0xFFFF) as f32 / 16.0, ((off >> 32) & 0xFFFF) as f32 / 16.0);
        let fst = self.prim & 0x100 != 0;
        let (u, v) = if fst { self.uv } else { (self.st.0 / self.q.max(1e-9), self.st.1 / self.q.max(1e-9)) };
        let vt = Vtx { x: x as f32 / 16.0 - ox, y: y as f32 / 16.0 - oy, z, u, v, rgba: self.rgbaq };
        self.queue.push(vt);
        if !kick {
            return;
        }
        let t = (self.prim & 7) as u8;
        let need = match t {
            0 => 1,
            1 | 2 | 6 => 2,
            3..=5 => 3,
            _ => return,
        };
        if self.queue.len() < need {
            return;
        }
        let v: Vec<Vtx> = self.queue[self.queue.len() - need..].to_vec();
        let ctx = self.ctx[c];
        self.draws.push(Draw {
            prim: t,
            prim_reg: self.prim,
            v,
            tex0: ctx[TEX0],
            tex1: ctx[TEX1],
            clamp: ctx[CLAMP],
            alpha: ctx[ALPHA],
            test: ctx[TEST],
            frame: ctx[FRAME],
            scissor: ctx[SCISSOR],
        });
        match t {
            2 | 4 => {
                let keep = need - 1;
                let n = self.queue.len();
                self.queue.drain(..n - keep);
            }
            5 => {
                let first = self.queue[0];
                let last = *self.queue.last().expect("pushed");
                self.queue = vec![first, last];
            }
            _ => self.queue.clear(),
        }
    }

    /// A register write by address (A+D and REGLIST, 64-bit forms).
    fn write(&mut self, addr: u8, d: u64) {
        match addr {
            0x00 => self.set_prim(d & 0x7FF),
            0x01 => {
                self.rgbaq = [d as u8, (d >> 8) as u8, (d >> 16) as u8, (d >> 24) as u8];
                self.q = f32::from_bits((d >> 32) as u32);
            }
            0x02 => self.st = (f32::from_bits(d as u32), f32::from_bits((d >> 32) as u32)),
            0x03 => self.uv = ((d & 0x3FFF) as f32 / 16.0, ((d >> 16) & 0x3FFF) as f32 / 16.0),
            0x04 | 0x0C => self.vertex((d & 0xFFFF) as u32, ((d >> 16) & 0xFFFF) as u32, ((d >> 32) & 0xFF_FFFF) as u32, addr == 0x04),
            0x05 | 0x0D => self.vertex((d & 0xFFFF) as u32, ((d >> 16) & 0xFFFF) as u32, (d >> 32) as u32, addr == 0x05),
            0x06 | 0x07 => self.ctx[(addr - 6) as usize][TEX0] = d,
            0x08 | 0x09 => self.ctx[(addr - 8) as usize][CLAMP] = d,
            0x14 | 0x15 => self.ctx[(addr - 0x14) as usize][TEX1] = d,
            0x18 | 0x19 => self.ctx[(addr - 0x18) as usize][XYOFF] = d,
            0x40 | 0x41 => self.ctx[(addr - 0x40) as usize][SCISSOR] = d,
            0x42 | 0x43 => self.ctx[(addr - 0x42) as usize][ALPHA] = d,
            0x47 | 0x48 => self.ctx[(addr - 0x47) as usize][TEST] = d,
            0x4C | 0x4D => self.ctx[(addr - 0x4C) as usize][FRAME] = d,
            0x50 => self.bitbltbuf = d,
            0x51 => self.trxpos = d,
            0x52 => self.trxreg = d,
            _ => {}
        }
    }

    /// A PACKED register (128 bits) of descriptor `r`.
    fn packed(&mut self, r: u8, lo: u64, hi: u64) {
        match r {
            0x0 => self.set_prim(lo & 0x7FF),
            0x1 => self.rgbaq = [lo as u8, (lo >> 32) as u8, hi as u8, (hi >> 32) as u8],
            0x2 => {
                self.st = (f32::from_bits(lo as u32), f32::from_bits((lo >> 32) as u32));
                self.q = f32::from_bits(hi as u32);
            }
            0x3 => self.uv = ((lo & 0x3FFF) as f32 / 16.0, ((lo >> 32) & 0x3FFF) as f32 / 16.0),
            0x4 => {
                let kick = (hi >> 47) & 1 == 0;
                self.vertex((lo & 0xFFFF) as u32, ((lo >> 32) & 0xFFFF) as u32, ((hi >> 4) & 0xFF_FFFF) as u32, kick)
            }
            0x5 => {
                let kick = (hi >> 47) & 1 == 0;
                self.vertex((lo & 0xFFFF) as u32, ((lo >> 32) & 0xFFFF) as u32, hi as u32, kick)
            }
            0x6..=0xA => self.write(r, lo),
            0xC => self.vertex((lo & 0xFFFF) as u32, ((lo >> 32) & 0xFFFF) as u32, ((hi >> 4) & 0xFF_FFFF) as u32, false),
            0xD => self.vertex((lo & 0xFFFF) as u32, ((lo >> 32) & 0xFFFF) as u32, hi as u32, false),
            0xE => self.write((hi & 0xFF) as u8, lo),
            _ => {}
        }
    }

    fn gif(&mut self, mut d: &[u8]) {
        let q = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        while d.len() >= 16 {
            let (tag, regs) = (q(d, 0), q(d, 8));
            d = &d[16..];
            let nloop = (tag & 0x7FFF) as usize;
            if (tag >> 46) & 1 == 1 {
                self.set_prim((tag >> 47) & 0x7FF);
            }
            let flg = (tag >> 58) & 3;
            let nreg = match ((tag >> 60) & 0xF) as usize {
                0 => 16,
                n => n,
            };
            let reg = |k: usize| ((regs >> (4 * k)) & 0xF) as u8;
            match flg {
                0 => {
                    for _ in 0..nloop {
                        for k in 0..nreg {
                            if d.len() < 16 {
                                return;
                            }
                            self.packed(reg(k), q(d, 0), q(d, 8));
                            d = &d[16..];
                        }
                    }
                }
                1 => {
                    let n = nloop * nreg;
                    for i in 0..n {
                        if d.len() < 8 {
                            return;
                        }
                        let r = reg(i % nreg);
                        if r != 0xE && r != 0xF {
                            self.write(r, q(d, 0));
                        }
                        d = &d[8..];
                    }
                    if n % 2 == 1 && d.len() >= 8 {
                        d = &d[8..];
                    }
                }
                _ => {
                    let n = (nloop * 16).min(d.len());
                    let b = self.bitbltbuf;
                    let (p, r) = (self.trxpos, self.trxreg);
                    self.uploads.push(Upload {
                        dbp: ((b >> 32) & 0x3FFF) as u32,
                        dbw: ((b >> 48) & 0x3F) as u32,
                        dpsm: ((b >> 56) & 0x3F) as u32,
                        x: ((p >> 32) & 0x7FF) as u32,
                        y: ((p >> 48) & 0x7FF) as u32,
                        w: (r & 0xFFF) as u32,
                        h: ((r >> 32) & 0xFFF) as u32,
                        data: d[..n].to_vec(),
                    });
                    d = &d[n..];
                }
            }
        }
    }
}

/// Reads a `.gs.zst` (or an uncompressed dump).
pub fn read(path: &Path) -> Result<Dump> {
    let raw = std::fs::read(path).with_context(|| path.display().to_string())?;
    let b = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        let out = std::process::Command::new("zstd").args(["-dc"]).arg(path).output().context("running zstd (is it installed?)")?;
        if !out.status.success() {
            bail!("zstd failed on {}", path.display());
        }
        out.stdout
    } else {
        raw
    };
    parse(&b)
}

pub fn parse(b: &[u8]) -> Result<Dump> {
    let u32_at = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(b.get(o..o + 4).context("short dump")?.try_into()?)) };
    let (hdr, mut p, state_size, serial, crc, shot);
    if u32_at(0)? == 0xFFFF_FFFF {
        let hsize = u32_at(4)? as usize;
        hdr = 8;
        state_size = u32_at(hdr + 4)? as usize;
        let (so, sl) = (u32_at(hdr + 8)? as usize, u32_at(hdr + 12)? as usize);
        serial = String::from_utf8_lossy(b.get(hdr + so..hdr + so + sl).context("serial")?).to_string();
        crc = u32_at(hdr + 16)?;
        let (w, h, io, il) = (u32_at(hdr + 20)?, u32_at(hdr + 24)?, u32_at(hdr + 28)? as usize, u32_at(hdr + 32)? as usize);
        shot = b.get(hdr + io..hdr + io + il).map(|s| (w, h, s.to_vec()));
        p = hdr + hsize;
    } else {
        // the old layout: u32 CRC, u32 state size
        crc = u32_at(0)?;
        state_size = u32_at(4)? as usize;
        serial = String::new();
        shot = None;
        p = 8;
    }
    p += state_size + 8192;
    let mut gs = Gs::default();
    let mut vsyncs = 0;
    while p < b.len() {
        let id = b[p];
        p += 1;
        match id {
            0 => {
                let size = u32_at(p + 1)? as usize;
                p += 5;
                let data = b.get(p..p + size).context("short transfer")?;
                gs.gif(data);
                p += size;
            }
            1 => {
                vsyncs += 1;
                p += 1;
            }
            2 => p += 4,
            3 => p += 8192,
            x => bail!("unknown packet {x} at {p:#x}"),
        }
    }
    Ok(Dump { serial, crc, draws: gs.draws, uploads: gs.uploads, vsyncs, shot })
}

/// A text listing: uploads, then every draw (merged runs of the same texture and state are not merged: one line
/// each).
pub fn listing(d: &Dump) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let _ = writeln!(s, "{} CRC {:08X}: {} draws, {} uploads, {} vsyncs", d.serial, d.crc, d.draws.len(), d.uploads.len(), d.vsyncs);
    for (i, u) in d.uploads.iter().enumerate() {
        let _ = writeln!(s, "up{i:03} dbp {:#06x} dbw {} psm {:#04x} at {},{} {}x{} ({} bytes)", u.dbp, u.dbw, u.dpsm, u.x, u.y, u.w, u.h, u.data.len());
    }
    const NAMES: [&str; 8] = ["point", "line", "lstrip", "tri", "strip", "fan", "sprite", "?"];
    for (i, dr) in d.draws.iter().enumerate() {
        let (x0, y0, x1, y1) = dr.v.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, v| (a.0.min(v.x), a.1.min(v.y), a.2.max(v.x), a.3.max(v.y)));
        let _ = write!(s, "d{i:05} {:6} fb {:#05x} rect {x0:.1},{y0:.1}..{x1:.1},{y1:.1}", NAMES[dr.prim as usize], dr.fbp());
        if dr.textured() {
            let (tw, th) = dr.tex_size();
            let (u0, v0, u1, v1) = dr.v.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, v| (a.0.min(v.u), a.1.min(v.v), a.2.max(v.u), a.3.max(v.v)));
            let _ = write!(s, " tex {:#06x} psm {:#04x} {tw}x{th} cbp {:#06x} uv {u0:.1},{v0:.1}..{u1:.1},{v1:.1}", dr.tbp(), dr.psm(), dr.cbp());
        }
        let c = dr.v.last().map(|v| v.rgba).unwrap_or_default();
        let _ = write!(s, " rgba {},{},{},{}", c[0], c[1], c[2], c[3]);
        if dr.blended() {
            let a = dr.alpha;
            let _ = write!(s, " alpha {}{}{}{} fix {}", a & 3, (a >> 2) & 3, (a >> 4) & 3, (a >> 6) & 3, (a >> 32) & 0xFF);
        }
        s.push('\n');
    }
    s
}
