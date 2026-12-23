//! Disk space: what is using it, and how that changed.

use super::*;
use crate::diskspace::{self as ds, Past, Progress, Scan};
use crate::fmt;
use crate::ui::theme::mix;
use egui_phosphor::regular as ph;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub struct State {
    folder: String,
    job: Job<Result<Option<Scan>, String>>,
    progress: Arc<Progress>,
    pub scan: Option<Arc<Scan>>,
    path: Vec<String>,
    past: Vec<Past>,
    view: &'static str,
    pick: Job<Option<PathBuf>>,
    error: Option<String>,
}

impl State {
    pub fn new(live: bool) -> Self {
        Self {
            folder: if live { crate::paths::home().display().to_string() } else { "/home/sam".into() },
            job: Job::default(),
            progress: Arc::default(),
            scan: None,
            path: vec![],
            past: if live { ds::history() } else { vec![] },
            view: "Folders",
            pick: Job::default(),
            error: None,
        }
    }
    fn go(&mut self, ctx: &Context) {
        self.progress = Arc::default();
        self.error = None;
        let (p, f) = (self.progress.clone(), PathBuf::from(self.folder.trim()));
        self.job.start(ctx, move || ds::scan(&f, &p));
    }
}

pub fn show(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    let ctx = a.ctx.clone();
    let live = a.st.live;
    let st = &mut a.st.disk;
    if st.pick.poll()
        && let Some(Some(f)) = st.pick.value.take()
    {
        st.folder = f.display().to_string();
        st.go(&ctx);
    }
    if st.job.poll() {
        match st.job.value.take() {
            Some(Ok(Some(s))) => {
                if live {
                    st.past = ds::remember(&s);
                }
                st.path.clear();
                st.view = "Folders";
                st.scan = Some(Arc::new(s));
            }
            Some(Err(e)) => st.error = Some(e),
            _ => {}
        }
    }
    let mut note = None;
    ui.horizontal_wrapped(|ui| {
        let r = ui.add(TextEdit::singleline(&mut st.folder).desired_width(300.0).hint_text("Folder"));
        named(ui, &r, "Folder");
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui.button(ph::FOLDER_OPEN).on_hover_text("Choose a folder").clicked() {
            st.pick.start(&ctx, || rfd::FileDialog::new().pick_folder());
        }
        if st.job.running() {
            if ui.button(t("Cancel")).clicked() {
                st.progress.cancel.store(true, Relaxed);
            }
        } else {
            if ui.button(t("Scan")).clicked() || enter {
                st.go(&ctx);
            }
            if ui.button(t("Whole computer")).clicked() {
                st.folder = "/".into();
                st.go(&ctx);
            }
        }
        ui.add_space(8.0);
        for v in ["Folders", "Largest files", "Past scans"] {
            if ui.selectable_label(st.view == v, t(v)).clicked() {
                st.view = v;
            }
        }
    });
    if let Some((free, all)) = ds::free_space(std::path::Path::new(st.folder.trim())) {
        let used = (all - free.min(all)) as f32 / all.max(1) as f32 * 100.0;
        ui.horizontal(|ui| {
            meter(ui, &p, "Disk used", Some(used), &fmt::pct(used), p.disk, vec2(300.0, 12.0), true);
            text(ui, format!("{} free of {}", fmt::bytes(free), fmt::bytes(all)), 13.5, p.dim);
        });
    }
    if let Some(e) = &st.error {
        notice(ui, &p, p.bad, e);
    }
    if st.job.running() {
        let at = crate::engine::lock(&st.progress.current).clone();
        card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spinner();
                num(ui, format!("{} files, {}", fmt::thousands(st.progress.files.load(Relaxed)), fmt::bytes(st.progress.bytes.load(Relaxed))), 14.0, p.text);
            });
            ui.add(Label::new(RichText::new(at).size(13.0).color(p.dim)).truncate());
        });
        ctx.request_repaint_after_secs(0.1);
    }
    if st.view == "Past scans" {
        if st.past.is_empty() {
            text(ui, "Finished scans are listed here, so you can see what grew.", 14.0, p.dim);
        }
        let mut forget = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (i, x) in st.past.iter().enumerate() {
                card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        title(ui, x.root.display().to_string(), 16.0);
                        num(ui, fmt::bytes(x.size), 14.0, p.disk);
                        // Compare with the scan before it of the same folder.
                        if let Some(o) = st.past[i + 1..].iter().find(|o| o.root == x.root) {
                            let d = x.size as i64 - o.size as i64;
                            text(ui, format!("{}{}", if d >= 0 { "+" } else { "−" }, fmt::bytes(d.unsigned_abs())), 14.0, if d > 0 { p.warn } else { p.good });
                            let grew = x.top.iter().filter_map(|(n, s)| Some((n, *s as i64 - o.top.iter().find(|q| q.0 == *n)?.1 as i64))).max_by_key(|g| g.1);
                            if let Some((n, g)) = grew.filter(|g| g.1 > 1 << 20) {
                                text(ui, format!("Most growth: {n} (+{})", fmt::bytes(g as u64)), 13.5, p.dim);
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(ph::TRASH).on_hover_text("Remove from this list").clicked() {
                                forget = Some(i);
                            }
                            text(ui, format!("{}   {} files", fmt::datetime(x.when), fmt::thousands(x.files)), 13.5, p.dim);
                        });
                    });
                });
            }
        });
        if let Some(i) = forget {
            st.past.remove(i);
            ds::save_history(&st.past);
        }
        return;
    }
    let Some(s) = st.scan.clone() else {
        if !st.job.running() {
            text(ui, "Scan a folder to see what takes up space. Nothing is changed or deleted.", 14.0, p.dim);
        }
        return;
    };
    if st.view == "Largest files" {
        let mut open = None;
        let v = &s.largest;
        let top = v.first().map_or(1.0, |f| f.1 as f32);
        table(ui, &p, &mut a.settings, "files", &[col("File", 620.0), rcol("Size", 130.0)], ("Size", false), v.len(), None, |i, c| if c == "File" { Cell::Text(v[i].0.display().to_string()) } else { Cell::Bar(fmt::bytes(v[i].1), v[i].1 as f32 / top, p.disk) }, |ui, i| {
            if ui.button(t("Open file location")).clicked() {
                open = Some(v[i].0.clone());
            }
            if ui.button(t("Copy path")).clicked() {
                ui.ctx().copy_text(v[i].0.display().to_string());
                note = Some("Copied");
            }
        });
        if let Some(f) = open {
            reveal(a, &f);
        }
        if let Some(n) = note {
            a.say(n);
        }
        return;
    }
    let mut to: Option<Vec<String>> = None;
    ui.horizontal_wrapped(|ui| {
        if ui.add(Button::new(s.root.display().to_string()).frame(false)).clicked() {
            to = Some(vec![]);
        }
        for (i, x) in st.path.iter().enumerate() {
            text(ui, "›", 14.0, p.dim);
            if ui.add(Button::new(x).frame(false)).clicked() {
                to = Some(st.path[..=i].to_vec());
            }
        }
        let denied = if s.denied > 0 { format!("   {} folders couldn't be read", fmt::thousands(s.denied)) } else { String::new() };
        text(ui, format!("{} files in {:.1} s{denied}", fmt::thousands(s.tree.files), s.seconds), 13.0, p.dim);
    });
    let node = s.tree.find(&st.path).unwrap_or(&s.tree);
    let full = ui.available_rect_before_wrap();
    let list_w = (full.width() * 0.34).clamp(240.0, 380.0);
    let map = Rect::from_min_max(full.min, pos2(full.right() - list_w - 12.0, full.bottom()));
    let hues = [p.disk, p.gpu, p.mem, p.temp, p.cpu, p.power, p.net, p.kernel];
    let color = |i: usize, dir: bool| if dir { hues[i % hues.len()] } else { p.dim };
    let kids: Vec<&ds::Node> = node.children.iter().filter(|c| c.size > 0).collect();
    let rects = ds::treemap(&kids.iter().map(|c| c.size).collect::<Vec<_>>(), (map.left(), map.top(), map.width(), map.height()));
    let rect = |r: &(f32, f32, f32, f32)| Rect::from_min_size(pos2(r.0, r.1), vec2(r.2, r.3)).shrink(1.0);
    for (i, (c, r)) in kids.iter().zip(&rects).enumerate() {
        let r = rect(r);
        if r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let resp = ui.interact(r, Id::unique(("map", i)), if c.dir { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| WidgetInfo::labeled(if c.dir { Role::Button } else { Role::Label }, true, format!("{} {}", c.name, fmt::bytes(c.size))));
        let g = ui.painter().with_clip_rect(r);
        let col = color(i, c.dir);
        g.rect_filled(r, 3.0, mix(p.bg, col, if resp.hovered() || resp.has_focus() { 0.42 } else { 0.28 }));
        // One level deeper, so you can see what is inside before opening it.
        if c.dir && r.width() > 70.0 && r.height() > 60.0 {
            let inner = Rect::from_min_max(r.min + vec2(3.0, 38.0), r.max - vec2(3.0, 3.0));
            let k: Vec<u64> = c.children.iter().map(|c| c.size).filter(|s| *s > 0).collect();
            for q in ds::treemap(&k, (inner.left(), inner.top(), inner.width(), inner.height())) {
                g.rect_filled(rect(&q).expand(0.25), 1.0, mix(p.bg, col, 0.4));
            }
        }
        g.rect_stroke(r, 3.0, Stroke::new(1.0, mix(p.bg, col, 0.7)), StrokeKind::Inside);
        if r.width() > 46.0 && r.height() > 18.0 {
            g.text(r.min + vec2(6.0, 3.0), Align2::LEFT_TOP, &c.name, FontId::proportional(13.5), p.text);
            if r.height() > 36.0 {
                g.text(r.min + vec2(6.0, 20.0), Align2::LEFT_TOP, fmt::bytes(c.size), FontId::monospace(11.5), mix(p.dim, p.text, 0.5));
            }
        }
        if resp.clicked() {
            to = Some(st.path.iter().cloned().chain([c.name.clone()]).collect());
        }
        resp.on_hover_text(format!("{}\n{}\n{} files", c.name, fmt::bytes(c.size), fmt::thousands(c.files)));
    }
    let mut side = ui.new_child(UiBuilder::new().max_rect(full.with_min_x(full.right() - list_w)));
    ScrollArea::vertical().auto_shrink(false).show(&mut side, |ui| {
        strong(ui, format!("{}   {}", fmt::bytes(node.size), if st.path.is_empty() { "" } else { st.path.last().unwrap() }), 15.0, p.text);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, c) in kids.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 24.0), if c.dir { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| WidgetInfo::labeled(if c.dir { Role::Button } else { Role::Label }, true, format!("{} {}", c.name, fmt::bytes(c.size))));
            let g = ui.painter().with_clip_rect(r);
            let col = color(i, c.dir);
            g.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * c.size as f32 / node.size.max(1) as f32, r.height())), 3.0, col.gamma_multiply(0.25));
            if resp.hovered() || resp.has_focus() {
                g.rect_stroke(r, 3.0, Stroke::new(1.0, col), StrokeKind::Inside);
            }
            g.text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, if c.dir { ph::FOLDER } else { ph::FILE }, FontId::proportional(14.0), col);
            g.with_clip_rect(r.with_max_x(r.right() - 84.0)).text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, &c.name, FontId::proportional(14.0), p.text);
            g.text(r.right_center() - vec2(5.0, 0.0), Align2::RIGHT_CENTER, fmt::bytes(c.size), FontId::monospace(12.5), p.text);
            if resp.clicked() {
                to = Some(st.path.iter().cloned().chain([c.name.clone()]).collect());
            }
        }
    });
    if ui.input(|i| i.key_pressed(Key::Backspace)) && ui.memory(|m| m.focused().is_none()) && !st.path.is_empty() {
        to = Some(st.path[..st.path.len() - 1].to_vec());
    }
    if let Some(x) = to {
        st.path = x;
    }
}
