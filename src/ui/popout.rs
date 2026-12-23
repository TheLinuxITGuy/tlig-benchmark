//! The popout: a small borderless window drawn with a skin.

use super::theme::{Palette, SystemTheme, heading, mix};
use super::widgets::*;
use super::{Moment, theme};
use crate::engine::Engine;
use crate::fmt;
use crate::i18n::t;
use crate::model::Snapshot;
use crate::settings::Settings;
use crate::skins::{Channel, Fit, Rgba, Shape as Outline, Skin, Style};
use crate::egui::*;
use egui_phosphor::regular as ph;
use std::sync::{Arc, Mutex};

type Loaded = (Vec<Skin>, Vec<String>);
static SKINS: Mutex<Option<Arc<Loaded>>> = Mutex::new(None);

/// Reads the skins folder once, until `reload`.
pub fn skins() -> (Vec<Skin>, Vec<String>) {
    let mut s = crate::engine::lock(&SKINS);
    s.get_or_insert_with(|| Arc::new(crate::skins::load(&crate::paths::skins()))).as_ref().clone()
}
pub fn reload() {
    *crate::engine::lock(&SKINS) = None;
}

pub const WIDTH: f32 = 300.0;

pub struct Popout {
    settings: Settings,
    engine: Option<Engine>,
    system: SystemTheme,
    base: Palette,
    skins: Vec<Skin>,
    skin: usize,
    image: Option<TextureHandle>,
    size: Vec2,
    collapsed: bool,
    pub now: Arc<Snapshot>,
    pub hist: Arc<Vec<Arc<Snapshot>>>,
}

fn color(c: Option<Rgba>, or: Color32) -> Color32 {
    c.map_or(or, |Rgba([r, g, b, a])| Color32::from_rgba_unmultiplied(r, g, b, a))
}

impl Popout {
    pub fn new(ctx: &Context, settings: Settings, live: bool) -> Self {
        ctx.set_fonts(theme::fonts());
        crate::i18n::set(&settings.language);
        let mut system = SystemTheme::default();
        if live {
            system.poll();
        }
        let base = Palette::new(&settings, system.palette.as_ref());
        base.apply(ctx, settings.text_size);
        let c = ctx.clone();
        let engine = live.then(|| Engine::start(settings.interval_ms.max(1000), true, move || c.request_repaint()));
        let skins = skins().0;
        let skin = skins.iter().position(|s| s.id == settings.skin).unwrap_or(0);
        let mut p = Self { settings, engine, system, base, skins, skin, image: None, size: Vec2::ZERO, collapsed: false, now: Arc::default(), hist: Arc::default() };
        p.load_image(ctx);
        p
    }

    fn load_image(&mut self, ctx: &Context) {
        self.image = match self.skins[self.skin].image() {
            Some(Ok(i)) => Some(ctx.load_texture("skin", ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR })),
            _ => None,
        };
    }

    fn pick(&mut self, ctx: &Context, i: usize) {
        self.skin = i;
        self.load_image(ctx);
        // Only this setting: the main window may have changed others meanwhile.
        if self.engine.is_some() {
            let mut s = Settings::load();
            s.skin = self.skins[i].id.clone();
            let _ = s.save();
        }
    }

    fn reading(&self, c: Channel) -> (Option<f32>, String) {
        let s = &self.now;
        let pct = |v: Option<f32>| (v, fmt::opt(v, |v| format!("{v:.0}%")));
        let rate = |v: Option<f32>, bits| (v.map(|b| ((b.max(1.0).log10() - 3.0) / 6.0 * 100.0).clamp(0.0, 100.0)), fmt::opt(v, |v| fmt::rate(v, bits)));
        match c {
            Channel::Cpu => pct(s.cpu.usage),
            Channel::Memory => pct(s.mem.pct()),
            Channel::Gpu => pct(s.gpu_busy()),
            Channel::Thermal => (s.hotspot().map(|v| v / 1.1), fmt::opt(s.hotspot(), |v| if self.settings.fahrenheit { format!("{:.0}°F", v * 1.8 + 32.0) } else { format!("{v:.0}°C") })),
            Channel::Disk => rate(s.disk_bps(), false),
            Channel::Network => rate(s.net_bps(), self.settings.bits),
            Channel::Power => (s.watts(), fmt::opt(s.watts(), fmt::watts)),
        }
    }

    fn palette(&self, k: &Skin) -> Palette {
        let mut p = self.base;
        p.card = color(k.surfaces.tile, p.card);
        p.bg = color(k.surfaces.window, p.bg);
        p.line = color(k.surfaces.border, p.line);
        p.text = color(k.ink.primary, p.text);
        p.dim = color(k.ink.secondary, p.dim);
        for (mine, theirs) in [(&mut p.cpu, k.ink.cpu), (&mut p.mem, k.ink.memory), (&mut p.gpu, k.ink.gpu), (&mut p.temp, k.ink.thermal), (&mut p.disk, k.ink.disk), (&mut p.net, k.ink.network), (&mut p.power, k.ink.power)] {
            *mine = color(theirs, *mine);
        }
        p.glow &= k.glow.radius > 0.0;
        p
    }

    /// Returns the size the content needs.
    pub fn show(&mut self, ui: &mut Ui) -> Vec2 {
        let ctx = ui.ctx().clone();
        if let Some(e) = &self.engine
            && let Some(s) = e.shared.latest()
            && s.generation != self.now.generation
        {
            self.now = s;
            self.hist = Arc::new(e.shared.history());
        }
        if self.engine.is_some() && self.system.poll() {
            self.base = Palette::new(&self.settings, self.system.palette.as_ref());
            self.base.apply(&ctx, self.settings.text_size);
        }
        let k = self.skins[self.skin].clone();
        let p = self.palette(&k);
        ui.visuals_mut().override_text_color = Some(p.text);
        let round = k.shape != Outline::Rectangle && k.shape != Outline::Capsule;
        let all = ui.max_rect();
        self.window(ui, &k, &p, all);
        let drag = ui.interact(all, Id::unique("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut pick = None;
        drag.context_menu(|ui| {
            ui.style_mut().visuals.override_text_color = Some(self.base.text);
            for (i, s) in self.skins.iter().enumerate() {
                if ui.radio(i == self.skin, &s.name).clicked() {
                    pick = Some(i);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Open TLIG Benchmark").clicked() {
                let _ = crate::tray::launch(&[]);
                ui.close();
            }
            if ui.button("Close").clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });
        // Round windows keep their content inside the largest square that fits.
        let pad = k.metrics.padding;
        let inner = if round { all.shrink2(vec2(WIDTH * 0.17, WIDTH * 0.09)) } else { all.shrink(pad) };
        let mut c = ui.new_child(UiBuilder::new().max_rect(inner));
        self.content(&mut c, &k, &p, inner.width());
        let h = c.min_rect().height() + pad * 2.0;
        let size = if round { Vec2::splat(WIDTH) } else { vec2(WIDTH, h.ceil()) };
        if let Some(i) = pick {
            self.pick(&ctx, i);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape) || (i.modifiers.ctrl && i.key_pressed(Key::Q))) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        size
    }

    fn window(&self, ui: &Ui, k: &Skin, p: &Palette, r: Rect) {
        let g = ui.painter();
        let b = Stroke::new(k.metrics.border_width, p.line);
        let half = k.metrics.border_width / 2.0;
        let r2 = r.shrink(half);
        let ring = |n: usize, turn: f32| -> Vec<Pos2> { (0..n).map(|i| r2.center() + Vec2::angled(turn + i as f32 / n as f32 * std::f32::consts::TAU) * (r2.size() / 2.0)).collect() };
        let points = match &k.shape {
            Outline::Circle | Outline::Ellipse => ring(96, 0.0),
            Outline::Polygon { sides, points } if points.is_empty() => ring(*sides as usize, -std::f32::consts::FRAC_PI_2),
            Outline::Polygon { points, .. } => points.iter().map(|q| r2.min + vec2(q[0], q[1]) * r2.size()).collect(),
            _ => {
                let c = if k.shape == Outline::Capsule { r.height().min(r.width()) / 2.0 } else { k.metrics.corner_radius };
                g.rect(r, c, p.bg, b, StrokeKind::Inside);
                if let Some(t) = &self.image {
                    let (at, uv) = place(t.resolution_vec2(), r, k.surfaces.image_fit);
                    g.add(epaint::RectShape::filled(at, c, Color32::WHITE).with_texture(t.id(), uv));
                }
                return;
            }
        };
        g.add(Shape::convex_polygon(points.clone(), p.bg, Stroke::NONE));
        if let Some(t) = &self.image {
            let (at, uv) = place(t.resolution_vec2(), r, k.surfaces.image_fit);
            let mut m = Mesh::with_texture(t.id());
            let map = |q: Pos2| pos2(remap(q.x, at.x_range(), uv.x_range()), remap(q.y, at.y_range(), uv.y_range()));
            m.vertices.push(epaint::Vertex { pos: r.center(), uv: map(r.center()), color: Color32::WHITE });
            for q in &points {
                m.vertices.push(epaint::Vertex { pos: *q, uv: map(*q), color: Color32::WHITE });
            }
            let n = points.len() as u32;
            for i in 0..n {
                m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
            }
            g.add(m);
        }
        g.add(Shape::closed_line(points, b));
    }

    fn content(&mut self, ui: &mut Ui, k: &Skin, p: &Palette, w: f32) {
        let size = k.typography.size;
        let family = if k.typography.monospaced { FontFamily::Monospace } else if k.typography.heading { heading() } else { FontFamily::Proportional };
        let say = |ui: &mut Ui, s: &str, k: f32, c: Color32| drop(ui.add(Label::new(RichText::new(s).font(FontId::new(size * k, family.clone())).color(c)).truncate().selectable(false).sense(Sense::hover())));
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        if k.header.visible {
            ui.horizontal(|ui| {
                ui.set_height(20.0);
                // A circle is narrower at the top.
                let inset = if k.shape == Outline::Rectangle || k.shape == Outline::Capsule { 0.0 } else { w * 0.17 };
                ui.set_max_width(w - inset);
                ui.add_space(inset);
                say(ui, k.header.title.as_deref().unwrap_or("TLIG Benchmark"), 1.12, p.text);
                if k.header.show_controls {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let b = |ui: &mut Ui, s: &str, name: &str| {
                            let r = ui.add(Button::new(RichText::new(s).size(12.0).color(p.dim)).frame(false)).on_hover_text(name);
                            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                            r.clicked()
                        };
                        if b(ui, ph::X, "Close") {
                            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                        }
                        if b(ui, if self.collapsed { ph::CARET_DOWN } else { ph::CARET_UP }, "Show more or less") {
                            self.collapsed = !self.collapsed;
                        }
                    });
                }
            });
            ui.add_space(k.metrics.header_gap);
        }
        self.meters(ui, k, p, w, &say);
        if self.collapsed {
            return;
        }
        let tile = |ui: &mut Ui, w: f32, add: &mut dyn FnMut(&mut Ui)| {
            Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.line)).corner_radius(k.metrics.tile_corner_radius).inner_margin(7.0).show(ui, |ui| {
                ui.set_width(w - 16.0);
                add(ui);
            });
        };
        if k.show.processes {
            ui.add_space(k.metrics.section_spacing);
            tile(ui, w, &mut |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for q in self.now.top_by_cpu(k.show.process_count as usize) {
                        ui.horizontal(|ui| {
                            ui.allocate_ui(vec2(w - 90.0, size * 1.3), |ui| {
                                ui.set_width(w - 90.0);
                                say(ui, &q.facts.name, 1.0, p.text);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| say(ui, &fmt::pct(q.cpu), 1.0, p.cpu));
                        });
                    }
                });
            });
        }
        if k.show.footer {
            ui.add_space(k.metrics.section_spacing);
            tile(ui, w, &mut |ui| {
                ui.horizontal(|ui| {
                    let cw = (w - 16.0 - 12.0) / 3.0;
                    for (c, col) in [(Channel::Disk, p.disk), (Channel::Network, p.net), (Channel::Power, p.power)] {
                        ui.vertical(|ui| {
                            ui.set_width(cw);
                            say(ui, t(c.short()), 0.85, p.dim);
                            say(ui, &self.reading(c).1, 0.95, col);
                        });
                    }
                });
            });
        }
    }

    fn meters(&self, ui: &mut Ui, k: &Skin, p: &Palette, w: f32, say: &dyn Fn(&mut Ui, &str, f32, Color32)) {
        let m = &k.meters;
        let size = k.typography.size;
        let n = (m.columns as usize).min(k.quadrants.len()).max(1);
        let gap = 6.0;
        let cw = (w - gap * (n as f32 - 1.0)) / n as f32;
        let every = self.settings.interval_ms.max(1000) as f64 / 1000.0;
        let mo = Moment { now: self.now.clone(), hist: self.hist.clone(), end: self.now.t, window: 60.0, gap: every * 3.0 };
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in k.quadrants.chunks(n) {
            let cells = |ui: &mut Ui| {
                for &c in row {
                    let col = [p.cpu, p.mem, p.gpu, p.temp, p.disk, p.net, p.power][c as usize];
                    let (v, shown) = self.reading(c);
                    let name = t(c.short());
                    if m.style == Style::Rows {
                        ui.allocate_ui(vec2(cw, size * 1.5), |ui| {
                            ui.set_width(cw);
                            let lw = size * 2.6;
                            let vw = size * if n == 1 { 5.4 } else { 4.6 };
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.allocate_ui(vec2(lw, size * 1.4), |ui| {
                                ui.set_width(lw);
                                say(ui, name, 0.92, col);
                            });
                            segments(ui, p, name, v, &shown, col, vec2((cw - lw - vw - 8.0).max(20.0), size * 0.85), m.segments, m.unlit);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| say(ui, &shown, 0.85, p.text));
                        });
                        continue;
                    }
                    ui.allocate_ui_with_layout(vec2(cw, 0.0), Layout::top_down(Align::Center), |ui| Frame::new().fill(p.card).stroke(Stroke::new(if p.card == Color32::TRANSPARENT { 0.0 } else { 1.0 }, p.line)).corner_radius(k.metrics.tile_corner_radius).inner_margin(6.0).show(ui, |ui| {
                        let iw = cw - 14.0;
                        ui.vertical_centered(|ui| {
                            ui.set_width(iw);
                            ui.spacing_mut().item_spacing.y = 3.0;
                            if m.style == Style::Gauge || m.style == Style::Vertical {
                                say(ui, name, 0.9, col);
                            } else {
                                ui.horizontal(|ui| {
                                    say(ui, name, 0.9, col);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| say(ui, &shown, 0.95, p.text));
                                });
                            }
                            match m.style {
                                Style::Gauge => drop(dial(ui, p, name, v, &shown, col, iw.min(if k.shape == Outline::Rectangle || k.shape == Outline::Capsule { 88.0 } else { 64.0 }), &DialStyle { start: m.start_angle, sweep: m.sweep_angle, ticks: m.major_ticks, arc: m.arc_width, needle: m.needle })),
                                Style::Vertical => drop(column(ui, p, name, v, &shown, col, vec2((iw * 0.55).max(14.0), m.height), c == Channel::Cpu)),
                                Style::Graph => {
                                    let me = |s: &Snapshot| -> Option<f32> {
                                        match c {
                                            Channel::Cpu => s.cpu.usage,
                                            Channel::Memory => s.mem.pct(),
                                            Channel::Gpu => s.gpu_busy(),
                                            Channel::Thermal => s.hotspot(),
                                            Channel::Disk => s.disk_bps(),
                                            Channel::Network => s.net_bps(),
                                            Channel::Power => s.watts(),
                                        }
                                    };
                                    let scale = match c {
                                        Channel::Disk | Channel::Network => Scale::Fit(1e5),
                                        Channel::Power => Scale::Fit(10.0),
                                        Channel::Thermal => Scale::To(110.0),
                                        _ => Scale::To(100.0),
                                    };
                                    let mut q = *p;
                                    if !m.shows_grid {
                                        q.line = Color32::TRANSPARENT;
                                    }
                                    graph(ui, &q, &mo.view(), Graph { label: name, size: vec2(iw, m.height), color: col, scale, axis: None, small: true }, &[series(name, col, true, me)]);
                                }
                                _ => segments(ui, p, name, v, &shown, col, vec2(iw, (m.height * 0.42).max(8.0)), m.segments, m.unlit),
                            }
                            if m.style == Style::Gauge || m.style == Style::Vertical {
                                say(ui, &shown, 0.95, p.text);
                            }
                        });
                    }));
                }
            };
            if m.style == Style::Rows { ui.horizontal(cells) } else { ui.horizontal_top(cells) };
        }
    }
}

/// A meter with exactly as many segments as the skin asks for.
#[allow(clippy::too_many_arguments)]
fn segments(ui: &mut Ui, p: &Palette, name: &str, v: Option<f32>, shown: &str, c: Color32, size: Vec2, n: u32, unlit: f32) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let label = format!("{name}: {shown}");
    resp.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &label));
    let gap = (size.x / n as f32 * 0.25).min(2.5);
    let w = (size.x + gap) / n as f32;
    let lit = v.unwrap_or(0.0) / 100.0 * n as f32;
    let solid = if p.bg.a() == 255 { p.bg } else { p.bg.to_opaque() };
    for i in 0..n {
        let s = Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w - gap, r.height()));
        let k = (lit - i as f32).clamp(0.0, 1.0);
        if k > 0.0 && p.glow {
            ui.painter().rect_filled(s.expand(1.5), 2.0, c.gamma_multiply(0.2 * k));
        }
        ui.painter().rect_filled(s, 1.0, mix(solid, c, unlit + (1.0 - unlit) * k));
    }
}

/// Where a picture goes and which part of it is shown.
fn place(img: Vec2, r: Rect, fit: Fit) -> (Rect, Rect) {
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    match fit {
        Fit::Stretch => (r, full),
        Fit::Tile => (r, Rect::from_min_size(Pos2::ZERO, r.size() / img)),
        Fit::Fit => (Rect::from_center_size(r.center(), img * (r.size() / img).min_elem()), full),
        Fit::Fill => (r, Rect::from_center_size(pos2(0.5, 0.5), r.size() / (img * (r.size() / img).max_elem()))),
    }
}

impl eframe::App for Popout {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let want = self.show(ui);
        if (want - self.size).length() > 1.0 {
            self.size = want;
            let ctx = ui.ctx();
            // Equal limits make tiling window managers float the window.
            for c in [ViewportCommand::MinInnerSize(want), ViewportCommand::MaxInnerSize(want), ViewportCommand::InnerSize(want)] {
                ctx.send_viewport_cmd(c);
            }
            ctx.request_repaint();
        }
        ui.ctx().request_repaint_after_secs(1.0);
    }
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn persist_egui_memory(&self) -> bool {
        false
    }
}
