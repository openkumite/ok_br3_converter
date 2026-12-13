//! `.TTM` model parser (Bloody Roar 3, PS2).
//!
//! All little endian. Matrices are 4x4 f32, row-major, row-vector convention
//! (`p' = p * M`, translation in the last row). The game space is Y-down, units ~= cm.
//!
//! ```text
//! header (0x30 bytes)
//!   0x00 u32 0x20, u32 0
//!   0x08 u32 part_table_off (0x30)   u32 part_count
//!   0x10 u32 vertex_off              u32 vertex_qwords   (vertex = 2 qwords: normal xyz0, position xyz1)
//!   0x18 u32 bone_off                u32 bone_count
//!   0x20 u32 skin_off                u32 skin_count
//!   0x28 u32 slot_map_off            u32 slot_count
//! part (0x80 bytes)
//!   u16 has_bone (1 = primitive records carry bone indices), u16 command_count, u32 dl_offset,
//!   8 bytes 0, f32[16] matrix, f32[4] bbox_min, f32[4] bbox_max, f32[4] center
//! bone (0x90 bytes)
//!   u32 0, u32 index, u32 parent (== index for the root), i16 slot (motion slot), i16 part
//!   (part culled by this bone's bbox, -1 = none),
//!   f32[16] local bind matrix (relative to parent), f32[4] tip, f32[4] bbox_min, f32[4] bbox_max,
//!   f32[4] center
//! skin entry (0x20 bytes)  -- "virtual bone" number bone_count + i
//!   u32 0, u16 n, u16 ref_mask, i16 bone[3], i16 parent[3], f32 weight[3]
//!   Bind position = v * M where M is the entry's "virtual bone" matrix: rotation = slerp of the
//!   bones' world rotations by weight, translation = weighted average of the world origins of
//!   the bones selected by ref_mask (see Ttm::skin_matrix; engine code at 0x16ef30).
//! face bones: motion slots 90..102 (13 bones under the head) are never animated by .MOT;
//!   expressions are 13 x {rot dir+twist, trans, scale} tables inside the character's .SEQ.
//! slot map: i16[slot_count], slot -> bone (inverse of bone.slot).
//! display list: command_count x { u8 type, u8 n, u16 flags, 12 bytes 0, n records }
//!   0x28: n GS A+D register writes (u64 value, u64 reg); reg 0x06 = TEX0 selects the texture
//!   primitives (records listed without bone fields; has_bone adds 8 bytes:
//!   for lists u16 bone[3] + pad, for strips u16 bone + 6 pad, placed right after the positions):
//!   0x25 tri list : rgba, u32 pos[3], f32 uv[3][2]                     (40/48)
//!   0x11 tri list : rgba[3], u32 pos[3], f32 uv[3][2]                  (48/56)
//!   0x26/0x12 strip: rgba, u32 pos, f32 uv[2]                          (16/24)
//!   0x18/0x1a tri list untextured: rgba, u32 pos[3]                    (16/24)
//!   0x06 tri list untextured: rgba[3], u32 pos[3]                      (24/32)
//!   0x07/0x1b strip untextured: rgba, u32 pos                          (8/16)
//!   u32 pos = byte offset into the vertex table (multiple of 32).
//!   rgba is PS2 style (0x80 = 1.0).
//! ```
use anyhow::{Result, bail, ensure};

pub type M4 = [[f32; 4]; 4];

pub fn mmul(a: &M4, b: &M4) -> M4 {
    let mut r = [[0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}
pub fn xf_point(v: [f32; 3], m: &M4) -> [f32; 3] {
    let mut r = [0f32; 3];
    for j in 0..3 {
        r[j] = v[0] * m[0][j] + v[1] * m[1][j] + v[2] * m[2][j] + m[3][j];
    }
    r
}
pub fn xf_dir(v: [f32; 3], m: &M4) -> [f32; 3] {
    let mut r = [0f32; 3];
    for j in 0..3 {
        r[j] = v[0] * m[0][j] + v[1] * m[1][j] + v[2] * m[2][j];
    }
    r
}

/// Quaternion (x, y, z, w) of the rotation part of a row-vector matrix (rows normalised).
fn quat_of(m: &M4) -> [f32; 4] {
    // column-form rotation c[r][k] = m[k][r]
    let mut c = [[0f32; 3]; 3];
    for k in 0..3 {
        let l = (m[k][0] * m[k][0] + m[k][1] * m[k][1] + m[k][2] * m[k][2]).sqrt().max(1e-9);
        for r in 0..3 {
            c[r][k] = m[k][r] / l;
        }
    }
    let tr = c[0][0] + c[1][1] + c[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(c[2][1] - c[1][2]) / s, (c[0][2] - c[2][0]) / s, (c[1][0] - c[0][1]) / s, 0.25 * s]
    } else if c[0][0] > c[1][1] && c[0][0] > c[2][2] {
        let s = (1.0 + c[0][0] - c[1][1] - c[2][2]).sqrt() * 2.0;
        [0.25 * s, (c[0][1] + c[1][0]) / s, (c[0][2] + c[2][0]) / s, (c[2][1] - c[1][2]) / s]
    } else if c[1][1] > c[2][2] {
        let s = (1.0 + c[1][1] - c[0][0] - c[2][2]).sqrt() * 2.0;
        [(c[0][1] + c[1][0]) / s, 0.25 * s, (c[1][2] + c[2][1]) / s, (c[0][2] - c[2][0]) / s]
    } else {
        let s = (1.0 + c[2][2] - c[0][0] - c[1][1]).sqrt() * 2.0;
        [(c[0][2] + c[2][0]) / s, (c[1][2] + c[2][1]) / s, 0.25 * s, (c[1][0] - c[0][1]) / s]
    };
    let l = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    q.map(|x| x / l)
}

/// Row-vector rotation matrix of a unit quaternion.
fn mat_of(q: [f32; 4]) -> M4 {
    let [x, y, z, w] = q;
    let c = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let mut m = [[0f32; 4]; 4];
    for r in 0..3 {
        for k in 0..3 {
            m[r][k] = c[k][r];
        }
    }
    m[3][3] = 1.0;
    m
}

/// The engine's slerp (0x16f33c): result = qa*sin((1-t)th)/sin th + qb*sin(t th)/sin th,
/// shortest path (qa negated when the dot product is negative), linear when nearly equal.
fn slerp(qa: [f32; 4], qb: [f32; 4], t: f32) -> [f32; 4] {
    let mut d: f32 = (0..4).map(|k| qa[k] * qb[k]).sum();
    let mut a = qa;
    if d < 0.0 {
        d = -d;
        a = a.map(|x| -x);
    }
    let (ka, kb) = if 1.0 - d > 1e-4 {
        let th = d.min(1.0).acos();
        let s = th.sin();
        (((1.0 - t) * th).sin() / s, (t * th).sin() / s)
    } else {
        (1.0 - t, t)
    };
    std::array::from_fn(|k| a[k] * ka + qb[k] * kb)
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub parent: Option<usize>,
    pub slot: i16,
    pub local: M4,
}

#[derive(Clone, Debug)]
pub struct SkinEnt {
    pub n: usize,
    pub mask: u16,
    pub bones: [i16; 3],
    pub weights: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub vi: u32,
    pub bi: u16,
    pub uv: [f32; 2],
    pub col: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tex0 {
    pub tbp: u16,
    pub tw: u32,
    pub th: u32,
    /// TCC: texture alpha is used (false = RGB only, alpha comes from the vertex colour)
    pub tcc: bool,
    /// TEX1 MMAG = nearest (sharp texels when magnified)
    pub nearest: bool,
}

impl Tex0 {
    fn from_reg(v: u64) -> Tex0 {
        Tex0 {
            tbp: (v & 0x3fff) as u16,
            tw: 1 << ((v >> 26) & 15),
            th: 1 << ((v >> 30) & 15),
            tcc: (v >> 34) & 1 == 1,
            nearest: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tri {
    pub c: [Corner; 3],
    pub tex: Option<Tex0>,
    pub part: usize,
}

pub struct Ttm {
    pub bones: Vec<Bone>,
    pub skin: Vec<SkinEnt>,
    /// (normal, position)
    pub verts: Vec<([f32; 3], [f32; 3])>,
    pub part_mats: Vec<M4>,
    pub tris: Vec<Tri>,
    pub slot_map: Vec<i16>,
    /// bind-pose world matrices (row-vector convention)
    pub world: Vec<M4>,
}

fn u16_(d: &[u8], o: usize) -> Result<u16> {
    match d.get(o..o + 2) {
        Some(b) => Ok(u16::from_le_bytes([b[0], b[1]])),
        None => bail!("truncated TTM at {o:#x}"),
    }
}
fn u32_(d: &[u8], o: usize) -> Result<u32> {
    match d.get(o..o + 4) {
        Some(b) => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        None => bail!("truncated TTM at {o:#x}"),
    }
}
fn f32_(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_(d, o)?))
}
fn m4_(d: &[u8], o: usize) -> Result<M4> {
    let mut m = [[0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            m[r][c] = f32_(d, o + (r * 4 + c) * 4)?;
        }
    }
    Ok(m)
}

/// (is_strip, colors per record, has uv, record size without bone fields)
fn prim_info(t: u8) -> Option<(bool, usize, bool, usize)> {
    Some(match t {
        0x25 => (false, 1, true, 40),
        0x11 => (false, 3, true, 48),
        0x26 | 0x12 => (true, 1, true, 16),
        0x18 | 0x1a => (false, 1, false, 16),
        0x06 => (false, 3, false, 24),
        0x07 | 0x1b => (true, 1, false, 8),
        _ => return None,
    })
}

impl Ttm {
    pub fn parse(d: &[u8]) -> Result<Ttm> {
        ensure!(d.len() >= 0x30 && u32_(d, 0)? == 0x20, "not a TTM file");
        let part_off = u32_(d, 8)? as usize;
        let nparts = u32_(d, 12)? as usize;
        let (vo, nq) = (u32_(d, 0x10)? as usize, u32_(d, 0x14)? as usize);
        let (bo, nb) = (u32_(d, 0x18)? as usize, u32_(d, 0x1c)? as usize);
        let (so, ns) = (u32_(d, 0x20)? as usize, u32_(d, 0x24)? as usize);
        let (mo, nm) = (u32_(d, 0x28)? as usize, u32_(d, 0x2c)? as usize);
        ensure!(nparts < 10000 && nb < 4096 && ns < 65536, "implausible TTM header");

        let mut bones = Vec::with_capacity(nb);
        for i in 0..nb {
            let o = bo + i * 0x90;
            let parent = u32_(d, o + 8)? as usize;
            let slot = u16_(d, o + 12)? as i16;
            let local = m4_(d, o + 16)?;
            bones.push(Bone { parent: if parent < i { Some(parent) } else { None }, slot, local });
        }
        let mut world: Vec<M4> = Vec::with_capacity(nb);
        for b in &bones {
            let w = match b.parent {
                Some(p) => mmul(&b.local, &world[p]),
                None => b.local,
            };
            world.push(w);
        }
        let mut skin = Vec::with_capacity(ns);
        for i in 0..ns {
            let o = so + i * 32;
            let n = (u16_(d, o + 4)? as usize).min(3);
            let mask = u16_(d, o + 6)?;
            let mut bs = [0i16; 3];
            let mut ws = [0f32; 3];
            for j in 0..3 {
                bs[j] = u16_(d, o + 8 + 2 * j)? as i16;
                ws[j] = f32_(d, o + 20 + 4 * j)?;
            }
            skin.push(SkinEnt { n, mask, bones: bs, weights: ws });
        }
        let nv = nq / 2;
        let mut verts = Vec::with_capacity(nv);
        for i in 0..nv {
            let o = vo + i * 32;
            let n = [f32_(d, o)?, f32_(d, o + 4)?, f32_(d, o + 8)?];
            let p = [f32_(d, o + 16)?, f32_(d, o + 20)?, f32_(d, o + 24)?];
            verts.push((n, p));
        }
        let mut slot_map = Vec::with_capacity(nm);
        for i in 0..nm {
            slot_map.push(u16_(d, mo + 2 * i)? as i16);
        }

        let mut tris = Vec::new();
        let mut part_mats = Vec::with_capacity(nparts);
        let mut tex: Option<Tex0> = None;
        let mut tex1_nearest = false;
        let nbs = (nb + ns) as u16;
        for pi in 0..nparts {
            let o = part_off + pi * 0x80;
            let has_bone = u16_(d, o)? != 0;
            let cnt = u16_(d, o + 2)? as usize;
            let mut p = u32_(d, o + 4)? as usize;
            part_mats.push(m4_(d, o + 16)?);
            for _ in 0..cnt {
                let t = *d.get(p).unwrap_or(&0);
                let n = *d.get(p + 1).unwrap_or(&0) as usize;
                p += 16;
                if t == 0x28 {
                    for k in 0..n {
                        let val = u32_(d, p + 16 * k)? as u64 | ((u32_(d, p + 16 * k + 4)? as u64) << 32);
                        let reg = u32_(d, p + 16 * k + 8)?;
                        if reg == 6 {
                            tex = Some(Tex0 { nearest: tex1_nearest, ..Tex0::from_reg(val) });
                        } else if reg == 0x14 {
                            // TEX1: MMAG bit 5 (0 = nearest, 1 = linear)
                            tex1_nearest = (val >> 5) & 1 == 0;
                            if let Some(t) = tex.as_mut() {
                                t.nearest = tex1_nearest;
                            }
                        }
                    }
                    p += 16 * n;
                    continue;
                }
                let Some((strip, ncol, has_uv, base)) = prim_info(t) else { break };
                let sz = base + if has_bone { 8 } else { 0 };
                ensure!(p + n * sz <= d.len(), "display list overruns file");
                let tx = if has_uv { tex } else { None };
                let col = |q: usize| -> [u8; 4] { [d[q], d[q + 1], d[q + 2], d[q + 3]] };
                if strip {
                    let mut vs = Vec::with_capacity(n);
                    for k in 0..n {
                        let mut q = p + k * sz;
                        let c = col(q);
                        let vi = u32_(d, q + 4)? / 32;
                        q += 8;
                        let mut bi = 0;
                        if has_bone {
                            bi = u16_(d, q)?;
                            q += 8;
                        }
                        let uv = if has_uv { [f32_(d, q)?, f32_(d, q + 4)?] } else { [0.0; 2] };
                        vs.push(Corner { vi, bi, uv, col: c });
                    }
                    for k in 0..n.saturating_sub(2) {
                        let c = if k % 2 == 0 { [vs[k], vs[k + 1], vs[k + 2]] } else { [vs[k + 1], vs[k], vs[k + 2]] };
                        tris.push(Tri { c, tex: tx, part: pi });
                    }
                } else {
                    for k in 0..n {
                        let mut q = p + k * sz;
                        let cols: [[u8; 4]; 3] =
                            if ncol == 3 { [col(q), col(q + 4), col(q + 8)] } else { [col(q); 3] };
                        q += 4 * ncol;
                        let vi = [u32_(d, q)? / 32, u32_(d, q + 4)? / 32, u32_(d, q + 8)? / 32];
                        q += 12;
                        let mut bi = [0u16; 3];
                        if has_bone {
                            bi = [u16_(d, q)?, u16_(d, q + 2)?, u16_(d, q + 4)?];
                            q += 8;
                        }
                        let mut c = [Corner { vi: 0, bi: 0, uv: [0.0; 2], col: [0; 4] }; 3];
                        for j in 0..3 {
                            let uv = if has_uv { [f32_(d, q + 8 * j)?, f32_(d, q + 8 * j + 4)?] } else { [0.0; 2] };
                            c[j] = Corner { vi: vi[j], bi: bi[j], uv, col: cols[j] };
                        }
                        tris.push(Tri { c, tex: tx, part: pi });
                    }
                }
                p += n * sz;
            }
        }
        // drop triangles with out-of-range references
        tris.retain(|t| {
            t.c.iter().all(|c| (c.vi as usize) < nv && (nb == 0 || c.bi < nbs))
                && t.c.iter().all(|c| verts[c.vi as usize].1.iter().all(|x| x.is_finite()))
        });
        Ok(Ttm { bones, skin, verts, part_mats, tris, slot_map, world })
    }

    /// Bind-pose (game space) position and normal of a corner.
    pub fn rebuild_world(&mut self) {
        let mut world: Vec<M4> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let w = match b.parent {
                Some(p) => mmul(&b.local, &world[p]),
                None => b.local,
            };
            world.push(w);
        }
        self.world = world;
    }

    pub fn bind_pos(&self, c: &Corner, part: usize, world: &[M4]) -> ([f32; 3], [f32; 3]) {
        let (n, v) = self.verts[c.vi as usize];
        let nb = self.bones.len();
        if nb == 0 {
            let m = &self.part_mats[part];
            return (xf_point(v, m), xf_dir(n, m));
        }
        let bi = c.bi as usize;
        if bi < nb {
            return (xf_point(v, &world[bi]), xf_dir(n, &world[bi]));
        }
        let Some(s) = self.skin.get(bi - nb) else { return (v, n) };
        let m = self.skin_matrix(s, world);
        (xf_point(v, &m), xf_dir(n, &m))
    }

    /// Matrix of a skin entry ("virtual bone"), as built by the engine (SLUS_202.12 0x16ef30):
    /// rotation = quaternion slerp of the bones' world rotations by weight
    /// (n=2: slerp(b1, b0, w0); n=3: slerp(b2, slerp(b1, b0, w0/(w0+w1)), w0+w1)),
    /// translation = weighted average of the world origins of the bones selected by ref_mask
    /// (mask 0/1: b0, 2: b1, 3: b0+b1, 4: b2, 5: b0+b2, 6: b1+b2, 7: all).
    pub fn skin_matrix(&self, s: &SkinEnt, world: &[M4]) -> M4 {
        let nb = self.bones.len();
        let bone = |j: usize| -> usize { (s.bones[j].max(0) as usize).min(nb - 1) };
        let w = s.weights;
        let q = |j: usize| quat_of(&world[bone(j)]);
        let rot = match s.n {
            0 | 1 => q(0),
            2 => slerp(q(1), q(0), w[0]),
            _ => {
                let s01 = w[0] + w[1];
                let q01 = slerp(q(1), q(0), if s01.abs() > 1e-9 { w[0] / s01 } else { 0.5 });
                slerp(q(2), q01, s01)
            }
        };
        let mut m = mat_of(rot);
        let t = |j: usize| world[bone(j)][3];
        let mix = |a: usize, b: usize| -> [f32; 4] {
            let sum = w[a] + w[b];
            let f = if sum.abs() > 1e-9 { w[a] / sum } else { 0.5 };
            let (ta, tb) = (t(a), t(b));
            std::array::from_fn(|k| ta[k] * f + tb[k] * (1.0 - f))
        };
        let mask = if s.n >= 3 { s.mask & 7 } else if s.n == 2 { s.mask & 3 } else { s.mask & 1 };
        let tr = match mask {
            0 | 1 => t(0),
            2 => t(1),
            3 => mix(0, 1),
            4 => t(2),
            5 => mix(0, 2),
            6 => mix(1, 2),
            _ => {
                let t01 = mix(0, 1);
                let f = w[0] + w[1];
                let t2 = t(2);
                std::array::from_fn(|k| t01[k] * f + t2[k] * (1.0 - f))
            }
        };
        m[3] = [tr[0], tr[1], tr[2], 1.0];
        m
    }

    /// Joint indices / weights (up to 4) for a corner.
    pub fn joints(&self, c: &Corner) -> ([u16; 4], [f32; 4]) {
        let nb = self.bones.len();
        let bi = c.bi as usize;
        if bi < nb {
            return ([bi as u16, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
        }
        let mut j = [0u16; 4];
        let mut w = [0f32; 4];
        if let Some(s) = self.skin.get(bi.wrapping_sub(nb)) {
            let mut k = 0;
            for i in 0..s.n {
                let b = s.bones[i];
                if b >= 0 && (b as usize) < nb && s.weights[i] > 0.0 {
                    j[k] = b as u16;
                    w[k] = s.weights[i];
                    k += 1;
                }
            }
            let sum: f32 = w.iter().sum();
            if sum > 1e-6 {
                for x in &mut w {
                    *x /= sum;
                }
                return (j, w);
            }
        }
        ([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])
    }
}
