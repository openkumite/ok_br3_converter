//! Minimal glTF 2.0 binary (.glb) builder.
use serde_json::{Value, json};

pub const ARRAY_BUFFER: u32 = 34962;
pub const ELEMENT_ARRAY_BUFFER: u32 = 34963;
pub const FLOAT: u32 = 5126;
pub const UNSIGNED_BYTE: u32 = 5121;
pub const UNSIGNED_SHORT: u32 = 5123;
pub const UNSIGNED_INT: u32 = 5125;

#[derive(Default)]
pub struct Gltf {
    pub bin: Vec<u8>,
    pub views: Vec<Value>,
    pub accessors: Vec<Value>,
    pub nodes: Vec<Value>,
    pub meshes: Vec<Value>,
    pub materials: Vec<Value>,
    pub textures: Vec<Value>,
    pub images: Vec<Value>,
    pub skins: Vec<Value>,
    pub animations: Vec<Value>,
    pub scene_roots: Vec<usize>,
    pub uses_unlit: bool,
}

fn pad4(v: &mut Vec<u8>, fill: u8) {
    while v.len() % 4 != 0 {
        v.push(fill);
    }
}

impl Gltf {
    /// Append raw bytes as a new bufferView (4-byte aligned). Returns view index.
    pub fn view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        pad4(&mut self.bin, 0);
        let off = self.bin.len();
        self.bin.extend_from_slice(data);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": data.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.views.len() - 1
    }

    pub fn accessor(&mut self, view: usize, byte_offset: usize, ctype: u32, count: usize, ty: &str) -> usize {
        let mut a = json!({"bufferView": view, "componentType": ctype, "count": count, "type": ty});
        if byte_offset > 0 {
            a["byteOffset"] = json!(byte_offset);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    pub fn f32_accessor(&mut self, data: &[f32], ncomp: usize, ty: &str, minmax: bool, target: Option<u32>) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        let v = self.view(&bytes, target);
        let a = self.accessor(v, 0, FLOAT, data.len() / ncomp, ty);
        if minmax {
            let (mn, mx) = minmax_of(data, ncomp);
            self.accessors[a]["min"] = json!(mn);
            self.accessors[a]["max"] = json!(mx);
        }
        a
    }

    pub fn u16_accessor(&mut self, data: &[u16], ncomp: usize, ty: &str, target: Option<u32>) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        let v = self.view(&bytes, target);
        self.accessor(v, 0, UNSIGNED_SHORT, data.len() / ncomp, ty)
    }

    pub fn u8_accessor_norm(&mut self, data: &[u8], ncomp: usize, ty: &str, target: Option<u32>) -> usize {
        let v = self.view(data, target);
        let a = self.accessor(v, 0, UNSIGNED_BYTE, data.len() / ncomp, ty);
        self.accessors[a]["normalized"] = json!(true);
        a
    }

    pub fn index_accessor(&mut self, idx: &[u32]) -> usize {
        let max = idx.iter().copied().max().unwrap_or(0);
        if max < 65535 {
            let d: Vec<u16> = idx.iter().map(|&i| i as u16).collect();
            self.u16_accessor(&d, 1, "SCALAR", Some(ELEMENT_ARRAY_BUFFER))
        } else {
            let bytes: Vec<u8> = idx.iter().flat_map(|f| f.to_le_bytes()).collect();
            let v = self.view(&bytes, Some(ELEMENT_ARRAY_BUFFER));
            self.accessor(v, 0, UNSIGNED_INT, idx.len(), "SCALAR")
        }
    }

    /// Embed a PNG; returns texture index.
    pub fn png_texture(&mut self, png: &[u8], name: &str) -> usize {
        let v = self.view(png, None);
        self.images.push(json!({"bufferView": v, "mimeType": "image/png", "name": name}));
        self.textures.push(json!({"source": self.images.len() - 1, "sampler": 0}));
        self.textures.len() - 1
    }

    /// Same image as `tex` with another sampler (0 = linear, 1 = nearest magnification).
    pub fn texture_with_sampler(&mut self, tex: usize, sampler: usize) -> usize {
        let mut t = self.textures[tex].clone();
        t["sampler"] = json!(sampler);
        self.textures.push(t);
        self.textures.len() - 1
    }

    pub fn to_glb(&self) -> Vec<u8> {
        let mut doc = json!({
            "asset": {"version": "2.0", "generator": "br3conv"},
            "scene": 0,
            "scenes": [{"nodes": self.scene_roots}],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "accessors": self.accessors,
            "bufferViews": self.views,
            "buffers": [{"byteLength": self.bin.len().next_multiple_of(4)}],
        });
        let o = doc.as_object_mut().unwrap();
        if !self.materials.is_empty() {
            o.insert("materials".into(), json!(self.materials));
        }
        if !self.textures.is_empty() {
            o.insert("textures".into(), json!(self.textures));
            o.insert("images".into(), json!(self.images));
            o.insert(
                "samplers".into(),
                json!([
                    {"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497},
                    {"magFilter": 9728, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}
                ]),
            );
        }
        if !self.skins.is_empty() {
            o.insert("skins".into(), json!(self.skins));
        }
        if !self.animations.is_empty() {
            o.insert("animations".into(), json!(self.animations));
        }
        if self.uses_unlit {
            o.insert("extensionsUsed".into(), json!(["KHR_materials_unlit"]));
        }
        if self.meshes.is_empty() {
            o.remove("meshes");
        }
        if self.accessors.is_empty() {
            o.remove("accessors");
            o.remove("bufferViews");
            o.remove("buffers");
        }
        let mut js = serde_json::to_vec(&doc).unwrap();
        pad4(&mut js, b' ');
        let mut bin = self.bin.clone();
        pad4(&mut bin, 0);
        let has_bin = !bin.is_empty();
        let total = 12 + 8 + js.len() + if has_bin { 8 + bin.len() } else { 0 };
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(js.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&js);
        if has_bin {
            out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
            out.extend_from_slice(b"BIN\0");
            out.extend_from_slice(&bin);
        }
        out
    }
}

pub fn minmax_of(data: &[f32], ncomp: usize) -> (Vec<f32>, Vec<f32>) {
    let mut mn = vec![f32::INFINITY; ncomp];
    let mut mx = vec![f32::NEG_INFINITY; ncomp];
    for c in data.chunks_exact(ncomp) {
        for k in 0..ncomp {
            mn[k] = mn[k].min(c[k]);
            mx[k] = mx[k].max(c[k]);
        }
    }
    if data.is_empty() {
        return (vec![0.0; ncomp], vec![0.0; ncomp]);
    }
    (mn, mx)
}

/// Encode RGBA8 as PNG.
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header()?;
        wr.write_image_data(rgba)?;
    }
    Ok(out)
}
