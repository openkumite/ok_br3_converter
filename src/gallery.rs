//! Writes manifest.json / manifest.js and the static gallery; `serve` command.
use anyhow::Result;
use std::fs;
use std::path::Path;

pub fn write(out: &Path, assets: &[serde_json::Value]) -> Result<()> {
    let json = serde_json::to_string(assets)?;
    fs::write(out.join("manifest.json"), &json)?;
    // manifest.js lets index.html work from file:// too
    // BR3_BUILD changes on every convert so cached model thumbnails are re-rendered
    let build = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    fs::write(out.join("manifest.js"), format!("window.BR3_BUILD={build};window.BR3_MANIFEST={json};"))?;
    fs::write(out.join("index.html"), include_str!("../gallery/index.html"))?;
    fs::write(out.join("demo.js"), include_str!("../gallery/demo.js"))?;
    println!("gallery: {} assets -> {}", assets.len(), out.join("index.html").display());
    Ok(())
}

pub fn serve(out: &Path, port: u16) -> Result<()> {
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("Serving {} at http://127.0.0.1:{port}/", out.display());
    let root = fs::canonicalize(out)?;
    for req in server.incoming_requests() {
        let url = req.url().split('?').next().unwrap_or("/").to_string();
        let rel = percent_decode(url.trim_start_matches('/'));
        let rel = if rel.is_empty() { "index.html".to_string() } else { rel };
        let path = root.join(&rel);
        let ok = fs::canonicalize(&path).map(|p| p.starts_with(&root)).unwrap_or(false);
        if !ok || !path.is_file() {
            let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
            continue;
        }
        let ct = match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript",
            "json" => "application/json",
            "png" => "image/png",
            "glb" => "model/gltf-binary",
            "ogg" => "audio/ogg",
            "wav" => "audio/wav",
            "mp3" => "audio/mpeg",
            "mp4" => "video/mp4",
            "css" => "text/css",
            "webm" => "video/webm",
            "opus" => "audio/ogg",
            "flac" => "audio/flac",
            "txt" => "text/plain; charset=utf-8",
            _ => "application/octet-stream",
        };
        // HTTP Range support so <audio>/<video> can seek and report durations.
        let range = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Range"))
            .and_then(|h| parse_range(h.value.as_str(), fs::metadata(&path).map(|m| m.len()).unwrap_or(0)));
        let hdr = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap();
        if let Some((start, end, total)) = range {
            use std::io::{Read, Seek, SeekFrom};
            let mut buf = vec![0u8; (end - start + 1) as usize];
            let ok = fs::File::open(&path)
                .and_then(|mut f| f.seek(SeekFrom::Start(start)).and_then(|_| f.read_exact(&mut buf)))
                .is_ok();
            if ok {
                let resp = tiny_http::Response::from_data(buf)
                    .with_status_code(206)
                    .with_header(hdr("Content-Type", ct))
                    .with_header(hdr("Accept-Ranges", "bytes"))
                    .with_header(hdr("Content-Range", &format!("bytes {start}-{end}/{total}")));
                let _ = req.respond(resp);
                continue;
            }
        }
        match fs::File::open(&path) {
            Ok(f) => {
                let resp = tiny_http::Response::from_file(f)
                    .with_header(hdr("Content-Type", ct))
                    .with_header(hdr("Accept-Ranges", "bytes"));
                let _ = req.respond(resp);
            }
            Err(_) => {
                let _ = req.respond(tiny_http::Response::from_string("error").with_status_code(500));
            }
        }
    }
    Ok(())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Parse a single `bytes=start-end` range (also `start-` and `-suffix`). Returns inclusive bounds.
fn parse_range(v: &str, total: u64) -> Option<(u64, u64, u64)> {
    let spec = v.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (total.saturating_sub(n), total - 1)
    } else {
        let s: u64 = a.parse().ok()?;
        let e: u64 = if b.is_empty() { total - 1 } else { b.parse::<u64>().ok()?.min(total - 1) };
        (s, e)
    };
    (start <= end && start < total).then_some((start, end, total))
}
