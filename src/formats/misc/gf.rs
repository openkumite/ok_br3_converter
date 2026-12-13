//! `CMN/SCExxIyy.GF`: Sony system font bitmaps (loaded by the game as cmn/sce20i22.gf and
//! cmn/sce24i26.gf). Headerless: 94 x 94 = 8836 glyph cells in JIS X 0208 order
//! (ku/ten grid), each cell `yy` x `yy` pixels at 4 bits per pixel, low nibble = left pixel.
//! The `xx` in the name is the nominal glyph size and `yy` the cell size.
use super::glb::encode_png;
use anyhow::{Result, ensure};

pub const GRID: usize = 94;

pub struct Font {
    pub cell: usize,
    pub glyphs: usize,
    pub atlas_png: Vec<u8>,
    pub atlas_w: usize,
    pub thumb_png: Vec<u8>,
    pub used_glyphs: usize,
}

fn glyph_px(d: &[u8], cell: usize, bpg: usize, idx: usize, x: usize, y: usize) -> u8 {
    let bpr = bpg / cell;
    let o = idx * bpg + y * bpr + x / 2;
    let b = d.get(o).copied().unwrap_or(0);
    let v = if x & 1 == 0 { b & 15 } else { b >> 4 };
    v * 17
}

pub fn convert(d: &[u8], cell: usize) -> Result<Font> {
    let glyphs = GRID * GRID;
    ensure!(d.len() % glyphs == 0, "font size {} is not a multiple of {glyphs} glyphs", d.len());
    let bpg = d.len() / glyphs;
    ensure!(bpg % cell == 0 && (bpg / cell) * 2 >= cell, "unexpected glyph stride {bpg} for cell {cell}");

    // full atlas: white glyphs, alpha = coverage
    let aw = GRID * cell;
    let mut la = vec![0u8; aw * aw * 2];
    let mut used = 0;
    for g in 0..glyphs {
        let (gx, gy) = ((g % GRID) * cell, (g / GRID) * cell);
        let mut any = false;
        for y in 0..cell {
            for x in 0..cell {
                let a = glyph_px(d, cell, bpg, g, x, y);
                if a != 0 {
                    any = true;
                }
                let o = ((gy + y) * aw + gx + x) * 2;
                la[o] = 255;
                la[o + 1] = a;
            }
        }
        used += any as usize;
    }
    let atlas_png = encode_png(aw as u32, aw as u32, 2, &la)?;

    // thumbnail: digits/latin (JIS row 3), hiragana (row 4), katakana (row 5), kanji (row 16),
    // drawn light-on-dark so it reads well as a card preview
    let picks: Vec<usize> = (2 * GRID + 15..2 * GRID + 31)
        .chain(2 * GRID + 32..2 * GRID + 48)
        .chain((0..16).map(|i| 3 * GRID + 1 + 2 * i))
        .chain((0..16).map(|i| 4 * GRID + 1 + 2 * i))
        .chain(15 * GRID..15 * GRID + 16)
        .collect();
    let cols = 16;
    let rows = picks.len().div_ceil(cols);
    let pad = 2;
    let (tw, th) = (cols * (cell + pad) + pad, rows * (cell + pad) + pad);
    let mut rgb = vec![0u8; tw * th * 3];
    for p in rgb.chunks_exact_mut(3) {
        p.copy_from_slice(&[0x16, 0x1a, 0x22]);
    }
    for (k, &g) in picks.iter().enumerate() {
        let (ox, oy) = (pad + (k % cols) * (cell + pad), pad + (k / cols) * (cell + pad));
        for y in 0..cell {
            for x in 0..cell {
                let a = glyph_px(d, cell, bpg, g, x, y) as u32;
                let o = ((oy + y) * tw + ox + x) * 3;
                for c in 0..3 {
                    let bg = rgb[o + c] as u32;
                    rgb[o + c] = ((bg * (255 - a) + 0xf0 * a) / 255) as u8;
                }
            }
        }
    }
    let thumb_png = encode_png(tw as u32, th as u32, 3, &rgb)?;
    Ok(Font { cell, glyphs, atlas_png, atlas_w: aw, thumb_png, used_glyphs: used })
}
