//! Finds what is using a disk.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
    pub current: Mutex<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
    /// Largest first.
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub root: PathBuf,
    pub tree: Node,
    pub largest: Vec<(PathBuf, u64)>,
    pub denied: u64,
    pub seconds: f64,
    pub when: f64,
}

/// What stays in the history once a scan is finished.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Past {
    pub root: PathBuf,
    pub when: f64,
    pub size: u64,
    pub files: u64,
    pub top: Vec<(String, u64)>,
}

const LARGEST: usize = 200;
/// Folders keep this many children; the rest are summed into one entry.
const KEEP: usize = 60;

struct Walk<'a> {
    p: &'a Progress,
    dev: u64,
    /// Hard links: count each file once.
    seen: Mutex<HashSet<u64>>,
    largest: Mutex<Vec<(PathBuf, u64)>>,
    denied: AtomicU64,
}

/// Stays on one filesystem and never follows links. None if cancelled.
pub fn scan(root: &Path, p: &Progress) -> Result<Option<Scan>, String> {
    let start = std::time::Instant::now();
    let meta = std::fs::metadata(root).map_err(|e| format!("Couldn't open {}: {e}", root.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} isn't a folder.", root.display()));
    }
    let w = Walk { p, dev: meta.dev(), seen: Mutex::default(), largest: Mutex::default(), denied: 0.into() };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let mut tree = w.folder(root, threads);
    tree.name = root.display().to_string();
    if p.cancel.load(Relaxed) {
        return Ok(None);
    }
    let mut largest = w.largest.into_inner().unwrap_or_default();
    largest.sort_by_key(|f| std::cmp::Reverse(f.1));
    largest.truncate(LARGEST);
    Ok(Some(Scan { root: root.into(), tree, largest, denied: w.denied.into_inner(), seconds: start.elapsed().as_secs_f64(), when: crate::fmt::now() }))
}

impl Walk<'_> {
    fn folder(&self, path: &Path, threads: usize) -> Node {
        let mut n = Node { name: path.file_name().unwrap_or_default().to_string_lossy().into(), dir: true, ..Default::default() };
        if self.p.cancel.load(Relaxed) {
            return n;
        }
        let Ok(rd) = std::fs::read_dir(path) else {
            self.denied.fetch_add(1, Relaxed);
            return n;
        };
        if threads > 1
            && let Ok(mut c) = self.p.current.try_lock()
        {
            *c = path.display().to_string();
        }
        let mut dirs = vec![];
        for e in rd.flatten() {
            // DirEntry::metadata doesn't follow links.
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                // btrfs gives every subvolume its own device number, so / and /home differ there.
                if m.dev() == self.dev || !is_mount(&e.path()) {
                    dirs.push(e.path());
                }
                continue;
            }
            if m.nlink() > 1 && !self.seen.lock().unwrap().insert(m.ino()) {
                continue;
            }
            // Space really used, not the apparent size: sparse files and compression count.
            let size = m.blocks() * 512;
            self.p.files.fetch_add(1, Relaxed);
            self.p.bytes.fetch_add(size, Relaxed);
            n.size += size;
            n.files += 1;
            if size > 1 << 20 {
                let mut l = self.largest.lock().unwrap();
                l.push((e.path(), size));
                if l.len() > LARGEST * 8 {
                    l.sort_by_key(|f| std::cmp::Reverse(f.1));
                    l.truncate(LARGEST);
                }
            }
            n.children.push(Node { name: e.file_name().to_string_lossy().into(), size, files: 1, ..Default::default() });
        }
        if threads > 1 && dirs.len() > 1 {
            let queue = Mutex::new(dirs.into_iter());
            let workers = threads.min(8);
            let found: Vec<Node> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..workers)
                    .map(|_| {
                        s.spawn(|| {
                            let mut v = vec![];
                            loop {
                                let Some(d) = queue.lock().unwrap().next() else { break v };
                                v.push(self.folder(&d, 1));
                            }
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            n.children.extend(found);
        } else {
            for d in dirs {
                let c = self.folder(&d, threads);
                n.children.push(c);
            }
        }
        for c in n.children.iter().filter(|c| c.dir) {
            n.size += c.size;
            n.files += c.files;
        }
        n.children.sort_by_key(|c| std::cmp::Reverse(c.size));
        if n.children.len() > KEEP {
            let rest = n.children.split_off(KEEP);
            n.children.push(Node { name: format!("{} smaller items", rest.len()), size: rest.iter().map(|r| r.size).sum(), files: rest.iter().map(|r| r.files).sum(), ..Default::default() });
        }
        n
    }
}

fn is_mount(p: &Path) -> bool {
    use std::sync::OnceLock;
    static MOUNTS: OnceLock<HashSet<PathBuf>> = OnceLock::new();
    MOUNTS
        .get_or_init(|| {
            std::fs::read_to_string("/proc/self/mounts").unwrap_or_default().lines().filter_map(|l| Some(PathBuf::from(l.split(' ').nth(1)?.replace("\\040", " ")))).collect()
        })
        .contains(p)
}

impl Node {
    pub fn find(&self, path: &[String]) -> Option<&Node> {
        path.iter().try_fold(self, |n, p| n.children.iter().find(|c| c.dir && c.name == *p))
    }
}

fn history_path() -> PathBuf {
    crate::paths::data().join("disk-scans.json")
}

pub fn history() -> Vec<Past> {
    std::fs::read(history_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn remember(s: &Scan) -> Vec<Past> {
    let mut h = history();
    h.insert(0, Past { root: s.root.clone(), when: s.when, size: s.tree.size, files: s.tree.files, top: s.tree.children.iter().take(12).map(|c| (c.name.clone(), c.size)).collect() });
    h.truncate(50);
    save_history(&h);
    h
}

pub fn save_history(h: &[Past]) {
    if let Ok(b) = serde_json::to_vec(h) {
        let _ = crate::paths::write_atomic(&history_path(), &b);
    }
}

pub fn free_space(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c.as_ptr(), &mut s) == 0).then(|| (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
    }
}

pub type Shared = Arc<Progress>;

/// Squarified treemap: rectangles whose area matches each value.
pub fn treemap(values: &[u64], (mut x, mut y, mut w, mut h): (f32, f32, f32, f32)) -> Vec<(f32, f32, f32, f32)> {
    let total: f64 = values.iter().map(|v| *v as f64).sum();
    let mut out = Vec::with_capacity(values.len());
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        return vec![(x, y, 0.0, 0.0); values.len()];
    }
    let scale = (w as f64 * h as f64) / total;
    let areas: Vec<f32> = values.iter().map(|v| (*v as f64 * scale) as f32).collect();
    let mut i = 0;
    while i < areas.len() {
        let side = w.min(h).max(0.001);
        let worst = |s: f32, max: f32, min: f32| ((side * side * max) / (s * s)).max((s * s) / (side * side * min.max(1e-6)));
        let (mut sum, first) = (areas[i].max(1e-6), areas[i].max(1e-6));
        let mut j = i + 1;
        while j < areas.len() && worst(sum + areas[j], first, areas[j]) <= worst(sum, first, areas[j - 1]) {
            sum += areas[j];
            j += 1;
        }
        let thick = (sum / side).min(w.max(h));
        let mut off = 0.0;
        for a in &areas[i..j] {
            let len = a / thick.max(1e-6);
            out.push(if w >= h { (x, y + off, thick, len) } else { (x + off, y, len, thick) });
            off += len;
        }
        if w >= h {
            x += thick;
            w = (w - thick).max(0.0);
        } else {
            y += thick;
            h = (h - thick).max(0.0);
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_once_per_hard_link() {
        let d = std::env::temp_dir().join(format!("tlig-scan-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::create_dir_all(d.join("c")).unwrap();
        std::fs::write(d.join("a/b/big"), vec![1u8; 3 << 20]).unwrap();
        std::fs::hard_link(d.join("a/b/big"), d.join("c/link")).unwrap();
        std::os::unix::fs::symlink("/", d.join("c/root")).unwrap();
        let s = scan(&d, &Progress::default()).unwrap().unwrap();
        assert_eq!(s.tree.files, 2, "one file and one symlink");
        assert!(s.tree.size >= 3 << 20 && s.tree.size < 4 << 20, "{}", s.tree.size);
        assert_eq!(s.largest.len(), 1);
        let p = Progress::default();
        p.cancel.store(true, Relaxed);
        assert!(scan(&d, &p).unwrap().is_none());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn treemap_fills_the_area() {
        let v = [600, 300, 200, 100, 50, 1];
        let r = treemap(&v, (0.0, 0.0, 400.0, 200.0));
        let area: f32 = r.iter().map(|r| r.2 * r.3).sum();
        assert!((area - 80_000.0).abs() < 100.0, "{area}");
        assert!(r.iter().all(|r| r.0 >= -0.1 && r.1 >= -0.1 && r.0 + r.2 <= 400.5 && r.1 + r.3 <= 200.5), "{r:?}");
        assert_eq!(treemap(&[0, 0], (0.0, 0.0, 10.0, 10.0)).len(), 2);
    }
}
