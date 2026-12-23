//! Meters, graphs, dials and tables.

use super::theme::{Palette, bold, heading, mix};
use crate::model::Snapshot;
use crate::settings::Settings;
use crate::egui::*;
use egui_phosphor::regular as ph;
use std::sync::Arc;

/// What a page draws: the current moment and the time around it. Live view
/// and replay both fill this in, so every graph works the same in both.
pub struct View<'a> {
    pub now: &'a Snapshot,
    pub hist: &'a [Arc<Snapshot>],
    /// Time at the right edge.
    pub end: f64,
    pub window: f64,
    /// Bigger gaps than this between samples are drawn as gaps.
    pub gap: f64,
}

pub fn text(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.label(RichText::new(s).size(size).color(color))
}
pub fn strong(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.label(RichText::new(s).size(size).color(color).family(bold()))
}
pub fn title(ui: &mut Ui, s: impl Into<String>, size: f32) -> Response {
    ui.label(RichText::new(s).size(size).family(heading()))
}
pub fn num(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.label(RichText::new(s).size(size).color(color).family(FontFamily::Monospace))
}

pub fn card(p: &Palette) -> Frame {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.line)).corner_radius(10.0).inner_margin(12.0)
}

pub fn tinted(p: &Palette, c: Color32) -> Frame {
    card(p).fill(mix(p.card, c, 0.07)).stroke(Stroke::new(1.0, mix(p.line, c, 0.4)))
}

/// Tells screen readers what a drawn meter shows.
fn describe(r: &Response, label: &str, value: Option<f32>, shown: &str) {
    let (label, shown) = (label.to_owned(), shown.to_owned());
    r.widget_info(|| {
        let mut w = WidgetInfo::labeled(Role::ProgressIndicator, true, format!("{label}: {shown}"));
        w.value = value.map(f64::from);
        w
    });
}

fn seg_color(p: &Palette, c: Color32, frac: f32, heat: bool) -> Color32 {
    if heat && frac > 0.9 { p.bad } else if heat && frac > 0.75 { mix(c, p.warn, 0.8) } else { c }
}

/// One lit or dark segment.
fn segment(painter: &Painter, p: &Palette, r: Rect, c: Color32, lit: f32) {
    let rad = CornerRadius::same(1);
    painter.rect_filled(r, rad, mix(p.bg, c, 0.16));
    if lit > 0.0 {
        if p.glow {
            painter.rect_filled(r.expand(2.5), CornerRadius::same(3), c.gamma_multiply(0.16 * lit));
        }
        painter.rect_filled(r, rad, c.gamma_multiply(0.25 + 0.75 * lit));
        if p.glow {
            // A brighter core makes it look lit rather than painted.
            painter.rect_filled(r.shrink2(vec2(r.width() * 0.2, r.height() * 0.3)), rad, mix(c, Color32::WHITE, 0.35 * lit));
        }
    }
}

/// Horizontal segmented meter. None (not measured) stays dark.
pub fn meter(ui: &mut Ui, p: &Palette, label: &str, pct: Option<f32>, shown: &str, c: Color32, size: Vec2, heat: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    describe(&resp, label, pct, shown);
    let n = ((size.x / 13.0) as usize).clamp(8, 60);
    let v = pct.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0 * n as f32;
    let w = (size.x + 3.0) / n as f32;
    for i in 0..n {
        let x = r.left() + i as f32 * w;
        let s = Rect::from_min_size(pos2(x, r.top()), vec2(w - 3.0, r.height()));
        segment(ui.painter(), p, s, seg_color(p, c, (i + 1) as f32 / n as f32, heat), (v - i as f32).clamp(0.0, 1.0));
    }
    resp
}

/// Vertical segmented meter, filling from the bottom.
pub fn column(ui: &mut Ui, p: &Palette, label: &str, pct: Option<f32>, shown: &str, c: Color32, size: Vec2, heat: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    describe(&resp, label, pct, shown);
    let n = ((size.y / 10.0) as usize).clamp(6, 40);
    let v = pct.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0 * n as f32;
    let h = (size.y + 3.0) / n as f32;
    for i in 0..n {
        let y = r.bottom() - (i + 1) as f32 * h + 3.0;
        let s = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), h - 3.0));
        segment(ui.painter(), p, s, seg_color(p, c, (i + 1) as f32 / n as f32, heat), (v - i as f32).clamp(0.0, 1.0));
    }
    resp
}

pub struct DialStyle {
    pub start: f32,
    pub sweep: f32,
    pub ticks: u32,
    pub arc: f32,
    pub needle: bool,
}
impl Default for DialStyle {
    fn default() -> Self {
        Self { start: 135.0, sweep: 270.0, ticks: 6, arc: 4.0, needle: true }
    }
}

pub fn dial(ui: &mut Ui, p: &Palette, label: &str, pct: Option<f32>, shown: &str, c: Color32, size: f32, st: &DialStyle) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    describe(&resp, label, pct, shown);
    let (o, rad) = (r.center(), size / 2.0 - 2.0);
    let at = |f: f32, d: f32| o + Vec2::angled((st.start + st.sweep * f).to_radians()) * d;
    let arc = |a: f32, b: f32| -> Vec<Pos2> {
        let n = ((b - a) * 48.0).ceil().max(1.0) as usize;
        (0..=n).map(|i| at(a + (b - a) * i as f32 / n as f32, rad)).collect()
    };
    let g = ui.painter();
    g.add(Shape::line(arc(0.0, 1.0), Stroke::new(st.arc.max(1.0), mix(p.card, c, 0.22))));
    for i in 0..st.ticks {
        let f = i as f32 / (st.ticks - 1) as f32;
        g.line_segment([at(f, rad * 0.86), at(f, rad * 0.74)], Stroke::new(1.0, p.dim));
    }
    if let Some(v) = pct {
        let f = (v / 100.0).clamp(0.0, 1.0);
        if f > 0.002 {
            if p.glow {
                g.add(Shape::line(arc(0.0, f), Stroke::new(st.arc + 5.0, c.gamma_multiply(0.18))));
            }
            g.add(Shape::line(arc(0.0, f), Stroke::new(st.arc.max(1.0), c)));
        }
        if st.needle {
            g.line_segment([at(f, -rad * 0.12), at(f, rad * 0.68)], Stroke::new(2.0, p.text));
            g.circle_filled(o, (size * 0.045).max(2.0), p.text);
        }
    }
    resp
}

pub type Get<'a> = Box<dyn Fn(&Snapshot) -> Option<f32> + 'a>;

pub struct Series<'a> {
    pub get: Get<'a>,
    pub color: Color32,
    pub fill: bool,
    pub name: &'a str,
}

pub fn series<'a>(name: &'a str, color: Color32, fill: bool, get: impl Fn(&Snapshot) -> Option<f32> + 'a) -> Series<'a> {
    Series { get: Box::new(get), color, fill, name }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scale {
    /// 0 to this value.
    To(f32),
    /// 0 to a round number above the highest point, at least this much.
    Fit(f32),
    /// Zooms in on the values, so small changes in a big number are visible.
    Around(f32),
}

pub struct Graph<'a> {
    pub label: &'a str,
    pub size: Vec2,
    pub color: Color32,
    pub scale: Scale,
    pub axis: Option<&'a dyn Fn(f32) -> String>,
    pub small: bool,
}

/// 0.83 -> 1, 1.2 -> 2, 37 -> 50
fn nice(v: f32) -> f32 {
    if v <= 0.0 || !v.is_finite() {
        return 1.0;
    }
    let m = 10f32.powf(v.log10().floor());
    let k = v / m;
    m * if k <= 1.0 { 1.0 } else if k <= 2.0 { 2.0 } else if k <= 5.0 { 5.0 } else { 10.0 }
}

pub fn graph(ui: &mut Ui, p: &Palette, v: &View, g: Graph, all: &[Series]) -> Response {
    let (r, resp) = ui.allocate_exact_size(g.size, Sense::hover());
    let now = all.first().and_then(|s| (s.get)(v.now));
    let shown = now.map_or("not measured".to_owned(), |n| g.axis.map_or(format!("{n:.1}"), |a| a(n)));
    describe(&resp, g.label, now, &shown);
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let rad = CornerRadius::same(if g.small { 4 } else { 6 });
    painter.rect_filled(r, rad, mix(p.bg, g.color, 0.045));
    let start = v.end - v.window;
    let first = v.hist.partition_point(|s| s.t < start).saturating_sub(1);
    let last = (v.hist.partition_point(|s| s.t <= v.end) + 1).min(v.hist.len());
    let shown_hist = &v.hist[first.min(last)..last];
    // Read each value once: the same numbers set the scale, the line and the tooltip.
    let vals: Vec<Vec<Option<f32>>> = all.iter().map(|s| shown_hist.iter().map(|h| (s.get)(h).filter(|v| v.is_finite())).collect()).collect();
    let (mut lo, mut hi) = vals.iter().flatten().flatten().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let (lo, hi) = match g.scale {
        Scale::To(m) => (0.0, m),
        Scale::Fit(min) => (0.0, nice((hi * 1.05).max(min))),
        Scale::Around(min) => {
            if lo > hi {
                (lo, hi) = (0.0, min);
            }
            let (mid, half) = ((lo + hi) / 2.0, ((hi - lo) * 0.65).max(min / 2.0));
            ((mid - half).max(0.0), mid + half)
        }
    };
    let grid = Stroke::new(1.0, p.line.gamma_multiply(if g.small { 0.35 } else { 0.55 }));
    let rows = if g.small { 2 } else { 4 };
    for i in 1..rows {
        let y = r.top() + r.height() * i as f32 / rows as f32;
        painter.hline(r.x_range(), y, grid);
    }
    // Vertical lines belong to clock time, so they travel with the data.
    let step = [5.0, 10.0, 30.0, 60.0, 300.0, 600.0].into_iter().find(|s| v.window / s <= if g.small { 5.0 } else { 14.0 }).unwrap_or(1200.0);
    let x_at = |t: f64| r.left() + ((t - start) / v.window) as f32 * r.width();
    let mut t = (start / step).ceil() * step;
    while t < v.end {
        painter.vline(x_at(t), r.y_range(), grid);
        t += step;
    }
    let y_at = |v: f32| r.bottom() - 1.5 - ((v - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0) * (r.height() - 3.0);
    for (s, vals) in all.iter().zip(&vals) {
        let mut runs: Vec<Vec<Pos2>> = vec![];
        let mut prev: Option<f64> = None;
        for (h, val) in shown_hist.iter().zip(vals) {
            let Some(val) = val else {
                prev = None;
                continue;
            };
            let pt = pos2(x_at(h.t), y_at(*val));
            if prev.is_none_or(|t| h.t - t > v.gap) {
                runs.push(vec![]);
            }
            prev = Some(h.t);
            let run = runs.last_mut().unwrap();
            let many = run.len() > 1;
            match run.last_mut() {
                // Several samples on one pixel: keep the peak.
                Some(l) if many && pt.x - l.x < 0.75 => l.y = l.y.min(pt.y),
                _ => run.push(pt),
            }
        }
        for run in runs {
            if run.len() == 1 {
                painter.circle_filled(run[0], 1.5, s.color);
                continue;
            }
            if s.fill {
                let mut m = Mesh::default();
                let (top, bottom) = (s.color.gamma_multiply(if p.dark { 0.32 } else { 0.22 }), s.color.gamma_multiply(0.03));
                for (i, q) in run.iter().enumerate() {
                    m.colored_vertex(*q, top);
                    m.colored_vertex(pos2(q.x, r.bottom()), bottom);
                    if i > 0 {
                        let k = i as u32 * 2;
                        m.add_triangle(k - 2, k - 1, k);
                        m.add_triangle(k - 1, k, k + 1);
                    }
                }
                painter.add(m);
            }
            if p.glow && !g.small {
                painter.add(Shape::line(run.clone(), Stroke::new(6.0, s.color.gamma_multiply(0.13))));
            }
            painter.add(Shape::line(run, Stroke::new(if g.small { 1.3 } else { 1.8 }, s.color)));
        }
    }
    painter.rect_stroke(r, rad, Stroke::new(1.0, mix(p.line, g.color, 0.55)), StrokeKind::Inside);
    if let Some(a) = g.axis.filter(|_| !g.small) {
        let f = FontId::monospace(11.0);
        painter.text(r.left_top() + vec2(7.0, 5.0), Align2::LEFT_TOP, a(hi), f.clone(), p.dim);
        painter.text(r.left_bottom() + vec2(7.0, -5.0), Align2::LEFT_BOTTOM, a(lo), f, p.dim);
    }
    if let Some(m) = resp.hover_pos().filter(|_| !g.small && !shown_hist.is_empty()) {
        let t = start + ((m.x - r.left()) / r.width()) as f64 * v.window;
        let i = shown_hist.partition_point(|s| s.t < t).min(shown_hist.len() - 1);
        let i = if i > 0 && (shown_hist[i - 1].t - t).abs() < (shown_hist[i].t - t).abs() { i - 1 } else { i };
        let h = &shown_hist[i];
        if (h.t - t).abs() <= v.gap {
            painter.vline(x_at(h.t), r.y_range(), Stroke::new(1.0, p.dim));
            for (s, vals) in all.iter().zip(&vals) {
                if let Some(v) = vals[i] {
                    painter.circle_filled(pos2(x_at(h.t), y_at(v)), 3.0, s.color);
                }
            }
            resp.clone().on_hover_ui_at_pointer(|ui| {
                num(ui, crate::fmt::datetime(h.t), 12.0, p.dim);
                for (s, vals) in all.iter().zip(&vals) {
                    ui.horizontal(|ui| {
                        text(ui, s.name, 13.0, s.color);
                        num(ui, vals[i].map_or("—".into(), |v| g.axis.map_or(format!("{v:.1}"), |a| a(v))), 13.0, p.text);
                    });
                }
            });
        }
    }
    resp
}

/// Label above value, laid out in as many columns as fit.
pub fn stats(ui: &mut Ui, p: &Palette, id: &str, rows: &[(&str, String)]) {
    let w = ui.available_width();
    let n = ((w / 165.0) as usize).clamp(1, 6);
    let cw = w / n as f32 - 10.0;
    Grid::new(id).num_columns(n).spacing([10.0, 10.0]).min_col_width(cw).max_col_width(cw).show(ui, |ui| {
        for (i, (k, v)) in rows.iter().enumerate() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                text(ui, *k, 12.5, p.dim);
                ui.add(Label::new(RichText::new(v).size(15.0).family(bold())).truncate());
            });
            if (i + 1) % n == 0 {
                ui.end_row();
            }
        }
    });
}

/// "Label  value" lines.
pub fn facts(ui: &mut Ui, p: &Palette, id: impl std::hash::Hash + std::fmt::Debug, rows: &[(String, String)]) {
    Grid::new(id).num_columns(2).spacing([18.0, 5.0]).min_col_width(120.0).show(ui, |ui| {
        for (k, v) in rows {
            text(ui, k, 13.5, p.dim);
            ui.add(Label::new(RichText::new(v).size(14.0)).wrap().selectable(true));
            ui.end_row();
        }
    });
}

pub struct Col {
    pub id: &'static str,
    pub width: f32,
    pub right: bool,
}
pub const fn col(id: &'static str, width: f32) -> Col {
    Col { id, width, right: false }
}
pub const fn rcol(id: &'static str, width: f32) -> Col {
    Col { id, width, right: true }
}

pub enum Cell {
    Text(String),
    Dim(String),
    Num(String),
    Tone(String, Color32),
    /// Number over a bar of this length (0..=1).
    Bar(String, f32, Color32),
    /// Indent, has children, open, icon, name.
    Tree(u16, bool, bool, Option<TextureHandle>, String),
    /// An app: its icon and name.
    App(Option<TextureHandle>, String),
}

pub struct Clicked {
    pub row: usize,
    pub toggle: bool,
    pub double: bool,
}

/// The sort order chosen for a table: (column, ascending).
pub fn sort_of(s: &Settings, table: &str, default: (&str, bool)) -> (String, bool) {
    s.sort.get(table).cloned().unwrap_or((default.0.into(), default.1))
}

/// A table with sortable, hideable, resizable columns and keyboard control.
#[allow(clippy::too_many_arguments)]
pub fn table(
    ui: &mut Ui,
    p: &Palette,
    s: &mut Settings,
    id: &'static str,
    cols: &[Col],
    default: (&str, bool),
    rows: usize,
    selected: Option<usize>,
    mut cell: impl FnMut(usize, &str) -> Cell,
    mut menu: impl FnMut(&mut Ui, usize),
) -> Option<Clicked> {
    use egui_extras::{Column, TableBuilder};
    let hidden = s.hidden.get(id).cloned().unwrap_or_default();
    let shown: Vec<&Col> = cols.iter().enumerate().filter(|(i, c)| *i == 0 || !hidden.iter().any(|h| h == c.id)).map(|(_, c)| c).collect();
    let (sort, asc) = sort_of(s, id, default);
    let mut clicked = None;
    let mut goto = None;
    if let Some(sel) = selected.filter(|_| ui.memory(|m| m.focused().is_none())) {
        let (dy, page) = ui.input_mut(|i| {
            let k = |i: &mut InputState, k| i.count_and_consume_key(Modifiers::NONE, k) as i64;
            (k(i, Key::ArrowDown) - k(i, Key::ArrowUp), k(i, Key::PageDown) - k(i, Key::PageUp))
        });
        let to = (sel as i64 + dy + page * 15).clamp(0, rows.max(1) as i64 - 1) as usize;
        if to != sel {
            clicked = Some(Clicked { row: to, toggle: false, double: false });
            goto = Some(to);
        }
    }
    let hl = s.row_highlights;
    ScrollArea::horizontal().id_salt((id, "h")).show(ui, |ui| {
        // The key includes the visible columns: widths belong to a certain set.
        let mut b = TableBuilder::new(ui).id_salt((id, shown.len())).striped(hl).resizable(true).sense(Sense::click()).cell_layout(Layout::left_to_right(Align::Center)).auto_shrink(false).min_scrolled_height(0.0);
        for (i, c) in shown.iter().enumerate() {
            b = b.column(if i == 0 { Column::initial(c.width).at_least(110.0).clip(true) } else { Column::initial(c.width).at_least(48.0).clip(true) });
        }
        if let Some(r) = goto {
            b = b.scroll_to_row(r, None);
        }
        b.header(28.0, |mut h| {
            for c in &shown {
                h.col(|ui| {
                    let on = sort == c.id;
                    let arrow = if !on { String::new() } else { format!(" {}", if asc { ph::CARET_UP } else { ph::CARET_DOWN }) };
                    let label = RichText::new(format!("{}{arrow}", crate::i18n::t(c.id))).size(13.0).family(bold()).color(if on { p.accent } else { p.dim });
                    let lay = if c.right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
                    ui.with_layout(lay, |ui| {
                        let r = ui.add(Button::new(label).frame(false).truncate());
                        if r.clicked() {
                            // Numbers are most useful biggest first, names from A.
                            s.sort.insert(id.into(), (c.id.into(), if on { !asc } else { !c.right }));
                        }
                        r.context_menu(|ui| {
                            text(ui, crate::i18n::t("Columns"), 12.5, p.dim);
                            for c in &cols[1..] {
                                let mut show = !hidden.iter().any(|h| h == c.id);
                                if ui.checkbox(&mut show, crate::i18n::t(c.id)).changed() {
                                    let h = s.hidden.entry(id.into()).or_default();
                                    h.retain(|x| x != c.id);
                                    if !show {
                                        h.push(c.id.into());
                                    }
                                }
                            }
                        });
                    });
                });
            }
        })
        .body(|body| {
            body.rows(26.0, rows, |mut row| {
                let i = row.index();
                row.set_selected(selected == Some(i));
                let mut toggle = false;
                for c in &shown {
                    row.col(|ui| {
                        let lay = if c.right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
                        let content = cell(i, c.id);
                        if let Cell::Bar(_, f, col) = &content
                            && *f > 0.004
                        {
                            let r = ui.max_rect().shrink2(vec2(0.0, 2.0));
                            let r = Rect::from_min_max(pos2(r.right() - r.width() * f.min(1.0), r.top()), r.max);
                            ui.painter().rect_filled(r, 3.0, col.gamma_multiply(0.28));
                        }
                        ui.with_layout(lay, |ui| {
                            let lab = |ui: &mut Ui, t: RichText| ui.add(Label::new(t).truncate().selectable(false));
                            match content {
                                Cell::Text(t) => drop(lab(ui, RichText::new(t))),
                                Cell::Dim(t) => drop(lab(ui, RichText::new(t).color(p.dim))),
                                Cell::Tone(t, c) => drop(lab(ui, RichText::new(t).color(c))),
                                Cell::Num(t) | Cell::Bar(t, ..) => {
                                    ui.add_space(6.0);
                                    lab(ui, RichText::new(t).family(FontFamily::Monospace).size(13.0));
                                }
                                Cell::Tree(depth, kids, open, icon, name) => {
                                    ui.add_space(depth as f32 * 16.0);
                                    if kids {
                                        let r = ui.add_sized([16.0, 20.0], Button::new(RichText::new(if open { ph::CARET_DOWN } else { ph::CARET_RIGHT }).size(11.0)).frame(false));
                                        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} {name}", if open { "Collapse" } else { "Expand" })));
                                        toggle |= r.clicked();
                                    } else {
                                        ui.add_space(24.0);
                                    }
                                    icon_of(ui, p, icon);
                                    lab(ui, RichText::new(name));
                                }
                                Cell::App(icon, name) => {
                                    icon_of(ui, p, icon);
                                    lab(ui, RichText::new(name));
                                }
                            }
                        });
                    });
                }
                let r = row.response();
                if r.clicked() || r.secondary_clicked() || toggle {
                    clicked = Some(Clicked { row: i, toggle, double: r.double_clicked() });
                }
                r.context_menu(|ui| menu(ui, i));
            });
        });
    });
    clicked
}

pub fn search(ui: &mut Ui, s: &mut String, hint: &str) {
    let r = ui.add(TextEdit::singleline(s).hint_text(hint).desired_width(220.0));
    named(ui, &r, hint);
    if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
        r.request_focus();
    }
    if !s.is_empty() && ui.button(ph::X).on_hover_text("Clear").clicked() {
        s.clear();
    }
}

pub fn matches(q: &str, hay: &[&str]) -> bool {
    let q = q.trim().to_lowercase();
    q.is_empty() || hay.iter().any(|h| h.to_lowercase().contains(&q))
}

/// A colored dot with text, so meaning never depends on color alone.
pub fn badge(ui: &mut Ui, label: &str, c: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, c);
        text(ui, label, 13.5, c);
    });
}

pub fn notice(ui: &mut Ui, p: &Palette, c: Color32, body: &str) {
    Frame::new().fill(mix(p.card, c, 0.1)).stroke(Stroke::new(1.0, mix(p.line, c, 0.5))).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(body).size(14.0)).wrap().selectable(true));
    });
}

/// Gives a control the name a screen reader says, when its label stands beside it.
pub fn named(ui: &Ui, r: &Response, name: &str) {
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name.to_owned()));
}

pub fn combo<R>(ui: &mut Ui, name: &str, width: f32, shown: impl Into<WidgetText>, add: impl FnOnce(&mut Ui) -> R) {
    let r = ComboBox::from_id_salt(name).width(width).selected_text(shown).show_ui(ui, add).response;
    named(ui, &r, name);
}

fn icon_of(ui: &mut Ui, p: &Palette, icon: Option<TextureHandle>) {
    match icon {
        Some(t) => drop(ui.add(Image::new(&t).fit_to_exact_size(vec2(18.0, 18.0)))),
        None => drop(ui.add_sized([18.0, 18.0], Label::new(RichText::new(ph::APP_WINDOW).size(15.0).color(p.dim.gamma_multiply(0.6))).selectable(false))),
    }
}

/// A label with a fixed width and its text on the left.
pub fn left(ui: &mut Ui, width: f32, l: Label) -> Response {
    ui.allocate_ui_with_layout(vec2(width, 18.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_width(width);
        ui.add(l.truncate())
    })
    .inner
}

/// A resizable area under a table that always leaves room for the table.
pub fn drawer(ui: &mut Ui, p: &Palette, id: &'static str, height: f32, add: impl FnOnce(&mut Ui)) {
    let most = (ui.available_height() * 0.55).max(60.0);
    Panel::bottom(id).resizable(true).default_size(height.min(most)).min_size(60.0).max_size(most).frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 0, right: 0, top: 10, bottom: 0 })).show(ui, add);
}

#[cfg(test)]
mod tests {
    #[test]
    fn nice_numbers() {
        for (v, n) in [(0.0, 1.0), (0.8, 1.0), (1.2, 2.0), (37.0, 50.0), (512.0, 1000.0)] {
            assert!((super::nice(v) - n).abs() < 0.01, "{v}");
        }
    }
}
