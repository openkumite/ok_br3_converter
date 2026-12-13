//! `*.SEQ`: bytecode scripts for the game's script VM ("seq"), interpreted by the
//! dispatcher at 0x1f64a0 in SLUS_202.12 (45 opcode handlers, each with a sub-op jump table).
//!
//! File layout: a 16-byte header (4 x u32) followed by code. Execution starts at 0x10.
//! Instruction word: `[op] [sub] [b2] [b3]`, optionally followed by extension words.
//! Operand descriptor bytes (see the decoder at 0x14a3a4 / 0x14a218):
//!   0x00-0x17 thread-local register r0..r23
//!   0x18-0x2f global register g0..g23
//!   0x30-0x3d fixed system variables (sys0..sys13)
//!   0x3e/0x3f immediate 32-bit value in the next word
//!   0x40|n    memory [reg n + 32-bit offset word]
//!   0x80|n    memory [reg n + reg idx + 16-bit offset] (one word: u16 idx, i16 offset)
//! One-operand forms use byte 3. Two-operand forms use bytes 2 and 3; when operand A needs an
//! extension word, operand B's descriptor moves to byte 0 of the word after it.
//! Jump/call targets are file offsets.
use super::seq_ops::OPS;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn u32le(b: &[u8], o: usize) -> u32 {
    if o + 4 > b.len() {
        return 0;
    }
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

struct Table(HashMap<(u8, u8), Vec<&'static str>>);

impl Table {
    fn new() -> Self {
        Table(OPS.iter().map(|&(o, s, f)| ((o, s), f.split_whitespace().collect())).collect())
    }
}

fn ext(d: u8) -> usize {
    if d & 0xc0 != 0 || d == 0x3e || d == 0x3f { 1 } else { 0 }
}
fn d1len(b: &[u8], ip: usize) -> usize {
    4 + 4 * ext(*b.get(ip + 3).unwrap_or(&0))
}
fn d2len(b: &[u8], ip: usize) -> usize {
    let a = *b.get(ip + 2).unwrap_or(&0);
    if ext(a) == 1 {
        12 + 4 * ext(*b.get(ip + 8).unwrap_or(&0))
    } else {
        4 + 4 * ext(*b.get(ip + 3).unwrap_or(&0))
    }
}

/// Operand text for a descriptor whose extension (if any) starts at `p`.
fn opnd(b: &[u8], d: u8, p: usize) -> String {
    let base = |n: u8| -> String {
        match n {
            0..=0x17 => format!("r{n}"),
            0x18..=0x2f => format!("g{}", n - 0x18),
            0x30..=0x3d => format!("sys{}", n - 0x30),
            _ => "imm".into(),
        }
    };
    if d & 0x40 != 0 {
        let off = u32le(b, p) as i32;
        return format!("[{} {:+#x}]", base(d & 0x3f), off);
    }
    if d & 0x80 != 0 {
        let w = u32le(b, p);
        let idx = (w & 0xffff) as u8;
        let off = (w >> 16) as u16 as i16;
        return format!("[{} + {} {:+#x}]", base(d & 0x3f), base(idx), off);
    }
    if d == 0x3e || d == 0x3f {
        return imm(u32le(b, p));
    }
    base(d)
}

/// Format an immediate; show a float reading when the bits look like a sane float.
fn imm(v: u32) -> String {
    let f = f32::from_bits(v);
    let e = (v >> 23) & 0xff;
    if v > 0xffff && (110..=150).contains(&e) && f.is_finite() {
        let r = (f * 1000.0).round() / 1000.0;
        return format!("#{v:#x} ({r}f)");
    }
    if v as i32 >= -0x10000 && (v as i32) < 0 {
        return format!("#{}", v as i32);
    }
    if v < 10 { format!("#{v}") } else { format!("#{v:#x}") }
}

fn d1(b: &[u8], ip: usize) -> String {
    opnd(b, b[ip + 3], ip + 4)
}
fn d2(b: &[u8], ip: usize) -> String {
    let a = b[ip + 2];
    if ext(a) == 1 {
        let bd = *b.get(ip + 8).unwrap_or(&0);
        format!("{}, {}", opnd(b, a, ip + 4), opnd(b, bd, ip + 12))
    } else {
        format!("{}, {}", opnd(b, a, ip + 4), opnd(b, b[ip + 3], ip + 4))
    }
}

fn cstr(b: &[u8], p: usize) -> (String, usize) {
    // word-aligned NUL-terminated string (ASCII or Shift-JIS)
    let mut q = p;
    while q + 4 <= b.len() {
        let w = &b[q..q + 4];
        q += 4;
        if w.contains(&0) {
            break;
        }
    }
    let raw: Vec<u8> = b[p..q.min(b.len())].iter().copied().take_while(|&c| c != 0).collect();
    (text(&raw), q)
}

fn text(raw: &[u8]) -> String {
    if raw.iter().all(|&c| (0x20..0x7f).contains(&c)) {
        String::from_utf8_lossy(raw).into_owned()
    } else {
        // Shift-JIS or binary: keep printable ASCII, hex-escape the rest
        let mut s = String::new();
        for &c in raw {
            if (0x20..0x7f).contains(&c) { s.push(c as char) } else { s.push_str(&format!("\\x{c:02x}")) }
        }
        s
    }
}

struct Ins {
    len: usize,
    text: String,
    targets: Vec<u32>,
    term: bool,
    strings: Vec<String>,
}

const JMP: [&str; 19] = [
    "jmp", "jeq", "jne", "jgt", "jge", "jlt", "jle", "jlt", "jge", "djnz", "call", "calleq", "callne", "callgt",
    "callge", "calllt", "callle", "calllt", "callge",
];
const RET: [&str; 9] = ["ret", "reteq", "retne", "retgt", "retge", "retlt", "retle", "retlt", "retge"];

fn decode(t: &Table, b: &[u8], ip: usize) -> Option<Ins> {
    if ip + 4 > b.len() {
        return None;
    }
    let (op, sub) = (b[ip], b[ip + 1]);
    let mk = |len: usize, text: String| Ins { len, text, targets: vec![], term: false, strings: vec![] };
    let ins = match op {
        0 => {
            if sub >= 8 {
                return None;
            }
            let mut i = mk(4, match sub { 0..=2 => format!("end{sub}"), 3 => "breakpoint".into(), _ => format!("sys.{sub}") });
            i.term = sub <= 2;
            i
        }
        1 => match sub {
            0 => mk(4, format!("wait {}", u16::from_le_bytes([b[ip + 2], b[ip + 3]]))),
            1 => mk(d1len(b, ip), format!("wait {}", d1(b, ip))),
            2 => {
                let tgt = u32le(b, ip + 4);
                let mut i = mk(8, format!("spawn thread {}, @{tgt:#x}", i16::from_le_bytes([b[ip + 2], b[ip + 3]])));
                i.targets.push(tgt);
                i
            }
            3 => {
                let n = d1len(b, ip);
                let tgt = u32le(b, ip + n);
                let mut i = mk(n + 4, format!("spawn thread {}, @{tgt:#x}", d1(b, ip)));
                i.targets.push(tgt);
                i
            }
            4 => mk(4, format!("kill thread {}", i16::from_le_bytes([b[ip + 2], b[ip + 3]]))),
            5 => mk(d1len(b, ip), format!("kill thread {}", d1(b, ip))),
            6 => mk(4, format!("join thread {}", i16::from_le_bytes([b[ip + 2], b[ip + 3]]))),
            7 => mk(d1len(b, ip), format!("join thread {}", d1(b, ip))),
            0x32..=0x44 => {
                let tgt = u32le(b, ip + 4);
                let mut i = mk(8, format!("{} @{tgt:#x}", JMP[(sub - 0x32) as usize]));
                i.targets.push(tgt);
                i.term = sub == 0x32;
                i
            }
            0x45..=0x4d => {
                let mut i = mk(4, RET[(sub - 0x45) as usize].to_string());
                i.term = sub == 0x45;
                i
            }
            0x4e => mk(d1len(b, ip), format!("loop {}", d1(b, ip))),
            0x4f => mk(4, "endloop".into()),
            0x50 | 0x51 => {
                let n = d1len(b, ip);
                let cnt = u32le(b, ip + n) as usize;
                if cnt > 256 || ip + n + 4 + 4 * cnt > b.len() {
                    return None;
                }
                let tg: Vec<u32> = (0..cnt).map(|k| u32le(b, ip + n + 4 + 4 * k)).collect();
                let list: Vec<String> = tg.iter().map(|t| format!("@{t:#x}")).collect();
                let name = if sub == 0x50 { "switch" } else { "switchcall" };
                let mut i = mk(n + 4 + 4 * cnt, format!("{name} {} [{}]", d1(b, ip), list.join(", ")));
                i.targets = tg;
                i
            }
            _ => return None,
        },
        _ => {
            let spec = t.0.get(&(op, sub))?;
            let mut p = ip;
            let mut parts: Vec<String> = Vec::new();
            let mut strings = Vec::new();
            let mut targets = Vec::new();
            for tok in spec {
                match *tok {
                    "D1" => {
                        parts.push(d1(b, p));
                        p += d1len(b, p);
                    }
                    "D2" => {
                        parts.push(d2(b, p));
                        p += d2len(b, p);
                    }
                    "W" => {
                        parts.push(imm(u32le(b, p)).replacen('#', "", 1));
                        p += 4;
                    }
                    "S" => {
                        if p == ip {
                            p += 4;
                        }
                        let (s, q) = cstr(b, p);
                        parts.push(format!("{s:?}"));
                        strings.push(s);
                        p = q;
                    }
                    "TBL8" => {
                        let n = b[ip + 2] as usize;
                        let mut ents = Vec::new();
                        for k in 0..n {
                            let e = ip + 4 + 8 * k;
                            let tgt = u32le(b, e + 4);
                            ents.push(format!("{}%:{}", b.get(e + 2).unwrap_or(&0), if tgt == 0 { "-".into() } else { format!("@{tgt:#x}") }));
                            if tgt != 0 {
                                targets.push(tgt);
                            }
                        }
                        parts.push(format!("random [{}]", ents.join(", ")));
                        p = ip + 4 + 8 * n;
                    }
                    f if f.starts_with('F') => {
                        let n: usize = f[1..].parse().unwrap_or(4);
                        if n > 4 {
                            let words: Vec<String> = (1..n / 4).map(|k| format!("{:08x}", u32le(b, ip + 4 * k))).collect();
                            parts.push(format!("{:02x}{:02x} {}", b[ip + 2], b[ip + 3], words.join(" ")));
                        } else if b[ip + 2] != 0 || b[ip + 3] != 0 {
                            parts.push(format!("{:02x}{:02x}", b[ip + 2], b[ip + 3]));
                        }
                        // 0x2c/00 and 0x2c/01: conditional branches to word targets
                        if op == 0x2c && sub <= 1 {
                            for k in 1..n / 4 {
                                let tgt = u32le(b, ip + 4 * k);
                                if tgt != 0 {
                                    targets.push(tgt);
                                }
                            }
                        }
                        p = ip + n;
                    }
                    _ => {}
                }
            }
            if p > b.len() {
                return None;
            }
            Ins { len: p - ip, text: format!("op{op:02x}.{sub:02x} {}", parts.join(", ")).trim_end().to_string(), targets, term: false, strings }
        }
    };
    if ip + ins.len > b.len() {
        return None;
    }
    Some(ins)
}

fn chain_ok(t: &Table, b: &[u8], mut ip: usize, n: usize) -> bool {
    for i in 0..n {
        if ip >= b.len() {
            return false;
        }
        match decode(t, b, ip) {
            Some(x) => {
                if i == 0 && b[ip] == 0 {
                    return false;
                }
                ip += x.len
            }
            None => return false,
        }
    }
    true
}

/// Disassemble a SEQ file into a JSON document.
pub fn dump(b: &[u8], source: &str) -> Value {
    let t = Table::new();
    let len = b.len();
    // 1) recursive descent from 0x10, plus code pointers found in operands
    let mut seen: BTreeMap<usize, Ins> = BTreeMap::new();
    let mut labels: BTreeSet<usize> = BTreeSet::new();
    let mut seeds: BTreeSet<usize> = BTreeSet::new();
    let mut work = vec![0x10usize];
    labels.insert(0x10);
    // pointer tables: runs of >= 4 consecutive words that all point at decodable code
    let mut tables = 0usize;
    {
        let ok = |v: usize| v >= 0x10 && v < len && v % 4 == 0 && chain_ok(&t, b, v, 4);
        let mut o = 0x10;
        while o + 4 <= len {
            let mut n = 0;
            while o + 4 * (n + 1) <= len && ok(u32le(b, o + 4 * n) as usize) {
                n += 1;
            }
            if n >= 4 {
                tables += 1;
                for k in 0..n {
                    let v = u32le(b, o + 4 * k) as usize;
                    if seeds.insert(v) {
                        labels.insert(v);
                        work.push(v);
                    }
                }
                o += 4 * n;
            } else {
                o += 4;
            }
        }
    }
    loop {
        while let Some(start) = work.pop() {
            let mut ip = start;
            while ip + 4 <= len && !seen.contains_key(&ip) {
                let Some(ins) = decode(&t, b, ip) else { break };
                for &tg in &ins.targets {
                    let tg = tg as usize;
                    if tg >= 0x10 && tg < len && tg % 4 == 0 {
                        labels.insert(tg);
                        work.push(tg);
                    }
                }
                let (l, term) = (ins.len, ins.term);
                seen.insert(ip, ins);
                if term {
                    break;
                }
                ip += l;
            }
        }
        let mut new = Vec::new();
        for (&ip, ins) in &seen {
            let mut o = ip + 4;
            while o < ip + ins.len {
                let v = u32le(b, o) as usize;
                if v >= 0x10 && v < len && v % 4 == 0 && !seen.contains_key(&v) && !seeds.contains(&v) && chain_ok(&t, b, v, 6) {
                    seeds.insert(v);
                    new.push(v);
                }
                o += 4;
            }
        }
        if new.is_empty() {
            break;
        }
        for v in new {
            labels.insert(v);
            work.push(v);
        }
    }
    let verified_bytes: usize = seen.values().map(|i| i.len).sum();

    // 2) linear listing: verified code, then best-effort decode of gaps, data words otherwise
    let mut listing = Vec::new();
    let mut hist: BTreeMap<String, usize> = BTreeMap::new();
    let mut strings = Vec::new();
    let mut ip = 0x10usize;
    let mut unverified = 0usize;
    let mut data_bytes = 0usize;
    let mut data_run: Vec<u32> = Vec::new();
    let mut data_start = 0usize;
    let flush = |listing: &mut Vec<String>, run: &mut Vec<u32>, start: usize| {
        if run.is_empty() {
            return;
        }
        for (k, chunk) in run.chunks(4).enumerate() {
            let off = start + k * 16;
            if chunk.iter().all(|&w| labels.contains(&(w as usize))) {
                let l: Vec<String> = chunk.iter().map(|w| format!("loc_{w:x}")).collect();
                listing.push(format!("{off:06x}:  .ptr  {}", l.join(", ")));
                continue;
            }
            let hex: Vec<String> = chunk.iter().map(|w| format!("{w:08x}")).collect();
            let bytes: Vec<u8> = chunk.iter().flat_map(|w| w.to_le_bytes()).collect();
            let asc: String = bytes.iter().map(|&c| if (0x20..0x7f).contains(&c) { c as char } else { '.' }).collect();
            let floats: Vec<String> = chunk
                .iter()
                .map(|&w| {
                    let e = (w >> 23) & 0xff;
                    if w != 0 && (110..=150).contains(&e) { format!("{}", (f32::from_bits(w) * 1000.0).round() / 1000.0) } else { "-".into() }
                })
                .collect();
            let fl = if floats.iter().any(|f| f != "-") { format!("  f32[{}]", floats.join(" ")) } else { String::new() };
            listing.push(format!("{off:06x}:  .data {}  |{asc}|{fl}", hex.join(" ")));
        }
        run.clear();
    };
    while ip + 4 <= len {
        let (ins, verified) = match seen.get(&ip) {
            Some(i) => (Some(Ins { len: i.len, text: i.text.clone(), targets: vec![], term: false, strings: i.strings.clone() }), true),
            None => (decode(&t, b, ip).filter(|_| u32le(b, ip) != 0), false),
        };
        // don't let an unverified decode swallow a verified instruction start
        let ins = ins.filter(|i| verified || !(ip + 4..ip + i.len).any(|q| seen.contains_key(&q)));
        match ins {
            Some(i) => {
                flush(&mut listing, &mut data_run, data_start);
                if labels.contains(&ip) {
                    listing.push(format!("loc_{ip:x}:"));
                }
                let raw: Vec<String> = (0..i.len / 4).take(4).map(|k| b[ip + 4 * k..ip + 4 * k + 4].iter().map(|c| format!("{c:02x}")).collect::<String>()).collect();
                let more = if i.len > 16 { " .." } else { "" };
                listing.push(format!("{ip:06x}:{} {:<36}{}{more}", if verified { ' ' } else { '?' }, raw.join(" "), i.text));
                let key = if b[ip] <= 1 { i.text.split_whitespace().next().unwrap_or("").to_string() } else { format!("op{:02x}.{:02x}", b[ip], b[ip + 1]) };
                *hist.entry(key).or_default() += 1;
                for s in i.strings {
                    if !s.is_empty() {
                        strings.push(json!({"offset": format!("{ip:#x}"), "text": s}));
                    }
                }
                if !verified {
                    unverified += i.len;
                }
                ip += i.len;
            }
            None => {
                if data_run.is_empty() {
                    data_start = ip;
                }
                data_run.push(u32le(b, ip));
                data_bytes += 4;
                ip += 4;
                if data_run.len() >= 64 {
                    flush(&mut listing, &mut data_run, data_start);
                }
            }
        }
    }
    flush(&mut listing, &mut data_run, data_start);

    // strings embedded in data (file names like "chr/yug/1750")
    let mut refs: BTreeSet<String> = BTreeSet::new();
    let mut run = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        if (0x20..0x7f).contains(&c) {
            run.push(c);
        } else {
            if run.len() >= 6 {
                let s = String::from_utf8_lossy(&run).to_string();
                if s.contains('/') && s.chars().all(|ch| ch.is_ascii_alphanumeric() || "/._-".contains(ch)) {
                    refs.insert(s);
                }
            }
            run.clear();
        }
        let _ = i;
    }

    let hdr: Vec<u32> = (0..4).map(|k| u32le(b, 4 * k)).collect();
    let mut hist_sorted: Vec<(String, usize)> = hist.into_iter().collect();
    hist_sorted.sort_by(|a, b| b.1.cmp(&a.1));
    json!({
        "format": "Bloody Roar 3 SEQ script (bytecode for the game's script VM)",
        "source": source,
        "size": len,
        "header": {"word0": hdr[0], "word1": format!("{:#x}", hdr[1]), "word2": format!("{:#x}", hdr[2]), "word3": hdr[3]},
        "notes": [
            "Raw bytes are shown in file order (first byte = opcode, second = sub-op). Disassembled with an opcode table recovered from the interpreter in SLUS_202.12 (dispatcher table at 0x1f64a0).",
            "Lines marked ':' were reached by following control flow from 0x10 and code pointers; lines marked '?' are best-effort linear decodes of the remaining bytes and may be data.",
            "Operands: rN thread register, gN global register, sysN system variable, #imm immediate, [base +off] memory. Jump/call targets (@offset) are file offsets.",
            "opXX.YY are game-specific commands (character state, motion, effects, sound, camera); only control flow (sub-ops of op 01) is named."
        ],
        "summary": {
            "verified_code_bytes": verified_bytes,
            "unverified_code_bytes": unverified,
            "data_bytes": data_bytes,
            "labels": labels.len(),
            "pointer_tables": tables,
            "opcode_histogram": hist_sorted.iter().take(40).map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "file_references": refs,
            "strings": strings,
        },
        "listing": listing,
    })
}
