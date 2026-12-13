//! The game's files in memory, by their path in the extract layout (`image00/CHR/ALI/0000.TTM`,
//! `disc/SLUS_202.12`), and where converted files go (`Out`).
//!
//! The converters read through `Files` instead of the file system, so the same code runs from an extracted folder
//! (the CLI, `Files::from_dir`) and from a disc image without a file system (`runtime`, a browser worker).
//! Paths use '/' and keep the disc's spelling (upper case).

use anyhow::{Context, Result};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Files {
    map: BTreeMap<String, Vec<u8>>,
}

impl Files {
    pub fn new() -> Files {
        Files::default()
    }

    pub fn insert(&mut self, path: impl Into<String>, data: Vec<u8>) {
        self.map.insert(path.into(), data);
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.map.get(path).map(Vec::as_slice)
    }

    /// The file's bytes, or an error naming it.
    pub fn read(&self, path: &str) -> Result<&[u8]> {
        self.get(path).with_context(|| format!("{path}: not found"))
    }

    pub fn exists(&self, path: &str) -> bool {
        self.map.contains_key(path)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Every path, sorted.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    /// The files directly inside `dir` (full paths, sorted).
    pub fn files_in(&self, dir: &str) -> Vec<&str> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        self.map.keys().filter(|k| k.strip_prefix(&prefix).is_some_and(|r| !r.contains('/'))).map(String::as_str).collect()
    }

    /// The names of the folders directly inside `dir` (sorted, each once).
    pub fn subdirs(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let mut v: Vec<String> = self.map.keys().filter_map(|k| k.strip_prefix(&prefix)?.split_once('/').map(|(d, _)| d.to_string())).collect();
        v.dedup();
        v
    }

    /// Every file under `dir` (any depth) whose extension is `ext` (any case), sorted.
    pub fn walk(&self, dir: &str, ext: &str) -> Vec<&str> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        self.map.keys().filter(|k| k.starts_with(&prefix) && extension(k).eq_ignore_ascii_case(ext)).map(String::as_str).collect()
    }

    /// The files of an extracted folder (`raw/`: `disc/…`, `image00/…`) whose path `keep` accepts.
    #[cfg(feature = "cli")]
    pub fn from_dir(root: &std::path::Path, keep: impl Fn(&str) -> bool) -> Result<Files> {
        fn walk(root: &std::path::Path, dir: &std::path::Path, keep: &dyn Fn(&str) -> bool, out: &mut Files) -> Result<()> {
            let mut rd: Vec<_> = std::fs::read_dir(dir).with_context(|| dir.display().to_string())?.flatten().map(|e| e.path()).collect();
            rd.sort();
            for p in rd {
                if p.is_dir() {
                    walk(root, &p, keep, out)?;
                    continue;
                }
                let rel = p.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
                if keep(&rel) {
                    out.insert(rel, std::fs::read(&p).with_context(|| p.display().to_string())?);
                }
            }
            Ok(())
        }
        let mut f = Files::new();
        walk(root, root, &keep, &mut f)?;
        Ok(f)
    }
}

/// The folder part of `path` ("" at the top).
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// The file name of `path`.
pub fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, f)| f)
}

/// The file name without its extension.
pub fn stem(path: &str) -> &str {
    let f = file_name(path);
    f.rsplit_once('.').map_or(f, |(s, _)| s)
}

/// The extension ("" without one).
pub fn extension(path: &str) -> &str {
    let f = file_name(path);
    f.rsplit_once('.').map_or("", |(_, e)| e)
}

/// `dir/name`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{}/{name}", dir.trim_end_matches('/')) }
}

/// Where converted files go: `put` writes `rel` (a '/' path under the output). Shared between threads.
pub trait Out: Sync {
    fn put(&self, rel: &str, data: &[u8]) -> Result<()>;
}

/// An output folder on disk (the CLI).
#[cfg(feature = "cli")]
pub struct DirOut(pub std::path::PathBuf);

#[cfg(feature = "cli")]
impl Out for DirOut {
    fn put(&self, rel: &str, data: &[u8]) -> Result<()> {
        let p = self.0.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&p, data).with_context(|| p.display().to_string())
    }
}

/// Files kept in memory until taken (the runtime: one step's files, then handed to the caller's sink in order).
#[derive(Default)]
pub struct MemOut(pub std::sync::Mutex<Vec<(String, Vec<u8>)>>);

impl Out for MemOut {
    fn put(&self, rel: &str, data: &[u8]) -> Result<()> {
        self.0.lock().map_err(|_| anyhow::anyhow!("output lock poisoned"))?.push((rel.to_string(), data.to_vec()));
        Ok(())
    }
}

impl MemOut {
    /// The files written so far, sorted by path.
    pub fn take(&self) -> Vec<(String, Vec<u8>)> {
        let mut v = self.0.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
}

/// `f` over `items`, on rayon's threads with the `threads` feature, else one after another (same order of results).
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    #[cfg(feature = "threads")]
    {
        use rayon::prelude::*;
        items.par_iter().map(f).collect()
    }
    #[cfg(not(feature = "threads"))]
    {
        items.iter().map(f).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing() {
        let mut f = Files::new();
        for p in ["image00/CHR/ALI/0000.TTM", "image00/CHR/ALI/0000.TI", "image00/CHR/YUG/0000.TTM", "image00/CHR/ALI/sub/X.TTM", "disc/SLUS_202.12"] {
            f.insert(p, vec![1]);
        }
        assert_eq!(f.subdirs("image00/CHR"), ["ALI", "YUG"]);
        assert_eq!(f.files_in("image00/CHR/ALI"), ["image00/CHR/ALI/0000.TI", "image00/CHR/ALI/0000.TTM"]);
        assert_eq!(f.walk("image00", "ttm").len(), 3);
        assert_eq!((parent("a/b/C.TTM"), stem("a/b/C.TTM"), extension("a/b/C.TTM")), ("a/b", "C", "TTM"));
        assert_eq!(join("a/b", "C.TI"), "a/b/C.TI");
    }
}
