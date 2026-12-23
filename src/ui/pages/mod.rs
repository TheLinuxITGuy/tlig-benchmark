//! One function per page.

mod bench;
mod disk;
mod manage;
mod monitor;
mod options;
mod procs;

use super::widgets::*;
use super::{App, Page};
use crate::i18n::t;
use crate::jobs::Job;
use crate::linux as lx;
use crate::egui::*;

/// What pages remember between frames.
pub struct State {
    pub live: bool,
    pub procs: procs::State,
    pub recorder: monitor::RecorderState,
    pub services: List<Vec<lx::services::Service>>,
    pub startup: List<Vec<lx::startup::StartupApp>>,
    pub sessions: List<Vec<lx::users::Session>>,
    pub connections: List<Vec<lx::connections::Connection>>,
    pub apps: List<Vec<lx::apps::App>>,
    pub drivers: List<lx::drivers::Drivers>,
    pub bench: bench::State,
    pub disk: disk::State,
}

/// A list loaded in the background, with its filter and selection.
pub struct List<T> {
    pub job: Job<Result<T, String>>,
    pub filter: String,
    pub view: String,
    pub selected: Option<String>,
    pub detail: Job<(String, Result<String, String>)>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self { job: Job::default(), filter: String::new(), view: String::new(), selected: None, detail: Job::default() }
    }
}

impl State {
    pub fn new(live: bool) -> Self {
        Self {
            live,
            procs: Default::default(),
            recorder: Default::default(),
            services: Default::default(),
            startup: Default::default(),
            sessions: Default::default(),
            connections: Default::default(),
            apps: Default::default(),
            drivers: Default::default(),
            bench: bench::State::new(live),
            disk: disk::State::new(live),
        }
    }
    /// Something was changed: read the lists again.
    pub fn stale(&mut self) {
        self.services.job.stale();
        self.startup.job.stale();
        self.sessions.job.stale();
        self.apps.job.stale();
    }
}

/// Pages whose graphs move.
pub fn animated(p: Page) -> bool {
    matches!(p, Page::Summary | Page::Performance | Page::Recorder | Page::Power)
}

/// Controls on the right of the page title.
pub fn toolbar(a: &mut App, ui: &mut Ui) {
    if animated(a.page) && a.page != Page::Summary {
        let names = [(60, "1 min"), (120, "2 min"), (300, "5 min"), (900, "15 min"), (3600, "1 hour")];
        let now = names.iter().find(|n| n.0 == a.settings.history_s).map_or_else(|| format!("{} s", a.settings.history_s), |n| n.1.into());
        combo(ui, t("History"), 80.0, now, |ui| {
            for (s, n) in names {
                ui.selectable_value(&mut a.settings.history_s, s, n);
            }
        });
        text(ui, t("History"), 13.5, a.palette.dim);
    }
}

pub fn show(a: &mut App, ui: &mut Ui) {
    match a.page {
        Page::Summary => monitor::summary(a, ui),
        Page::Performance => monitor::performance(a, ui),
        Page::Processes => procs::show(a, ui),
        Page::AppHistory => procs::app_history(a, ui),
        Page::SystemInfo => manage::system_info(a, ui),
        Page::Startup => manage::startup(a, ui),
        Page::Users => manage::users(a, ui),
        Page::Services => manage::services(a, ui),
        Page::Recorder => monitor::recorder(a, ui),
        Page::Power => monitor::power(a, ui),
        Page::Benchmarks => bench::show(a, ui),
        Page::Connections => manage::connections(a, ui),
        Page::Apps => manage::apps(a, ui),
        Page::Drivers => manage::drivers(a, ui),
        Page::DiskSpace => disk::show(a, ui),
        Page::Phone => options::phone(a, ui),
        Page::Settings => options::settings(a, ui),
    }
}

/// Opens the folder a file is in.
pub fn reveal(a: &mut App, p: &std::path::Path) {
    let dir = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
    open_path(a, dir.to_owned());
}

/// Opens a folder, file or web page with the desktop's own app.
pub fn open_path(a: &mut App, p: std::path::PathBuf) {
    // Detached: xdg-open can stay running as long as the app it opens.
    match std::process::Command::new("xdg-open").arg(&p).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
        Err(e) => a.fail(format!("Couldn't open {}: {e}", p.display())),
    }
}
