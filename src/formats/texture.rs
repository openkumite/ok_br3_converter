//! Bloody Roar 3 `.TI` texture container (PS2 GS textures).
//!
//! Layout (all little endian):
//! ```text
//! 0x00 u32 header size (always 0x10)
//! 0x04 u16 clut_count
//! 0x06 u16 image_count
//! 0x08 u32 data_start (absolute; all data offsets below are relative to it)
//! 0x0C u32 0
//! 0x10 clut_count x 16-byte CLUT entries:
//!        u32 unused/vram hint, u16 0, u16 kind (1 = 256 x RGBA32 = 0x400 bytes,
//!        0 = 16 x RGBA32 = 0x40 bytes), u32 data offset, u32 0
//!      image_count x 16-byte image entries:
//!        u16 vram block hint, u16 width, u16 height, u16 format,
//!        u32 data offset, u16 clut index (0xFFFF = none), u16 TBW (buffer width / 64)
//! ```
//! Format low nibble: 0 = PSMT4 (4bpp, low nibble first), 1 = PSMT8, 3 = PSMCT24 (RGB),
//! 4 = PSMCT32 (RGBA). High nibble is a blend/alpha mode flag (0 = opaque).
//! Pixel data is linear (not GS-swizzled). 256-colour CLUTs use the CSM1 layout
//! (entries 8-15 and 16-23 swapped in each 32-entry block). Alpha is PS2 style
//! 0..0x80 and is scaled to 0..255; 32-bit direct-colour textures whose alpha
//! exceeds 0x80 already store full 8-bit alpha and are kept as is.

#[cfg(feature = "cli")]
use crate::asset::{Asset, Ctx};
use anyhow::{Context, Result, bail, ensure};
#[cfg(feature = "cli")]
use rayon::prelude::*;
#[cfg(feature = "cli")]
use std::path::{Path, PathBuf};

/// One decoded picture inside a .TI file (RGBA8, row-major, top-left origin).
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decoded image plus its header metadata.
#[derive(Debug, Clone)]
pub struct TiImage {
    pub image: DecodedImage,
    /// Raw format field from the header.
    pub format_code: u16,
    /// Human-readable pixel format ("PSMT4", "PSMT8", "PSMCT24", "PSMCT32").
    pub format: &'static str,
    /// CLUT index used (None for direct colour).
    pub clut: Option<u16>,
}

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).context("truncated TI header")
}
fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).context("truncated TI header")
}

#[inline]
fn ps2_alpha(a: u8) -> u8 {
    (a as u32 * 255 / 128).min(255) as u8
}

/// PUBLIC API used by model.rs: decode every image in a .TI file, in file order.
pub fn decode_ti(data: &[u8]) -> Result<Vec<DecodedImage>> {
    Ok(decode_ti_full(data)?.into_iter().map(|t| t.image).collect())
}

/// Decode every image with metadata.
pub fn decode_ti_full(d: &[u8]) -> Result<Vec<TiImage>> {
    ensure!(u32_at(d, 0)? == 0x10, "not a TI file (bad header size)");
    let nclut = u16_at(d, 4)? as usize;
    let nimg = u16_at(d, 6)? as usize;
    let ds = u32_at(d, 8)? as usize;
    let img_tab = 0x10 + 16 * nclut;
    let mut out = Vec::with_capacity(nimg);
    for i in 0..nimg {
        let e = img_tab + 16 * i;
        let w = u16_at(d, e + 2)? as usize;
        let h = u16_at(d, e + 4)? as usize;
        let fmt = u16_at(d, e + 6)?;
        let off = ds + u32_at(d, e + 8)? as usize;
        let ci = u16_at(d, e + 12)?;
        let n = w * h;
        let mut rgba = vec![0u8; n * 4];
        let (name, clut) = match fmt & 0xF {
            t @ (0 | 1) => {
                ensure!((ci as usize) < nclut, "image {i}: CLUT index {ci} out of range");
                let ce = 0x10 + 16 * ci as usize;
                let co = ds + u32_at(d, ce + 8)? as usize;
                let ncol = if t == 1 { 256 } else { 16 };
                let raw = d.get(co..co + ncol * 4).context("CLUT out of bounds")?;
                let mut pal = vec![[0u8; 4]; ncol];
                for (k, p) in pal.iter_mut().enumerate() {
                    // CSM1 swizzle for 256-colour palettes
                    let s = if ncol == 256 { (k & !0x18) | ((k & 8) << 1) | ((k & 0x10) >> 1) } else { k };
                    let c = &raw[s * 4..s * 4 + 4];
                    *p = [c[0], c[1], c[2], ps2_alpha(c[3])];
                }
                if t == 1 {
                    let px = d.get(off..off + n).context("pixel data out of bounds")?;
                    for (j, &idx) in px.iter().enumerate() {
                        rgba[j * 4..j * 4 + 4].copy_from_slice(&pal[idx as usize]);
                    }
                    ("PSMT8", Some(ci))
                } else {
                    let px = d.get(off..off + n.div_ceil(2)).context("pixel data out of bounds")?;
                    for j in 0..n {
                        let idx = (px[j / 2] >> ((j & 1) * 4)) & 0xF;
                        rgba[j * 4..j * 4 + 4].copy_from_slice(&pal[idx as usize]);
                    }
                    ("PSMT4", Some(ci))
                }
            }
            3 => {
                let px = d.get(off..off + n * 3).context("pixel data out of bounds")?;
                for j in 0..n {
                    rgba[j * 4..j * 4 + 3].copy_from_slice(&px[j * 3..j * 3 + 3]);
                    rgba[j * 4 + 3] = 255;
                }
                ("PSMCT24", None)
            }
            4 => {
                let px = d.get(off..off + n * 4).context("pixel data out of bounds")?;
                let full = px.chunks_exact(4).any(|c| c[3] > 0x80);
                for (j, c) in px.chunks_exact(4).enumerate() {
                    let a = if full { c[3] } else { ps2_alpha(c[3]) };
                    rgba[j * 4..j * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], a]);
                }
                ("PSMCT32", None)
            }
            _ => bail!("image {i}: unknown pixel format {fmt:#x}"),
        };
        out.push(TiImage {
            image: DecodedImage { width: w as u32, height: h as u32, rgba },
            format_code: fmt,
            format: name,
            clut,
        });
    }
    Ok(out)
}

/// Write an RGBA8 PNG.
#[cfg(feature = "cli")]
pub fn write_png(path: &Path, img: &DecodedImage) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(f, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header()?;
    w.write_image_data(&img.rgba)?;
    w.finish()?;
    Ok(())
}

#[cfg(feature = "cli")]
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ti")) {
                out.push(p);
            }
        }
    }
}

#[cfg(feature = "cli")]
fn convert_one(ctx: &Ctx, root: &Path, path: &Path) -> Result<Vec<Asset>> {
    let rel = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
    let data = std::fs::read(path)?;
    let imgs = decode_ti_full(&data).with_context(|| rel.clone())?;
    let group = rel.rsplit_once('/').map(|(g, _)| g.to_string()).unwrap_or_default();
    let stem = rel.strip_suffix(".TI").or_else(|| rel.strip_suffix(".ti")).unwrap_or(&rel).to_string();
    let base_name = stem.rsplit('/').next().unwrap_or(&stem).to_string();
    let single = imgs.len() == 1;
    let mut assets = Vec::with_capacity(imgs.len());
    for (i, t) in imgs.iter().enumerate() {
        let (file, name) = if single {
            (format!("images/{stem}.png"), base_name.clone())
        } else {
            (format!("images/{stem}/{i}.png"), format!("{base_name} #{i}"))
        };
        write_png(&ctx.out.join(&file), &t.image)?;
        assets.push(Asset {
            kind: "image".into(),
            name,
            group: group.clone(),
            file: file.clone(),
            thumb: Some(file),
            source: format!("image00/{rel}"),
            meta: serde_json::json!({
                "width": t.image.width,
                "height": t.image.height,
                "format": t.format,
                "format_code": format!("{:#04x}", t.format_code),
                "clut": t.clut,
                "index": i,
                "count": imgs.len(),
            }),
        });
    }
    Ok(assets)
}

#[cfg(feature = "cli")]
pub fn convert(ctx: &Ctx) -> Result<Vec<Asset>> {
    let root = ctx.image00();
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    let results: Vec<_> = files.par_iter().map(|p| convert_one(ctx, &root, p)).collect();
    let mut assets = Vec::new();
    for (p, r) in files.iter().zip(results) {
        match r {
            Ok(v) => assets.extend(v),
            Err(e) => eprintln!("[texture] {}: {e:#}", p.display()),
        }
    }
    Ok(assets)
}
