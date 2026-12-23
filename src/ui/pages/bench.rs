//! Benchmarks.

use super::*;
use crate::bench::{self as bn, Group, Options, Progress, Report};
use crate::fmt;
use crate::ui::theme::mix;
use egui_phosphor::regular as ph;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub struct State {
    pub history: Vec<Report>,
    /// Which result is shown, and which one it is compared with.
    shown: usize,
    compare: Option<usize>,
    job: Job<Option<Report>>,
    progress: Arc<Progress>,
    groups: Vec<Group>,
    folder: String,
    pick: Job<Option<std::path::PathBuf>>,
    export: Job<Option<Result<(), String>>>,
}

impl State {
    pub fn new(live: bool) -> Self {
        Self {
            history: if live { bn::history() } else { vec![] },
            shown: 0,
            compare: None,
            job: Job::default(),
            progress: Arc::default(),
            groups: Group::ALL.to_vec(),
            folder: if live { crate::paths::cache().display().to_string() } else { "/home/sam/.cache".into() },
            pick: Job::default(),
            export: Job::default(),
        }
    }
}

fn value(v: Option<f64>, unit: &str) -> String {
    v.map_or("—".into(), |v| if v >= 1000.0 { format!("{} {unit}", fmt::thousands(v as u64)) } else if v >= 10.0 { format!("{v:.1} {unit}") } else { format!("{v:.2} {unit}") })
}

/// Everything about the machine's state that moves results.
fn conditions(s: &crate::model::Snapshot) -> String {
    let mut v = vec![];
    if let Some(x) = &s.power.profile {
        v.push(format!("{x} profile"));
    }
    if let Some(x) = &s.power.governor {
        v.push(format!("{x} governor"));
    }
    if s.power.on_ac == Some(false) {
        v.push("on battery".into());
    }
    if let Some(t) = s.hotspot() {
        v.push(format!("{t:.0} °C at start"));
    }
    v.join(", ")
}

pub fn show(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    let ctx = a.ctx.clone();
    let now = a.latest();
    let st = &mut a.st.bench;
    let mut msg: Option<Result<String, String>> = None;
    if st.pick.poll()
        && let Some(Some(f)) = st.pick.value.take()
    {
        st.folder = f.display().to_string();
    }
    if st.export.poll()
        && let Some(Some(r)) = st.export.value.take()
    {
        msg = Some(r.map(|_| "Results saved".into()));
    }
    if st.job.poll()
        && let Some(Some(r)) = st.job.value.take()
    {
        st.history.insert(0, r);
        st.history.truncate(100);
        st.shown = 0;
        st.compare = None;
        if a.st.live
            && let Err(e) = bn::save_history(&st.history)
        {
            msg = Some(Err(e));
        }
    }
    let running = st.job.running();
    card(&p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            for g in Group::ALL {
                let mut on = st.groups.contains(&g);
                if ui.add_enabled(!running, Checkbox::new(&mut on, t(g.name()))).changed() {
                    st.groups.retain(|x| *x != g);
                    if on {
                        st.groups.push(g);
                    }
                }
            }
            ui.add_space(10.0);
            if running {
                if ui.button(format!("{}  {}", ph::STOP, t("Cancel"))).clicked() {
                    st.progress.cancel.store(true, Relaxed);
                }
            } else {
                let b = Button::new(RichText::new(format!("{}  {}", ph::PLAY, t("Run benchmarks"))).color(p.bg)).fill(p.accent);
                if ui.add_enabled(!st.groups.is_empty(), b).clicked() {
                    st.progress = Arc::default();
                    let o = Options { groups: st.groups.clone(), folder: st.folder.trim().into(), ..Default::default() };
                    let (pr, cond) = (st.progress.clone(), conditions(&now));
                    let cpu = a.facts.value.as_ref().and_then(|f| f.as_ref().ok()).map(|f| f.cpu.model.clone());
                    st.job.start(&ctx, move || {
                        let mut r = bn::run(&o, &pr)?;
                        r.cpu = cpu.unwrap_or_else(|| crate::linux::sysinfo::gather().map(|f| f.cpu.model).unwrap_or_default());
                        r.disk = o.folder.display().to_string();
                        r.conditions = cond;
                        Some(r)
                    });
                }
            }
        });
        if st.groups.contains(&Group::Disk) {
            ui.horizontal_wrapped(|ui| {
                text(ui, t("Disk to test"), 13.5, p.dim);
                let r = ui.add_enabled(!running, TextEdit::singleline(&mut st.folder).desired_width(300.0));
                named(ui, &r, t("Disk to test"));
                if ui.add_enabled(!running, Button::new(ph::FOLDER_OPEN)).on_hover_text("Choose a folder on the disk to test").clicked() {
                    st.pick.start(&ctx, || rfd::FileDialog::new().pick_folder());
                }
                text(ui, "Writes a 1 GB file there and deletes it afterwards.", 13.5, p.dim);
            });
        }
        if running {
            let (d, n) = (st.progress.done.load(Relaxed), st.progress.total.load(Relaxed).max(1));
            let f = d as f32 / n as f32 * 100.0;
            let shown = format!("{d} of {n}");
            let w = ui.available_width();
            meter(ui, &p, "Progress", Some(f), &shown, p.accent, vec2(w, 14.0), false);
            ui.horizontal(|ui| {
                text(ui, crate::engine::lock(&st.progress.now).clone(), 14.5, p.text);
                num(ui, shown, 13.5, p.dim);
            });
            ctx.request_repaint_after_secs(0.1);
        } else {
            text(ui, "Takes about a minute. For fair results, close other apps and plug in the charger.", 13.5, p.dim);
            if now.power.profile.as_deref().is_some_and(|x| x.contains("saver") || x == "low-power" || x == "quiet") {
                text(ui, "Power saving is on, so results will be lower than this computer can reach.", 13.5, p.warn);
            }
            if cfg!(debug_assertions) && a.st.live {
                text(ui, "This is a development build: results are far too low.", 13.5, p.bad);
            }
        }
    });
    if running {
        let partial = Report { results: crate::engine::lock(&st.progress.results).clone(), ..Default::default() };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| results(ui, &p, &partial, None));
        return;
    }
    if st.history.is_empty() {
        text(ui, "No results yet. Every test scores 1,000 points on a 2022 laptop processor with eight cores; higher is faster.", 14.0, p.dim);
    } else {
        st.shown = st.shown.min(st.history.len() - 1);
        st.compare = st.compare.filter(|c| *c < st.history.len() && *c != st.shown);
        let name = |r: &Report| format!("{}   {}", fmt::datetime(r.when), r.total().map_or("partial".into(), |s| fmt::thousands(s as u64)));
        let mut delete = false;
        ui.horizontal_wrapped(|ui| {
            combo(ui, t("Result"), 240.0, name(&st.history[st.shown]), |ui| {
                for (i, r) in st.history.iter().enumerate() {
                    ui.selectable_value(&mut st.shown, i, name(r));
                }
            });
            text(ui, t("Compare with"), 13.5, p.dim);
            combo(ui, t("Compare with"), 240.0, st.compare.map_or("—".into(), |c| name(&st.history[c])), |ui| {
                ui.selectable_value(&mut st.compare, None, "—");
                for (i, r) in st.history.iter().enumerate().filter(|(i, _)| *i != st.shown) {
                    ui.selectable_value(&mut st.compare, Some(i), name(r));
                }
            });
            ui.menu_button(format!("{}  {}", ph::EXPORT, t("Export")), |ui| {
                let r = st.history[st.shown].clone();
                for (label, ext) in [("CSV…", "csv"), ("JSON…", "json")] {
                    if ui.button(label).clicked() {
                        let r = r.clone();
                        st.export.start(&ctx, move || {
                            let f = rfd::FileDialog::new().set_file_name(format!("tlig-benchmark.{ext}")).save_file()?;
                            let body = if ext == "csv" { r.csv() } else { serde_json::to_string_pretty(&r).unwrap_or_default() };
                            Some(std::fs::write(f, body).map_err(|e| format!("Couldn't save the results: {e}")))
                        });
                    }
                }
                if ui.button(t("Copy as text")).clicked() {
                    ui.ctx().copy_text(as_text(&r));
                    msg = Some(Ok("Copied".into()));
                }
            });
            delete = ui.button(ph::TRASH).on_hover_text("Delete this result").clicked();
        });
        let r = st.history[st.shown].clone();
        let other = st.compare.map(|c| st.history[c].clone());
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            results(ui, &p, &r, other.as_ref());
            text(ui, [r.cpu.as_str(), &r.gpu, &r.conditions, &format!("version {}", r.version)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   ·   "), 13.0, p.dim);
        });
        if delete {
            let i = st.shown;
            a.ask("Delete this result?", "You can't undo this.", "Delete", move |a| {
                a.st.bench.history.remove(i);
                a.st.bench.compare = None;
                if let Err(e) = bn::save_history(&a.st.bench.history) {
                    a.fail(e);
                }
            });
        }
    }
    match msg {
        Some(Ok(m)) => a.say(m),
        Some(Err(e)) => a.fail(e),
        None => {}
    }
}

fn as_text(r: &Report) -> String {
    let mut s = format!("TLIG Benchmark {}\n{}\n{}\n{}\n\n", r.version, r.cpu, r.gpu, r.conditions);
    if let Some(t) = r.total() {
        s += &format!("Total score: {}\n", fmt::thousands(t as u64));
    }
    for g in Group::ALL {
        if let Some(x) = r.group_score(g) {
            s += &format!("\n{}: {}\n", g.name(), fmt::thousands(x as u64));
            for m in r.results.iter().filter(|m| bn::test(&m.id).is_some_and(|t| t.group == g)) {
                let t = bn::test(&m.id).unwrap();
                s += &format!("  {}: {}\n", t.name, value(m.value, t.unit));
            }
        }
    }
    s
}

fn results(ui: &mut Ui, p: &crate::ui::theme::Palette, r: &Report, other: Option<&Report>) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let w = ui.available_width() - 4.0;
    let delta = |ui: &mut Ui, now: Option<f64>, was: Option<f64>| {
        if let (Some(a), Some(b)) = (now, was) {
            let d = (a / b - 1.0) * 100.0;
            // Under 2% is the difference between two runs of the same machine.
            let c = if d.abs() < 2.0 { p.dim } else if d > 0.0 { p.good } else { p.bad };
            num(ui, format!("{d:+.1}%"), 13.0, c);
        }
    };
    if let Some(s) = r.total() {
        tinted(p, p.accent).show(ui, |ui| {
            ui.set_width(w - 26.0);
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                title(ui, t("Total score"), 20.0);
                title(ui, fmt::thousands(s as u64), 38.0);
                delta(ui, Some(s), other.and_then(Report::total));
            });
        });
    }
    let two = w > 780.0;
    let cw = if two { (w - 10.0) / 2.0 } else { w };
    let groups: Vec<Group> = Group::ALL.into_iter().filter(|g| r.results.iter().any(|m| bn::test(&m.id).is_some_and(|t| t.group == *g))).collect();
    for row in groups.chunks(if two { 2 } else { 1 }) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for g in row {
                let c = match g {
                    Group::CpuSingle | Group::CpuMulti => p.cpu,
                    Group::Memory => p.mem,
                    Group::Disk => p.disk,
                    Group::Gpu => p.gpu,
                };
                card(p).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(cw - 26.0);
                        ui.horizontal(|ui| {
                            title(ui, t(g.name()), 17.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                title(ui, r.group_score(*g).map_or("—".into(), |s| fmt::thousands(s as u64)), 20.0);
                                delta(ui, r.group_score(*g), other.and_then(|o| o.group_score(*g)));
                            });
                        });
                        for m in r.results.iter().filter(|m| bn::test(&m.id).is_some_and(|t| t.group == *g)) {
                            let test = bn::test(&m.id).unwrap();
                            ui.horizontal(|ui| {
                                text(ui, test.name, 14.0, p.text);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    num(ui, value(m.value, test.unit), 13.5, c).on_hover_text(format!("Rounds varied by ±{:.1}%", m.spread));
                                    if m.spread > 10.0 {
                                        text(ui, format!("±{:.0}%", m.spread), 12.5, p.warn).on_hover_text("The rounds differed a lot. Something else was probably using the computer.");
                                    }
                                    let was = other.and_then(|o| o.results.iter().find(|x| x.id == m.id)).and_then(|m| m.score());
                                    delta(ui, m.score(), was);
                                });
                            });
                            if m.value.is_none() || !m.note.is_empty() {
                                text(ui, &m.note, 13.0, p.warn);
                            }
                            // The line marks 1,000 points; the bar ends at 3,000.
                            let (b, resp) = ui.allocate_exact_size(vec2(cw - 26.0, 7.0), Sense::hover());
                            let s = m.score().unwrap_or(0.0) as f32;
                            resp.on_hover_text(format!("{s:.0} points"));
                            let g = ui.painter();
                            g.rect_filled(b, 3.0, mix(p.bg, c, 0.15));
                            g.rect_filled(b.with_max_x(b.left() + b.width() * (s / 3000.0).min(1.0)), 3.0, c);
                            g.vline(b.left() + b.width() / 3.0, b.expand(2.0).y_range(), Stroke::new(1.5, p.text));
                        }
                    });
                });
            }
        });
    }
}
