use ok_br3_converter::{archive, asset, disc, files, formats, gallery};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "okconv-br3", about = "Bloody Roar 3 (PS2) asset converter")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List files on the disc image and inside IMAGE00.DAT
    List { image: PathBuf },
    /// Extract raw files (ISO filesystem + IMAGE00 archive) to <out>/raw
    Extract {
        image: PathBuf,
        #[arg(short, long, default_value = "output")]
        out: PathBuf,
    },
    /// Convert extracted files to modern formats and build the gallery.
    /// `only` selects converters: texture,audio,model,misc (default: all)
    Convert {
        #[arg(short, long, default_value = "output")]
        out: PathBuf,
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
    /// extract + convert in one step
    All {
        image: PathBuf,
        #[arg(short, long, default_value = "output")]
        out: PathBuf,
    },
    /// The runtime data for OpenKumiteBeast (what the game's setup screen writes), into <out>
    Runtime {
        image: PathBuf,
        #[arg(short, long, default_value = "okb3_export")]
        out: PathBuf,
    },
    /// List what a PCSX2 GS dump (.gs.zst) drew: uploads and every primitive
    Gsdump { file: PathBuf },
    /// Serve the gallery over HTTP
    Serve {
        #[arg(short, long, default_value = "output")]
        out: PathBuf,
        #[arg(short, long, default_value_t = 8080)]
        port: u16,
    },
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::List { image } => list(&image),
        Cmd::Extract { image, out } => extract(&image, &out),
        Cmd::Convert { out, only } => convert(&out, &only),
        Cmd::All { image, out } => {
            extract(&image, &out)?;
            convert(&out, &[])
        }
        Cmd::Serve { out, port } => gallery::serve(&out, port),
        Cmd::Runtime { image, out } => runtime(&image, &out),
        Cmd::Gsdump { file } => {
            print!("{}", ok_br3_converter::gsdump::listing(&ok_br3_converter::gsdump::read(&file)?));
            Ok(())
        }
    }
}

/// `runtime`: the in-app converter's steps on an image file, written to a folder.
fn runtime(image: &Path, out: &Path) -> Result<()> {
    use ok_br3_converter::runtime;
    struct Dir<'a>(&'a Path);
    impl runtime::Sink for Dir<'_> {
        fn put(&mut self, path: &str, data: &[u8]) -> std::result::Result<(), String> {
            let p = self.0.join(path);
            fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))
        }
    }
    let disc = disc::Disc::open(image)?;
    let disc = disc::Disc::open_checked(disc.into_sectors()).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let t = std::time::Instant::now();
    let conv = runtime::Converter::new(disc)?;
    let mut last = std::time::Instant::now();
    let summary = conv.run(&mut Dir(out), &mut |p| {
        println!("[{:>3}/{}] {:6.1}s (+{:.1}s) {}", p.done, p.total, t.elapsed().as_secs_f64(), last.elapsed().as_secs_f64(), p.step);
        last = std::time::Instant::now();
        true
    })?;
    let bytes: u64 = summary.files.values().map(|f| f.0).sum();
    println!("{} files, {} MB, {:.1}s", summary.files.len(), bytes >> 20, t.elapsed().as_secs_f64());
    Ok(())
}

fn open_archive(d: &mut disc::Disc) -> Result<(Vec<disc::IsoEntry>, Vec<archive::Entry>, disc::IsoEntry)> {
    let iso = d.list()?;
    let tbl = iso.iter().find(|e| e.path.eq_ignore_ascii_case("IMAGE00.TBL")).context("IMAGE00.TBL missing")?;
    let dat = iso.iter().find(|e| e.path.eq_ignore_ascii_case("IMAGE00.DAT")).context("IMAGE00.DAT missing")?.clone();
    let tbl_data = d.read(tbl.lba, tbl.size)?;
    let entries = archive::parse_tbl(&tbl_data)?;
    Ok((iso, entries, dat))
}

fn list(image: &Path) -> Result<()> {
    let mut d = disc::Disc::open(image)?;
    let (iso, entries, _) = open_archive(&mut d)?;
    for e in &iso {
        println!("ISO  {:>10} {}", e.size, e.path);
    }
    for e in &entries {
        println!("DAT  {:>10} {:>10} {}", e.offset, e.size, e.name);
    }
    Ok(())
}

fn extract(image: &Path, out: &Path) -> Result<()> {
    let mut d = disc::Disc::open(image)?;
    let (iso, entries, dat) = open_archive(&mut d)?;
    let raw = out.join("raw");
    for e in &iso {
        if e.path.eq_ignore_ascii_case("IMAGE00.DAT") {
            continue;
        }
        let p = raw.join("disc").join(&e.path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(&p, d.read(e.lba, e.size)?)?;
    }
    let dat_bytes = d.read(dat.lba, dat.size)?;
    let mut n = 0;
    for e in &entries {
        let (s, l) = (e.offset as usize, e.size as usize);
        if l == 0 {
            continue; // the TBL has one empty terminator entry
        }
        if s + l > dat_bytes.len() {
            eprintln!("skip {} (offset {} size {})", e.name, s, l);
            continue;
        }
        let p = raw.join("image00").join(&e.name);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(&p, &dat_bytes[s..s + l])?;
        n += 1;
    }
    fs::write(raw.join("image00_index.json"), serde_json::to_string_pretty(&entries)?)?;
    println!("extracted {} ISO files and {} archive entries to {}", iso.len(), n, raw.display());
    Ok(())
}

/// The models through `Files` (the fighter and stage folders read into memory).
fn convert_models(ctx: &asset::Ctx) -> Result<Vec<asset::Asset>> {
    let fs = files::Files::from_dir(&ctx.raw, |p| p.starts_with("image00/CHR/") || p.starts_with("image00/STG/"))?;
    formats::model::convert(&fs, &files::DirOut(ctx.out.clone()))
}

fn convert(out: &Path, only: &[String]) -> Result<()> {
    let ctx = asset::Ctx { raw: out.join("raw"), out: out.to_path_buf() };
    anyhow::ensure!(ctx.image00().exists(), "run `extract` first ({} missing)", ctx.image00().display());
    type Conv = fn(&asset::Ctx) -> Result<Vec<asset::Asset>>;
    let convs: [(&str, Conv); 4] = [
        ("texture", formats::texture::convert),
        ("audio", formats::audio::convert),
        ("model", convert_models),
        ("misc", formats::misc::convert),
    ];
    let mut all = Vec::new();
    for (name, f) in convs {
        if !only.is_empty() && !only.iter().any(|o| o == name) {
            continue;
        }
        let t = std::time::Instant::now();
        match f(&ctx) {
            Ok(v) => {
                println!("[{name}] {} assets in {:.1}s", v.len(), t.elapsed().as_secs_f32());
                all.extend(v);
            }
            Err(e) => eprintln!("[{name}] FAILED: {e:#}"),
        }
    }
    // Merge with existing manifest so partial (--only) runs keep other kinds.
    let mpath = out.join("manifest.json");
    if !only.is_empty() {
        if let Ok(old) = fs::read_to_string(&mpath) {
            if let Ok(old) = serde_json::from_str::<Vec<serde_json::Value>>(&old) {
                let new_srcs: std::collections::HashSet<_> = all.iter().map(|a| a.source.clone()).collect();
                let mut merged: Vec<serde_json::Value> = old.into_iter()
                    .filter(|v| !new_srcs.contains(v["source"].as_str().unwrap_or("")) || v["kind"].is_null())
                    .collect();
                merged.extend(all.iter().map(|a| serde_json::to_value(a).unwrap()));
                return gallery::write(out, &merged);
            }
        }
    }
    let vals: Vec<_> = all.iter().map(|a| serde_json::to_value(a).unwrap()).collect();
    gallery::write(out, &vals)
}
