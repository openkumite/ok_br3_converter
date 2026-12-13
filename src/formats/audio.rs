//! Audio / video converter.
//!
//! * Music  `disc/STR/Mxx.PCM`: headerless raw s16le stereo, 48000 Hz, channels interleaved in
//!   0x200-byte blocks (SPU2 AutoDMA layout: 512 bytes L, 512 bytes R, ...). No loop info.
//! * Video  `disc/STR/*.PSS`: MPEG-2 PS. Audio is in private stream 1 (substream 0xff) with an
//!   `SShd`/`SSbd` header (PCM16LE, 48000 Hz, stereo, 0x200 interleave). Demuxed here and muxed
//!   by ffmpeg with H.264 video into MP4.
//! * SFX    `image00/SE/<dir>/<BANK>.CFG/.WFP`: the CFG is a byte-reversed-tag container
//!   (`_GFC` = "CFG_", `SFFO` = "OFFS" chunk offset table, `EVAW`, `__ES`, `DHVW` = "WVHD").
//!   The WVHD chunk holds a standard Sony SCEI HD bank (Vers/Head/Vagi/Smpl/Sset/Prog) and the
//!   WFP is its BD body (SPU ADPCM). Each Vagi entry is {u32 bd offset, u16 rate, u8 loop, u8 0xff}.
mod pss;
mod spu;

use crate::asset::{Asset, Ctx};
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const FFMPEG: &str = "ffmpeg";

fn ffmpeg_bin() -> &'static str {
    static B: OnceLock<String> = OnceLock::new();
    B.get_or_init(|| {
        if Path::new("/opt/homebrew/bin/ffmpeg").exists() {
            "/opt/homebrew/bin/ffmpeg".into()
        } else {
            FFMPEG.into()
        }
    })
}

fn ffprobe_bin() -> String {
    let f = ffmpeg_bin();
    if f.ends_with("ffmpeg") { format!("{}probe", &f[..f.len() - 4]) } else { "ffprobe".into() }
}

/// Lossy audio encoder choice: (file extension, ffmpeg codec args for given bitrate kbps).
#[derive(Clone, Copy)]
enum Enc {
    Vorbis,
    Opus,
    Mp3,
}

impl Enc {
    fn ext(self) -> &'static str {
        match self {
            Enc::Vorbis | Enc::Opus => "ogg",
            Enc::Mp3 => "mp3",
        }
    }
    fn args(self, kbps: u32) -> Vec<String> {
        let (c, q): (&str, Vec<String>) = match self {
            Enc::Vorbis => ("libvorbis", vec!["-q:a".into(), if kbps >= 128 { "6" } else { "4" }.into()]),
            Enc::Opus => ("libopus", vec!["-b:a".into(), format!("{kbps}k")]),
            Enc::Mp3 => ("libmp3lame", vec!["-b:a".into(), format!("{kbps}k")]),
        };
        let mut v = vec!["-c:a".to_string(), c.to_string()];
        v.extend(q);
        v
    }
    fn name(self) -> &'static str {
        match self {
            Enc::Vorbis => "vorbis",
            Enc::Opus => "opus",
            Enc::Mp3 => "mp3",
        }
    }
}

fn pick_encoder() -> Result<Enc> {
    let out = Command::new(ffmpeg_bin())
        .args(["-hide_banner", "-encoders"])
        .output()
        .context("running ffmpeg (is it installed?)")?;
    let s = String::from_utf8_lossy(&out.stdout);
    let has = |n: &str| s.lines().any(|l| l.split_whitespace().nth(1) == Some(n));
    Ok(if has("libvorbis") {
        Enc::Vorbis
    } else if has("libopus") {
        Enc::Opus
    } else if has("libmp3lame") {
        Enc::Mp3
    } else {
        bail!("ffmpeg has no libvorbis/libopus/libmp3lame encoder")
    })
}

/// True if `out` exists and is at least as new as `src`.
fn fresh(out: &Path, src: &Path) -> bool {
    let m = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    match (m(out), m(src)) {
        (Some(o), Some(s)) => o >= s,
        _ => false,
    }
}

fn tmp_path(out: &Path) -> PathBuf {
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    out.with_extension(format!("part.{ext}"))
}

fn run_ffmpeg(args: &[String], stdin_data: Option<&[u8]>) -> Result<()> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin"].iter().filter(|a| stdin_data.is_none() || **a != "-nostdin"));
    cmd.args(args);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    cmd.stdin(if stdin_data.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().context("spawning ffmpeg")?;
    let writer = stdin_data.map(|d| {
        let mut sin = child.stdin.take().unwrap();
        let d = d.to_vec();
        std::thread::spawn(move || {
            let _ = sin.write_all(&d);
        })
    });
    let out = child.wait_with_output()?;
    if let Some(w) = writer {
        let _ = w.join();
    }
    if !out.status.success() {
        bail!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// Encode interleaved s16 PCM to `out` via ffmpeg (written atomically).
fn encode_pcm(pcm: &[i16], rate: u32, ch: u32, out: &Path, enc: Enc, kbps: u32) -> Result<()> {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    let tmp = tmp_path(out);
    let mut a: Vec<String> = ["-f", "s16le", "-ar", &rate.to_string(), "-ac", &ch.to_string(), "-i", "pipe:0"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    a.extend(enc.args(kbps));
    a.push(tmp.to_string_lossy().into());
    run_ffmpeg(&a, Some(&bytes))?;
    fs::rename(&tmp, out)?;
    Ok(())
}

fn write_wav(pcm: &[i16], rate: u32, ch: u16, out: &Path) -> Result<()> {
    let spec = hound::WavSpec { channels: ch, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let tmp = tmp_path(out);
    let mut w = hound::WavWriter::create(&tmp, spec)?;
    for &s in pcm {
        w.write_sample(s)?;
    }
    w.finalize()?;
    fs::rename(&tmp, out)?;
    Ok(())
}

fn rel(ctx: &Ctx, p: &Path) -> String {
    p.strip_prefix(&ctx.out).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

fn src_rel(ctx: &Ctx, p: &Path) -> String {
    p.strip_prefix(&ctx.raw).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

fn list(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().into_owned()
}

pub fn convert(ctx: &Ctx) -> Result<Vec<Asset>> {
    let enc = pick_encoder()?;
    let mut assets = Vec::new();
    let mut fails = 0usize;
    for (name, r) in [("music", music(ctx, enc)), ("video", video(ctx)), ("sfx", sfx(ctx, enc))] {
        match r {
            Ok((v, f)) => {
                println!("  audio/{name}: {} assets, {} failures", v.len(), f);
                fails += f;
                assets.extend(v);
            }
            Err(e) => {
                eprintln!("  audio/{name} FAILED: {e:#}");
                fails += 1;
            }
        }
    }
    if fails > 0 {
        eprintln!("  audio: {fails} failures total");
    }
    Ok(assets)
}

// ---------------------------------------------------------------- music

const MUSIC_RATE: u32 = 48000;
const MUSIC_INTERLEAVE: usize = 0x200;

fn music(ctx: &Ctx, enc: Enc) -> Result<(Vec<Asset>, usize)> {
    let files = list(&ctx.disc().join("STR"), "PCM");
    let odir = ctx.out.join("music");
    fs::create_dir_all(&odir)?;
    let res: Vec<Result<Asset>> = files
        .par_iter()
        .map(|src| -> Result<Asset> {
            let name = stem(src);
            let out = odir.join(format!("{name}.{}", enc.ext()));
            let size = fs::metadata(src)?.len() as usize;
            let frames = size / (MUSIC_INTERLEAVE * 2) * (MUSIC_INTERLEAVE / 2);
            if !fresh(&out, src) {
                let data = fs::read(src)?;
                let pcm = pss::deinterleave_pcm16(&data, 2, MUSIC_INTERLEAVE);
                encode_pcm(&pcm, MUSIC_RATE, 2, &out, enc, 192).with_context(|| format!("{name}"))?;
            }
            Ok(Asset {
                kind: "music".into(),
                name: name.clone(),
                group: "Music".into(),
                file: rel(ctx, &out),
                thumb: None,
                source: src_rel(ctx, src),
                meta: json!({
                    "duration_s": (frames as f64 / MUSIC_RATE as f64 * 100.0).round() / 100.0,
                    "sample_rate": MUSIC_RATE,
                    "channels": 2,
                    "codec": enc.name(),
                    "source_format": "raw s16le stereo, 0x200-byte channel interleave, no header",
                }),
            })
        })
        .collect();
    Ok(split(res))
}

fn split(res: Vec<Result<Asset>>) -> (Vec<Asset>, usize) {
    let mut ok = Vec::new();
    let mut f = 0;
    for r in res {
        match r {
            Ok(a) => ok.push(a),
            Err(e) => {
                eprintln!("    audio: {e:#}");
                f += 1;
            }
        }
    }
    (ok, f)
}

// ---------------------------------------------------------------- video

fn probe_duration(p: &Path) -> Option<f64> {
    let o = Command::new(ffprobe_bin())
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(p)
        .output()
        .ok()?;
    String::from_utf8_lossy(&o.stdout).trim().parse().ok()
}

/// Run ffmpeg's idet on the first frames; true if mostly interlaced.
fn is_interlaced(src: &Path) -> bool {
    let o = Command::new(ffmpeg_bin())
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(src)
        .args(["-vf", "idet", "-frames:v", "400", "-an", "-f", "null", "-"])
        .output();
    let Ok(o) = o else { return false };
    let s = String::from_utf8_lossy(&o.stderr);
    let Some(line) = s.lines().filter(|l| l.contains("Multi frame detection")).last() else { return false };
    let num = |k: &str| -> u64 {
        line.split(k).nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0)
    };
    num("TFF:") + num("BFF:") > num("Progressive:")
}

fn video(ctx: &Ctx) -> Result<(Vec<Asset>, usize)> {
    let files = list(&ctx.disc().join("STR"), "PSS");
    let odir = ctx.out.join("video");
    fs::create_dir_all(&odir)?;
    // x264 is multithreaded already; run two at a time.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let res: Vec<Result<Asset>> = pool.install(|| files.par_iter().map(|src| video_one(ctx, src, &odir)).collect());
    Ok(split(res))
}

fn video_one(ctx: &Ctx, src: &Path, odir: &Path) -> Result<Asset> {
    let name = stem(src);
    let out = odir.join(format!("{name}.mp4"));
    let thumb = odir.join(format!("{name}.jpg"));
    let mut meta = json!({});
    let data = fs::read(src)?;
    let audio = pss::extract_audio(&data).with_context(|| format!("{name}: audio demux"))?;
    if let Some(a) = &audio {
        meta["sample_rate"] = json!(a.rate);
        meta["channels"] = json!(a.channels);
        meta["audio_duration_s"] = json!(((a.pcm.len() as f64 / a.channels as f64 / a.rate as f64) * 100.0).round() / 100.0);
    }
    drop(data);
    if !fresh(&out, src) {
        let deint = is_interlaced(src);
        let wav = odir.join(format!("{name}.audio.wav"));
        let mut a: Vec<String> = vec!["-i".into(), src.to_string_lossy().into()];
        if let Some(au) = &audio {
            write_wav(&au.pcm, au.rate, au.channels as u16, &wav)?;
            a.extend(["-i".into(), wav.to_string_lossy().into(), "-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
        } else {
            a.extend(["-map".into(), "0:v:0".into()]);
        }
        if deint {
            a.extend(["-vf".into(), "bwdif=mode=send_frame:parity=auto:deint=all".into()]);
        }
        let tmp = tmp_path(&out);
        a.extend(
            [
                "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k",
                "-movflags", "+faststart",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        a.push(tmp.to_string_lossy().into());
        let r = run_ffmpeg(&a, None);
        let _ = fs::remove_file(&wav);
        r.with_context(|| format!("{name}: encode"))?;
        fs::rename(&tmp, &out)?;
    }
    let dur = probe_duration(&out).unwrap_or(0.0);
    if !fresh(&thumb, &out) {
        let t = format!("{:.2}", (dur * 0.4).min(20.0));
        let a: Vec<String> = ["-ss", &t, "-i", &out.to_string_lossy(), "-frames:v", "1", "-vf", "scale=trunc(iw*sar/2)*2:ih,scale=480:-2,setsar=1", "-q:v", "3"]
            .iter()
            .map(|s| s.to_string())
            .chain([thumb.to_string_lossy().into_owned()])
            .collect();
        run_ffmpeg(&a, None).with_context(|| format!("{name}: thumbnail"))?;
    }
    meta["duration_s"] = json!((dur * 100.0).round() / 100.0);
    meta["video"] = json!("H.264 from MPEG-2 PSS");
    Ok(Asset {
        kind: "video".into(),
        name: name.clone(),
        group: "Video".into(),
        file: rel(ctx, &out),
        thumb: Some(rel(ctx, &thumb)),
        source: src_rel(ctx, src),
        meta,
    })
}

// ---------------------------------------------------------------- sfx

fn sfx(ctx: &Ctx, enc: Enc) -> Result<(Vec<Asset>, usize)> {
    let se = ctx.image00().join("SE");
    let mut jobs = Vec::new(); // (dir, bank cfg path)
    for dir in ["CHR", "CMN", "STG"] {
        for cfg in list(&se.join(dir), "CFG") {
            jobs.push((dir, cfg));
        }
    }
    let banks: Vec<Result<Vec<Result<Asset>>>> = jobs.par_iter().map(|(dir, cfg)| sfx_bank(ctx, dir, cfg, enc)).collect();
    let mut all = Vec::new();
    for b in banks {
        match b {
            Ok(v) => all.extend(v),
            Err(e) => all.push(Err(e)),
        }
    }
    Ok(split(all))
}

fn sfx_bank(ctx: &Ctx, dir: &str, cfg_path: &Path, enc: Enc) -> Result<Vec<Result<Asset>>> {
    let bank = stem(cfg_path);
    let wfp_path = cfg_path.with_extension("WFP");
    let cfg = fs::read(cfg_path)?;
    let bd = fs::read(&wfp_path).with_context(|| format!("{}", wfp_path.display()))?;
    let vags = spu::parse_cfg(&cfg).with_context(|| format!("{}", cfg_path.display()))?;
    let odir = ctx.out.join("sfx").join(dir).join(&bank);
    fs::create_dir_all(&odir)?;
    let group = format!("SFX/{dir}/{bank}");
    let src = src_rel(ctx, &wfp_path);
    let res = (0..vags.len())
        .into_par_iter()
        .map(|i| -> Result<Asset> {
            let v = &vags[i];
            let end = vags.get(i + 1).map(|n| n.offset).unwrap_or(bd.len()).min(bd.len());
            if v.offset >= end {
                bail!("{group}/{i:03}: empty sample (offset {:#x})", v.offset);
            }
            let d = spu::decode(&bd[v.offset..end]);
            let stem = format!("{i:03}");
            let wav = odir.join(format!("{stem}.wav"));
            let lossy = odir.join(format!("{stem}.{}", enc.ext()));
            if !fresh(&wav, &wfp_path) || !fresh(&wav, cfg_path) {
                write_wav(&d.pcm, v.rate, 1, &wav)?;
            }
            if !fresh(&lossy, &wav) {
                encode_pcm(&d.pcm, v.rate, 1, &lossy, enc, 96).with_context(|| format!("{group}/{stem}"))?;
            }
            let peak = d.pcm.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
            let mut meta = json!({
                "duration_s": ((d.pcm.len() as f64 / v.rate as f64) * 1000.0).round() / 1000.0,
                "sample_rate": v.rate,
                "channels": 1,
                "bd_offset": v.offset,
                "peak": peak,
                "looped": d.looped || v.loop_flag,
                "compressed": rel(ctx, &lossy),
            });
            if let Some(ls) = d.loop_start {
                meta["loop_start"] = json!(ls);
            }
            Ok(Asset {
                kind: "sfx".into(),
                name: format!("{bank} #{stem}"),
                group: group.clone(),
                file: rel(ctx, &wav),
                thumb: None,
                source: format!("{src}#{stem}"),
                meta,
            })
        })
        .collect();
    Ok(res)
}
