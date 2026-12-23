//! The window.

pub mod icons;
pub mod pages;
pub mod popout;
pub mod saver;
pub mod theme;
pub mod widgets;

use crate::engine::{Engine, Shared};
use crate::i18n::t;
use crate::jobs::Job;
use crate::model::Snapshot;
use crate::recorder::Recording;
use crate::settings::{Settings, Tint};
use crate::egui::*;
use egui_phosphor::regular as ph;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use theme::{Palette, SystemTheme, heading, mix};
use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Summary,
    Performance,
    Processes,
    AppHistory,
    SystemInfo,
    Startup,
    Users,
    Services,
    Recorder,
    Power,
    Benchmarks,
    Connections,
    Apps,
    Drivers,
    DiskSpace,
    Phone,
    Settings,
}

impl Page {
    pub const ALL: [(Page, &'static str, &'static str); 17] = [
        (Page::Summary, "Summary", ph::GAUGE),
        (Page::Performance, "Performance", ph::PULSE),
        (Page::Processes, "Processes", ph::LIST_BULLETS),
        (Page::AppHistory, "App history", ph::CLOCK_COUNTER_CLOCKWISE),
        (Page::SystemInfo, "System info", ph::INFO),
        (Page::Startup, "Startup apps", ph::POWER),
        (Page::Users, "Users", ph::USERS),
        (Page::Services, "Services", ph::GEAR_SIX),
        (Page::Recorder, "Flight recorder", ph::RECORD),
        (Page::Benchmarks, "Benchmarks", ph::SPEEDOMETER),
        (Page::Power, "Power & frequency", ph::LIGHTNING),
        (Page::Connections, "Connections", ph::PLUGS_CONNECTED),
        (Page::Apps, "Installed apps", ph::SQUARES_FOUR),
        (Page::Drivers, "Drivers", ph::PUZZLE_PIECE),
        (Page::DiskSpace, "Disk space", ph::CHART_PIE_SLICE),
        (Page::Phone, "Phone view", ph::DEVICE_MOBILE),
        (Page::Settings, "Settings", ph::SLIDERS_HORIZONTAL),
    ];
    const TOOLS: usize = 8;
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

/// The readings one frame is drawn from, live or replayed.
#[derive(Clone)]
pub struct Moment {
    pub now: Arc<Snapshot>,
    pub hist: Arc<Vec<Arc<Snapshot>>>,
    pub end: f64,
    pub window: f64,
    pub gap: f64,
}

impl Moment {
    pub fn view(&self) -> View<'_> {
        View { now: &self.now, hist: &self.hist, end: self.end, window: self.window, gap: self.gap }
    }
}

pub struct Replay {
    pub name: String,
    pub frames: Arc<Vec<Arc<Snapshot>>>,
    pub cut_short: bool,
    pub at: f64,
    pub playing: bool,
    pub speed: f32,
    pub index: usize,
}

type Act = Box<dyn FnOnce(&mut App)>;
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub button: String,
    pub act: Act,
}

pub struct App {
    pub ctx: Context,
    pub settings: Settings,
    saved: Settings,
    pub palette: Palette,
    applied: Option<(Palette, u16)>,
    system: SystemTheme,
    _engine: Option<Engine>,
    pub shared: Arc<Shared>,
    pub page: Page,
    latest: Arc<Snapshot>,
    hist: Arc<Vec<Arc<Snapshot>>>,
    pub replay: Option<Replay>,
    pub paused: Option<f64>,
    toasts: Vec<(String, bool, Instant)>,
    pub confirm: Option<Confirm>,
    /// Ctrl+Q closes everything, the notification area icon included.
    quitting: bool,
    pub icons: icons::AppIcons,
    pub facts: Job<Result<crate::linux::sysinfo::Facts, String>>,
    /// Actions that take a moment: (what to say when done, result).
    actions: Vec<(String, Job<Result<(), String>>)>,
    open_file: Job<Option<PathBuf>>,
    loading: Job<Result<Recording, String>>,
    pub update: Job<Result<Option<String>, String>>,
    pub saver: Option<saver::Saver>,
    pub history: crate::history::AppHistory,
    history_saved: Instant,
    pub remote: Option<crate::remote::Remote>,
    pub remote_error: Option<String>,
    pub st: pages::State,
}

impl App {
    pub fn new(ctx: &Context, settings: Settings) -> Self {
        let c = ctx.clone();
        let engine = Engine::start(settings.interval_ms, settings.include_self, move || c.request_repaint());
        let shared = engine.shared.clone();
        Self::with(ctx, settings, shared, Some(engine))
    }

    /// Without its own sampler: tests feed readings through `shared`.
    pub fn with(ctx: &Context, settings: Settings, shared: Arc<Shared>, engine: Option<Engine>) -> Self {
        ctx.set_fonts(theme::fonts());
        crate::i18n::set(&settings.language);
        let live = engine.is_some();
        let mut system = SystemTheme::default();
        if live {
            system.poll();
        }
        let mut a = Self {
            ctx: ctx.clone(),
            palette: Palette::new(&settings, system.palette.as_ref()),
            page: Page::ALL.iter().find(|p| p.1 == settings.page).map_or(Page::Summary, |p| p.0),
            saved: settings.clone(),
            settings,
            applied: None,
            system,
            _engine: engine,
            shared,
            latest: Arc::default(),
            hist: Arc::default(),
            replay: None,
            paused: None,
            toasts: vec![],
            confirm: None,
            quitting: false,
            icons: Default::default(),
            facts: Job::default(),
            actions: vec![],
            open_file: Job::default(),
            loading: Job::default(),
            update: Job::default(),
            saver: None,
            history: if live { crate::history::AppHistory::load() } else { Default::default() },
            history_saved: Instant::now(),
            remote: None,
            remote_error: None,
            st: pages::State::new(live),
        };
        if live {
            a.sync_remote();
            if a.settings.check_updates {
                a.update.start(ctx, crate::update::check);
            }
        }
        a
    }

    pub fn say(&mut self, m: impl Into<String>) {
        self.toasts.push((m.into(), false, Instant::now()));
    }
    pub fn fail(&mut self, m: impl Into<String>) {
        self.toasts.push((m.into(), true, Instant::now()));
    }
    pub fn ask(&mut self, title: impl Into<String>, body: impl Into<String>, button: impl Into<String>, act: impl FnOnce(&mut App) + 'static) {
        self.confirm = Some(Confirm { title: title.into(), body: body.into(), button: button.into(), act: Box::new(act) });
    }
    /// Runs something slow and reports how it went.
    pub fn go(&mut self, done: impl Into<String>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let mut j = Job::default();
        j.start(&self.ctx, f);
        self.actions.push((done.into(), j));
    }
    pub fn busy(&self) -> bool {
        !self.actions.is_empty()
    }

    pub fn latest(&self) -> Arc<Snapshot> {
        self.latest.clone()
    }

    /// What graphs should show right now.
    pub fn moment(&self) -> Moment {
        let window = self.settings.history_s as f64;
        if let Some(r) = &self.replay {
            let gap = 3.0 * (r.frames.windows(2).map(|w| w[1].t - w[0].t).fold(0.5f64, |a, b| if b < 15.0 { a.max(b) } else { a }));
            return Moment { now: r.frames[r.index].clone(), hist: r.frames.clone(), end: r.frames[0].t + r.at, window, gap };
        }
        let every = self.settings.interval_ms as f64 / 1000.0;
        if let Some(end) = self.paused {
            let i = self.hist.partition_point(|s| s.t <= end).saturating_sub(1);
            return Moment { now: self.hist.get(i).cloned().unwrap_or_else(|| self.latest.clone()), hist: self.hist.clone(), end, window, gap: every * 3.0 };
        }
        // One sample behind, so the line slides in smoothly instead of jumping.
        let behind = if self._engine.is_some() { crate::fmt::now() - self.latest.t } else { every };
        Moment { now: self.latest.clone(), hist: self.hist.clone(), end: self.latest.t - every + behind.clamp(0.0, every * 2.0), window, gap: every * 3.0 }
    }

    pub fn facts(&self) -> Option<&crate::linux::sysinfo::Facts> {
        self.facts.value.as_ref().and_then(|f| f.as_ref().ok())
    }

    pub fn open(&mut self, p: Page) {
        self.page = p;
        self.settings.page = p.name().into();
    }

    pub fn toggle_recording(&mut self) {
        if self.shared.recording().is_some() {
            match self.shared.stop_recording() {
                Some(Ok(p)) => self.say(format!("Saved {}", p.file_name().unwrap_or_default().to_string_lossy())),
                Some(Err(e)) => self.fail(e),
                None => {}
            }
            self.st.recorder.refresh();
        } else {
            match self.shared.start_recording() {
                Ok(_) => self.say(t("Recording")),
                Err(e) => self.fail(e),
            }
        }
    }

    pub fn load_recording(&mut self, p: PathBuf) {
        self.loading.start(&self.ctx.clone(), move || Recording::load(&p));
    }
    pub fn pick_recording(&mut self) {
        self.open_file.start(&self.ctx.clone(), || rfd::FileDialog::new().add_filter("Recordings", &[crate::recorder::EXTENSION]).set_directory(crate::paths::recordings()).pick_file());
    }

    pub fn sync_remote(&mut self) {
        self.remote_error = None;
        self.remote = None;
        if self.settings.remote {
            match crate::remote::Remote::start(self.shared.clone(), self.settings.remote_port) {
                Ok(r) => self.remote = Some(r),
                Err(e) => {
                    self.settings.remote = false;
                    self.remote_error = Some(e);
                }
            }
        }
    }

    fn tick(&mut self, ctx: &Context) {
        if let Some(s) = self.shared.latest()
            && s.generation != self.latest.generation
        {
            self.history.add(&s);
            self.latest = s;
            self.hist = Arc::new(self.shared.history());
        }
        if self.history_saved.elapsed() > Duration::from_secs(60) && self._engine.is_some() {
            self.history.save();
            self.history_saved = Instant::now();
        }
        let theme_changed = self._engine.is_some() && self.settings.tint == Tint::System && self.system.poll();
        if self.applied.is_none() || theme_changed || self.settings != self.saved {
            self.palette = Palette::new(&self.settings, self.system.palette.as_ref());
            if self.applied != Some((self.palette, self.settings.text_size)) {
                self.palette.apply(ctx, self.settings.text_size);
                self.applied = Some((self.palette, self.settings.text_size));
            }
        }
        if self.settings != self.saved {
            self.shared.interval_ms.store(self.settings.interval_ms, Relaxed);
            self.shared.include_self.store(self.settings.include_self, Relaxed);
            crate::i18n::set(&self.settings.language);
            // Dragging a slider changes this every frame: write once it's let go.
            if self._engine.is_some() && !ctx.input(|i| i.pointer.any_down()) {
                if let Err(e) = self.settings.save() {
                    self.fail(e);
                }
                self.saved = self.settings.clone();
            }
        }
        let mut said = vec![];
        self.actions.retain_mut(|(done, j)| {
            if j.poll() {
                said.push(j.value.take().unwrap_or(Ok(())).map(|_| done.clone()));
            }
            j.running()
        });
        if !said.is_empty() {
            self.st.stale();
        }
        for s in said {
            match s {
                Ok(m) => self.say(m),
                Err(e) => self.fail(e),
            }
        }
        if self.open_file.poll()
            && let Some(Some(p)) = self.open_file.value.take()
        {
            self.load_recording(p);
        }
        if self.loading.poll() {
            match self.loading.value.take() {
                Some(Ok(r)) => {
                    let name = r.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    self.paused = None;
                    self.replay = Some(Replay { name, cut_short: r.cut_short, frames: Arc::new(r.frames), at: 0.0, playing: true, speed: 1.0, index: 0 });
                    if ![Page::Summary, Page::Performance, Page::Power].contains(&self.page) {
                        self.open(Page::Recorder);
                    }
                }
                Some(Err(e)) => self.fail(e),
                None => {}
            }
        }
        if self.update.poll()
            && let Some(Ok(Some(v))) = &self.update.value
        {
            let m = format!("Version {v} is available. See Settings.");
            self.say(m);
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.5) as f64;
        if let Some(r) = &mut self.replay {
            let len = r.frames.last().unwrap().t - r.frames[0].t;
            if r.playing {
                r.at += dt * r.speed as f64;
                if r.at >= len {
                    r.playing = false;
                }
            }
            r.at = r.at.clamp(0.0, len);
            let now = r.frames[0].t + r.at;
            r.index = r.frames.partition_point(|f| f.t <= now).saturating_sub(1);
        }
        self.icons.poll(ctx);
        self.facts.poll();
    }

    fn keys(&mut self, ctx: &Context) {
        let k = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        if k(Modifiers::NONE, Key::F12) {
            self.start_saver(ctx);
        }
        if k(Modifiers::CTRL, Key::R) {
            self.toggle_recording();
        }
        if k(Modifiers::CTRL, Key::B) {
            self.settings.sidebar = !self.settings.sidebar;
        }
        if k(Modifiers::CTRL, Key::Comma) {
            self.open(Page::Settings);
        }
        if k(Modifiers::CTRL, Key::Q) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
            if k(Modifiers::CTRL, key) {
                self.open(Page::ALL[i].0);
            }
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing && k(Modifiers::NONE, Key::Space) {
            self.toggle_pause();
        }
    }

    pub fn toggle_pause(&mut self) {
        if let Some(r) = &mut self.replay {
            if !r.playing && r.index + 1 >= r.frames.len() {
                r.at = 0.0;
            }
            r.playing = !r.playing;
        } else {
            self.paused = if self.paused.is_some() { None } else { Some(self.latest.t) };
        }
    }

    pub fn start_saver(&mut self, ctx: &Context) {
        self.saver = Some(saver::Saver::default());
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        if let Some(mut s) = self.saver.take() {
            if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::F12)) {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            } else {
                s.show(ui, &self.palette, &self.latest, &self.settings);
                self.saver = Some(s);
                self.pace(&ctx);
                return;
            }
        }
        self.keys(&ctx);
        let p = self.palette;
        Panel::bottom("status").exact_size(40.0).frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(14, 0))).show(ui, |ui| self.status(ui));
        // Only the icons when there is little room, as with large text.
        let slim = ui.available_width() < 900.0;
        if self.settings.sidebar {
            Panel::left(if slim { "nav-slim" } else { "nav" }).exact_size(if slim { 54.0 } else { 208.0 }).resizable(false).frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(10, 12))).show(ui, |ui| self.nav(ui, slim));
        }
        CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 18, right: 18, top: 12, bottom: 12 })).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(34.0);
                if ui.add(Button::new(RichText::new(ph::SIDEBAR_SIMPLE).size(18.0)).frame(false)).on_hover_text("Show or hide the menu (Ctrl+B)").clicked() {
                    self.settings.sidebar = !self.settings.sidebar;
                }
                title(ui, t(self.page.name()), 26.0);
                if let Some(r) = &self.replay {
                    ui.add_space(8.0);
                    badge(ui, &format!("{}: {}", t("Replay"), r.name), p.warn);
                } else if self.paused.is_some() {
                    ui.add_space(8.0);
                    badge(ui, t("Paused"), p.warn);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| pages::toolbar(self, ui));
            });
            ui.add_space(6.0);
            pages::show(self, ui);
        });
        self.overlays(&ctx);
        self.pace(&ctx);
    }

    /// Draws at the chosen rate, and hardly at all when nobody can see it.
    fn pace(&self, ctx: &Context) {
        let (hidden, focused) = ctx.input(|i| (i.viewport().minimized == Some(true) || i.viewport().occluded == Some(true), i.viewport().focused != Some(false)));
        let moving = self.saver.is_some() || self.replay.as_ref().is_some_and(|r| r.playing) || (self.paused.is_none() && pages::animated(self.page));
        let fps = self.settings.frame_rate as f32;
        let every = if hidden {
            2.0
        } else if !moving {
            1.0
        } else if self.saver.is_none() && self.replay.is_none() && self.settings.history_s >= 600 {
            // Long graphs move less than a pixel per frame.
            0.25
        } else if focused {
            1.0 / fps
        } else {
            1.0 / fps.min(15.0)
        };
        ctx.request_repaint_after_secs(every);
    }

    fn nav(&mut self, ui: &mut Ui, slim: bool) {
        let p = self.palette;
        if !slim {
            logo(ui, &p, self.latest.cpu.usage);
            ui.add_space(12.0);
        }
        let bar = if slim { scroll_area::ScrollBarVisibility::AlwaysHidden } else { Default::default() };
        ScrollArea::vertical().auto_shrink(false).scroll_bar_visibility(bar).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (page, name, icon)) in Page::ALL.into_iter().enumerate() {
                if i == Page::TOOLS || page == Page::Settings {
                    ui.add_space(6.0);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.line));
                    ui.add_space(6.0);
                }
                let on = self.page == page;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, t(name)));
                let fill = if on { mix(p.panel, p.accent, 0.24) } else if resp.hovered() { mix(p.panel, p.text, 0.07) } else { Color32::TRANSPARENT };
                ui.painter().rect_filled(r, 6.0, fill);
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, 6.0, Stroke::new(2.0, p.accent), StrokeKind::Inside);
                }
                if on {
                    ui.painter().rect_filled(Rect::from_min_size(r.left_top() + vec2(0.0, 7.0), vec2(3.0, 18.0)), 2.0, p.accent);
                }
                let c = if on { p.text } else { p.dim };
                ui.painter().text(r.left_center() + vec2(if slim { 8.0 } else { 14.0 }, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(18.0), if on { p.accent } else { c });
                let resp = if slim { resp.on_hover_text(t(name)) } else { resp };
                let g = if slim { ui.painter().with_clip_rect(Rect::NOTHING) } else { ui.painter().clone() };
                g.text(r.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, t(name), FontId::proportional(15.0), if on { p.text } else { mix(p.dim, p.text, 0.45) });
                if resp.clicked() {
                    self.open(page);
                }
            }
        });
    }

    fn status(&mut self, ui: &mut Ui) {
        let p = self.palette;
        ui.horizontal_centered(|ui| {
            let s = &self.latest;
            if s.generation == 0 {
                badge(ui, "Starting…", p.dim);
            } else {
                match (&self.replay, self.paused) {
                    (Some(_), _) => badge(ui, t("Replay"), p.warn),
                    (_, Some(_)) => badge(ui, t("Paused"), p.warn),
                    _ => badge(ui, t("Live"), p.good),
                };
                if ui.available_width() > 420.0 {
                    text(ui, format!("{} {}", s.cpu.processes, t("processes")), 13.5, p.dim);
                }
                if ui.available_width() > 560.0 {
                    text(ui, format!("{} {}", t("Up time"), crate::fmt::uptime(s.cpu.uptime)), 13.5, p.dim);
                }
            }
            if self.busy() {
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let rec = self.shared.recording();
                let time = match (&self.replay, rec) {
                    (Some(r), _) => r.at,
                    (_, Some((s, _))) => s,
                    _ => 0.0,
                };
                num(ui, crate::fmt::timecode(time), 14.0, if rec.is_some() { p.bad } else if self.replay.is_some() { p.warn } else { p.dim });
                let live = self.replay.is_none() && self.paused.is_none();
                let playing = self.replay.as_ref().map_or(live, |r| r.playing);
                if ui.button(if playing { ph::PAUSE } else { ph::PLAY }).on_hover_text("Freeze or continue (Space)").clicked() {
                    self.toggle_pause();
                }
                let b = Button::new(RichText::new(if rec.is_some() { ph::STOP } else { ph::RECORD }).color(p.bad));
                if ui.add(b).on_hover_text(if rec.is_some() { "Stop recording (Ctrl+R)" } else { "Record (Ctrl+R)" }).clicked() {
                    self.toggle_recording();
                }
                if !live && ui.button(t("Back to live")).clicked() {
                    self.replay = None;
                    self.paused = None;
                }
                ui.add_space(6.0);
                if ui.button(ph::PICTURE_IN_PICTURE).on_hover_text("Open the popout").clicked()
                    && let Err(e) = crate::tray::launch(&["--popout"])
                {
                    self.fail(e);
                }
                ui.menu_button(ph::PALETTE, |ui| self.colors(ui)).response.on_hover_text("Colors");
            });
        });
    }

    pub fn colors(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        for tint in Tint::ALL {
            ui.radio_value(&mut self.settings.tint, tint, t(tint.name()));
        }
        ui.separator();
        ui.label(t("Saturation"));
        let r = ui.add(Slider::new(&mut self.settings.saturation, 0..=10));
        named(ui, &r, t("Saturation"));
    }

    fn overlays(&mut self, ctx: &Context) {
        let p = self.palette;
        if let Some(c) = self.confirm.take() {
            let mut keep = true;
            let mut yes = false;
            let m = Modal::new(Id::unique("confirm")).show(ctx, |ui| {
                ui.set_width(420.0);
                title(ui, &c.title, 20.0);
                ui.add_space(4.0);
                ui.add(Label::new(&c.body).wrap());
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new(RichText::new(&c.button).color(p.bg)).fill(p.bad)).clicked() {
                        yes = true;
                    }
                    let cancel = ui.button(t("Cancel"));
                    // Enter must never confirm by accident.
                    if ui.memory(|m| m.focused().is_none()) {
                        cancel.request_focus();
                    }
                    keep = !cancel.clicked();
                });
            });
            if yes {
                (c.act)(self);
            } else if keep && !m.should_close() {
                self.confirm = Some(c);
            }
        }
        self.toasts.retain(|t| t.2.elapsed().as_secs() < if t.1 { 12 } else { 5 });
        if !self.toasts.is_empty() {
            let mut close = None;
            Area::new(Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -52.0)).order(Order::Foreground).show(ctx, |ui| {
                for (i, (m, bad, _)) in self.toasts.iter().enumerate() {
                    let c = if *bad { p.bad } else { p.good };
                    card(&p).fill(mix(p.card, c, 0.12)).stroke(Stroke::new(1.0, c)).show(ui, |ui| {
                        ui.set_width(340.0);
                        ui.horizontal(|ui| {
                            text(ui, if *bad { ph::WARNING } else { ph::CHECK_CIRCLE }, 18.0, c);
                            ui.vertical(|ui| {
                                ui.set_width(270.0);
                                ui.add(Label::new(m).wrap().selectable(true));
                            });
                            if ui.add(Button::new(ph::X).frame(false)).clicked() {
                                close = Some(i);
                            }
                        });
                    });
                }
            });
            if let Some(i) = close {
                self.toasts.remove(i);
            }
        }
    }
}

/// Our mark: a rising row of meter segments with the CPU level lit.
pub fn logo(ui: &mut Ui, p: &Palette, cpu: Option<f32>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, "TLIG Benchmark"));
    let g = ui.painter();
    for i in 0..5 {
        let h = 10.0 + i as f32 * 6.0;
        let b = Rect::from_min_max(pos2(r.left() + 6.0 + i as f32 * 7.0, r.bottom() - 4.0 - h), pos2(r.left() + 11.0 + i as f32 * 7.0, r.bottom() - 4.0));
        let lit = cpu.unwrap_or(0.0) / 100.0 * 5.0 > i as f32 || i == 0;
        g.rect_filled(b, 1.0, mix(p.panel, p.accent, if lit { 1.0 } else { 0.35 }));
    }
    g.text(r.left_top() + vec2(50.0, 3.0), Align2::LEFT_TOP, "TLIG", FontId::new(23.0, heading()), p.text);
    g.text(r.left_bottom() + vec2(51.0, -3.0), Align2::LEFT_BOTTOM, "BENCHMARK", FontId::new(11.5, heading()), p.accent);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
    fn on_exit(&mut self) {
        // Closing the window ends a recording properly instead of cutting it short.
        let _ = self.shared.stop_recording();
        self.history.save();
        let _ = self.settings.save();
        if self.settings.close_to_tray && !self.quitting {
            let _ = crate::tray::launch(&["--tray"]);
        }
    }
}
