//! Summary, Performance, Power & frequency and the Flight recorder.

use super::*;
use crate::fmt;
use crate::model::*;
use crate::ui::Moment;
use crate::ui::theme::{Palette, mix};
use egui_phosphor::regular as ph;

/// How far up the clock meter goes: share of the top speed.
fn clock_pct(s: &Snapshot) -> Option<f32> {
    Some(s.cpu.mhz? / s.cpu.max_mhz? * 100.0)
}
/// Temperatures on a 0..110 degree scale.
fn temp_pct(c: f32) -> f32 {
    c / 110.0 * 100.0
}
/// Network and disk rates have no ceiling, so their meters are logarithmic:
/// each tenth is about 8 times more. Full is 1 GB/s and up.
fn rate_pct(bps: f32) -> f32 {
    ((bps.max(1.0).log10() - 3.0) / 6.0 * 100.0).clamp(0.0, 100.0)
}
fn watts_pct(w: f32) -> f32 {
    w / if w > 100.0 { 300.0 } else { 100.0 } * 100.0
}

pub fn summary(a: &mut App, ui: &mut Ui) {
    let m = a.moment();
    let p = a.palette;
    let f = a.settings.fahrenheit;
    let bits = a.settings.bits;
    let mut open: Option<&str> = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let s = &*m.now;
        let w = ui.available_width();
        let wide = w > 860.0;
        let tiles_h = 88.0 * if wide { 2.0 } else { 4.0 } + 20.0;
        let top_h = (ui.available_height() - tiles_h - 190.0 - 34.0).clamp(270.0, 460.0);
        let top = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            card(&p).show(ui, |ui| ui.horizontal_top(|ui| {
                ui.set_height(top_h);
                ui.spacing_mut().item_spacing.x = 14.0;
                let gpu = s.gpu_busy();
                let t0 = s.hotspot();
                for (n, v, shown, c) in [
                    ("CPU", s.cpu.usage, fmt::opt(s.cpu.usage, |v| format!("{v:.0}%")), p.cpu),
                    ("Clock", clock_pct(s), fmt::opt(s.cpu.mhz, |v| format!("{:.1}G", v / 1000.0)), p.kernel),
                    ("Temp", t0.map(temp_pct), fmt::opt(t0, |v| format!("{:.0}°", if f { v * 1.8 + 32.0 } else { v })), p.temp),
                    ("GPU", gpu, fmt::opt(gpu, |v| format!("{v:.0}%")), p.gpu),
                ] {
                    ui.vertical(|ui| {
                        ui.set_width(40.0);
                        ui.vertical_centered(|ui| strong(ui, t(n), 12.5, c));
                        column(ui, &p, n, v, &shown, c, vec2(40.0, top_h - 50.0), n == "CPU" || n == "GPU");
                        ui.vertical_centered(|ui| num(ui, &shown, 12.5, c));
                    });
                }
            }));
            let list_w = if wide { 340.0 } else { 0.0 };
            card(&p).show(ui, |ui| {
                let gw = ui.available_width() - if wide { list_w + 36.0 } else { 0.0 };
                ui.vertical(|ui| {
                    ui.set_width(gw);
                    ui.set_height(top_h);
                    ui.horizontal(|ui| {
                        title(ui, t("Processor"), 19.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, fmt::opt(s.cpu.usage, fmt::pct), 19.0, p.cpu));
                    });
                    cpu_graph(ui, &p, &m, f, vec2(gw, top_h - 86.0));
                    ui.horizontal(|ui| {
                        legend(ui, t("Usage"), p.cpu);
                        legend(ui, t("Kernel"), p.kernel);
                        legend(ui, t("Temperature"), p.temp);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, fmt::opt(s.cpu.mhz, fmt::mhz), 13.0, p.dim));
                    });
                });
            });
            if wide {
                card(&p).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ui.set_height(top_h);
                        if let Some(id) = top_list(ui, &p, s, ((top_h - 34.0) / 24.0) as usize) {
                            a.st.procs.select(id);
                            open = Some("Processes");
                        }
                    });
                });
            }
        };
        if w > 520.0 { ui.horizontal(top) } else { ui.vertical(top) };
        ui.add_space(2.0);
        card(&p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(56.0);
                    let v = s.mem.pct();
                    column(ui, &p, "Memory", v, &fmt::opt(v, fmt::pct), p.mem, vec2(56.0, 128.0), false);
                    ui.vertical_centered(|ui| num(ui, fmt::opt(v, fmt::pct), 12.5, p.mem));
                });
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    let gw = ui.available_width();
                    ui.horizontal(|ui| {
                        title(ui, t("Memory"), 19.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, format!("{} / {}", fmt::bytes(s.mem.used), fmt::bytes(s.mem.total)), 14.0, p.text));
                    });
                    memory_graph(ui, &p, &m, vec2(gw, 92.0));
                    ui.horizontal(|ui| {
                        for (k, v) in [("Available", s.mem.available), ("Cached", s.mem.cached), ("Swap", s.mem.swap_used)] {
                            text(ui, t(k), 13.0, p.dim);
                            num(ui, fmt::bytes(v), 13.0, p.text);
                            ui.add_space(12.0);
                        }
                    });
                });
            });
        });
        ui.add_space(2.0);
        let mut tiles: Vec<Tile> = vec![
            Tile { dev: "disks".into(), icon: ph::HARD_DRIVES, name: t("Disks").into(), value: fmt::opt(s.disk_busy(), fmt::pct), pct: s.disk_busy(), c: p.disk, sub: format!("{} {}   {} {}", t("Read"), fmt::opt(s.disk_read(), |v| fmt::rate(v, false)), t("Write"), fmt::opt(s.disk_write(), |v| fmt::rate(v, false))) },
            Tile { dev: "nets".into(), icon: ph::GLOBE, name: t("Network").into(), value: fmt::opt(s.net_bps(), |v| fmt::rate(v, bits)), pct: s.net_bps().map(rate_pct), c: p.net, sub: format!("{} {}   {} {}", t("Down"), fmt::opt(s.net_rx(), |v| fmt::rate(v, bits)), t("Up"), fmt::opt(s.net_tx(), |v| fmt::rate(v, bits))) },
            Tile { dev: "power".into(), icon: ph::LIGHTNING, name: t("Power").into(), value: s.power.watts.text(|v| fmt::watts(*v)), pct: s.watts().map(watts_pct), c: p.power, sub: power_line(s) },
        ];
        for (i, g) in s.gpus.iter().enumerate() {
            tiles.push(Tile { dev: format!("gpu{i}"), icon: ph::GRAPHICS_CARD, name: format!("{} {i}", t("Graphics")), value: g.busy.text(|v| fmt::pct(*v)), pct: g.busy.get(), c: p.gpu, sub: g.name.clone() });
        }
        for (i, n) in s.npus.iter().enumerate() {
            tiles.push(Tile { dev: format!("npu{i}"), icon: ph::BRAIN, name: format!("NPU {i}"), value: n.busy.text(|v| fmt::pct(*v)), pct: n.busy.get(), c: p.npu, sub: n.name.clone() });
        }
        tiles.push(Tile { dev: "temps".into(), icon: ph::THERMOMETER_SIMPLE, name: t("Temperature").into(), value: fmt::opt(s.hotspot(), |v| fmt::temp(v, f)), pct: s.hotspot().map(temp_pct), c: p.temp, sub: t(s.thermal_state()).into() });
        if let Some(x) = s.pressure {
            let worst = x.cpu.max(x.memory).max(x.io);
            tiles.push(Tile { dev: "pressure".into(), icon: ph::GAUGE, name: t("Pressure").into(), value: fmt::pct(worst), pct: Some(worst), c: p.kernel, sub: format!("CPU {:.0}%   {} {:.0}%   {} {:.0}%", x.cpu, t("Memory"), x.memory, t("Disks"), x.io) });
        }
        let n = if wide { 3 } else if w > 520.0 { 2 } else { 1 };
        let tw = (w - 10.0 * (n as f32 - 1.0)) / n as f32;
        for row in tiles.chunks(n) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for x in row {
                    if tile(ui, &p, x, tw) {
                        a.settings.device = x.dev.clone();
                        open = Some("Performance");
                    }
                }
            });
        }
    });
    if let Some(o) = open {
        a.open(if o == "Processes" { Page::Processes } else { Page::Performance });
    }
}

struct Tile {
    dev: String,
    icon: &'static str,
    name: String,
    value: String,
    pct: Option<f32>,
    c: Color32,
    sub: String,
}

/// True when clicked.
fn tile(ui: &mut Ui, p: &Palette, x: &Tile, w: f32) -> bool {
    let r = tinted(p, x.c)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(w - 26.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    text(ui, x.icon, 18.0, x.c);
                    title(ui, &x.name, 16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, &x.value, 14.5, x.c));
                });
                ui.add(Label::new(RichText::new(&x.sub).size(12.5).color(p.dim)).truncate());
                meter(ui, p, &x.name, x.pct, &x.value, x.c, vec2(w - 26.0, 14.0), false);
            });
        })
        .response;
    let r = ui.interact(r.rect, Id::unique(("tile", &x.dev)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} {}", x.name, x.value)));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_stroke(r.rect, 10.0, Stroke::new(1.5, x.c), StrokeKind::Inside);
    }
    r.clicked()
}

fn legend(ui: &mut Ui, s: &str, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 10.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(2.5, c));
    text(ui, s, 13.0, p_dim(ui));
    ui.add_space(6.0);
}
fn p_dim(ui: &Ui) -> Color32 {
    mix(ui.visuals().panel_fill, ui.visuals().text_color(), 0.7)
}

fn cpu_graph(ui: &mut Ui, p: &Palette, m: &Moment, fahrenheit: bool, size: Vec2) {
    let axis = |v: f32| format!("{v:.0}%");
    // The temperature line uses its own 0..110 degree scale, noted in the tooltip name.
    let hot = m.now.hotspot().map_or_else(|| t("Temperature").to_owned(), |v| format!("{} ({})", t("Temperature"), fmt::temp(v, fahrenheit)));
    let mut s = vec![series(t("Usage"), p.cpu, true, |s| s.cpu.usage), series(t("Kernel"), p.kernel, true, |s| s.cpu.kernel)];
    if m.now.hotspot().is_some() {
        s.push(series(&hot, p.temp, false, |s| s.hotspot().map(temp_pct)));
    }
    graph(ui, p, &m.view(), Graph { label: t("Processor"), size, color: p.cpu, scale: Scale::To(100.0), axis: Some(&axis), small: false }, &s);
}

fn memory_graph(ui: &mut Ui, p: &Palette, m: &Moment, size: Vec2) {
    let axis = |v: f32| fmt::bytes(v.max(0.0) as u64);
    let min = m.now.mem.total as f32 * 0.02;
    graph(ui, p, &m.view(), Graph { label: t("Memory"), size, color: p.mem, scale: Scale::Around(min), axis: Some(&axis), small: false }, &[series(t("In use"), p.mem, true, |s| Some(s.mem.used as f32))]);
}

fn top_list(ui: &mut Ui, p: &Palette, s: &Snapshot, n: usize) -> Option<ProcId> {
    let mut hit = None;
    ui.horizontal(|ui| {
        title(ui, t("Top processes"), 19.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| text(ui, "CPU / RAM", 12.5, p.dim));
    });
    ui.spacing_mut().item_spacing.y = 2.0;
    for q in s.top_by_cpu(n) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} {:.1}% {}", q.facts.name, q.cpu, fmt::bytes(q.mem))));
        let g = ui.painter().with_clip_rect(r);
        let f = (q.cpu / 100.0).sqrt().min(1.0);
        g.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, r.height())), 3.0, p.cpu.gamma_multiply(0.16));
        if resp.hovered() || resp.has_focus() {
            g.rect_stroke(r, 3.0, Stroke::new(1.0, p.accent), StrokeKind::Inside);
        }
        let mono = FontId::monospace(12.5);
        g.text(r.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, fmt::bytes(q.mem), mono.clone(), p.dim);
        g.text(r.right_center() - vec2(88.0, 0.0), Align2::RIGHT_CENTER, fmt::pct(q.cpu), mono, p.cpu);
        g.with_clip_rect(r.with_max_x(r.right() - 146.0)).text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, &q.facts.name, FontId::proportional(14.0), p.text);
        if resp.clicked() {
            hit = Some(q.id());
        }
    }
    hit
}

fn power_line(s: &Snapshot) -> String {
    let mut v = vec![];
    if let Some(b) = s.power.batteries.first() {
        v.push(format!("{} {:.0}%", t("Battery"), b.percent));
    } else if s.power.on_ac == Some(true) {
        v.push(t("Mains power").into());
    }
    if !s.power.source.is_empty() {
        v.push(s.power.source.clone());
    }
    v.join("   ")
}

struct Dev<'a> {
    id: String,
    icon: &'static str,
    name: String,
    value: String,
    sub: String,
    c: Color32,
    scale: Scale,
    get: Vec<Series<'a>>,
}

fn devices<'a>(a: &App, s: &'a Snapshot) -> Vec<Dev<'a>> {
    let p = a.palette;
    let f = a.settings.fahrenheit;
    let bits = a.settings.bits;
    let r = move |v: Option<f32>| fmt::opt(v, |v| fmt::rate(v, bits));
    let d = |id: &str, icon, name: String, value, sub, c, scale, get| Dev { id: id.into(), icon, name, value, sub, c, scale, get };
    let pc = Scale::To(100.0);
    let mut v = vec![
        d("cpu", ph::CPU, t("Processor").into(), fmt::opt(s.cpu.usage, fmt::pct), format!("{} {}", s.cpu.cores.len(), t("logical processors")), p.cpu, pc, vec![series("CPU", p.cpu, true, |s| s.cpu.usage), series("Kernel", p.kernel, false, |s| s.cpu.kernel)]),
        d("mem", ph::MEMORY, t("Memory").into(), fmt::opt(s.mem.pct(), fmt::pct), format!("{} / {}", fmt::bytes(s.mem.used), fmt::bytes(s.mem.total)), p.mem, pc, vec![series("Memory", p.mem, true, |s| s.mem.pct())]),
    ];
    for (i, g) in s.gpus.iter().enumerate() {
        v.push(d(&format!("gpu{i}"), ph::GRAPHICS_CARD, format!("{} {i}", t("Graphics")), g.busy.text(|v| fmt::pct(*v)), g.name.clone(), p.gpu, pc, vec![series("GPU", p.gpu, true, move |s| s.gpus.get(i)?.busy.get())]));
    }
    for (i, n) in s.npus.iter().enumerate() {
        v.push(d(&format!("npu{i}"), ph::BRAIN, format!("NPU {i}"), n.busy.text(|v| fmt::pct(*v)), n.name.clone(), p.npu, pc, vec![series("NPU", p.npu, true, move |s| s.npus.get(i)?.busy.get())]));
    }
    v.push(d("disks", ph::HARD_DRIVES, t("Disks").into(), fmt::opt(s.disk_busy(), fmt::pct), format!("{} {}", s.disks.len(), t("combined")), p.disk, pc, vec![series("Active", p.disk, true, |s| s.disk_busy())]));
    if s.disks.len() > 1 {
        for x in &s.disks {
            v.push(d(&format!("disk:{}", x.name), ph::HARD_DRIVE, x.name.clone(), fmt::opt(x.busy, fmt::pct), format!("R {}  W {}", fmt::opt(x.read_bps, |v| fmt::rate(v, false)), fmt::opt(x.write_bps, |v| fmt::rate(v, false))), p.disk, pc, vec![series("Active", p.disk, true, move |s| s.disks.iter().find(|d| d.name == x.name)?.busy)]));
        }
    }
    let phys = s.nets.iter().filter(|n| n.physical).count();
    v.push(d("nets", ph::GLOBE, t("Network").into(), r(s.net_bps()), format!("{phys} {}", t("combined")), p.net, Scale::Fit(1e4), vec![series("Total", p.net, true, |s| s.net_bps())]));
    for x in s.nets.iter().filter(|n| n.rx_total + n.tx_total > 0) {
        v.push(d(&format!("net:{}", x.name), if x.name.starts_with("wl") { ph::WIFI_HIGH } else { ph::GLOBE }, x.name.clone(), r(x.rx_bps.zip(x.tx_bps).map(|(a, b)| a + b)), format!("{} {}  {} {}", ph::ARROW_DOWN, r(x.rx_bps), ph::ARROW_UP, r(x.tx_bps)), p.net, Scale::Fit(1e4), vec![series("Total", p.net, true, move |s| s.nets.iter().find(|n| n.name == x.name).and_then(|n| Some(n.rx_bps? + n.tx_bps?)))]));
    }
    v.push(d("power", ph::LIGHTNING, t("Power").into(), s.power.watts.text(|v| fmt::watts(*v)), power_line(s), p.power, Scale::Fit(10.0), vec![series("Power", p.power, true, |s| s.watts())]));
    v.push(d("temps", ph::THERMOMETER_SIMPLE, t("Temperature").into(), fmt::opt(s.hotspot(), |v| fmt::temp(v, f)), t(s.thermal_state()).into(), p.temp, Scale::To(110.0), vec![series("Temperature", p.temp, true, |s| s.hotspot())]));
    if let Some(x) = s.pressure {
        v.push(d("pressure", ph::GAUGE, t("Pressure").into(), fmt::pct(x.cpu.max(x.memory).max(x.io)), t("Time spent waiting").into(), p.kernel, pc, vec![series("Pressure", p.kernel, true, |s| s.pressure.map(|x| x.cpu.max(x.memory).max(x.io)))]));
    }
    v
}

pub fn performance(a: &mut App, ui: &mut Ui) {
    let m = a.moment();
    let p = a.palette;
    if a.st.live {
        a.facts.refresh(&a.ctx.clone(), std::time::Duration::from_secs(30), crate::linux::sysinfo::gather);
    }
    let devs = devices(a, &m.now);
    // An unplugged drive or adapter falls back to the processor.
    let sel = devs.iter().position(|d| d.id == a.settings.device).unwrap_or(0);
    let mut pick = None;
    let narrow = ui.available_width() < 640.0;
    Panel::left("devices").exact_size(if narrow { 190.0 } else { 262.0 }).resizable(false).frame(Frame::new().inner_margin(Margin { left: 0, right: 12, top: 0, bottom: 0 })).show_separator_line(false).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, d) in devs.iter().enumerate() {
                let on = i == sel;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 66.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{} {}", d.name, d.value)));
                ui.painter().rect(r, 8.0, if on { mix(p.card, d.c, 0.16) } else if resp.hovered() { mix(p.bg, p.text, 0.05) } else { p.bg }, Stroke::new(1.0, if on || resp.has_focus() { d.c } else { Color32::TRANSPARENT }), StrokeKind::Inside);
                let gw = if narrow { 0.0 } else { 78.0 };
                let g = ui.painter().with_clip_rect(r.with_max_x(r.right() - gw - 12.0));
                g.text(r.left_top() + vec2(9.0, 8.0), Align2::LEFT_TOP, d.icon, FontId::proportional(17.0), d.c);
                g.text(r.left_top() + vec2(33.0, 7.0), Align2::LEFT_TOP, &d.name, FontId::new(15.0, crate::ui::theme::heading()), p.text);
                g.text(r.left_top() + vec2(33.0, 26.0), Align2::LEFT_TOP, &d.value, FontId::monospace(12.5), d.c);
                g.text(r.left_top() + vec2(33.0, 44.0), Align2::LEFT_TOP, &d.sub, FontId::proportional(12.0), p.dim);
                if !narrow {
                    let gr = Rect::from_min_size(pos2(r.right() - gw - 8.0, r.top() + 8.0), vec2(gw, 50.0));
                    let mut c = ui.new_child(UiBuilder::new().max_rect(gr));
                    graph(&mut c, &p, &m.view(), Graph { label: &d.name, size: gr.size(), color: d.c, scale: d.scale, axis: None, small: true }, &d.get);
                }
                if resp.clicked() {
                    pick = Some(d.id.clone());
                }
            }
        });
    });
    let id = devs[sel].id.clone();
    ScrollArea::vertical().id_salt(&id).auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let d = &devs[sel];
        ui.horizontal(|ui| {
            title(ui, &d.name, 24.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, &d.value, 22.0, d.c));
        });
        text(ui, &d.sub, 14.0, p.dim);
        let s = &*m.now;
        let (kind, name) = id.split_once(':').unwrap_or((&id, ""));
        let pct = match kind {
            "cpu" => s.cpu.usage,
            "mem" => s.mem.pct(),
            "disks" => s.disk_busy(),
            "disk" => s.disks.iter().find(|x| x.name == name).and_then(|x| x.busy),
            "nets" => s.net_bps().map(rate_pct),
            "net" => s.nets.iter().find(|x| x.name == name).and_then(|x| Some(rate_pct(x.rx_bps? + x.tx_bps?))),
            "power" => s.watts().map(watts_pct),
            "temps" => s.hotspot().map(temp_pct),
            "pressure" => s.pressure.map(|x| x.cpu.max(x.memory).max(x.io)),
            k if k.starts_with("gpu") => s.gpu_busy(),
            _ => None,
        };
        let w = ui.available_width() - 4.0;
        meter(ui, &p, &d.name, pct, &d.value, d.c, vec2(w, 18.0), kind == "cpu" || kind.starts_with("gpu"));
        ui.add_space(2.0);
        let tall = (ui.available_height() * 0.48).clamp(190.0, 420.0);
        match kind {
            "cpu" => cpu(a, ui, &m, w, tall),
            "mem" => memory(a, ui, &m, w, tall),
            "disks" | "disk" => disk(a, ui, &m, w, tall, (kind == "disk").then_some(name)),
            "nets" | "net" => net(a, ui, &m, w, tall, (kind == "net").then_some(name)),
            "power" => power_detail(a, ui, &m, w, tall),
            "temps" => temps(a, ui, &m, w, tall),
            "pressure" => pressure(a, ui, &m, w),
            _ => {
                let i: usize = kind[3..].parse().unwrap_or(0);
                if kind.starts_with("gpu") { gpu(a, ui, &m, w, tall, i) } else { npu(a, ui, &m, w, tall, i) }
            }
        }
    });
    if let Some(d) = pick {
        a.settings.device = d;
    }
}

fn section(ui: &mut Ui, p: &Palette, s: &str) {
    ui.add_space(4.0);
    text(ui, t(s), 13.5, p.dim);
}

fn cpu(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32) {
    let p = a.palette;
    let s = &*m.now;
    let nodes: std::collections::BTreeSet<u32> = s.cpu.cores.iter().map(|c| c.node).collect();
    ui.horizontal(|ui| {
        for v in ["Overall", "Logical processors", "NUMA nodes"] {
            if v == "NUMA nodes" && nodes.len() < 2 {
                continue;
            }
            if ui.selectable_label(a.settings.cpu_view == v, t(v)).clicked() {
                a.settings.cpu_view = v.into();
            }
        }
        let kinds = |k| s.cpu.cores.iter().filter(|c| c.kind == k).count();
        if kinds(CoreKind::Efficiency) > 0 {
            ui.add_space(8.0);
            badge(ui, &format!("{} {}", kinds(CoreKind::Performance), t("performance")), p.cpu);
            badge(ui, &format!("{} {}", kinds(CoreKind::Efficiency), t("efficiency")), p.net);
        }
    });
    let axis = |v: f32| format!("{v:.0}%");
    match a.settings.cpu_view.as_str() {
        "Overall" => cpu_graph(ui, &p, m, a.settings.fahrenheit, vec2(w, tall)),
        "NUMA nodes" if nodes.len() > 1 => {
            for n in nodes {
                text(ui, format!("Node {n}"), 13.5, p.dim);
                let get = move |s: &Snapshot| {
                    let v: Vec<f32> = s.cpu.cores.iter().filter(|c| c.node == n).map(|c| c.usage).collect();
                    (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
                };
                graph(ui, &p, &m.view(), Graph { label: "NUMA node", size: vec2(w, (tall / 2.0).max(120.0)), color: p.cpu, scale: Scale::To(100.0), axis: Some(&axis), small: false }, &[series(t("Usage"), p.cpu, true, get)]);
            }
        }
        _ => {
            let n = s.cpu.cores.len();
            if n == 0 {
                text(ui, "Unsupported", 14.0, p.dim);
                return;
            }
            // As square as the space allows.
            let cols = (1..=n).min_by_key(|c| ((w / *c as f32 - tall / n.div_ceil(*c) as f32 * 1.7).abs() * 10.0) as i64).unwrap_or(4).max((w / 260.0).ceil() as usize).min(n);
            // Full rows look better than one core left over.
            let cols = (cols..=(cols * 8 / 5).min(n)).find(|c| n.is_multiple_of(*c)).unwrap_or(cols);
            let rows = n.div_ceil(cols);
            let cell = vec2((w - 6.0 * (cols as f32 - 1.0)) / cols as f32, ((tall - 6.0 * (rows as f32 - 1.0)) / rows as f32).max(48.0));
            for r in 0..rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in r * cols..((r + 1) * cols).min(n) {
                        let core = &s.cpu.cores[i];
                        let c = if core.kind == CoreKind::Efficiency { p.net } else { p.cpu };
                        let name = format!("CPU {i}");
                        let g = graph(
                            ui,
                            &p,
                            &m.view(),
                            Graph { label: &name, size: cell, color: c, scale: Scale::To(100.0), axis: None, small: true },
                            &[series("Usage", c, true, move |s| s.cpu.cores.get(i).filter(|_| s.cpu.usage.is_some()).map(|c| c.usage)), series("Kernel", p.kernel, false, move |s| s.cpu.cores.get(i).map(|c| c.kernel))],
                        );
                        let f = FontId::monospace(10.5);
                        ui.painter().text(g.rect.left_top() + vec2(5.0, 3.0), Align2::LEFT_TOP, i, f.clone(), p.dim);
                        ui.painter().text(g.rect.right_top() + vec2(-5.0, 3.0), Align2::RIGHT_TOP, format!("{:.0}%", core.usage), f, p.dim);
                        g.on_hover_text(format!("{name}: {:.1}%\n{}", core.usage, fmt::opt(core.mhz, fmt::mhz)));
                    }
                });
            }
        }
    }
    ui.add_space(4.0);
    let c = &s.cpu;
    let f = a.facts().map(|f| f.cpu.clone()).unwrap_or_default();
    let b = |v: Option<u64>| fmt::opt(v, fmt::bytes);
    stats(
        ui,
        &p,
        "cpu-stats",
        &[
            (t("Usage"), fmt::opt(c.usage, fmt::pct)),
            (t("Kernel"), fmt::opt(c.kernel, fmt::pct)),
            (t("Speed"), fmt::opt(c.mhz, fmt::mhz)),
            (t("Top speed"), fmt::opt(c.max_mhz, fmt::mhz)),
            (t("Processes"), c.processes.to_string()),
            (t("Threads"), fmt::thousands(c.threads as u64)),
            (t("Load average"), fmt::opt(c.load, |l| format!("{:.2}  {:.2}  {:.2}", l[0], l[1], l[2]))),
            (t("Context switches"), fmt::opt(c.ctx_per_s, |v| format!("{}/s", fmt::thousands(v as u64)))),
            (t("Up time"), fmt::uptime(c.uptime)),
            (t("Temperature"), fmt::opt(s.cpu_temp(), |v| fmt::temp(v, a.settings.fahrenheit))),
            (t("Sockets"), f.sockets.to_string()),
            (t("Cores"), f.cores.to_string()),
            (t("L1 cache"), b(f.l1)),
            (t("L2 cache"), b(f.l2)),
            (t("L3 cache"), b(f.l3)),
            (t("Virtualization"), f.virtualization.clone()),
            (t("Virtual machine"), f.hypervisor.clone().unwrap_or_else(|| t("No").into())),
            (t("Frequency driver"), s.power.driver.clone().unwrap_or_else(|| "—".into())),
            (t("Governor"), s.power.governor.clone().unwrap_or_else(|| "—".into())),
            (t("Energy preference"), s.power.preference.clone().unwrap_or_else(|| "—".into())),
        ],
    );
    if !f.model.is_empty() {
        ui.add_space(4.0);
        text(ui, f.model, 13.5, p.dim);
    }
}

fn memory(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32) {
    let p = a.palette;
    let x = &m.now.mem;
    memory_graph(ui, &p, m, vec2(w, tall));
    section(ui, &p, "What memory is used for");
    let parts = [
        ("Apps", x.anon, p.mem),
        ("Shared", x.shared, p.gpu),
        ("Kernel", x.slab, p.kernel),
        ("Cached files", x.cached.saturating_sub(x.shared) + x.buffers, p.disk),
        ("Free", x.free, mix(p.card, p.text, 0.16)),
    ];
    let sum: u64 = parts.iter().map(|q| q.1).sum::<u64>().max(1);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, parts.iter().map(|q| format!("{} {}", q.0, fmt::bytes(q.1))).collect::<Vec<_>>().join(", ")));
    let mut at = r.left();
    for (_, v, c) in parts {
        let pw = w * v as f32 / sum as f32;
        ui.painter().rect_filled(Rect::from_min_size(pos2(at, r.top()), vec2((pw - 2.0).max(1.0), 26.0)), 3.0, c);
        at += pw;
    }
    ui.horizontal_wrapped(|ui| {
        for (n, v, c) in parts {
            badge(ui, &format!("{} {}", t(n), fmt::bytes(v)), if n == "Free" { p.dim } else { c });
            ui.add_space(8.0);
        }
    });
    let f = a.facts().map(|f| f.memory.clone()).unwrap_or_default();
    let first = f.modules.first();
    let hw = |v: Option<String>| if f.denied { "Access restricted".into() } else if f.missing { "Unsupported".into() } else { v.unwrap_or_else(|| "—".into()) };
    let rate = |v: Option<f32>| fmt::opt(v, |v| fmt::rate(v, false));
    stats(
        ui,
        &p,
        "mem-stats",
        &[
            (t("In use"), fmt::bytes(x.used)),
            (t("Available"), fmt::bytes(x.available)),
            (t("Cached"), fmt::bytes(x.cached)),
            (t("Committed"), format!("{} / {}", fmt::bytes(x.committed), fmt::bytes(x.commit_limit))),
            (t("Swap used"), fmt::bytes(x.swap_used)),
            (t("Swap total"), fmt::bytes(x.swap_total)),
            (t("Compressed"), x.compressed.map_or("—".into(), |(o, c)| if c > 0 { format!("{} to {}", fmt::bytes(o), fmt::bytes(c)) } else { fmt::bytes(o) })),
            (t("Waiting to be saved"), fmt::bytes(x.dirty)),
            (t("Pressure"), m.now.pressure.map_or("Unsupported".into(), |q| fmt::pct(q.memory))),
            (t("Paging in"), rate(x.page_in_bps)),
            (t("Paging out"), rate(x.page_out_bps)),
            (t("Type"), hw(first.map(|q| q.kind.clone()))),
            (t("Speed"), hw(first.map(|q| format!("{} MT/s", q.speed)))),
            (t("Slots used"), hw(Some(format!("{} / {}", f.modules.len(), f.slots)))),
            (t("Form factor"), hw(first.map(|q| q.form.clone()))),
        ],
    );
    if f.denied {
        notice(ui, &p, p.warn, "Memory type, speed and slots are in a firmware table that only administrators can read, because it also holds serial numbers: /sys/firmware/dmi/tables/DMI. The guide in docs/linux-permissions.md shows how to allow it. You don't need to run the app as root.");
    }
}

fn disk(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32, one: Option<&str>) {
    let p = a.palette;
    let list: Vec<&Disk> = m.now.disks.iter().filter(|d| one.is_none_or(|n| d.name == n)).collect();
    let axis = |v: f32| format!("{v:.0}%");
    let rate = |v: f32| fmt::rate(v, false);
    let pick = |s: &Snapshot, f: fn(&Disk) -> Option<f32>, max: bool| -> Option<f32> {
        s.disks.iter().filter(|d| one.is_none_or(|n| d.name == n)).filter_map(f).reduce(|a, b| if max { a.max(b) } else { a + b })
    };
    section(ui, &p, "Active time");
    graph(ui, &p, &m.view(), Graph { label: "Active time", size: vec2(w, tall * 0.6), color: p.disk, scale: Scale::To(100.0), axis: Some(&axis), small: false }, &[series(t("Active time"), p.disk, true, |s| pick(s, |d| d.busy, true))]);
    section(ui, &p, "Transfer rate");
    graph(
        ui,
        &p,
        &m.view(),
        Graph { label: "Transfer rate", size: vec2(w, tall * 0.4), color: p.disk, scale: Scale::Fit(1e5), axis: Some(&rate), small: false },
        &[series(t("Read"), p.disk, true, |s| pick(s, |d| d.read_bps, false)), series(t("Write"), p.power, false, |s| pick(s, |d| d.write_bps, false))],
    );
    ui.horizontal(|ui| {
        legend(ui, t("Read"), p.disk);
        legend(ui, t("Write"), p.power);
    });
    let sum = |f: fn(&Disk) -> u64| fmt::bytes(list.iter().map(|d| f(d)).sum());
    stats(
        ui,
        &p,
        "disk-stats",
        &[
            (t("Read"), fmt::opt(pick(&m.now, |d| d.read_bps, false), rate)),
            (t("Write"), fmt::opt(pick(&m.now, |d| d.write_bps, false), rate)),
            (t("Response time"), fmt::opt(pick(&m.now, |d| d.response_ms, true), |v| format!("{v:.2} ms"))),
            (t("Read since start"), sum(|d| d.read_total)),
            (t("Written since start"), sum(|d| d.write_total)),
        ],
    );
    let facts: Vec<_> = a.facts().map(|f| f.disks.clone()).unwrap_or_default();
    for d in facts.iter().filter(|d| one.is_none_or(|n| d.name == n)) {
        card(&p).show(ui, |ui| {
            ui.set_width(w - 26.0);
            ui.horizontal(|ui| {
                title(ui, &d.model, 17.0);
                match d.healthy {
                    Some(true) => badge(ui, t("Healthy"), p.good),
                    Some(false) => badge(ui, t("Needs attention"), p.bad),
                    None => {}
                }
            });
            text(ui, format!("{}   {}   {}{}", d.name, fmt::bytes(d.size), d.kind, if d.system { format!("   {}", t("System disk")) } else { String::new() }), 13.5, p.dim);
            for q in &d.mounts {
                let pct = (q.size > 0).then(|| q.used as f32 / q.size as f32 * 100.0);
                ui.horizontal(|ui| {
                    left(ui, 150.0, Label::new(RichText::new(&q.path).size(14.0)));
                    let shown = format!("{} of {} ({})", fmt::bytes(q.used), fmt::bytes(q.size), q.fs);
                    meter(ui, &p, &q.path, pct, &shown, p.disk, vec2((w - 460.0).max(80.0), 12.0), true);
                    num(ui, shown, 12.5, p.dim);
                });
            }
            CollapsingHeader::new(t("Drive health")).id_salt(&d.name).show(ui, |ui| match &d.smart {
                Ok(rows) => facts_grid(ui, &p, &d.name, rows),
                Err(e) => drop(text(ui, e, 14.0, p.dim)),
            });
        });
    }
}

fn facts_grid(ui: &mut Ui, p: &Palette, id: &str, rows: &[(String, String)]) {
    crate::ui::widgets::facts(ui, p, id, rows);
}

fn net(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32, one: Option<&str>) {
    let p = a.palette;
    let bits = a.settings.bits;
    let rate = move |v: f32| fmt::rate(v, bits);
    let on = |n: &Net| one.map_or(n.physical, |o| n.name == o);
    let sum = |s: &Snapshot, f: fn(&Net) -> Option<f32>| s.nets.iter().filter(|n| on(n)).filter_map(f).reduce(|a, b| a + b);
    graph(
        ui,
        &p,
        &m.view(),
        Graph { label: "Network", size: vec2(w, tall), color: p.net, scale: Scale::Fit(1e4), axis: Some(&rate), small: false },
        &[series(t("Down"), p.net, true, |s| sum(s, |n| n.rx_bps)), series(t("Up"), p.power, false, |s| sum(s, |n| n.tx_bps))],
    );
    ui.horizontal(|ui| {
        legend(ui, t("Down"), p.net);
        legend(ui, t("Up"), p.power);
    });
    let list: Vec<&Net> = m.now.nets.iter().filter(|n| on(n)).collect();
    stats(
        ui,
        &p,
        "net-stats",
        &[
            (t("Down"), fmt::opt(sum(&m.now, |n| n.rx_bps), rate)),
            (t("Up"), fmt::opt(sum(&m.now, |n| n.tx_bps), rate)),
            (t("Total received"), fmt::bytes(list.iter().map(|n| n.rx_total).sum())),
            (t("Total sent"), fmt::bytes(list.iter().map(|n| n.tx_total).sum())),
        ],
    );
    let facts = a.facts().map(|f| f.nets.clone()).unwrap_or_default();
    for n in facts.iter().filter(|n| list.iter().any(|l| l.name == n.name)) {
        card(&p).show(ui, |ui| {
            ui.set_width(w - 26.0);
            ui.horizontal(|ui| {
                title(ui, format!("{} ({})", n.kind, n.name), 17.0);
                badge(ui, t(if n.up { "Connected" } else { "Disconnected" }), if n.up { p.good } else { p.dim });
            });
            let mut rows = n.wifi.clone();
            let mut add = |k: &str, v: String| {
                if !v.is_empty() {
                    rows.push((k.into(), v));
                }
            };
            add("Link speed", n.speed.clone().unwrap_or_default());
            add("IPv4 address", n.ipv4.join(", "));
            add("IPv6 address", n.ipv6.join(", "));
            add("Hardware address", n.mac.clone());
            add("Driver", n.driver.clone());
            facts_grid(ui, &p, &n.name, &rows);
        });
    }
}

fn gpu(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32, i: usize) {
    let p = a.palette;
    let axis = |v: f32| format!("{v:.0}%");
    let Some(g) = m.now.gpus.get(i) else { return };
    let share = |u: Option<u64>, t: Option<u64>| Some(u? as f32 / t.filter(|t| *t > 0)? as f32 * 100.0);
    graph(
        ui,
        &p,
        &m.view(),
        Graph { label: "Graphics", size: vec2(w, tall), color: p.gpu, scale: Scale::To(100.0), axis: Some(&axis), small: false },
        &[series(t("Usage"), p.gpu, true, move |s| s.gpus.get(i)?.busy.get()), series(t("Dedicated memory"), p.mem, false, move |s| s.gpus.get(i).and_then(|g| share(g.vram_used, g.vram_total)))],
    );
    ui.horizontal(|ui| {
        legend(ui, t("Usage"), p.gpu);
        legend(ui, t("Dedicated memory"), p.mem);
    });
    let two = |u: Option<u64>, t: Option<u64>| u.zip(t).map_or("—".into(), |(u, t)| format!("{} / {}", fmt::bytes(u), fmt::bytes(t)));
    stats(
        ui,
        &p,
        "gpu-stats",
        &[
            (t("Usage"), g.busy.text(|v| fmt::pct(*v))),
            (t("Dedicated memory"), two(g.vram_used, g.vram_total)),
            (t("Shared memory"), two(g.shared_used, g.shared_total)),
            (t("Speed"), fmt::opt(g.mhz, fmt::mhz)),
            (t("Memory speed"), fmt::opt(g.mem_mhz, fmt::mhz)),
            (t("Temperature"), fmt::opt(g.temp, |v| fmt::temp(v, a.settings.fahrenheit))),
            (t("Power"), fmt::opt(g.watts, fmt::watts)),
            (t("Fan"), fmt::opt(g.fan_rpm, |v| format!("{v:.0} RPM"))),
            (t("Driver"), g.driver.clone()),
        ],
    );
    section(ui, &p, "Processes using graphics");
    ranking(ui, &p, &m.now, p.gpu, |q| q.gpu.get().unwrap_or(0.0), fmt::pct, 100.0);
}

fn npu(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32, i: usize) {
    let p = a.palette;
    let axis = |v: f32| format!("{v:.0}%");
    graph(ui, &p, &m.view(), Graph { label: "NPU", size: vec2(w, tall), color: p.npu, scale: Scale::To(100.0), axis: Some(&axis), small: false }, &[series(t("Usage"), p.npu, true, move |s| s.npus.get(i)?.busy.get())]);
    if m.now.npus.get(i).is_some_and(|n| n.busy == Reading::Unsupported) {
        notice(ui, &p, p.warn, "This NPU's driver doesn't report how busy it is.");
    }
}

/// The processes with the highest value, as bars.
fn ranking(ui: &mut Ui, p: &Palette, s: &Snapshot, c: Color32, get: impl Fn(&Proc) -> f32, show: impl Fn(f32) -> String, full: f32) {
    let mut v: Vec<(&Proc, f32)> = s.procs.iter().map(|q| (q, get(q))).filter(|x| x.1 > 0.05).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    if v.is_empty() {
        text(ui, t("Nothing right now."), 14.0, p.dim);
    }
    let w = ui.available_width() - 4.0;
    for (q, x) in v.into_iter().take(8) {
        ui.horizontal(|ui| {
            left(ui, 190.0, Label::new(&q.facts.name));
            let (r, _) = ui.allocate_exact_size(vec2((w - 290.0).max(60.0), 8.0), Sense::hover());
            ui.painter().rect_filled(r, 4.0, mix(p.bg, c, 0.16));
            ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * (x / full).clamp(0.01, 1.0)), 4.0, c);
            num(ui, show(x), 13.0, p.text);
        });
    }
}

fn power_detail(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32) {
    let p = a.palette;
    let axis = |v: f32| fmt::watts(v);
    graph(ui, &p, &m.view(), Graph { label: "Power", size: vec2(w, tall * 0.8), color: p.power, scale: Scale::Fit(10.0), axis: Some(&axis), small: false }, &[series(t("Power"), p.power, true, |s| s.watts())]);
    power_notes(ui, &p, &m.now);
    let x = &m.now.power;
    stats(
        ui,
        &p,
        "power-stats",
        &[
            (t("Measured"), if x.source.is_empty() { "—".into() } else { x.source.clone() }),
            (t("Power source"), t(match x.on_ac { Some(true) => "Mains power", Some(false) => "Battery", None => "Unknown" }).into()),
            (t("Power profile"), x.profile.clone().unwrap_or_else(|| "—".into())),
            (t("Temperature"), t(m.now.thermal_state()).into()),
        ],
    );
    batteries(ui, &p, &m.now, w);
    section(ui, &p, "Highest energy demand (estimate from CPU, graphics, disk and network use)");
    let top = m.now.procs.iter().map(Proc::energy_score).fold(1.0, f32::max);
    ranking(ui, &p, &m.now, p.power, Proc::energy_score, |v| format!("{v:.1}"), top);
}

fn power_notes(ui: &mut Ui, p: &Palette, s: &Snapshot) {
    match &s.power.watts {
        Reading::Denied(path) => notice(ui, p, p.warn, &format!("Power access restricted. Linux only lets administrators read {path}, because exact power readings can leak secrets. The guide in docs/linux-permissions.md shows how to allow it for your account. You don't need to run the app as root.")),
        Reading::Unsupported => notice(ui, p, p.warn, "This computer has no power sensor that Linux can read."),
        _ => {}
    }
}

fn batteries(ui: &mut Ui, p: &Palette, s: &Snapshot, w: f32) {
    for b in &s.power.batteries {
        card(p).show(ui, |ui| {
            ui.set_width(w - 26.0);
            title(ui, format!("{} {}", t("Battery"), b.name), 17.0);
            let shown = format!("{:.0}% {}", b.percent, b.status);
            meter(ui, p, &b.name, Some(b.percent), &shown, p.power, vec2(w - 26.0, 14.0), false);
            stats(
                ui,
                p,
                &b.name,
                &[
                    (t("Charge"), shown),
                    (t("Power"), fmt::opt(b.watts, fmt::watts)),
                    (t("Health"), fmt::opt(b.health, |h| format!("{h:.0}% {}", t("of original capacity")))),
                    (t("Charge cycles"), fmt::opt(b.cycles, |c| c.to_string())),
                    (t("Full charge"), fmt::opt(b.full_wh, |c| format!("{c:.1} Wh"))),
                ],
            );
        });
    }
}

fn temps(a: &mut App, ui: &mut Ui, m: &Moment, w: f32, tall: f32) {
    let p = a.palette;
    let f = a.settings.fahrenheit;
    let axis = move |v: f32| fmt::temp(v, f);
    section(ui, &p, "Hottest processor sensor");
    graph(ui, &p, &m.view(), Graph { label: "Temperature", size: vec2(w, tall * 0.7), color: p.temp, scale: Scale::To(110.0), axis: Some(&axis), small: false }, &[series(t("Temperature"), p.temp, true, |s| s.hotspot())]);
    section(ui, &p, "Sensors");
    let n = ((w / 250.0) as usize).clamp(1, 4);
    let cw = (w - 10.0 * (n as f32 - 1.0)) / n as f32;
    let list: Vec<&Temp> = m.now.temps.iter().collect();
    for row in list.chunks(n) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for x in row {
                card(&p).inner_margin(9.0).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(cw - 20.0);
                        ui.horizontal(|ui| {
                            left(ui, cw - 104.0, Label::new(sensor_name(x)));
                            num(ui, fmt::temp(x.celsius, f), 13.0, if x.critical.is_some_and(|c| x.celsius > c - 10.0) { p.bad } else { p.temp });
                        });
                        graph(ui, &p, &m.view(), Graph { label: &x.label, size: vec2(cw - 20.0, 54.0), color: p.temp, scale: Scale::To(110.0), axis: Some(&axis), small: true }, &[series("Temperature", p.temp, true, |s| s.temps.iter().find(|q| q.chip == x.chip && q.label == x.label).map(|q| q.celsius))]);
                    });
                });
            }
        });
    }
    if list.is_empty() {
        notice(ui, &p, p.warn, "No temperature sensors were found. Virtual machines usually have none.");
    }
    if !m.now.fans.is_empty() {
        section(ui, &p, "Fans");
        let rows: Vec<(&str, String)> = m.now.fans.iter().map(|x| (x.label.as_str(), format!("{:.0} RPM", x.rpm))).collect();
        stats(ui, &p, "fans", &rows);
    }
}

/// Driver names mean little, so say what the part is.
fn sensor_name(x: &Temp) -> String {
    let part = match x.chip.as_str() {
        "k10temp" | "coretemp" | "zenpower" | "cpu_thermal" => "CPU",
        "amdgpu" | "nouveau" | "i915" | "xe" => "GPU",
        "nvme" | "drivetemp" => "Drive",
        "acpitz" => "Board",
        c if c.starts_with("iwlwifi") || c.starts_with("mt7") || c.starts_with("ath") => "Wi-Fi",
        c if c.starts_with("spd5118") || c == "jc42" => "Memory",
        _ => "",
    };
    if part.is_empty() || x.label == x.chip { if part.is_empty() { x.label.clone() } else { part.into() } } else { format!("{part}: {}", x.label) }
}

fn pressure(a: &mut App, ui: &mut Ui, m: &Moment, w: f32) {
    let p = a.palette;
    text(ui, "How much of the last 10 seconds something had to wait. If the computer feels slow, the highest one is usually why.", 14.0, p.dim);
    let axis = |v: f32| format!("{v:.0}%");
    type F = fn(&Pressure) -> f32;
    for (n, why, c, get) in [
        ("Processor", "Waiting for a free processor", p.cpu, (|x| x.cpu) as F),
        ("Memory", "Waiting because memory is short", p.mem, |x| x.memory),
        ("Disks", "Waiting for a drive", p.disk, |x| x.io),
    ] {
        ui.horizontal(|ui| {
            title(ui, t(n), 16.0);
            text(ui, t(why), 13.5, p.dim);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, fmt::opt(m.now.pressure.as_ref().map(get), fmt::pct), 15.0, c));
        });
        graph(ui, &p, &m.view(), Graph { label: n, size: vec2(w, 110.0), color: c, scale: Scale::Fit(10.0), axis: Some(&axis), small: false }, &[series(n, c, true, move |s| s.pressure.as_ref().map(get))]);
    }
}

pub fn power(a: &mut App, ui: &mut Ui) {
    let m = a.moment();
    let p = a.palette;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let w = ui.available_width() - 4.0;
        let s = &*m.now;
        let half = if w > 640.0 { (w - 10.0) / 2.0 } else { w };
        let watts = |v: f32| fmt::watts(v);
        let ghz = |v: f32| fmt::mhz(v);
        let top = s.cpu.max_mhz.unwrap_or(5000.0);
        let graphs = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (n, v, c) in [("Power", s.power.watts.text(|v| fmt::watts(*v)), p.power), ("Average speed", fmt::opt(s.cpu.mhz, fmt::mhz), p.cpu)] {
                card(&p).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(half - 28.0);
                        ui.horizontal(|ui| {
                            title(ui, t(n), 18.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, v, 17.0, c));
                        });
                        let size = vec2(half - 28.0, 170.0);
                        if n == "Power" {
                            graph(ui, &p, &m.view(), Graph { label: n, size, color: c, scale: Scale::Fit(10.0), axis: Some(&watts), small: false }, &[series(n, c, true, |s| s.watts())]);
                        } else {
                            graph(ui, &p, &m.view(), Graph { label: n, size, color: c, scale: Scale::To(top), axis: Some(&ghz), small: false }, &[series(n, c, true, |s| s.cpu.mhz)]);
                        }
                    });
                });
            }
        };
        if half < w { ui.horizontal_top(graphs) } else { ui.vertical(graphs) };
        power_notes(ui, &p, s);
        let x = &s.power;
        let o = |v: &Option<String>| v.clone().unwrap_or_else(|| "—".into());
        let mut rows = vec![
            (t("Measured"), if x.source.is_empty() { "—".into() } else { x.source.clone() }),
            (t("Power profile"), o(&x.profile)),
            (t("Governor"), o(&x.governor)),
            (t("Energy preference"), o(&x.preference)),
            (t("Frequency driver"), o(&x.driver)),
            (t("Boost"), x.boost.map_or("—".into(), |b| t(if b { "On" } else { "Off" }).into())),
            (t("Top speed"), fmt::opt(s.cpu.max_mhz, fmt::mhz)),
            (t("Power source"), t(match x.on_ac { Some(true) => "Mains power", Some(false) => "Battery", None => "Unknown" }).into()),
        ];
        for (n, v) in &x.domains {
            rows.push((n, fmt::watts(*v)));
        }
        for g in &s.gpus {
            rows.push(("GPU", format!("{}  {}", fmt::opt(g.mhz, fmt::mhz), fmt::opt(g.watts, fmt::watts))));
        }
        stats(ui, &p, "pf", &rows);
        batteries(ui, &p, s, w);
        section(ui, &p, "Speed of each logical processor");
        let n = ((w / 230.0) as usize).clamp(1, 4);
        let cw = w / n as f32;
        for (r, row) in s.cpu.cores.chunks(n).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, c) in row.iter().enumerate() {
                    ui.allocate_ui(vec2(cw, 22.0), |ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        num(ui, format!("{:>2}", r * n + i), 13.0, p.dim);
                        let shown = fmt::opt(c.mhz, fmt::mhz);
                        let col = if c.kind == CoreKind::Efficiency { p.net } else { p.cpu };
                        meter(ui, &p, "Speed", c.mhz.map(|m| m / top * 100.0), &shown, col, vec2(cw - 140.0, 12.0), false);
                        num(ui, shown, 13.0, p.text);
                    });
                }
            });
        }
    });
}

#[derive(Default)]
pub struct RecorderState {
    saved: Option<Vec<(std::path::PathBuf, u64, f64)>>,
}
impl RecorderState {
    pub fn refresh(&mut self) {
        self.saved = None;
    }
}

pub fn recorder(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    let m = a.moment();
    let rec = a.shared.recording();
    ui.horizontal_wrapped(|ui| {
        if let Some((s, n)) = rec {
            badge(ui, &format!("{} {}", t("Recording"), fmt::timecode(s)), p.bad);
            text(ui, format!("{n} samples"), 13.5, p.dim);
        }
        let b = if rec.is_some() { format!("{}  {}", ph::STOP, t("Stop and save")) } else { format!("{}  {}", ph::RECORD, t("Record")) };
        if ui.add(Button::new(b).stroke(Stroke::new(1.0, p.bad))).clicked() {
            a.toggle_recording();
        }
        if ui.button(format!("{}  {}", ph::FOLDER_OPEN, t("Open recording…"))).clicked() {
            a.pick_recording();
        }
        if a.replay.is_some() && ui.button(t("Back to live")).clicked() {
            a.replay = None;
        }
    });
    if let Some(r) = &mut a.replay {
        let len = r.frames.last().unwrap().t - r.frames[0].t;
        card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui.button(if r.playing { ph::PAUSE } else { ph::PLAY }).on_hover_text("Play or pause (Space)").clicked() {
                    if r.at >= len {
                        r.at = 0.0;
                    }
                    r.playing = !r.playing;
                }
                for x in [0.5, 1.0, 2.0, 5.0, 10.0, 30.0] {
                    ui.selectable_value(&mut r.speed, x, format!("{x}×"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    num(ui, format!("{} / {}", fmt::timecode(r.at), fmt::timecode(len)), 14.0, p.text);
                    text(ui, fmt::datetime(m.now.t), 13.5, p.dim);
                });
            });
            // The whole recording at a glance, which is also the scrubber.
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click_and_drag());
            resp.widget_info(|| WidgetInfo::slider(true, r.at, "Position in recording"));
            let g = ui.painter();
            g.rect_filled(rect, 5.0, mix(p.bg, p.cpu, 0.05));
            let px = rect.width().max(1.0) as usize;
            let mut peaks = vec![None::<f32>; px + 1];
            for f in r.frames.iter() {
                if let Some(u) = f.cpu.usage {
                    let i = ((f.t - r.frames[0].t) / len.max(0.001) * px as f64) as usize;
                    let q = &mut peaks[i.min(px)];
                    *q = Some(q.map_or(u, |x: f32| x.max(u)));
                }
            }
            let every = px as f32 / r.frames.len() as f32;
            for (i, v) in peaks.iter().enumerate() {
                if let Some(v) = v {
                    let x = rect.left() + i as f32;
                    g.rect_filled(Rect::from_min_max(pos2(x, rect.bottom() - 2.0 - v / 100.0 * 40.0), pos2(x + every.max(1.0), rect.bottom())), 0.0, p.cpu.gamma_multiply(0.55));
                }
            }
            let x = rect.left() + (r.at / len.max(0.001)) as f32 * rect.width();
            g.vline(x, rect.y_range(), Stroke::new(2.0, p.text));
            g.circle_filled(pos2(x, rect.top() + 5.0), 5.0, p.text);
            if let Some(q) = resp.interact_pointer_pos() {
                r.at = ((q.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * len;
                r.playing = false;
            }
            if resp.has_focus() {
                g.rect_stroke(rect, 5.0, Stroke::new(2.0, p.accent), StrokeKind::Inside);
                let d = ui.input(|i| i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64);
                r.at = (r.at + d * 5.0).clamp(0.0, len);
            }
            if r.cut_short {
                text(ui, "This recording ended early, for example because the computer lost power. Everything saved until then is here.", 13.5, p.warn);
            }
        });
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let w = ui.available_width() - 4.0;
        let two = w > 760.0;
        let gw = if two { (w - 10.0) / 2.0 } else { w };
        let f = a.settings.fahrenheit;
        let bits = a.settings.bits;
        let s = &*m.now;
        let pct = |v: f32| format!("{v:.0}%");
        let watts = |v: f32| fmt::watts(v);
        let temp = move |v: f32| fmt::temp(v, f);
        let drate = |v: f32| fmt::rate(v, false);
        let nrate = move |v: f32| fmt::rate(v, bits);
        type Axis<'a> = &'a dyn Fn(f32) -> String;
        #[allow(clippy::type_complexity)]
        let panels: Vec<(&str, String, Color32, Scale, Axis, Vec<Series>)> = vec![
            ("Processor", fmt::opt(s.cpu.usage, fmt::pct), p.cpu, Scale::To(100.0), &pct, vec![series(t("Usage"), p.cpu, true, |s| s.cpu.usage), series(t("Kernel"), p.kernel, false, |s| s.cpu.kernel)]),
            ("Memory", fmt::opt(s.mem.pct(), fmt::pct), p.mem, Scale::To(100.0), &pct, vec![series(t("Memory"), p.mem, true, |s| s.mem.pct())]),
            ("Graphics", fmt::opt(s.gpu_busy(), fmt::pct), p.gpu, Scale::To(100.0), &pct, vec![series(t("Graphics"), p.gpu, true, |s| s.gpu_busy())]),
            ("Disks", fmt::opt(s.disk_bps(), drate), p.disk, Scale::Fit(1e5), &drate, vec![series(t("Read"), p.disk, true, |s| s.disk_read()), series(t("Write"), p.power, false, |s| s.disk_write())]),
            ("Network", fmt::opt(s.net_bps(), nrate), p.net, Scale::Fit(1e4), &nrate, vec![series(t("Down"), p.net, true, |s| s.net_rx()), series(t("Up"), p.power, false, |s| s.net_tx())]),
            ("Power", fmt::opt(s.watts(), fmt::watts), p.power, Scale::Fit(10.0), &watts, vec![series(t("Power"), p.power, true, |s| s.watts())]),
            ("Temperature", fmt::opt(s.hotspot(), temp), p.temp, Scale::To(110.0), &temp, vec![series(t("Temperature"), p.temp, true, |s| s.hotspot())]),
        ];
        let mut it = panels.into_iter().map(Some).chain([None]).peekable();
        while it.peek().is_some() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for _ in 0..if two { 2 } else { 1 } {
                    let Some(x) = it.next() else { break };
                    card(&p).inner_margin(10.0).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(gw - 22.0);
                            ui.set_min_height(142.0);
                            let Some((n, v, c, scale, axis, get)) = x else {
                                title(ui, t("Top processes"), 16.0);
                                for q in s.top_by_cpu(5) {
                                    ui.horizontal(|ui| {
                                        left(ui, gw - 210.0, Label::new(&q.facts.name));
                                        num(ui, format!("{:>6}", fmt::pct(q.cpu)), 13.0, p.cpu);
                                        num(ui, fmt::bytes(q.mem), 13.0, p.dim);
                                    });
                                }
                                return;
                            };
                            ui.horizontal(|ui| {
                                title(ui, t(n), 16.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| num(ui, v, 14.5, c));
                            });
                            graph(ui, &p, &m.view(), Graph { label: n, size: vec2(gw - 22.0, 112.0), color: c, scale, axis: Some(axis), small: false }, &get);
                        });
                    });
                }
            });
        }
        if !a.st.live {
            return;
        }
        let list = a.st.recorder.saved.get_or_insert_with(|| crate::recorder::saved(&crate::paths::recordings())).clone();
        ui.add_space(6.0);
        title(ui, t("Saved recordings"), 18.0);
        if list.is_empty() {
            text(ui, "Nothing recorded yet. Press Record, or Ctrl+R on any page, when the computer starts to slow down.", 14.0, p.dim);
        }
        for (path, size, when) in list {
            ui.horizontal(|ui| {
                if ui.button(format!("{}  {}", ph::PLAY, t("Replay"))).clicked() {
                    a.load_recording(path.clone());
                }
                if ui.button(ph::EXPORT).on_hover_text("Show in the file manager").clicked() {
                    super::reveal(a, &path);
                }
                if ui.button(ph::TRASH).on_hover_text("Delete").clicked() {
                    let q = path.clone();
                    a.ask("Delete this recording?", format!("{} will be deleted. You can't undo this.", crate::linux::file_name(&path)), "Delete", move |a| {
                        if let Err(e) = std::fs::remove_file(&q) {
                            a.fail(format!("Couldn't delete it: {e}"));
                        }
                        a.st.recorder.refresh();
                    });
                }
                text(ui, path.file_stem().unwrap_or_default().to_string_lossy(), 14.5, p.text);
                num(ui, fmt::bytes(size), 13.0, p.dim);
                let _ = when;
            });
        }
    });
}
