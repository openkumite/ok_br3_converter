//! Name tables pulled from the game executable for nicer gallery labels.
//!
//! * `chr/<code>/tbl00.bin` strings give the character folder order (cmn, ali, bak, ...).
//! * A table of 10-byte entries starting with "COMMON" lists display names in the same order
//!   (COMMON, ALICE, BAKURYU, ...), so folder code N maps to name N. MBA (mecha Bakuryu) lands
//!   on KOHRYU and RON on SHENLONG, which confirms the alignment.
//! * 32-byte entries "ALICE -RABBIT-" ... give each fighter's beast form.
//! * 32-byte entries "-RANDOM-", "-DINO MUSEUM-" ... are the stage select names; entry N is
//!   taken as STG/00N (stage select order; the game also builds paths with "STG/%03d").
use serde_json::{Map, Value, json};

fn cstr_at(d: &[u8], o: usize, max: usize) -> String {
    if o >= d.len() {
        return String::new();
    }
    let end = d[o..(o + max).min(d.len())].iter().position(|&c| c == 0).map(|p| o + p).unwrap_or((o + max).min(d.len()));
    String::from_utf8_lossy(&d[o..end]).to_string()
}

fn find(d: &[u8], pat: &[u8]) -> Vec<usize> {
    d.windows(pat.len()).enumerate().filter(|(_, w)| *w == pat).map(|(i, _)| i).collect()
}

fn titlecase(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn extract(elf: &[u8]) -> Value {
    extract_for(elf, crate::disc::Region::Usa)
}

pub fn extract_for(elf: &[u8], region: crate::disc::Region) -> Value {
    // character folder codes, in table order
    let mut codes: Vec<String> = Vec::new();
    for o in find(elf, b"/tbl00.bin\0") {
        if o >= 7 && &elf[o - 7..o - 3] == b"chr/" {
            let c = String::from_utf8_lossy(&elf[o - 3..o]).to_string();
            if !codes.contains(&c) {
                codes.push(c);
            }
        }
    }
    // display names: 10-byte stride table beginning with COMMON
    let mut names: Vec<String> = Vec::new();
    for o in find(elf, b"COMMON\0") {
        let mut v = Vec::new();
        for k in 0..codes.len().max(1) {
            let s = cstr_at(elf, o + 10 * k, 10);
            if s.is_empty() || !s.bytes().all(|c| c.is_ascii_uppercase()) {
                break;
            }
            v.push(s);
        }
        if v.len() == codes.len() && v.len() > 1 {
            names = v;
            break;
        }
    }
    // beast forms: "NAME -ANIMAL-" (32-byte stride)
    let mut beasts: Map<String, Value> = Map::new();
    if let Some(&o) = find(elf, b"ALICE -").first() {
        for k in 0..32 {
            let s = cstr_at(elf, o + 32 * k, 32);
            let Some((n, a)) = s.split_once(" -") else { break };
            beasts.insert(n.to_string(), json!(titlecase(a.trim_end_matches('-'))));
        }
    }
    let mut chr = Map::new();
    let mut chr_full = Map::new();
    for (c, n) in codes.iter().zip(&names) {
        let key = format!("CHR/{}", c.to_uppercase());
        let pretty = if n == "COMMON" { "Common".to_string() } else { titlecase(n) };
        chr.insert(key.clone(), json!(pretty));
        let full = match beasts.get(n.as_str()).and_then(|v| v.as_str()) {
            Some(b) => format!("{pretty} ({b})"),
            None => pretty,
        };
        chr_full.insert(key, json!(full));
    }
    // stages
    let mut stg = Map::new();
    if let Some(&o) = find(elf, b"-RANDOM-\0").first() {
        for k in 1..32 {
            let s = cstr_at(elf, o + 32 * k, 32);
            if !(s.starts_with('-') && s.ends_with('-') && s.len() > 2) {
                break;
            }
            stg.insert(format!("STG/{k:03}"), json!(titlecase(s.trim_matches('-'))));
        }
    }
    stg.insert("STG/CMN".into(), json!("Stage Common"));
    let mut groups = Map::new();
    for (k, v) in chr_full.iter().chain(stg.iter()) {
        groups.insert(k.clone(), v.clone());
    }
    groups.insert("CMN".into(), json!("Common"));
    groups.insert("ISSHIKI".into(), json!("Menus and Demo"));
    json!({
        "source": region.executable(),
        "notes": [
            "Character names: ELF name table (COMMON, ALICE, ...) aligned with the chr/<code>/tbl00.bin path table; both start with the common entry.",
            "Stage names: ELF stage select table (-RANDOM-, -DINO MUSEUM-, ...); entry N is assumed to be STG/00N (probable, not verified in code)."
        ],
        "characters": chr,
        "characters_full": chr_full,
        "stages": stg,
        "groups": groups,
    })
}
