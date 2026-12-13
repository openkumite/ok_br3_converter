//! Minimal glTF 2.0 binary (.glb) builder: one buffer, accessors, embedded PNG images.
use serde_json::{Value, json};

pub const FLOAT: u32 = 5126;
pub const UINT16: u32 = 5123;
pub const UINT32: u32 = 5125;
pub const ARRAY_BUFFER: u32 = 34962;
pub const ELEMENT_ARRAY_BUFFER: u32 = 34963;

#[derive(Default)]
pub struct Glb {
    pub bin: Vec<u8>,
    pub views: Vec<Value>,
    pub accessors: Vec<Value>,
    pub images: Vec<Value>,
}

impl Glb {
    fn align(&mut self) {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
    }

    pub fn view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        self.align();
        let off = self.bin.len();
        self.bin.extend_from_slice(data);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": data.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.views.len() - 1
    }

    /// Add a float accessor of `comps` components per element (VEC2/VEC3/VEC4/SCALAR).
    pub fn floats(&mut self, data: &[f32], comps: usize, target: Option<u32>, minmax: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let ty = match comps {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            _ => "VEC4",
        };
        let count = data.len() / comps;
        let mut a = json!({"bufferView": view, "componentType": FLOAT, "count": count, "type": ty});
        if minmax && count > 0 {
            let mut mn = vec![f32::INFINITY; comps];
            let mut mx = vec![f32::NEG_INFINITY; comps];
            for c in data.chunks_exact(comps) {
                for k in 0..comps {
                    mn[k] = mn[k].min(c[k]);
                    mx[k] = mx[k].max(c[k]);
                }
            }
            a["min"] = json!(mn);
            a["max"] = json!(mx);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    pub fn indices(&mut self, idx: &[u32]) -> usize {
        let max = idx.iter().copied().max().unwrap_or(0);
        let (bytes, ct): (Vec<u8>, u32) = if max < 65535 {
            (idx.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect(), UINT16)
        } else {
            (idx.iter().flat_map(|&i| i.to_le_bytes()).collect(), UINT32)
        };
        let view = self.view(&bytes, Some(ELEMENT_ARRAY_BUFFER));
        self.accessors.push(json!({"bufferView": view, "componentType": ct, "count": idx.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }

    pub fn png_image(&mut self, png: &[u8], name: &str) -> usize {
        let view = self.view(png, None);
        self.images.push(json!({"bufferView": view, "mimeType": "image/png", "name": name}));
        self.images.len() - 1
    }

    /// Serialise. `doc` holds everything except buffers/bufferViews/accessors/images.
    pub fn finish(mut self, mut doc: Value) -> Vec<u8> {
        self.align();
        doc["asset"] = json!({"version": "2.0", "generator": "br3conv misc"});
        doc["buffers"] = json!([{"byteLength": self.bin.len()}]);
        doc["bufferViews"] = Value::Array(self.views);
        doc["accessors"] = Value::Array(self.accessors);
        if !self.images.is_empty() {
            doc["images"] = Value::Array(self.images);
        }
        let mut js = serde_json::to_vec(&doc).unwrap();
        while js.len() % 4 != 0 {
            js.push(b' ');
        }
        let total = 12 + 8 + js.len() + 8 + self.bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(js.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&js);
        out.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&self.bin);
        out
    }
}

/// Encode an 8-bit PNG (RGBA when `channels` = 4, gray+alpha when 2, gray when 1) into memory.
pub fn encode_png(w: u32, h: u32, channels: u8, data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(match channels {
            1 => png::ColorType::Grayscale,
            2 => png::ColorType::GrayscaleAlpha,
            3 => png::ColorType::Rgb,
            _ => png::ColorType::Rgba,
        });
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header()?;
        wr.write_image_data(data)?;
        wr.finish()?;
    }
    Ok(out)
}
