//! The sampling thread. The window, the recorder and the remote view all read
//! what it publishes, so nothing is ever measured twice.

use crate::linux::Sampler;
use crate::model::Snapshot;
use crate::recorder::Writer;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// An hour at one sample a second.
pub const HISTORY: usize = 3600;

#[derive(Default)]
pub struct Shared {
    pub interval_ms: AtomicU64,
    pub include_self: AtomicBool,
    stop: AtomicBool,
    latest: Mutex<Option<Arc<Snapshot>>>,
    history: Mutex<VecDeque<Arc<Snapshot>>>,
    recorder: Mutex<Option<Writer>>,
}

/// A panic elsewhere must not take the readings down with it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        lock(&self.latest).clone()
    }
    pub fn history(&self) -> Vec<Arc<Snapshot>> {
        lock(&self.history).iter().cloned().collect()
    }
    /// Adds a sample as if it had just been measured.
    pub fn publish(&self, s: Snapshot) {
        let slim = Arc::new(s.slim(12));
        let mut failed = false;
        if let Some(w) = lock(&self.recorder).as_mut() {
            failed = w.push(&slim).is_err();
        }
        if failed {
            // Disk full or folder removed: stop here so the part already saved stays good.
            let _ = self.stop_recording();
        }
        let mut h = lock(&self.history);
        h.push_back(slim);
        while h.len() > HISTORY {
            h.pop_front();
        }
        drop(h);
        *lock(&self.latest) = Some(Arc::new(s));
    }
    pub fn start_recording(&self) -> Result<PathBuf, String> {
        let w = Writer::create(&crate::paths::recordings(), self.interval_ms.load(Relaxed)).map_err(|e| format!("Couldn't start recording: {e}"))?;
        let p = w.path.clone();
        *lock(&self.recorder) = Some(w);
        Ok(p)
    }
    pub fn stop_recording(&self) -> Option<Result<PathBuf, String>> {
        let w = lock(&self.recorder).take()?;
        Some(w.finish().map_err(|e| format!("Couldn't finish the recording: {e}")))
    }
    /// (seconds recorded, frames) while recording.
    pub fn recording(&self) -> Option<(f64, usize)> {
        lock(&self.recorder).as_ref().map(|w| (w.seconds(), w.frames))
    }
}

pub struct Engine {
    pub shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Engine {
    pub fn start(interval_ms: u64, include_self: bool, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared { interval_ms: interval_ms.into(), include_self: include_self.into(), ..Default::default() });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("sampler".into())
            .spawn(move || {
                let mut sampler = Sampler::new();
                // Two quick samples, so the first screen has rates instead of blanks.
                sampler.sample(true);
                nap(&s, Duration::from_millis(250));
                while !s.stop.load(Relaxed) {
                    let t = Instant::now();
                    s.publish(sampler.sample(s.include_self.load(Relaxed)));
                    wake();
                    let every = Duration::from_millis(s.interval_ms.load(Relaxed).clamp(250, 10_000));
                    nap(&s, every.saturating_sub(t.elapsed()));
                }
            })
            .ok();
        Self { shared, thread }
    }
}

/// Sleeps in short steps so closing the window is instant.
fn nap(s: &Shared, d: Duration) {
    let end = Instant::now() + d;
    while !s.stop.load(Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = self.shared.stop_recording();
    }
}
