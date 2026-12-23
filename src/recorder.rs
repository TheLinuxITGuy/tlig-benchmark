//! Flight recorder files (`.tligtrace`): gzip-compressed JSON lines, one
//! header followed by one snapshot per line. See docs/recordings.md.

use crate::model::{ProcFacts, Snapshot};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXTENSION: &str = "tligtrace";
const FORMAT: &str = "tlig-trace";
const VERSION: u32 = 1;
/// Stops a damaged or hostile file from filling memory.
const MAX_BYTES: u64 = 2 << 30;
const MAX_LINE: u64 = 8 << 20;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Header {
    pub format: String,
    pub version: u32,
    pub app: String,
    pub created: f64,
    pub interval_ms: u64,
    pub cpu: String,
}

pub struct Writer {
    out: GzEncoder<BufWriter<File>>,
    pub path: PathBuf,
    pub frames: usize,
    first: f64,
    last: f64,
}

impl Writer {
    pub fn create(folder: &Path, interval_ms: u64) -> std::io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let created = crate::fmt::now();
        let stem = crate::fmt::datetime(created).replace(':', "-").replace(' ', " at ");
        // Two recordings in the same second must not overwrite each other.
        let (path, file) = (0..100)
            .find_map(|i| {
                let n = if i == 0 { format!("{stem}.{EXTENSION}") } else { format!("{stem} ({i}).{EXTENSION}") };
                let p = folder.join(n);
                match File::create_new(&p) {
                    Ok(f) => Some(Ok((p, f))),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => Some(Err(e)),
                }
            })
            .unwrap_or_else(|| Err(std::io::Error::other("too many recordings with this name")))?;
        let mut w = Self { out: GzEncoder::new(BufWriter::new(file), Compression::fast()), path, frames: 0, first: 0.0, last: 0.0 };
        let cpu = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|s| Some(s.lines().find(|l| l.starts_with("model name"))?.split_once(':')?.1.trim().to_owned()));
        let h = Header { format: FORMAT.into(), version: VERSION, app: env!("CARGO_PKG_VERSION").into(), created, interval_ms, cpu: cpu.unwrap_or_default() };
        serde_json::to_writer(&mut w.out, &h)?;
        w.out.write_all(b"\n")?;
        Ok(w)
    }

    pub fn push(&mut self, s: &Snapshot) -> std::io::Result<()> {
        let mut s = s.clone();
        for p in &mut s.procs {
            // Command lines can hold passwords and paths, and people share recordings.
            p.facts = Arc::new(ProcFacts { name: p.facts.name.clone(), kernel: p.facts.kernel, ..Default::default() });
        }
        serde_json::to_writer(&mut self.out, &s)?;
        self.out.write_all(b"\n")?;
        if self.frames == 0 {
            self.first = s.t;
        }
        self.last = s.t;
        self.frames += 1;
        // If the computer crashes, everything up to the last flush can still be replayed.
        if self.frames.is_multiple_of(10) {
            self.out.flush()?;
        }
        Ok(())
    }

    pub fn seconds(&self) -> f64 {
        self.last - self.first
    }

    pub fn finish(self) -> std::io::Result<PathBuf> {
        let mut f = self.out.finish()?;
        f.flush()?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(self.path)
    }
}

pub struct Recording {
    pub header: Header,
    pub frames: Vec<Arc<Snapshot>>,
    pub path: PathBuf,
    /// The file ended early, for example after a power cut.
    pub cut_short: bool,
}

impl Recording {
    pub fn load(path: &Path) -> Result<Self, String> {
        let f = File::open(path).map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
        let mut r = BufReader::new(MultiGzDecoder::new(BufReader::new(f)).take(MAX_BYTES));
        let bad = || "This isn't a TLIG Benchmark recording.".to_owned();
        let mut line = vec![];
        r.by_ref().take(MAX_LINE).read_until(b'\n', &mut line).map_err(|_| bad())?;
        let header: Header = serde_json::from_slice(&line).map_err(|_| bad())?;
        if header.format != FORMAT {
            return Err(bad());
        }
        if header.version > VERSION {
            return Err("This recording was made by a newer version. Update TLIG Benchmark to open it.".into());
        }
        let mut frames: Vec<Arc<Snapshot>> = vec![];
        let mut cut_short = false;
        loop {
            line.clear();
            match r.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) => match serde_json::from_slice::<Snapshot>(&line) {
                    Ok(s) if s.t.is_finite() && frames.last().is_none_or(|l| s.t >= l.t) => frames.push(Arc::new(s)),
                    // The clock went backwards (time sync): skip that sample.
                    Ok(_) => {}
                    Err(_) => {
                        cut_short = true;
                        break;
                    }
                },
                Err(_) => {
                    cut_short = true;
                    break;
                }
            }
        }
        if frames.is_empty() {
            return Err("This recording is empty.".into());
        }
        Ok(Self { header, frames, path: path.into(), cut_short })
    }

    pub fn duration(&self) -> f64 {
        self.frames.last().map_or(0.0, |l| l.t) - self.frames.first().map_or(0.0, |f| f.t)
    }

    /// The last frame at or before `at` seconds from the start.
    pub fn index_at(&self, at: f64) -> usize {
        let t = self.frames[0].t + at;
        self.frames.partition_point(|f| f.t <= t).saturating_sub(1)
    }
}

/// Saved recordings, newest first: (path, bytes, modified).
pub fn saved(folder: &Path) -> Vec<(PathBuf, u64, f64)> {
    let mut v: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
            Some((e.path(), m.len(), t))
        })
        .collect();
    v.sort_by(|a, b| b.2.total_cmp(&a.2));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Proc;

    fn dir(n: &str) -> PathBuf {
        std::env::temp_dir().join(format!("tlig-rec-{n}-{}", std::process::id()))
    }

    fn snap(t: f64) -> Snapshot {
        let facts = ProcFacts { name: "app".into(), cmdline: "app --password=hunter2".into(), user: "me".into(), ..Default::default() };
        let mut s = Snapshot { t, procs: vec![Proc { pid: 9, facts: Arc::new(facts), ..Default::default() }], ..Default::default() };
        s.cpu.usage = Some(t as f32);
        s
    }

    #[test]
    fn round_trip_without_private_details() {
        let d = dir("a");
        let mut w = Writer::create(&d, 1000).unwrap();
        for i in 0..25 {
            w.push(&snap(100.0 + i as f64)).unwrap();
        }
        assert_eq!(w.seconds(), 24.0);
        let p = w.finish().unwrap();
        let r = Recording::load(&p).unwrap();
        assert_eq!((r.frames.len(), r.duration(), r.cut_short), (25, 24.0, false));
        assert_eq!(r.frames[3].cpu.usage, Some(103.0));
        assert_eq!(r.frames[0].procs[0].facts.name, "app");
        assert_eq!(r.frames[0].procs[0].facts.cmdline, "");
        assert_eq!((r.index_at(0.0), r.index_at(3.9), r.index_at(999.0)), (0, 3, 24));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn survives_a_crash_and_rejects_junk() {
        let d = dir("b");
        let mut w = Writer::create(&d, 1000).unwrap();
        for i in 0..35 {
            w.push(&snap(i as f64)).unwrap();
        }
        let p = w.finish().unwrap();
        let bytes = std::fs::read(&p).unwrap();
        std::fs::write(&p, &bytes[..bytes.len() - 60]).unwrap();
        let r = Recording::load(&p).unwrap();
        assert!(r.cut_short && r.frames.len() >= 25, "{}", r.frames.len());
        std::fs::write(&p, b"hello").unwrap();
        assert!(Recording::load(&p).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
