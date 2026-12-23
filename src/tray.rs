//! The notification-area icon: a live CPU and memory meter that stays after
//! the window is closed. It runs as its own small process.

use crate::linux::Sampler;
use crate::model::Snapshot;
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use std::os::fd::AsRawFd;
use std::sync::mpsc::{Sender, channel};

struct Tray {
    now: Snapshot,
    disk: String,
    tx: Sender<Msg>,
}

enum Msg {
    Open(&'static [&'static str]),
    Quit,
}

impl Tray {
    fn lines(&self) -> [String; 3] {
        let m = &self.now.mem;
        [
            format!("CPU {}", crate::fmt::opt(self.now.cpu.usage, crate::fmt::pct)),
            format!("Memory {} of {}", crate::fmt::bytes(m.used), crate::fmt::bytes(m.total)),
            self.disk.clone(),
        ]
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "tlig-benchmark".into()
    }
    fn title(&self) -> String {
        "TLIG Benchmark".into()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.tx.send(Msg::Open(&[]));
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "TLIG Benchmark".into(), description: self.lines().join("\n"), ..Default::default() }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![icon(self.now.cpu.usage.unwrap_or(0.0), self.now.mem.pct().unwrap_or(0.0))]
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let mut v: Vec<ksni::MenuItem<Self>> = self.lines().into_iter().map(|l| StandardItem { label: l, enabled: false, ..Default::default() }.into()).collect();
        let item = |label: &str, args: &'static [&'static str]| -> ksni::MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.tx.send(Msg::Open(args));
                }),
                ..Default::default()
            }
            .into()
        };
        v.push(ksni::MenuItem::Separator);
        v.push(item("Open TLIG Benchmark", &[]));
        v.push(item("Open popout", &["--popout"]));
        v.push(StandardItem { label: "Quit".into(), activate: Box::new(|t: &mut Self| drop(t.tx.send(Msg::Quit))), ..Default::default() }.into());
        v
    }
}

/// Two segmented columns, CPU green and memory purple.
fn icon(cpu: f32, mem: f32) -> ksni::Icon {
    const S: i32 = 32;
    let mut data = Vec::with_capacity((S * S * 4) as usize);
    for y in 0..S {
        for x in 0..S {
            let col = match x {
                4..=13 => Some((cpu, [0x4a, 0xde, 0x80])),
                18..=27 => Some((mem, [0xc0, 0x84, 0xfc])),
                _ => None,
            };
            // Six segments of four pixels with one-pixel gaps.
            let row = (y - 1) / 5;
            let px = match col {
                Some((v, c)) if y >= 1 && (y - 1) % 5 < 4 && row < 6 => {
                    let lit = (5 - row) as f32 * 100.0 / 6.0 < v.max(1.0);
                    [if lit { 255 } else { 70 }, c[0], c[1], c[2]]
                }
                _ => [0; 4],
            };
            data.extend(px);
        }
    }
    ksni::Icon { width: S, height: S, data }
}

fn disk_free() -> String {
    crate::diskspace::free_space(std::path::Path::new("/")).map_or("Disk —".into(), |(f, t)| format!("Disk {} free of {}", crate::fmt::bytes(f), crate::fmt::bytes(t)))
}

/// None if a tray icon is already running.
fn single() -> Option<std::fs::File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(crate::paths::cache);
    let _ = std::fs::create_dir_all(&dir);
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("tlig-benchmark-tray.lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

/// Starts this program again, separate from the current one.
pub fn launch(args: &[&str]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let null = std::process::Stdio::null;
    std::process::Command::new(exe).args(args).stdin(null()).stdout(null()).stderr(null()).process_group(0).spawn().map(|mut c| {
        // Collects the exit status, so no zombie is left behind.
        std::thread::spawn(move || c.wait());
    }).map_err(|e| format!("Couldn't start TLIG Benchmark: {e}"))
}

pub fn run() -> Result<(), String> {
    let Some(_lock) = single() else { return Ok(()) };
    let (tx, rx) = channel();
    let mut s = Sampler::new();
    s.sample(true);
    let h = Tray { now: Snapshot::default(), disk: disk_free(), tx }.spawn().map_err(|e| format!("No notification area was found: {e}"))?;
    loop {
        match rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(Msg::Open(args)) => launch(args)?,
            Ok(Msg::Quit) => {
                h.shutdown().wait();
                return Ok(());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let now = s.sample(true);
                if h.update(|t| {
                    t.now = now;
                    t.disk = disk_free();
                }).is_none()
                {
                    return Ok(());
                }
            }
            Err(_) => return Ok(()),
        }
    }
}
