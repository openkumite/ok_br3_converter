//! The CLI's gallery entries of the misc formats (feature `cli`).
use crate::asset::{Asset, Ctx};
use anyhow::{Context, Result};
use rayon::prelude::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, ext, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

fn write(out: &Path, file: &str, data: &[u8]) -> Result<()> {
    let p = out.join(file);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(&p, data).with_context(|| p.display().to_string())
}

fn group_of(rel: &str) -> String {
    rel.rsplit_once('/').map(|(g, _)| g.to_string()).unwrap_or_else(|| "root".into())
}

fn seq_assets(ctx: &Ctx) -> Vec<Asset> {
    let root = ctx.image00();
    let mut files = Vec::new();
    walk(&root, "seq", &mut files);
    files.sort();
    let res: Vec<Result<Asset>> = files
        .par_iter()
        .map(|p| {
            let r = rel(&root, p);
            let d = fs::read(p)?;
            let doc = super::seq::dump(&d, &format!("image00/{r}"));
            let file = format!("data/{r}.json");
            write(&ctx.out, &file, serde_json::to_string_pretty(&doc)?.as_bytes())?;
            let s = &doc["summary"];
            let stem = r.rsplit('/').next().unwrap_or(&r).trim_end_matches(".SEQ").to_string();
            let role = match (r.split('/').next().unwrap_or(""), stem.as_str()) {
                ("CHR", "0000") => "character script",
                ("CHR", "0010") => "character control script",
                ("CHR", "1000") => "character effect script",
                ("STG", "0000") => "stage script",
                ("STG", "0100") => "stage field effect script",
                ("ISSHIKI", _) => "menu script",
                _ => "script",
            };
            Ok(Asset {
                kind: "other".into(),
                name: format!("{stem}.SEQ ({role})"),
                group: group_of(&r),
                file,
                thumb: None,
                source: format!("image00/{r}"),
                meta: json!({
                    "format": "SEQ bytecode script",
                    "size": d.len(),
                    "verified_code_bytes": s["verified_code_bytes"],
                    "unverified_code_bytes": s["unverified_code_bytes"],
                    "data_bytes": s["data_bytes"],
                    "strings": s["strings"].as_array().map(|a| a.len()).unwrap_or(0),
                    "file_references": s["file_references"],
                }),
            })
        })
        .collect();
    let mut v = Vec::new();
    for (p, r) in files.iter().zip(res) {
        match r {
            Ok(a) => v.push(a),
            Err(e) => eprintln!("[misc] {}: {e:#}", p.display()),
        }
    }
    v
}

fn ico_assets(ctx: &Ctx) -> Vec<Asset> {
    let root = ctx.image00();
    let mut files = Vec::new();
    walk(&root, "ico", &mut files);
    files.sort();
    let mut v = Vec::new();
    for p in files {
        let r = rel(&root, &p);
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let res = (|| -> Result<Vec<Asset>> {
            let d = fs::read(&p)?;
            let icon = super::ico::convert(&d, &stem)?;
            let gfile = format!("models/icons/{stem}.glb");
            let tfile = format!("images/icons/{stem}.png");
            write(&ctx.out, &gfile, &icon.glb)?;
            write(&ctx.out, &tfile, &icon.tex_png)?;
            let meta = json!({
                "format": "PS2 memory card icon",
                "vertices": icon.verts,
                "triangles": icon.verts / 3,
                "shapes": icon.shapes,
                "texture_type": icon.tex_type,
                "texture": tfile,
                "frame_length": icon.frame_length,
                "anim_speed": icon.anim_speed,
                "frames": icon.frames,
                "clips": if icon.shapes > 1 { json!(["morph"]) } else { json!([]) },
            });
            Ok(vec![
                Asset {
                    kind: "model".into(),
                    name: format!("{stem} icon"),
                    group: "Memory Card Icons".into(),
                    file: gfile,
                    thumb: Some(tfile.clone()),
                    source: format!("image00/{r}"),
                    meta,
                },
                Asset {
                    kind: "image".into(),
                    name: format!("{stem} icon texture"),
                    group: "Memory Card Icons".into(),
                    file: tfile.clone(),
                    thumb: Some(tfile),
                    source: format!("image00/{r}"),
                    meta: json!({"width": 128, "height": 128, "format": "A1B5G5R5"}),
                },
            ])
        })();
        match res {
            Ok(a) => v.extend(a),
            Err(e) => eprintln!("[misc] {}: {e:#}", p.display()),
        }
    }
    v
}

fn gf_assets(ctx: &Ctx) -> Vec<Asset> {
    let root = ctx.image00();
    let mut files = Vec::new();
    walk(&root, "gf", &mut files);
    files.sort();
    let res: Vec<Result<Asset>> = files
        .par_iter()
        .map(|p| {
            let r = rel(&root, p);
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
            // SCE20I22 -> nominal 20, cell 22
            let cell: usize = stem.rsplit(['I', 'i']).next().and_then(|s| s.parse().ok()).context("cell size from name")?;
            let nominal: String = stem.trim_start_matches("SCE").chars().take_while(|c| c.is_ascii_digit()).collect();
            let d = fs::read(p)?;
            let f = super::gf::convert(&d, cell)?;
            let file = format!("images/fonts/{stem}.png");
            let thumb = format!("images/fonts/{stem}_preview.png");
            write(&ctx.out, &file, &f.atlas_png)?;
            write(&ctx.out, &thumb, &f.thumb_png)?;
            Ok(Asset {
                kind: "image".into(),
                name: format!("{stem} font atlas ({nominal}pt, {cell}x{cell} cells)"),
                group: "Fonts".into(),
                file,
                thumb: Some(thumb),
                source: format!("image00/{r}"),
                meta: json!({
                    "format": "4bpp glyph bitmaps, JIS X 0208 94x94 grid",
                    "width": f.atlas_w, "height": f.atlas_w,
                    "cell": f.cell, "glyph_slots": f.glyphs, "non_empty_glyphs": f.used_glyphs,
                    "layout": "row = JIS ku (1..94), column = JIS ten (1..94)",
                }),
            })
        })
        .collect();
    let mut v = Vec::new();
    for (p, r) in files.iter().zip(res) {
        match r {
            Ok(a) => v.push(a),
            Err(e) => eprintln!("[misc] {}: {e:#}", p.display()),
        }
    }
    v
}

fn names_asset(ctx: &Ctx) -> Option<Asset> {
    let disc = ctx.disc();
    use crate::disc::Region;
    let region = match fs::read(disc.join("SYSTEM.CNF")) {
        Ok(cnf) => Region::from_cnf(&cnf)?,
        // A partial extraction may only have the executable. Do not guess between two regions.
        Err(_) => match (disc.join(Region::Usa.executable()).is_file(), disc.join(Region::Europe.executable()).is_file()) {
            (true, false) => Region::Usa,
            (false, true) => Region::Europe,
            _ => return None,
        },
    };
    let n = region.executable();
    let d = fs::read(disc.join(n)).ok()?;
    let doc = super::names::extract_for(&d, region);
    let file = "data/names.json".to_string();
    // names.js lets index.html pick the labels up from file:// too
    let js = format!("window.BR3_NAMES={};", serde_json::to_string(&doc).ok()?);
    if let Err(e) = write(&ctx.out, "data/names.js", js.as_bytes()) {
        eprintln!("[misc] names.js: {e:#}");
    }
    if let Err(e) = write(&ctx.out, &file, serde_json::to_string_pretty(&doc).ok()?.as_bytes()) {
        eprintln!("[misc] names.json: {e:#}");
        return None;
    }
    Some(Asset {
        kind: "other".into(),
        name: "Character and stage names".into(),
        group: "Executable".into(),
        file,
        thumb: None,
        source: format!("disc/{n}"),
        meta: json!({
            "characters": doc["characters"].as_object().map(|o| o.len()).unwrap_or(0),
            "stages": doc["stages"].as_object().map(|o| o.len()).unwrap_or(0),
        }),
    })
}

fn endings_asset(ctx: &Ctx) -> Option<Asset> {
    let d = fs::read(ctx.image00().join("ISSHIKI/ENDING/ENDING.SEQ")).ok()?;
    let doc = super::ending::extract(&d);
    let file = "data/endings.json".to_string();
    if let Err(e) = write(&ctx.out, &file, serde_json::to_string(&doc).ok()?.as_bytes()) {
        eprintln!("[misc] endings.json: {e:#}");
        return None;
    }
    Some(Asset {
        kind: "other".into(),
        name: "Ending sequences (pictures, dialogue, timing)".into(),
        group: "ISSHIKI".into(),
        file,
        thumb: None,
        source: "image00/ISSHIKI/ENDING/ENDING.SEQ".into(),
        meta: json!({"endings": doc["endings"].as_object().map(|o| o.len()).unwrap_or(0)}),
    })
}

pub fn convert(ctx: &Ctx) -> Result<Vec<Asset>> {
    let mut v = Vec::new();
    v.extend(names_asset(ctx));
    v.extend(ico_assets(ctx));
    v.extend(gf_assets(ctx));
    v.extend(seq_assets(ctx));
    v.extend(endings_asset(ctx));
    Ok(v)
}
