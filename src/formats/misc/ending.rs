//! Ending sequences from `ISSHIKI/ENDING/ENDING.SEQ`.
//!
//! Each fighter's ending is a script block that starts by playing BGM id 0x15 (M22). Byte patterns
//! (4-byte aligned SEQ bytecode):
//! ```text
//! 14 00 00 3f <u32 id>                    play BGM id (op 0x14 sub 0)          -> block start
//! 01 3c 00 00 <u32 target>                call: picture fade in/out, wait-for-button, clear text
//! 1f 02 0a 3f 01 00 00 00 <u32 ptr>       set text object r10 to the text block at ptr
//! 01 00 <u16 frames>                      wait N frames (60 per second)
//! text block: 00 00 01 00, then lines separated by '\n' (first line "--Name--" is the speaker)
//! ```
//! The picture subroutines set sprite slot `g20+0x8*k` to fade program 0x1178 (alpha 0 -> 0x60
//! over 30 frames) or 0x11c0 (to 0 over 30 frames). Slot k>=1 shows ending picture k-1 (texture
//! pair 2(k-1) top 640x256 + 2(k-1)+1 bottom 640x128). Wait-for-button calls time out after
//! 480 (0xbe0) or 600 (0xbfc) frames. Subroutine addresses are those of the USA ENDING.SEQ.
use serde_json::{Value, json};

const ORDER: [&str; 13] = ["ALI", "BAK", "BUS", "GAD", "JEN", "LON", "MAR", "RON", "SHU", "STU", "ULI", "YUG", "CMN"];

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn text_at(d: &[u8], p: usize) -> Option<String> {
    if d.get(p..p + 4)? != [0, 0, 1, 0] {
        return None;
    }
    let s = &d[p + 4..];
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len()).min(1024);
    Some(String::from_utf8_lossy(&s[..end]).into_owned())
}

fn call_event(t: u32) -> Option<Value> {
    let fade_in = [0x908, 0x934, 0x988, 0x9dc, 0xa30, 0xa84];
    let fade_out = [0xad8, 0xb04, 0xb30, 0xb5c, 0xb88, 0xbb4];
    if let Some(k) = fade_in.iter().position(|&a| a == t) {
        return Some(json!(["in", k]));
    }
    if let Some(k) = fade_out.iter().position(|&a| a == t) {
        return Some(json!(["out", k]));
    }
    match t {
        0xbe0 => Some(json!(["key", 480])),
        0xbfc => Some(json!(["key", 600])),
        0xc18 => Some(json!(["clear"])),
        _ => None,
    }
}

/// Returns {code: {events: [...]}} for every ending block found.
pub fn extract(d: &[u8]) -> Value {
    let starts: Vec<usize> = (0..d.len().saturating_sub(8))
        .step_by(4)
        .filter(|&o| d[o..o + 4] == [0x14, 0, 0, 0x3f] && u32le(d, o + 4) == Some(0x15))
        .collect();
    let mut out = serde_json::Map::new();
    for (i, &st) in starts.iter().enumerate() {
        let en = starts.get(i + 1).copied().unwrap_or(d.len());
        let mut ev = vec![json!(["music", 0x15])];
        let mut o = st + 8;
        while o + 4 <= en {
            let w = &d[o..o + 4];
            if w == [1, 0x3c, 0, 0] {
                if let Some(e) = u32le(d, o + 4).and_then(call_event) {
                    ev.push(e);
                }
                o += 8;
                continue;
            }
            if w == [0x1f, 2, 0x0a, 0x3f] && u32le(d, o + 4) == Some(1) {
                if let Some(t) = u32le(d, o + 8).and_then(|p| text_at(d, p as usize)) {
                    ev.push(json!(["text", t]));
                }
                o += 12;
                continue;
            }
            if w[0] == 1 && w[1] == 0 {
                let n = u16::from_le_bytes([w[2], w[3]]);
                if n > 6 && n < 3600 {
                    ev.push(json!(["wait", n]));
                }
            }
            o += 4;
        }
        // stop after the final fade-out to black (slot 0); later bytes are shared data
        if let Some(p) = ev.iter().rposition(|e| e == &json!(["out", 0])) {
            ev.truncate(p + 1);
            ev.push(json!(["wait", 60]));
        }
        let code = ORDER.get(i).copied().unwrap_or("?");
        let pictures = if code == "SHU" { 5 } else if code == "CMN" { 1 } else { 4 };
        out.insert(code.to_string(), json!({"events": ev, "pictures": pictures, "bgm": "M22"}));
    }
    json!({
        "source": "ISSHIKI/ENDING/ENDING.SEQ",
        "notes": "events: music id | in/out slot (slot k>=1 = picture k-1, 30-frame fades, alpha 0x60) | text | key timeout_frames | clear | wait frames (60 fps)",
        "endings": out,
    })
}
