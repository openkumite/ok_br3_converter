//! PS2 memory-card icon (`*.ICO`, standard Sony icon.sys model format).
//!
//! ```text
//! u32 0x00010000, u32 shape_count, u32 texture_type, f32 1.0, u32 vertex_count
//! vertex_count x { shape_count x (s16 x,y,z,w) ; s16 nx,ny,nz,w ; s16 u,v ; u8 r,g,b,a }
//! animation: u32 id(1), u32 frame_length, f32 speed, u32 play_offset, u32 frame_count,
//!            frame_count x { u32 shape, u32 key_count, key_count x (f32 time, f32 value) }
//! texture:   128x128 A1B5G5R5; when texture_type & 8 it is RLE compressed:
//!            u32 size, then u16 codes (< 0xff00: repeat next u16 `code` times, else copy 0x10000-code u16s)
//! ```
//! Coordinates and UVs are 4.12 fixed point. Vertices form a plain triangle list.
use super::glb::{self, ARRAY_BUFFER, Glb};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub struct Icon {
    pub shapes: usize,
    pub tex_type: u32,
    pub verts: usize,
    pub glb: Vec<u8>,
    pub tex_png: Vec<u8>,
    pub frame_length: u32,
    pub anim_speed: f32,
    pub frames: Vec<Value>,
}

fn rd16(d: &[u8], o: usize) -> Result<i16> {
    d.get(o..o + 2).map(|b| i16::from_le_bytes([b[0], b[1]])).context("truncated icon")
}
fn rd32(d: &[u8], o: usize) -> Result<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).context("truncated icon")
}

pub fn convert(d: &[u8], name: &str) -> Result<Icon> {
    ensure!(rd32(d, 0)? == 0x0001_0000, "not a PS2 icon (bad magic)");
    let shapes = rd32(d, 4)? as usize;
    let tex_type = rd32(d, 8)?;
    let nv = rd32(d, 16)? as usize;
    ensure!((1..=16).contains(&shapes) && nv < 100_000, "implausible icon header");
    let stride = 8 * shapes + 16;
    let vbase = 20;
    ensure!(vbase + nv * stride <= d.len(), "vertex data truncated");

    let fx = |v: i16| v as f32 / 4096.0;
    let mut pos: Vec<Vec<f32>> = vec![Vec::with_capacity(nv * 3); shapes];
    let mut nrm = Vec::with_capacity(nv * 3);
    let mut uv = Vec::with_capacity(nv * 2);
    let mut col = Vec::with_capacity(nv * 4);
    for i in 0..nv {
        let o = vbase + i * stride;
        for (s, p) in pos.iter_mut().enumerate() {
            let q = o + 8 * s;
            // PS2 icon space is Y-down; rotate 180 degrees about X for glTF (Y-up), keeping handedness.
            p.extend_from_slice(&[fx(rd16(d, q)?), -fx(rd16(d, q + 2)?), -fx(rd16(d, q + 4)?)]);
        }
        let q = o + 8 * shapes;
        let (nx, ny, nz) = (fx(rd16(d, q)?), -fx(rd16(d, q + 2)?), -fx(rd16(d, q + 4)?));
        let l = (nx * nx + ny * ny + nz * nz).sqrt();
        if l > 1e-6 { nrm.extend_from_slice(&[nx / l, ny / l, nz / l]) } else { nrm.extend_from_slice(&[0.0, 1.0, 0.0]) }
        uv.extend_from_slice(&[fx(rd16(d, q + 8)?), fx(rd16(d, q + 10)?)]);
        let c = &d[q + 12..q + 16];
        // PS2 colour: 0x80 = 1.0
        col.extend(c.iter().map(|&v| (v as f32 / 128.0).min(1.0)));
    }

    // animation section
    let mut p = vbase + nv * stride;
    let mut frames = Vec::new();
    let (mut frame_length, mut anim_speed) = (0, 1.0);
    if rd32(d, p).unwrap_or(0) == 1 {
        frame_length = rd32(d, p + 4)?;
        anim_speed = f32::from_bits(rd32(d, p + 8)?);
        let nframes = rd32(d, p + 16)? as usize;
        p += 20;
        for _ in 0..nframes.min(256) {
            let shape = rd32(d, p)?;
            let nk = rd32(d, p + 4)? as usize;
            p += 8;
            let mut keys = Vec::new();
            for _ in 0..nk.min(4096) {
                keys.push(json!([f32::from_bits(rd32(d, p)?), f32::from_bits(rd32(d, p + 4)?)]));
                p += 8;
            }
            frames.push(json!({"shape": shape, "keys": keys}));
        }
    }

    // texture
    let mut px: Vec<u16> = Vec::with_capacity(128 * 128);
    if tex_type & 8 != 0 {
        let size = rd32(d, p)? as usize;
        let mut q = p + 4;
        let end = (q + size).min(d.len());
        while q + 2 <= end && px.len() < 128 * 128 {
            let code = rd16(d, q)? as u16;
            q += 2;
            if code < 0xff00 {
                let v = rd16(d, q)? as u16;
                q += 2;
                px.extend(std::iter::repeat_n(v, code as usize));
            } else {
                for _ in 0..(0x10000 - code as u32) {
                    px.push(rd16(d, q)? as u16);
                    q += 2;
                }
            }
        }
    } else {
        // uncompressed texture is the last 32 KiB of the file
        let start = d.len().checked_sub(0x8000).context("texture missing")?;
        px = d[start..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    }
    px.resize(128 * 128, 0);
    let mut rgba = Vec::with_capacity(128 * 128 * 4);
    let x5 = |v: u16| ((v as u32 * 255 + 15) / 31) as u8;
    for &c in &px {
        rgba.extend_from_slice(&[x5(c & 31), x5((c >> 5) & 31), x5((c >> 10) & 31), 255]);
    }
    let tex_png = glb::encode_png(128, 128, 4, &rgba)?;

    // glTF
    let mut g = Glb::default();
    let a_pos = g.floats(&pos[0], 3, Some(ARRAY_BUFFER), true);
    let a_nrm = g.floats(&nrm, 3, Some(ARRAY_BUFFER), false);
    let a_uv = g.floats(&uv, 2, Some(ARRAY_BUFFER), false);
    let a_col = g.floats(&col, 4, Some(ARRAY_BUFFER), false);
    let mut targets = Vec::new();
    for s in pos.iter().skip(1) {
        let delta: Vec<f32> = s.iter().zip(&pos[0]).map(|(a, b)| a - b).collect();
        let a = g.floats(&delta, 3, Some(ARRAY_BUFFER), true);
        targets.push(json!({"POSITION": a}));
    }
    let img = g.png_image(&tex_png, &format!("{name}_texture"));
    let mut prim = json!({
        "attributes": {"POSITION": a_pos, "NORMAL": a_nrm, "TEXCOORD_0": a_uv, "COLOR_0": a_col},
        "material": 0, "mode": 4
    });
    let mut mesh = json!({"name": name, "primitives": []});
    if !targets.is_empty() {
        prim["targets"] = json!(targets);
        mesh["weights"] = json!(vec![0.0; targets.len()]);
    }
    mesh["primitives"] = json!([prim]);
    let mut doc = json!({
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": name, "mesh": 0}],
        "meshes": [mesh],
        "materials": [{
            "name": format!("{name}_mat"),
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 1.0},
            "doubleSided": true
        }],
        "textures": [{"source": img, "sampler": 0}],
        "samplers": [{"magFilter": 9729, "minFilter": 9729}],
    });
    // Morph animation (only when the icon has extra shapes): one weight track per frame key list.
    if shapes > 1 && !frames.is_empty() {
        let fps = 60.0 * anim_speed.max(0.01);
        let mut times = Vec::new();
        let mut weights = Vec::new();
        let n = shapes - 1;
        let len = frame_length.max(1);
        for f in 0..=len {
            times.push(f as f32 / fps);
            // shape blend: position within the cycle selects between consecutive shapes
            let t = f as f32 / len as f32 * (shapes as f32 - 1.0);
            for s in 1..shapes {
                let w = (1.0 - (t - s as f32).abs()).clamp(0.0, 1.0);
                weights.push(w);
            }
        }
        let at = g.floats(&times, 1, None, true);
        let aw = g.floats(&weights, 1, None, false);
        let _ = n;
        doc["animations"] = json!([{
            "name": "morph",
            "samplers": [{"input": at, "output": aw, "interpolation": "LINEAR"}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]
        }]);
    }
    let glb = g.finish(doc);
    Ok(Icon { shapes, tex_type, verts: nv, glb, tex_png, frame_length, anim_speed, frames })
}
