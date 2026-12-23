//! Slow work off the drawing thread.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub struct Job<T> {
    rx: Option<Receiver<T>>,
    pub value: Option<T>,
    done: Option<Instant>,
}

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self { rx: None, value: None, done: None }
    }
}

impl<T: Send + 'static> Job<T> {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    /// Starts unless it is already running.
    pub fn start(&mut self, ctx: &crate::egui::Context, f: impl FnOnce() -> T + Send + 'static) {
        if self.running() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }
    /// True once, when a result has just arrived.
    pub fn poll(&mut self) -> bool {
        match self.rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(v)) => {
                self.value = Some(v);
                self.done = Some(Instant::now());
                self.rx = None;
                true
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.rx = None;
                self.done = Some(Instant::now());
                false
            }
            _ => false,
        }
    }
    /// Runs now if it never ran, then again whenever the result is this old.
    pub fn refresh(&mut self, ctx: &crate::egui::Context, every: Duration, f: impl FnOnce() -> T + Send + 'static) {
        self.poll();
        if self.done.is_none_or(|d| d.elapsed() > every) {
            self.start(ctx, f);
        }
    }
    pub fn stale(&mut self) {
        self.done = None;
    }
}
