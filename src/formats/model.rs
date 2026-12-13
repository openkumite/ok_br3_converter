//! Bloody Roar 3 model / animation converter: `.TTM` (+ `.TI` textures, `.MOT` motions) -> `.glb`.
//!
//! See `model/ttm.rs` and `model/mot.rs` for the reverse-engineered file layouts.
//!
//! Coordinate conversion: the game uses Y-down, centimetre-ish units, characters face -Z.
//! glTF space = rotate 180 degrees about X (x, -y, -z) and scale 0.01, so models stand on Y=0,
//! face +Z, and handedness / winding is preserved (pure rotation).
mod gltf;
pub mod mot;
mod motnames;
mod ttm;

use crate::asset::Asset;
use crate::files::{self, Files, Out};
use crate::formats::texture;
use anyhow::{Context, Result};
use gltf::Gltf;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use ttm::{M4, Ttm};

const SCALE: f32 = 0.01;

type Q = [f32; 4]; // x y z w
type M3 = [[f32; 3]; 3]; // column convention m[row][col]

fn conv_p(p: [f32; 3]) -> [f32; 3] {
    [p[0] * SCALE, -p[1] * SCALE, -p[2] * SCALE]
}
fn conv_n(n: [f32; 3]) -> [f32; 3] {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l < 1e-6 {
        return [0.0, 1.0, 0.0];
    }
    [n[0] / l, -n[1] / l, -n[2] / l]
}
fn conv_q(q: Q) -> Q {
    [q[0], -q[1], -q[2], q[3]]
}
fn qmul(a: Q, b: Q) -> Q {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}
fn qnorm(q: Q) -> Q {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l < 1e-9 { [0.0, 0.0, 0.0, 1.0] } else { [q[0] / l, q[1] / l, q[2] / l, q[3] / l] }
}
fn qaxis(axis: [f32; 3], ang: f32) -> Q {
    let l = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if l < 1e-9 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let s = (ang * 0.5).sin() / l;
    [axis[0] * s, axis[1] * s, axis[2] * s, (ang * 0.5).cos()]
}
fn qdot(a: Q, b: Q) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}
fn quat_from_m3(m: &M3) -> Q {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    qnorm(q)
}
fn m3_from_q(q: Q) -> M3 {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Bind-local transform of a game (row-vector) matrix, in glTF TRS (converted space).
#[derive(Clone, Copy)]
struct Trs {
    t: [f32; 3],
    r: Q,
    s: [f32; 3],
    /// unconverted column-form rotation quaternion (game space)
    rq_game: Q,
}

fn trs_of(m: &M4) -> Trs {
    // row i of the 3x3 part = image of basis e_i -> column i of the column-form matrix
    let mut s = [1f32; 3];
    let mut c: M3 = [[0.0; 3]; 3];
    for i in 0..3 {
        let l = (m[i][0] * m[i][0] + m[i][1] * m[i][1] + m[i][2] * m[i][2]).sqrt();
        s[i] = if l > 1e-6 { l } else { 1.0 };
        for r in 0..3 {
            c[r][i] = m[i][r] / s[i];
        }
    }
    // guard against reflections (det < 0): flip one axis into the scale
    let det = c[0][0] * (c[1][1] * c[2][2] - c[1][2] * c[2][1]) - c[0][1] * (c[1][0] * c[2][2] - c[1][2] * c[2][0])
        + c[0][2] * (c[1][0] * c[2][1] - c[1][1] * c[2][0]);
    if det < 0.0 {
        s[2] = -s[2];
        for r in 0..3 {
            c[r][2] = -c[r][2];
        }
    }
    let rq = quat_from_m3(&c);
    let s = if s.iter().all(|x| (x - 1.0).abs() < 1e-3) { [1.0; 3] } else { s };
    Trs { t: conv_p([m[3][0], m[3][1], m[3][2]]), r: conv_q(rq), s, rq_game: rq }
}

type C4 = [[f32; 4]; 4]; // column convention, m[row][col]

fn c4_from_trs(t: &Trs) -> C4 {
    let r = m3_from_q(t.r);
    let mut m = [[0f32; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = r[i][j] * t.s[j];
        }
        m[i][3] = t.t[i];
    }
    m[3][3] = 1.0;
    m
}
fn c4_mul(a: &C4, b: &C4) -> C4 {
    let mut r = [[0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}
fn c4_inv_affine(m: &C4) -> C4 {
    let a = |r: usize, c: usize| m[r][c] as f64;
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0))
        + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
    let id = if det.abs() < 1e-12 { 0.0 } else { 1.0 / det };
    let mut inv = [[0f64; 3]; 3];
    inv[0][0] = (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) * id;
    inv[0][1] = (a(0, 2) * a(2, 1) - a(0, 1) * a(2, 2)) * id;
    inv[0][2] = (a(0, 1) * a(1, 2) - a(0, 2) * a(1, 1)) * id;
    inv[1][0] = (a(1, 2) * a(2, 0) - a(1, 0) * a(2, 2)) * id;
    inv[1][1] = (a(0, 0) * a(2, 2) - a(0, 2) * a(2, 0)) * id;
    inv[1][2] = (a(0, 2) * a(1, 0) - a(0, 0) * a(1, 2)) * id;
    inv[2][0] = (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0)) * id;
    inv[2][1] = (a(0, 1) * a(2, 0) - a(0, 0) * a(2, 1)) * id;
    inv[2][2] = (a(0, 0) * a(1, 1) - a(0, 1) * a(1, 0)) * id;
    let mut r = [[0f32; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = inv[i][j] as f32;
        }
        r[i][3] = -(0..3).map(|k| inv[i][k] * a(k, 3)).sum::<f64>() as f32;
    }
    r[3][3] = 1.0;
    r
}

// ---------------------------------------------------------------------------------------------
// textures

struct TexSet {
    /// tbp -> image index
    by_tbp: HashMap<u16, usize>,
    images: Vec<texture::DecodedImage>,
}

fn load_texset(fs: &Files, path: &str) -> Option<TexSet> {
    let d = fs.get(path)?;
    if d.len() < 16 {
        return None;
    }
    let nclut = u16::from_le_bytes([d[4], d[5]]) as usize;
    let nimg = u16::from_le_bytes([d[6], d[7]]) as usize;
    let images = match texture::decode_ti(d) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[model] {path}: texture decode failed: {e:#}");
            return None;
        }
    };
    let mut by_tbp = HashMap::new();
    for i in 0..nimg.min(images.len()) {
        let e = 0x10 + 16 * nclut + 16 * i;
        if let Some(b) = d.get(e..e + 2) {
            by_tbp.entry(u16::from_le_bytes([b[0], b[1]])).or_insert(i);
        }
    }
    Some(TexSet { by_tbp, images })
}

/// Same-named .TI, else the closest lower-numbered .TI in the same directory.
fn find_ti(fs: &Files, ttm: &str) -> Option<String> {
    let dir = files::parent(ttm);
    let stem = files::stem(ttm);
    let p = files::join(dir, &format!("{stem}.TI"));
    if fs.exists(&p) {
        return Some(p);
    }
    let n: i32 = stem.parse().ok()?;
    (1..=9).map(|k| files::join(dir, &format!("{:04}.TI", n - k))).find(|p| fs.exists(p))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TexKey {
    img: usize,
    /// canvas size written to the glb (image size, or padded GS size)
    w: u32,
    h: u32,
}

/// Copy an image into a w x h canvas, replicating the right / bottom edge into the padding.
fn pad_image(im: &texture::DecodedImage, w: u32, h: u32) -> Vec<u8> {
    let (iw, ih) = (im.width as usize, im.height as usize);
    let (w, h) = (w as usize, h as usize);
    if (iw, ih) == (w, h) || iw == 0 || ih == 0 {
        return im.rgba.clone();
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let sy = y.min(ih - 1);
        for x in 0..w {
            let sx = x.min(iw - 1);
            let s = (sy * iw + sx) * 4;
            out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&im.rgba[s..s + 4]);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Alpha {
    Opaque,
    Mask,
    Blend,
}

/// Effect textures meant for additive blending: fully opaque, mostly black.
/// (The blend mode is set by game code, not stored in the model.)
fn looks_additive(img: &texture::DecodedImage) -> bool {
    let n = img.rgba.len() / 4;
    if n == 0 {
        return false;
    }
    let (mut dark, mut opaque) = (0usize, 0usize);
    for px in img.rgba.chunks_exact(4) {
        if px[3] >= 250 {
            opaque += 1;
        }
        if px[0].max(px[1]).max(px[2]) < 24 {
            dark += 1;
        }
    }
    opaque * 100 >= n * 98 && dark * 100 >= n * 10
}

fn image_alpha(img: &texture::DecodedImage) -> Alpha {
    let (mut transp, mut mid) = (0usize, 0usize);
    for px in img.rgba.chunks_exact(4) {
        let a = px[3];
        if a < 250 {
            transp += 1;
            if (8..=247).contains(&a) {
                mid += 1;
            }
        }
    }
    if transp == 0 {
        Alpha::Opaque
    } else if mid * 10 < transp * 3 {
        Alpha::Mask
    } else {
        Alpha::Blend
    }
}

// ---------------------------------------------------------------------------------------------
// mesh

#[derive(Default)]
struct Stats {
    vertices: usize,
    triangles: usize,
    textures: usize,
}

struct MeshOpts {
    skinned: bool,
    unlit: bool,
    /// effect model: opaque textures on a black background are drawn additively in game
    fx: bool,
}

/// Build one glTF mesh from a TTM. Returns mesh index (None if no geometry).
fn build_mesh(
    g: &mut Gltf,
    t: &Ttm,
    texset: Option<&TexSet>,
    tex_cache: &mut HashMap<TexKey, usize>,
    opts: &MeshOpts,
    name: &str,
    stats: &mut Stats,
) -> Result<Option<usize>> {
    #[derive(Default)]
    struct Prim {
        pos: Vec<f32>,
        nrm: Vec<f32>,
        uv: Vec<f32>,
        col: Vec<u8>,
        jnt: Vec<u16>,
        wgt: Vec<f32>,
        idx: Vec<u32>,
        map: HashMap<(u32, u16, usize, u32, u32, [u8; 4]), u32>,
    }
    // material key: (texture, translucent vertex colours, texture alpha used (TCC), nearest filter)
    type MatKey = (Option<TexKey>, bool, bool, bool);
    let mut prims: Vec<(MatKey, Prim)> = Vec::new();
    for tri in &t.tris {
        let img = tri.tex.and_then(|tx| {
            let ts = texset?;
            let i = *ts.by_tbp.get(&tx.tbp)?;
            let im = &ts.images[i];
            let (w, h) = (im.width, im.height);
            // NPOT images are padded up to the GS texture size (TEX0 TW/TH) so UVs stay exact
            let pad = tx.tw >= w && tx.th >= h && tx.tw <= 1024 && tx.th <= 1024 && (!w.is_power_of_two() || !h.is_power_of_two());
            let (cw, ch) = if pad { (tx.tw, tx.th) } else { (w, h) };
            Some((TexKey { img: i, w: cw, h: ch }, tx))
        });
        let translucent = tri.c.iter().any(|c| c.col[3] < 0x78);
        let (tcc, nearest) = img.map_or((false, false), |(_, tx)| (tx.tcc, tx.nearest));
        let key: MatKey = (img.map(|(k, _)| k), translucent, tcc, nearest);
        let pi = match prims.iter().position(|(k, _)| *k == key) {
            Some(p) => p,
            None => {
                prims.push((key, Prim::default()));
                prims.len() - 1
            }
        };
        let pr = &mut prims[pi].1;
        let pn: Vec<([f32; 3], [f32; 3])> = tri.c.iter().map(|c| t.bind_pos(c, tri.part, &t.world)).collect();
        let e1 = [pn[1].0[0] - pn[0].0[0], pn[1].0[1] - pn[0].0[1], pn[1].0[2] - pn[0].0[2]];
        let e2 = [pn[2].0[0] - pn[0].0[0], pn[2].0[1] - pn[0].0[1], pn[2].0[2] - pn[0].0[2]];
        let cr = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let ns: [f32; 3] = std::array::from_fn(|k| pn[0].1[k] + pn[1].1[k] + pn[2].1[k]);
        let dot = cr[0] * ns[0] + cr[1] * ns[1] + cr[2] * ns[2];
        let mut order = [0usize, 1, 2];
        if dot > 0.0 {
            order = [0, 2, 1];
        }
        let mut ids = [0u32; 3];
        for (slot, &k) in order.iter().enumerate() {
            let c = &tri.c[k];
            let mut uv = c.uv;
            if let Some((k, tx)) = img {
                // GS UVs are normalised to the TEX0 size; rescale to the stored canvas size
                if k.w > 0 && k.h > 0 {
                    uv[0] *= tx.tw as f32 / k.w as f32;
                    uv[1] *= tx.th as f32 / k.h as f32;
                }
            }
            let part_key = if t.bones.is_empty() { tri.part } else { 0 };
            let vkey = (c.vi, c.bi, part_key, uv[0].to_bits(), uv[1].to_bits(), c.col);
            let id = match pr.map.get(&vkey) {
                Some(&id) => id,
                None => {
                    let id = (pr.pos.len() / 3) as u32;
                    let (p, n) = pn[k];
                    pr.pos.extend_from_slice(&conv_p(p));
                    pr.nrm.extend_from_slice(&conv_n([-n[0], -n[1], -n[2]]));
                    pr.uv.extend_from_slice(&uv);
                    pr.col.extend(c.col.iter().map(|&x| (x as u32 * 2).min(255) as u8));
                    if opts.skinned {
                        let (j, w) = t.joints(c);
                        pr.jnt.extend_from_slice(&j);
                        pr.wgt.extend_from_slice(&w);
                    }
                    pr.map.insert(vkey, id);
                    id
                }
            };
            ids[slot] = id;
        }
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            pr.idx.extend_from_slice(&ids);
        }
    }
    if prims.is_empty() {
        return Ok(None);
    }
    let mut out_prims = Vec::new();
    let mut mat_cache: HashMap<MatKey, usize> = HashMap::new();
    let mut nearest_tex: HashMap<usize, usize> = HashMap::new();
    for (mkey @ (img, translucent, tcc, nearest), pr) in prims.iter().filter(|(_, p)| !p.idx.is_empty()) {
        let mat = match mat_cache.get(mkey) {
            Some(&m) => m,
            None => {
                let mut m = json!({
                    "name": match img { Some(k) => format!("tex{}", k.img), None => "untextured".into() },
                    "pbrMetallicRoughness": {"metallicFactor": 0.0, "roughnessFactor": 1.0},
                    "doubleSided": true,
                });
                let mut alpha = if *translucent { Alpha::Blend } else { Alpha::Opaque };
                if let (Some(k), Some(ts)) = (img, texset) {
                    let ti = match tex_cache.get(k) {
                        Some(&x) => x,
                        None => {
                            let im = &ts.images[k.img];
                            let rgba = pad_image(im, k.w, k.h);
                            let png = gltf::encode_png(k.w, k.h, &rgba)?;
                            let x = g.png_texture(&png, &format!("tex{}", k.img));
                            stats.textures += 1;
                            tex_cache.insert(*k, x);
                            x
                        }
                    };
                    let ti = if *nearest { *nearest_tex.entry(ti).or_insert_with(|| g.texture_with_sampler(ti, 1)) } else { ti };
                    m["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": ti});
                    // with TCC = 0 the GS ignores texture alpha: the texture draws opaque
                    if *tcc {
                        alpha = image_alpha(&ts.images[k.img]).max_with(alpha);
                    }
                    if opts.fx && looks_additive(&ts.images[k.img]) {
                        // glTF has no additive mode: BLEND is the portable fallback, the
                        // gallery reads this hint and switches to additive blending
                        alpha = Alpha::Blend;
                        m["extras"] = json!({"br3_blend": "additive"});
                    }
                }
                match alpha {
                    Alpha::Opaque => {}
                    Alpha::Mask => {
                        m["alphaMode"] = json!("MASK");
                        m["alphaCutoff"] = json!(0.5);
                    }
                    Alpha::Blend => m["alphaMode"] = json!("BLEND"),
                }
                if opts.unlit {
                    m["extensions"] = json!({"KHR_materials_unlit": {}});
                    g.uses_unlit = true;
                }
                g.materials.push(m);
                let mi = g.materials.len() - 1;
                mat_cache.insert(*mkey, mi);
                mi
            }
        };
        let pos = g.f32_accessor(&pr.pos, 3, "VEC3", true, Some(gltf::ARRAY_BUFFER));
        let nrm = g.f32_accessor(&pr.nrm, 3, "VEC3", false, Some(gltf::ARRAY_BUFFER));
        let col = g.u8_accessor_norm(&pr.col, 4, "VEC4", Some(gltf::ARRAY_BUFFER));
        let mut attrs = json!({"POSITION": pos, "NORMAL": nrm, "COLOR_0": col});
        if img.is_some() {
            attrs["TEXCOORD_0"] = json!(g.f32_accessor(&pr.uv, 2, "VEC2", false, Some(gltf::ARRAY_BUFFER)));
        }
        if opts.skinned {
            attrs["JOINTS_0"] = json!(g.u16_accessor(&pr.jnt, 4, "VEC4", Some(gltf::ARRAY_BUFFER)));
            attrs["WEIGHTS_0"] = json!(g.f32_accessor(&pr.wgt, 4, "VEC4", false, Some(gltf::ARRAY_BUFFER)));
        }
        let idx = g.index_accessor(&pr.idx);
        out_prims.push(json!({"attributes": attrs, "indices": idx, "material": mat, "mode": 4}));
        stats.vertices += pr.pos.len() / 3;
        stats.triangles += pr.idx.len() / 3;
    }
    if out_prims.is_empty() {
        return Ok(None);
    }
    g.meshes.push(json!({"name": name, "primitives": out_prims}));
    Ok(Some(g.meshes.len() - 1))
}

impl Alpha {
    fn max_with(self, o: Alpha) -> Alpha {
        let r = |a: Alpha| match a {
            Alpha::Opaque => 0,
            Alpha::Mask => 1,
            Alpha::Blend => 2,
        };
        if r(self) >= r(o) { self } else { o }
    }
}

// ---------------------------------------------------------------------------------------------
// skeleton + animation

struct Skel {
    /// glTF node index of each bone
    nodes: Vec<usize>,
    trs: Vec<Trs>,
    roots: Vec<usize>,
}

fn add_skeleton(g: &mut Gltf, t: &Ttm) -> Skel {
    let nb = t.bones.len();
    let base = g.nodes.len();
    let trs: Vec<Trs> = t.bones.iter().map(|b| trs_of(&b.local)).collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nb];
    let mut roots = Vec::new();
    for (i, b) in t.bones.iter().enumerate() {
        match b.parent {
            Some(p) => children[p].push(base + i),
            None => roots.push(base + i),
        }
    }
    for (i, b) in t.bones.iter().enumerate() {
        let tr = &trs[i];
        let mut n = json!({
            "name": if b.slot >= 0 { format!("bone{i:03}_slot{}", b.slot) } else { format!("bone{i:03}") },
            "translation": tr.t, "rotation": tr.r,
        });
        if tr.s != [1.0; 3] {
            n["scale"] = json!(tr.s);
        }
        if !children[i].is_empty() {
            n["children"] = json!(children[i]);
        }
        g.nodes.push(n);
    }
    Skel { nodes: (base..base + nb).collect(), trs, roots }
}

fn add_skin(g: &mut Gltf, t: &Ttm, sk: &Skel) -> usize {
    let nb = t.bones.len();
    let mut world: Vec<C4> = Vec::with_capacity(nb);
    for (i, b) in t.bones.iter().enumerate() {
        let l = c4_from_trs(&sk.trs[i]);
        world.push(match b.parent {
            Some(p) => c4_mul(&world[p], &l),
            None => l,
        });
    }
    let mut ibm = Vec::with_capacity(nb * 16);
    for w in &world {
        let inv = c4_inv_affine(w);
        for c in 0..4 {
            for r in 0..4 {
                ibm.push(inv[r][c]);
            }
        }
    }
    let acc = g.f32_accessor(&ibm, 16, "MAT4", false, None);
    let mut skin = json!({"joints": sk.nodes, "inverseBindMatrices": acc});
    if sk.roots.len() == 1 {
        skin["skeleton"] = json!(sk.roots[0]);
    }
    g.skins.push(skin);
    g.skins.len() - 1
}

/// Local rotation of the motion key (dir, twist) in game column convention.
fn key_quat(v: [f32; 4]) -> Q {
    let mut d = [v[0], v[1], v[2]];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if l < 1e-6 {
        d = [0.0, 1.0, 0.0];
    } else {
        d = [d[0] / l, d[1] / l, d[2] / l];
    }
    let twist = qaxis([0.0, 1.0, 0.0], v[3].to_radians());
    // swing +Y onto d: axis = Y x d
    let ax = [d[2], 0.0, -d[0]];
    let al = (ax[0] * ax[0] + ax[2] * ax[2]).sqrt();
    let swing = if al > 1e-7 {
        qaxis(ax, al.atan2(d[1]))
    } else if d[1] < 0.0 {
        qaxis([1.0, 0.0, 0.0], std::f32::consts::PI)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    qnorm(qmul(swing, twist))
}

struct AnimWriter {
    data: Vec<u8>,
    pending: Vec<Value>,
    base_acc: usize,
    view: usize,
    cache: HashMap<(String, Vec<u32>), usize>,
}

impl AnimWriter {
    fn new(g: &Gltf) -> Self {
        AnimWriter { data: Vec::new(), pending: Vec::new(), base_acc: g.accessors.len(), view: g.views.len(), cache: HashMap::new() }
    }
    /// Store an accessor (identical data is shared).
    fn push(&mut self, vals: &[f32], ty: &str, n: usize, minmax: bool) -> usize {
        let key = (ty.to_string(), vals.iter().map(|x| x.to_bits()).collect::<Vec<u32>>());
        if let Some(&a) = self.cache.get(&key) {
            return a;
        }
        let off = self.data.len();
        for v in vals {
            self.data.extend_from_slice(&v.to_le_bytes());
        }
        let mut a = json!({"bufferView": self.view, "byteOffset": off, "componentType": gltf::FLOAT, "count": vals.len() / n, "type": ty});
        if minmax {
            let (mn, mx) = gltf::minmax_of(vals, n);
            a["min"] = json!(mn);
            a["max"] = json!(mx);
        }
        self.pending.push(a);
        let a = self.base_acc + self.pending.len() - 1;
        self.cache.insert(key, a);
        a
    }
    fn times(&mut self, t: &[f32]) -> usize {
        self.push(t, "SCALAR", 1, true)
    }
    fn finish(self, g: &mut Gltf) {
        if self.pending.is_empty() {
            return;
        }
        assert_eq!(g.views.len(), self.view);
        assert_eq!(g.accessors.len(), self.base_acc);
        g.view(&self.data, None);
        g.accessors.extend(self.pending);
    }
}

/// Make times strictly increasing (drops offending keys). Returns kept key indices.
fn clean_times(times: &[f32]) -> Vec<usize> {
    let mut keep = Vec::new();
    let mut last = f32::NEG_INFINITY;
    for (i, &t) in times.iter().enumerate() {
        if t > last && t >= 0.0 {
            keep.push(i);
            last = t;
        }
    }
    keep
}

fn add_animations(g: &mut Gltf, t: &Ttm, sk: &Skel, sets: &[(&str, &[mot::Motion])]) -> Vec<String> {
    let nb = t.bones.len();
    let bone_of = |slot: i16| -> Option<usize> {
        if slot < 0 {
            return None;
        }
        let b = *t.slot_map.get(slot as usize)?;
        if b >= 0 && (b as usize) < nb { Some(b as usize) } else { None }
    };
    // bones touched by any clip, per channel kind (for reset channels)
    let mut touched: [BTreeSet<usize>; 3] = Default::default();
    for (_, ms) in sets {
        for m in ms.iter() {
            for tr in &m.tracks {
                if let Some(b) = bone_of(tr.slot) {
                    let k = match tr.kind {
                        0x28 => 0,
                        0x21 => 1,
                        _ => 2,
                    };
                    touched[k].insert(b);
                }
            }
        }
    }
    let mut w = AnimWriter::new(g);
    let mut names = Vec::new();
    for (prefix, ms) in sets {
        for m in ms.iter() {
            let mut channels = Vec::new();
            let mut samplers = Vec::new();
            let mut done: [BTreeSet<usize>; 3] = Default::default();
            for tr in &m.tracks {
                let Some(b) = bone_of(tr.slot) else { continue };
                let keep = clean_times(&tr.times);
                if keep.is_empty() {
                    continue;
                }
                let bind = &sk.trs[b];
                let (path, k, ty, n, times, vals): (&str, usize, &str, usize, Vec<f32>, Vec<f32>) = match tr.kind {
                    0x28 => {
                        let qb = bind.rq_game;
                        let mk = |v: [f32; 4]| conv_q(qnorm(qmul(qb, key_quat(v))));
                        let mut ts = Vec::new();
                        let mut qs: Vec<Q> = Vec::new();
                        for (ii, &i) in keep.iter().enumerate() {
                            if ii > 0 {
                                // subdivide large rotations using the game's dir/twist lerp
                                let p = keep[ii - 1];
                                let (a, bq) = (mk(tr.vals[p]), mk(tr.vals[i]));
                                let ang = 2.0 * qdot(a, bq).abs().min(1.0).acos();
                                let steps = ((ang / 20f32.to_radians()).ceil() as usize).clamp(1, 8);
                                for s in 1..steps {
                                    let f = s as f32 / steps as f32;
                                    let v: [f32; 4] = std::array::from_fn(|c| tr.vals[p][c] + (tr.vals[i][c] - tr.vals[p][c]) * f);
                                    ts.push(tr.times[p] + (tr.times[i] - tr.times[p]) * f);
                                    qs.push(mk(v));
                                }
                            }
                            ts.push(tr.times[i]);
                            qs.push(mk(tr.vals[i]));
                        }
                        for i in 1..qs.len() {
                            if qdot(qs[i - 1], qs[i]) < 0.0 {
                                qs[i] = [-qs[i][0], -qs[i][1], -qs[i][2], -qs[i][3]];
                            }
                        }
                        ("rotation", 0, "VEC4", 4, ts, qs.into_iter().flatten().collect())
                    }
                    0x21 => {
                        let lm = &t.bones[b].local;
                        let vals = keep
                            .iter()
                            .flat_map(|&i| {
                                let d = tr.vals[i];
                                let off = ttm::xf_dir([d[0], d[1], d[2]], lm);
                                conv_p([off[0] + lm[3][0], off[1] + lm[3][1], off[2] + lm[3][2]])
                            })
                            .collect();
                        ("translation", 1, "VEC3", 3, keep.iter().map(|&i| tr.times[i]).collect(), vals)
                    }
                    0x22 => {
                        let vals = keep.iter().flat_map(|&i| [tr.vals[i][0], tr.vals[i][1], tr.vals[i][2]]).collect();
                        ("scale", 2, "VEC3", 3, keep.iter().map(|&i| tr.times[i]).collect(), vals)
                    }
                    _ => continue,
                };
                if !done[k].insert(b) {
                    continue; // duplicate channel for the same target
                }
                let ia = w.times(&times);
                let oa = w.push(&vals, ty, n, false);
                samplers.push(json!({"input": ia, "output": oa, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": sk.nodes[b], "path": path}}));
            }
            if channels.is_empty() {
                continue;
            }
            // reset bones animated by other clips back to bind pose
            for k in 0..3 {
                for &b in touched[k].difference(&done[k]) {
                    let bind = &sk.trs[b];
                    let (path, ty, n, v): (&str, &str, usize, Vec<f32>) = match k {
                        0 => ("rotation", "VEC4", 4, bind.r.to_vec()),
                        1 => ("translation", "VEC3", 3, bind.t.to_vec()),
                        _ => ("scale", "VEC3", 3, bind.s.to_vec()),
                    };
                    let ia = w.times(&[0.0]);
                    let oa = w.push(&v, ty, n, false);
                    samplers.push(json!({"input": ia, "output": oa, "interpolation": "LINEAR"}));
                    channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": sk.nodes[b], "path": path}}));
                }
            }
            // character clips ("mot"/"cmn") share one ID space; add the readable label
            let label = if *prefix == "mot" || *prefix == "cmn" { motnames::label(m.index as u32) } else { None };
            let name = match &label {
                Some(l) => format!("{prefix}{:03} {l}", m.index),
                None => format!("{prefix}{:03}", m.index),
            };
            let mut extras = json!({"duration": m.duration, "id": m.index});
            if let Some(l) = &label {
                extras["label"] = json!(l);
            }
            g.animations.push(json!({"name": name, "channels": channels, "samplers": samplers, "extras": extras}));
            names.push(name);
        }
    }
    w.finish(g);
    names
}

// ---------------------------------------------------------------------------------------------
// drivers

struct Built {
    glb: Vec<u8>,
    stats: Stats,
    bones: usize,
    anims: Vec<String>,
}

/// Face expression tables: 32 blocks of 13 records {dir xyz, twist deg, translation xyz, 0,
/// scale xyz, 0} (0x30 bytes, one per face slot 90..102), found in the human-form script
/// (0000.SEQ). Block 0 is the neutral face; the game blends the face bones toward a block
/// (SEQ op 0x14 sub 8/9 -> 0x18546c). Beast forms have no table and keep the template pose.
fn face_expressions(fs: &Files, ttm: &str) -> Option<Vec<Vec<[f32; 11]>>> {
    let stem = files::stem(ttm);
    if stem.len() == 4 && stem.as_bytes()[2] == b'1' {
        return None;
    }
    let d = fs.get(&files::join(files::parent(ttm), "0000.SEQ"))?;
    let f = |o: usize| f32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
    let ones = |o: usize| (0..3).all(|k| f(o + 0x20 + 4 * k) == 1.0);
    let sane_scale = |o: usize| (0..3).all(|k| (0.05..20.0).contains(&f(o + 0x20 + 4 * k)));
    let start = (0..d.len().saturating_sub(13 * 0x30)).step_by(4).find(|&o| (0..13).all(|i| ones(o + i * 0x30)))?;
    let mut out = Vec::new();
    while out.len() < 32 && start + (out.len() + 1) * 13 * 0x30 <= d.len() {
        let base = start + out.len() * 13 * 0x30;
        let mut blk = Vec::with_capacity(13);
        for i in 0..13 {
            let e = base + i * 0x30;
            // dir xyz, twist, translation xyz, pad, scale xyz
            let v: [f32; 11] = std::array::from_fn(|k| f(e + 4 * k));
            let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            if !v.iter().all(|x| x.is_finite()) || l2 < 1e-6 || !sane_scale(e) {
                break;
            }
            blk.push(v);
        }
        if blk.len() < 13 {
            break;
        }
        out.push(blk);
    }
    (!out.is_empty()).then_some(out)
}

/// Local matrix of a face bone posed with an expression record (as the engine: rotation and
/// translation pre-multiplied onto the template bind matrix).
fn face_local(orig: &M4, e: &[f32; 11]) -> M4 {
    let c = m3_from_q(key_quat([e[0], e[1], e[2], e[3]]));
    // row-vector: v * Scale * Rot + T (engine 0x16eb68: rotation from +0x70, scale +0x60, translation +0x50)
    let mut m = [[0f32; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = c[j][i] * e[8 + i];
        }
    }
    m[3] = [e[4], e[5], e[6], 1.0];
    ttm::mmul(&m, orig)
}

fn is_identity_expr(blk: &[[f32; 11]]) -> bool {
    blk.iter().enumerate().all(|(i, e)| {
        let l = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
        matches!(i, 7 | 10)
            || ((e[1] / l - 1.0).abs() < 1e-3 && e[3].abs() < 0.5 && e[4..7].iter().all(|x| x.abs() < 1e-3) && e[8..11].iter().all(|x| (x - 1.0).abs() < 1e-3))
    })
}

/// One clip per non-empty expression block ("face:NN"), holding the face bones in that pose.
/// The gallery plays these on top of a body clip.
fn add_face_clips(g: &mut Gltf, orig: &[ttm::Bone], sk: &Skel, exprs: &[Vec<[f32; 11]>]) -> Vec<String> {
    let mut w = AnimWriter::new(g);
    let mut names = Vec::new();
    for (k, blk) in exprs.iter().enumerate() {
        if k > 0 && is_identity_expr(blk) {
            continue;
        }
        let (mut channels, mut samplers) = (Vec::new(), Vec::new());
        for (b, bone) in orig.iter().enumerate() {
            let slot = bone.slot;
            if !(90..=102).contains(&slot) || slot == 97 || slot == 100 {
                continue;
            }
            let tr = trs_of(&face_local(&bone.local, &blk[(slot - 90) as usize]));
            let ia = w.times(&[0.0, 1.0]);
            for (path, ty, n, v) in [("rotation", "VEC4", 4, [tr.r, tr.r].concat()), ("translation", "VEC3", 3, [tr.t, tr.t].concat())] {
                let oa = w.push(&v, ty, n, false);
                samplers.push(json!({"input": ia, "output": oa, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": sk.nodes[b], "path": path}}));
            }
        }
        if channels.is_empty() {
            continue;
        }
        let name = format!("face:{k:02}");
        g.animations.push(json!({"name": name, "channels": channels, "samplers": samplers, "extras": {"duration": 1.0, "face": true}}));
        names.push(name);
    }
    w.finish(g);
    names
}

/// Apply the neutral expression to the face bones (eyeballs 97/100 are aimed by look-at code).
fn apply_face_expression(t: &mut Ttm, expr: &[[f32; 11]]) {
    let mut changed = false;
    for b in 0..t.bones.len() {
        let slot = t.bones[b].slot;
        if !(90..=102).contains(&slot) || slot == 97 || slot == 100 {
            continue;
        }
        t.bones[b].local = face_local(&t.bones[b].local, &expr[(slot - 90) as usize]);
        changed = true;
    }
    if changed {
        t.rebuild_world();
    }
}

fn build_single(fs: &Files, path: &str, motions: &[(&str, &[mot::Motion])], skinned: bool, unlit: bool, fx: bool, name: &str) -> Result<Option<Built>> {
    let d = fs.read(path)?;
    let mut t = Ttm::parse(d).with_context(|| format!("parse {path}"))?;
    let orig_bones = t.bones.clone();
    let exprs = if skinned && !t.bones.is_empty() { face_expressions(fs, path) } else { None };
    if let Some(e) = exprs.as_ref() {
        apply_face_expression(&mut t, &e[0]);
    }
    let texset = find_ti(fs, path).and_then(|p| load_texset(fs, &p));
    let mut g = Gltf::default();
    let mut stats = Stats::default();
    let mut tc = HashMap::new();
    let skinned = skinned && !t.bones.is_empty();
    let Some(mesh) = build_mesh(&mut g, &t, texset.as_ref(), &mut tc, &MeshOpts { skinned, unlit, fx }, name, &mut stats)? else {
        return Ok(None);
    };
    let mut anims = Vec::new();
    if skinned {
        let sk = add_skeleton(&mut g, &t);
        let skin = add_skin(&mut g, &t, &sk);
        g.nodes.push(json!({"name": name, "mesh": mesh, "skin": skin}));
        let mn = g.nodes.len() - 1;
        g.scene_roots = std::iter::once(mn).chain(sk.roots.iter().copied()).collect();
        if !motions.is_empty() {
            anims = add_animations(&mut g, &t, &sk, motions);
        }
        if let Some(e) = exprs.as_ref() {
            anims.extend(add_face_clips(&mut g, &orig_bones, &sk, e));
        }
    } else {
        g.nodes.push(json!({"name": name, "mesh": mesh}));
        g.scene_roots = vec![g.nodes.len() - 1];
    }
    Ok(Some(Built { glb: g.to_glb(), stats, bones: if skinned { t.bones.len() } else { 0 }, anims }))
}

fn load_motions(fs: &Files, path: &str) -> Vec<mot::Motion> {
    let Some(d) = fs.get(path) else { return Vec::new() };
    mot::parse(d).unwrap_or_else(|e| {
        eprintln!("[model] {path}: {e:#}");
        Vec::new()
    })
}

/// The `.TTM` files of `dir` as (stem, path), sorted.
fn ttm_files(fs: &Files, dir: &str) -> Vec<(String, String)> {
    fs.files_in(dir).into_iter().filter(|p| files::extension(p).eq_ignore_ascii_case("ttm")).map(|p| (files::stem(p).to_string(), p.to_string())).collect()
}

fn describe_chr(stem: &str) -> &'static str {
    match stem {
        "0000" => "human form",
        "0010" => "beast form",
        "0100" => "human form, costume 2",
        "0110" => "beast form, costume 2",
        "0200" => "human form, costume 3",
        "0210" => "beast form, costume 3",
        s if s.len() == 4 && s.starts_with('0') && (s.ends_with('1')) => "shadow / collision proxy",
        _ => "effect / prop",
    }
}

/// One fighter folder (`image00/CHR/<ch>`): every model, the main ones (each costume's human and beast form) with
/// the fighter's own and the common motions as clips.
pub fn convert_chr_dir(fs: &Files, o: &dyn Out, ch: &str, cmn: &[mot::Motion]) -> Vec<Asset> {
    let dir = format!("image00/CHR/{ch}");
    let own = load_motions(fs, &files::join(&dir, "0000.MOT"));
    let mut out = Vec::new();
    for (stem, path) in ttm_files(fs, &dir) {
        // every costume (0c00 human / 0c10 beast) shares the fighter's motion banks
        let b = stem.as_bytes();
        let main = ch != "CMN" && stem.len() == 4 && b[0] == b'0' && matches!(b[1], b'0'..=b'2') && matches!(b[2], b'0' | b'1') && b[3] == b'0';
        let mut sets: Vec<(&str, &[mot::Motion])> = Vec::new();
        if main {
            if !own.is_empty() {
                sets.push(("mot", &own));
            }
            if !cmn.is_empty() {
                sets.push(("cmn", cmn));
            }
        }
        let desc = describe_chr(&stem);
        let name = format!("{ch} {stem}");
        match build_single(fs, &path, &sets, true, false, desc == "effect / prop", &name) {
            Ok(Some(b)) => {
                let rel = format!("models/CHR/{ch}/{stem}.glb");
                if let Err(e) = o.put(&rel, &b.glb) {
                    eprintln!("[model] write {rel}: {e:#}");
                    continue;
                }
                out.push(Asset {
                    kind: "model".into(),
                    name: format!("{name} ({desc})"),
                    group: format!("CHR/{ch}"),
                    file: rel,
                    thumb: None,
                    source: format!("image00/CHR/{ch}/{stem}.TTM"),
                    meta: json!({
                        "vertices": b.stats.vertices, "triangles": b.stats.triangles, "bones": b.bones,
                        "animations": b.anims, "textures": b.stats.textures, "description": desc,
                    }),
                });
            }
            Ok(None) => {}
            Err(e) => eprintln!("[model] {path}: {e:#}"),
        }
    }
    out
}

/// Play a prop's clips back to back as one looping "ambient" motion (stage props cycle through
/// their idle clips). Every (slot, kind) channel gets hold keys at each clip's start and end so
/// values never interpolate across clip boundaries; channels a clip does not drive hold the rest pose.
fn chain_motions(ms: &[mot::Motion]) -> Option<mot::Motion> {
    let ms: Vec<&mot::Motion> = ms.iter().filter(|m| m.duration > 0.0 && !m.tracks.is_empty()).collect();
    if ms.is_empty() {
        return None;
    }
    let mut keys: BTreeSet<(i16, u8)> = BTreeSet::new();
    for m in &ms {
        for tr in &m.tracks {
            if tr.slot >= 0 && matches!(tr.kind, 0x21 | 0x22 | 0x28) {
                keys.insert((tr.slot, tr.kind));
            }
        }
    }
    let rest = |kind: u8| -> [f32; 4] {
        match kind {
            0x28 => [0.0, 1.0, 0.0, 0.0],
            0x22 => [1.0, 1.0, 1.0, 0.0],
            _ => [0.0; 4],
        }
    };
    let mut tracks = Vec::new();
    for &(slot, kind) in &keys {
        let (mut times, mut vals) = (Vec::new(), Vec::new());
        let mut off = 0f32;
        for m in &ms {
            let d = m.duration;
            match m.tracks.iter().find(|t| t.slot == slot && t.kind == kind && !t.times.is_empty()) {
                Some(tr) => {
                    let n = tr.times.len();
                    times.push(off);
                    vals.push(tr.vals[0]);
                    for i in 0..n {
                        let t = tr.times[i].clamp(0.0, d);
                        if t > 0.0 && t < d {
                            times.push(off + t);
                            vals.push(tr.vals[i]);
                        }
                    }
                    times.push(off + d);
                    vals.push(tr.vals[n - 1]);
                }
                None => {
                    times.extend([off, off + d]);
                    vals.extend([rest(kind), rest(kind)]);
                }
            }
            // tiny gap so the next clip's first key does not share the previous clip's last time
            off += d + 1.0 / 60.0;
        }
        tracks.push(mot::Track { kind, slot, times, vals });
    }
    let duration = ms.iter().map(|m| m.duration + 1.0 / 60.0).sum::<f32>();
    Some(mot::Motion { index: 0, duration, tracks })
}

/// Animated props the stage scripts spawn at fixed spots (STG/nnn/0100.SEQ). Each entry is
/// (model stem, game-space position, yaw in 1/65536 turns, uniform scale).
/// - 004 Sea Fortress deck crew, model 1003, scripts 0x3d60 / 0x3ed0 / 0x416c.
/// - 006 Silent Temple crows, model 0500 scaled x2 (op10.26), script 0x11c0 -> 0x1440:
///   variant 0 and 1 have fixed spots; variants 8..10 pick a random point in the box
///   x -6200..-6000, y -900..-700, z -2000..500, here spread evenly through that box.
fn script_props(st: &str) -> &'static [(&'static str, [f32; 3], u16, f32)] {
    match st {
        "004" => &[
            ("1003", [400.0, 0.0, 1200.0], 0x8000, 1.0),
            ("1003", [600.0, 0.0, 2000.0], 0, 1.0),
            ("1003", [-3000.0, 0.0, 1000.0], 0x3eee, 1.0),
        ],
        "006" => &[
            ("0500", [-355.0, -155.0, 1200.0], 0, 2.0),
            ("0500", [255.0, 25.0, 1200.0], 0, 2.0),
            ("0500", [-6200.0, -900.0, -2000.0], 0, 2.0),
            ("0500", [-6100.0, -800.0, -750.0], 0, 2.0),
            ("0500", [-6000.0, -700.0, 500.0], 0, 2.0),
        ],
        _ => &[],
    }
}

/// One stage folder (`image00/STG/<st>`): every part on its own, and the combined scene `stage.glb`.
pub fn convert_stg_dir(fs: &Files, o: &dyn Out, st: &str) -> Vec<Asset> {
    let dir = format!("image00/STG/{st}");
    let mut out = Vec::new();
    let files = ttm_files(fs, &dir);
    // individual files
    for (stem, path) in &files {
        let motions = load_motions(fs, &files::join(&dir, &format!("{stem}.MOT")));
        let sets: Vec<(&str, &[mot::Motion])> = if motions.is_empty() { vec![] } else { vec![("mot", &motions)] };
        let name = format!("STG {st} {stem}");
        match build_single(fs, path, &sets, !motions.is_empty(), true, false, &name) {
            Ok(Some(b)) => {
                let rel = format!("models/STG/{st}/{stem}.glb");
                if let Err(e) = o.put(&rel, &b.glb) {
                    eprintln!("[model] write {rel}: {e:#}");
                    continue;
                }
                out.push(Asset {
                    kind: "model".into(),
                    name: format!("{name} (stage part)"),
                    group: format!("STG/{st}"),
                    file: rel,
                    thumb: None,
                    source: format!("image00/STG/{st}/{stem}.TTM"),
                    meta: json!({
                        "vertices": b.stats.vertices, "triangles": b.stats.triangles, "bones": b.bones,
                        "animations": b.anims, "textures": b.stats.textures,
                    }),
                });
            }
            Ok(None) => {}
            Err(e) => eprintln!("[model] {path}: {e:#}"),
        }
    }
    // combined scene: all parts numbered below 1000 share one world space, except the
    // 03xx breakable wall/barrier templates and 04xx debris/glow templates, which sit at
    // the origin and are instanced around the ring by stage scripts at runtime.
    let mut g = Gltf::default();
    let mut stats = Stats::default();
    let mut children = Vec::new();
    let mut parts = Vec::new();
    let mut anims: Vec<String> = Vec::new();
    let mut extra_roots: Vec<usize> = Vec::new();
    let mut tis: HashMap<String, Option<TexSet>> = HashMap::new();
    for (stem, path) in &files {
        if stem.parse::<u32>().map_or(true, |n| n >= 1000 || (300..500).contains(&n)) {
            continue;
        }
        let Some(d) = fs.get(path) else { continue };
        let t = match Ttm::parse(d) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[model] {path}: {e:#}");
                continue;
            }
        };
        let tip = find_ti(fs, path);
        let ts = tip.as_ref().map(|p| tis.entry(p.clone()).or_insert_with(|| load_texset(fs, p)));
        let ts = ts.and_then(|o| o.as_ref());
        // texture cache is per TI file; keep separate caches per part (different TIs)
        let mut tc = HashMap::new();
        // animated props: world-placed ones (stage 001 dinosaurs) loop their clips in place;
        // templates at the origin (stage 006 crows) are spawned at random spots by the stage
        // script at runtime, so they are left out like the 03xx/04xx templates
        let motions = load_motions(fs, &files::join(&dir, &format!("{stem}.MOT")));
        if !motions.is_empty() && !t.bones.is_empty() {
            let c: Vec<[f32; 3]> = t.world.iter().map(|w| [w[3][0], w[3][1], w[3][2]]).collect();
            let far = c.iter().map(|p| (p[0] * p[0] + p[2] * p[2]).sqrt()).fold(0f32, f32::max);
            if far < 300.0 {
                continue;
            }
            let Some(chain) = chain_motions(&motions) else { continue };
            match build_mesh(&mut g, &t, ts, &mut tc, &MeshOpts { skinned: true, unlit: true, fx: false }, stem, &mut stats) {
                Ok(Some(m)) => {
                    let sk = add_skeleton(&mut g, &t);
                    let skin = add_skin(&mut g, &t, &sk);
                    // glTF wants skinned mesh nodes at the scene root
                    g.nodes.push(json!({"name": stem, "mesh": m, "skin": skin}));
                    extra_roots.push(g.nodes.len() - 1);
                    extra_roots.extend(sk.roots.iter().copied());
                    let prefix = format!("ambient:{stem}:");
                    anims.extend(add_animations(&mut g, &t, &sk, &[(prefix.as_str(), std::slice::from_ref(&chain))]));
                    parts.push(stem.clone());
                }
                Ok(None) => {}
                Err(e) => eprintln!("[model] {path}: {e:#}"),
            }
            continue;
        }
        match build_mesh(&mut g, &t, ts, &mut tc, &MeshOpts { skinned: false, unlit: true, fx: false }, stem, &mut stats) {
            Ok(Some(m)) => {
                g.nodes.push(json!({"name": stem, "mesh": m}));
                children.push(g.nodes.len() - 1);
                parts.push(stem.clone());
            }
            Ok(None) => {}
            Err(e) => eprintln!("[model] {path}: {e:#}"),
        }
    }
    // script-spawned animated props: one skinned instance per spawn point
    let mut by_stem: Vec<(&str, Vec<([f32; 3], u16, f32)>)> = Vec::new();
    for &(stem, pos, yaw, scale) in script_props(st) {
        match by_stem.iter_mut().find(|(s, _)| *s == stem) {
            Some((_, v)) => v.push((pos, yaw, scale)),
            None => by_stem.push((stem, vec![(pos, yaw, scale)])),
        }
    }
    for (stem, spots) in by_stem {
        let path = files::join(&dir, &format!("{stem}.TTM"));
        let Some(d) = fs.get(&path) else { continue };
        let Ok(t) = Ttm::parse(d) else { continue };
        let motions = load_motions(fs, &files::join(&dir, &format!("{stem}.MOT")));
        let Some(chain) = chain_motions(&motions) else { continue };
        let tip = find_ti(fs, &path);
        let ts = tip.as_ref().map(|p| tis.entry(p.clone()).or_insert_with(|| load_texset(fs, p)));
        let ts = ts.and_then(|o| o.as_ref());
        let mut tc = HashMap::new();
        let Ok(Some(mesh)) = build_mesh(&mut g, &t, ts, &mut tc, &MeshOpts { skinned: true, unlit: true, fx: false }, stem, &mut stats) else {
            continue;
        };
        for (k, (pos, yaw, scale)) in spots.into_iter().enumerate() {
            let sk = add_skeleton(&mut g, &t);
            let skin = add_skin(&mut g, &t, &sk);
            let rot = conv_q(qaxis([0.0, 1.0, 0.0], yaw as f32 / 65536.0 * std::f32::consts::TAU));
            g.nodes.push(json!({
                "name": format!("{stem}_spawn{k}"), "translation": conv_p(pos), "rotation": rot,
                "scale": [scale, scale, scale], "children": sk.roots,
            }));
            let place = g.nodes.len() - 1;
            g.nodes.push(json!({"name": format!("{stem}_{k}"), "mesh": mesh, "skin": skin}));
            extra_roots.push(g.nodes.len() - 1);
            extra_roots.push(place);
            let prefix = format!("ambient:{stem}#{k}:");
            anims.extend(add_animations(&mut g, &t, &sk, &[(prefix.as_str(), std::slice::from_ref(&chain))]));
            parts.push(format!("{stem}#{k}"));
        }
    }
    if !children.is_empty() {
        g.nodes.push(json!({"name": format!("STG_{st}"), "children": children}));
        g.scene_roots = std::iter::once(g.nodes.len() - 1).chain(extra_roots).collect();
        let rel = format!("models/STG/{st}/stage.glb");
        match o.put(&rel, &g.to_glb()) {
            Ok(()) => out.push(Asset {
                kind: "level".into(),
                name: format!("Stage {st}"),
                group: format!("STG/{st}"),
                file: rel,
                thumb: None,
                source: format!("image00/STG/{st}/*.TTM"),
                meta: json!({
                    "vertices": stats.vertices, "triangles": stats.triangles, "bones": 0,
                    "animations": anims, "textures": stats.textures, "parts": parts,
                }),
            }),
            Err(e) => eprintln!("[model] write {rel}: {e:#}"),
        }
    }
    out
}

/// The fighters' common motions (`image00/CHR/CMN/0000.MOT`), shared by every fighter's main models.
pub fn common_motions(fs: &Files) -> Vec<mot::Motion> {
    load_motions(fs, "image00/CHR/CMN/0000.MOT")
}

/// The fighter folders (`image00/CHR/*`, `CMN` included: its effect models) and stage folders (`image00/STG/*`).
pub fn folders(fs: &Files) -> (Vec<String>, Vec<String>) {
    (fs.subdirs("image00/CHR"), fs.subdirs("image00/STG"))
}

/// Every fighter and stage folder.
pub fn convert(fs: &Files, o: &dyn Out) -> Result<Vec<Asset>> {
    let cmn = common_motions(fs);
    let (chr, stg) = folders(fs);
    let jobs: Vec<(bool, String)> = chr.into_iter().map(|c| (true, c)).chain(stg.into_iter().map(|s| (false, s))).collect();
    let res = files::par_map(&jobs, |(is_chr, n)| if *is_chr { convert_chr_dir(fs, o, n, &cmn) } else { convert_stg_dir(fs, o, n) });
    Ok(res.into_iter().flatten().collect())
}
