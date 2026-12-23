//! Processes and App history.

use super::*;
use crate::fmt;
use crate::linux::procs::{self as px, Action};
use crate::model::*;
use crate::ui::theme::Palette;
use egui_phosphor::regular as ph;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    pub filter: String,
    pub selected: Option<ProcId>,
    open: HashSet<String>,
    files: Job<(ProcId, Result<Vec<px::OpenFile>, String>)>,
    show_files: bool,
    affinity: Option<(ProcId, String, Vec<usize>)>,
    history_filter: String,
}

impl State {
    pub fn select(&mut self, id: ProcId) {
        self.selected = Some(id);
        self.show_files = false;
    }
}

const COLS: [Col; 12] = [
    col("Name", 260.0),
    rcol("PID", 70.0),
    col("Status", 100.0),
    col("User", 80.0),
    rcol("CPU", 80.0),
    rcol("Memory", 90.0),
    rcol("Disk", 90.0),
    rcol("Network", 90.0),
    rcol("GPU", 70.0),
    rcol("Energy", 70.0),
    rcol("Threads", 70.0),
    rcol("Priority", 70.0),
];

/// One line of the table: a heading, an app with its totals, or a process.
struct Row {
    depth: u16,
    kids: bool,
    open: bool,
    key: String,
    name: String,
    icon: Option<TextureHandle>,
    p: Option<Proc>,
    /// Processes this row stands for.
    count: usize,
}

fn sum(items: &[&Proc], f: impl Fn(&Proc) -> Reading<f32>) -> Reading<f32> {
    let mut total = None;
    let mut why = Reading::Unsupported;
    for i in items {
        match f(i) {
            Reading::Ok(v) => total = Some(total.unwrap_or(0.0) + v),
            r => why = r,
        }
    }
    total.map_or(why, Reading::Ok)
}

fn total(root: &Proc, all: &[&Proc]) -> Proc {
    Proc {
        cpu: all.iter().map(|p| p.cpu).sum(),
        mem: all.iter().map(|p| p.mem).sum(),
        threads: all.iter().map(|p| p.threads).sum(),
        read_bps: sum(all, |p| p.read_bps.clone()),
        write_bps: sum(all, |p| p.write_bps.clone()),
        net_bps: sum(all, |p| p.net_bps.clone()),
        gpu: sum(all, |p| p.gpu.clone()),
        ..root.clone()
    }
}

fn compare(a: &Proc, b: &Proc, by: &str) -> std::cmp::Ordering {
    let r = |v: Option<f32>| v.unwrap_or(-1.0);
    match by {
        "PID" => a.pid.cmp(&b.pid),
        "Status" => a.state_name().cmp(b.state_name()),
        "User" => a.facts.user.cmp(&b.facts.user),
        "CPU" => a.cpu.total_cmp(&b.cpu),
        "Memory" => a.mem.cmp(&b.mem),
        "Disk" => r(a.disk_bps()).total_cmp(&r(b.disk_bps())),
        "Network" => r(a.net_bps.get()).total_cmp(&r(b.net_bps.get())),
        "GPU" => r(a.gpu.get()).total_cmp(&r(b.gpu.get())),
        "Energy" => a.energy_score().total_cmp(&b.energy_score()),
        "Threads" => a.threads.cmp(&b.threads),
        "Priority" => a.nice.cmp(&b.nice),
        _ => a.facts.name.to_lowercase().cmp(&b.facts.name.to_lowercase()),
    }
}

struct Build<'a> {
    a: &'a App,
    by: String,
    asc: bool,
    rows: Vec<Row>,
}

impl Build<'_> {
    fn sort(&self, v: &mut [&Proc]) {
        // PID last, so rows with equal values keep still.
        v.sort_by(|x, y| {
            let o = compare(x, y, &self.by);
            (if self.asc { o } else { o.reverse() }).then(x.pid.cmp(&y.pid))
        });
    }
    fn hit(&self, p: &Proc) -> bool {
        matches(&self.a.st.procs.filter, &[&p.facts.name, &p.facts.user, &p.pid.to_string(), &p.facts.cmdline])
    }
    fn icon(&self, p: &Proc) -> Option<(String, Option<TextureHandle>)> {
        let exe = p.facts.exe.rsplit('/').next().unwrap_or("");
        self.a.icons.find(&[&p.facts.name, exe]).map(|(n, i)| (n.to_owned(), i))
    }
    fn heading(&mut self, name: &str, n: usize) {
        self.rows.push(Row { depth: 0, kids: false, open: false, key: String::new(), name: format!("{} ({n})", t(name)), icon: None, p: None, count: 0 });
    }
    fn flat(&mut self, mut v: Vec<&Proc>, depth: u16) {
        self.sort(&mut v);
        for p in v {
            let icon = self.icon(p).and_then(|i| i.1);
            self.rows.push(Row { depth, kids: false, open: false, key: String::new(), name: p.facts.name.clone(), icon, p: Some(p.clone()), count: 1 });
        }
    }

    /// Apps with all their helper processes added up, then everything else.
    fn apps(&mut self, all: &[&Proc]) {
        let mut groups: HashMap<&str, Vec<&Proc>> = HashMap::new();
        let (mut back, mut system) = (vec![], vec![]);
        let me = unsafe { libc::geteuid() };
        for p in all {
            match &p.facts.app {
                Some(g) => groups.entry(g).or_default().push(p),
                None if p.facts.uid == me && !p.facts.kernel => back.push(*p),
                None => system.push(*p),
            }
        }
        let mut roots: Vec<(Proc, Vec<&Proc>, &str)> = groups
            .into_iter()
            .map(|(g, v)| {
                let root = v.iter().filter(|p| !v.iter().any(|q| q.pid == p.ppid)).min_by_key(|p| p.pid).unwrap_or(&v[0]);
                (total(root, &v), v, g)
            })
            .collect();
        roots.retain(|(r, v, _)| self.hit(r) || v.iter().any(|p| self.hit(p)) || self.icon(r).is_some_and(|i| matches(&self.a.st.procs.filter, &[&i.0])));
        let ordered: Vec<&Proc> = {
            let mut v: Vec<&Proc> = roots.iter().map(|r| &r.0).collect();
            self.sort(&mut v);
            v
        };
        let order: Vec<i32> = ordered.iter().map(|p| p.pid).collect();
        roots.sort_by_key(|r| order.iter().position(|p| *p == r.0.pid));
        self.heading("Apps", roots.len());
        for (r, v, g) in roots {
            let known = self.icon(&r).or_else(|| v.iter().find_map(|p| self.icon(p)));
            let (name, icon) = known.unwrap_or((r.facts.name.clone(), None));
            let open = self.a.st.procs.open.contains(g);
            let n = v.len();
            self.rows.push(Row { depth: 0, kids: n > 1, open, key: g.into(), name: if n > 1 { format!("{name} ({n})") } else { name }, icon, p: Some(r), count: n });
            if open && n > 1 {
                self.flat(v, 1);
            }
        }
        for (name, mut v) in [("Background processes", back), ("System", system)] {
            v.retain(|p| self.hit(p));
            self.heading(name, v.len());
            self.flat(v, 0);
        }
    }

    fn tree(&mut self, all: &[&Proc]) {
        let by_pid: HashMap<i32, &Proc> = all.iter().map(|p| (p.pid, *p)).collect();
        let mut kids: HashMap<i32, Vec<&Proc>> = HashMap::new();
        let mut roots = vec![];
        for p in all {
            if by_pid.contains_key(&p.ppid) && p.ppid != p.pid { kids.entry(p.ppid).or_default().push(p) } else { roots.push(*p) }
        }
        // A match keeps its parents, so you can see where it belongs.
        let mut keep = HashSet::new();
        for p in all.iter().filter(|p| self.hit(p)) {
            let mut at = Some(*p);
            while let Some(q) = at {
                if !keep.insert(q.pid) {
                    break;
                }
                at = by_pid.get(&q.ppid).copied();
            }
        }
        let filtering = !self.a.st.procs.filter.trim().is_empty();
        self.branch(roots, &kids, &keep, filtering, 0);
    }
    fn branch(&mut self, mut v: Vec<&Proc>, kids: &HashMap<i32, Vec<&Proc>>, keep: &HashSet<i32>, filtering: bool, depth: u16) {
        self.sort(&mut v);
        for p in v.into_iter().filter(|p| keep.contains(&p.pid)) {
            let k = kids.get(&p.pid);
            let key = format!("{}:{}", p.pid, p.start);
            // Here the set holds what was closed: a tree starts fully open.
            let open = filtering || !self.a.st.procs.open.contains(&key);
            let icon = self.icon(p).and_then(|i| i.1);
            self.rows.push(Row { depth, kids: k.is_some(), open, key, name: p.facts.name.clone(), icon, p: Some(p.clone()), count: 1 });
            if let Some(k) = k.filter(|_| open && depth < 60) {
                self.branch(k.clone(), kids, keep, filtering, depth + 1);
            }
        }
    }
}

fn cell(r: &Row, col: &str, p: &Palette, bits: bool, cores: usize) -> Cell {
    let Some(q) = &r.p else {
        return if col == "Name" { Cell::Tone(r.name.clone(), p.accent) } else { Cell::Dim(String::new()) };
    };
    let rd = |v: &Reading<f32>, f: &dyn Fn(f32) -> String, full: f32, c: Color32| match v {
        Reading::Ok(v) => Cell::Bar(f(*v), v / full, c),
        Reading::Denied(_) => Cell::Dim(ph::LOCK_SIMPLE.into()),
        _ => Cell::Dim("—".into()),
    };
    match col {
        "Name" => Cell::Tree(r.depth, r.kids, r.open, r.icon.clone(), r.name.clone()),
        "PID" => Cell::Num(q.pid.to_string()),
        "Status" => if q.state == 'Z' || q.state == 'T' { Cell::Tone(q.state_name().into(), p.warn) } else { Cell::Dim(q.state_name().into()) },
        "User" => Cell::Text(q.facts.user.clone()),
        "CPU" => Cell::Bar(fmt::pct(q.cpu), q.cpu * cores as f32 / 400.0, p.cpu),
        "Memory" => Cell::Bar(fmt::bytes(q.mem), q.mem as f32 / 4e9, p.mem),
        "Disk" => match q.disk_bps() {
            Some(v) => Cell::Bar(fmt::rate(v, false), v / 100e6, p.disk),
            None => rd(&q.read_bps, &|v| fmt::rate(v, false), 1e8, p.disk),
        },
        "Network" => rd(&q.net_bps, &|v| fmt::rate(v, bits), 2e7, p.net),
        "GPU" => rd(&q.gpu, &fmt::pct, 100.0, p.gpu),
        "Energy" => Cell::Num(format!("{:.1}", q.energy_score())),
        "Threads" => Cell::Num(q.threads.to_string()),
        _ => Cell::Num(q.nice.to_string()),
    }
}

pub fn show(a: &mut App, ui: &mut Ui) {
    let s = a.latest();
    let p = a.palette;
    ui.horizontal_wrapped(|ui| {
        for v in ["Apps", "Tree", "List"] {
            if ui.selectable_label(a.settings.process_view == v, t(v)).clicked() {
                a.settings.process_view = v.into();
                a.st.procs.open.clear();
            }
        }
        ui.add_space(8.0);
        search(ui, &mut a.st.procs.filter, t("Name, user, PID or command"));
        ui.checkbox(&mut a.settings.kernel_threads, t("Kernel threads"));
        text(ui, format!("{} {}", s.cpu.processes, t("processes")), 13.5, p.dim);
    });
    let (by, asc) = sort_of(&a.settings, "processes", ("CPU", false));
    let all: Vec<&Proc> = s.procs.iter().filter(|p| a.settings.kernel_threads || !p.facts.kernel).collect();
    let mut b = Build { a, by, asc, rows: vec![] };
    match b.a.settings.process_view.as_str() {
        "Tree" => b.tree(&all),
        "List" => {
            let v: Vec<&Proc> = all.iter().copied().filter(|p| b.hit(p)).collect();
            b.flat(v, 0);
        }
        _ => b.apps(&all),
    }
    let rows = b.rows;
    let sel = a.st.procs.selected;
    let at = sel.and_then(|id| rows.iter().position(|r| r.p.as_ref().is_some_and(|p| p.id() == id)));
    let current = sel.and_then(|id| s.procs.iter().find(|p| p.id() == id)).cloned();
    if let Some(q) = &current {
        details(a, ui, q, &s, at.is_none());
    }
    let bits = a.settings.bits;
    let cores = s.cpu.cores.len().max(1);
    let mut act: Option<(Proc, usize, String, &'static str)> = None;
    let click = table(ui, &p, &mut a.settings, "processes", &COLS, ("CPU", false), rows.len(), at, |i, c| cell(&rows[i], c, &p, bits, cores), |ui, i| {
        if let Some(q) = &rows[i].p {
            for x in ["End", "Force stop", "Suspend", "Resume", "Processors…", "Open files", "Open file location", "Copy command"] {
                if ui.button(t(x)).clicked() {
                    act = Some((q.clone(), rows[i].count, rows[i].key.clone(), x));
                }
            }
            ui.menu_button(t("Priority"), |ui| {
                for (n, x) in PRIORITIES {
                    if ui.radio(q.nice == x, t(n)).clicked() {
                        act = Some((q.clone(), 1, String::new(), n));
                    }
                }
            });
        }
    });
    if let Some(c) = click {
        let r = &rows[c.row];
        if (c.toggle || (c.double && r.kids))
            && !a.st.procs.open.remove(&r.key)
        {
            a.st.procs.open.insert(r.key.clone());
        }
        if let Some(q) = &r.p {
            a.st.procs.select(q.id());
        }
    }
    if ui.input(|i| i.key_pressed(Key::Delete)) && ui.memory(|m| m.focused().is_none())
        && let Some(q) = current
    {
        let row = at.map(|i| &rows[i]);
        act = Some((q, row.map_or(1, |r| r.count), row.map(|r| r.key.clone()).unwrap_or_default(), "End"));
    }
    if let Some((q, n, key, what)) = act {
        // An app row stands for every process in it.
        let ids: Vec<ProcId> = if n > 1 { s.procs.iter().filter(|p| p.facts.app.as_deref() == Some(&key)).map(Proc::id).collect() } else { vec![q.id()] };
        perform(a, &q, ids, what);
    }
    affinity_window(a, ui);
}

const PRIORITIES: [(&str, i32); 5] = [("Very low", 19), ("Low", 10), ("Normal", 0), ("High", -5), ("Very high", -15)];

fn perform(a: &mut App, q: &Proc, ids: Vec<ProcId>, what: &str) {
    let name = q.facts.name.clone();
    let signal = |a: &mut App, ids: Vec<ProcId>, x: Action, done: String| {
        let errs: Vec<String> = ids.iter().filter_map(|i| px::act(*i, x).err()).collect();
        match errs.first() {
            // Helpers often exit by themselves as soon as the main process goes.
            Some(e) if errs.len() == ids.len() => a.fail(e.clone()),
            _ => a.say(done),
        }
    };
    let n = ids.len();
    let who = if n > 1 { format!("{name} and its {n} processes") } else { format!("{name} (PID {})", q.pid) };
    match what {
        "End" => a.ask(format!("End {name}?"), format!("{who} will be asked to close. Anything unsaved in it may be lost."), "End", move |a| signal(a, ids, Action::End, format!("Asked {name} to close"))),
        "Force stop" => a.ask(format!("Force {name} to stop?"), format!("{who} will stop at once, without saving anything. If the system needs it, your session may end."), "Force stop", move |a| signal(a, ids, Action::Kill, format!("Stopped {name}"))),
        "Suspend" => a.ask(format!("Suspend {name}?"), format!("{who} will freeze until you choose Resume. Suspending part of the desktop can lock up the screen."), "Suspend", move |a| signal(a, ids, Action::Suspend, format!("Suspended {name}"))),
        "Resume" => signal(a, ids, Action::Resume, format!("Resumed {name}")),
        "Processors…" => a.st.procs.affinity = Some((q.id(), name, px::affinity(q.pid))),
        "Open files" => {
            a.st.procs.select(q.id());
            a.st.procs.show_files = true;
        }
        "Open file location" => {
            if q.facts.exe.is_empty() {
                a.fail("Linux doesn't show where this program is, because it belongs to another user.");
            } else {
                reveal(a, std::path::Path::new(q.facts.exe.trim_end_matches(" (deleted)")));
            }
        }
        "Copy command" => {
            a.ctx.copy_text(q.facts.cmdline.clone());
            a.say("Copied");
        }
        _ => {
            if let Some((n, x)) = PRIORITIES.iter().find(|x| x.0 == what) {
                match px::set_nice(q.id(), *x) {
                    Ok(()) => a.say(format!("{name}: {} priority", n.to_lowercase())),
                    Err(e) => a.fail(e),
                }
            }
        }
    }
}

fn details(a: &mut App, ui: &mut Ui, q: &Proc, s: &Arc<Snapshot>, hidden: bool) {
    let p = a.palette;
    let mut act = None;
    drawer(ui, &p, "process", 210.0, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, format!("{} ({})", q.facts.name, q.pid), 18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(ph::X).on_hover_text("Close details").clicked() {
                        act = Some("close");
                    }
                    for x in ["Force stop", "End"] {
                        if ui.button(t(x)).clicked() {
                            act = Some(x);
                        }
                    }
                    if ui.selectable_label(a.st.procs.show_files, format!("{}  {}", ph::FOLDER_OPEN, t("Open files"))).clicked() {
                        a.st.procs.show_files = !a.st.procs.show_files;
                    }
                    if hidden {
                        ui.add_space(8.0);
                        if ui.button(t("Show it in the list")).clicked() {
                            act = Some("reveal");
                        }
                        badge(ui, t("Hidden by the filter or inside a closed group"), p.warn);
                    }
                });
            });
            if !q.facts.cmdline.is_empty() {
                ui.add(Label::new(RichText::new(&q.facts.cmdline).size(13.0).color(p.dim)).truncate().selectable(true)).on_hover_text(&q.facts.cmdline);
            }
            if a.st.procs.show_files {
                open_files(a, ui, q);
                return;
            }
            let parent = s.procs.iter().find(|x| x.pid == q.ppid).map_or(q.ppid.to_string(), |x| format!("{} ({})", x.facts.name, x.pid));
            let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
            let age = (s.cpu.uptime - q.start as f64 / hz).max(0.0);
            let bits = a.settings.bits;
            let rate = |r: &Reading<f32>, b: bool| r.text(|v| fmt::rate(*v, b));
            stats(
                ui,
                &p,
                "proc",
                &[
                    (t("Status"), q.state_name().into()),
                    (t("User"), q.facts.user.clone()),
                    (t("Parent"), parent),
                    (t("Started"), fmt::datetime(s.t - age)),
                    (t("Running for"), fmt::uptime(age)),
                    (t("CPU"), fmt::pct(q.cpu)),
                    (t("CPU time"), fmt::uptime(q.cpu_time)),
                    (t("Threads"), q.threads.to_string()),
                    (t("Priority"), q.nice.to_string()),
                    (t("Memory"), fmt::bytes(q.mem)),
                    (t("Page faults"), fmt::thousands(q.faults)),
                    (t("Read"), rate(&q.read_bps, false)),
                    (t("Write"), rate(&q.write_bps, false)),
                    (t("Network (TCP)"), rate(&q.net_bps, bits)),
                    (t("GPU"), q.gpu.text(|v| fmt::pct(*v))),
                    (t("Program"), if q.facts.exe.is_empty() { "—".into() } else { q.facts.exe.clone() }),
                ],
            );
        });
    });
    match act {
        Some("close") => a.st.procs.selected = None,
        Some("reveal") => {
            a.st.procs.filter.clear();
            a.settings.process_view = "List".into();
        }
        Some(x) => perform(a, q, vec![q.id()], x),
        None => {}
    }
}

fn open_files(a: &mut App, ui: &mut Ui, q: &Proc) {
    let id = q.id();
    let p = a.palette;
    if a.st.procs.files.value.as_ref().is_some_and(|f| f.0 != id) {
        a.st.procs.files.stale();
        a.st.procs.files.value = None;
    }
    let ctx = a.ctx.clone();
    a.st.procs.files.refresh(&ctx, std::time::Duration::from_secs(2), move || (id, px::open_files(id.pid)));
    match a.st.procs.files.value.as_ref().map(|f| &f.1) {
        None => drop(ui.spinner()),
        Some(Err(e)) => notice(ui, &p, p.warn, e),
        Some(Ok(v)) if v.is_empty() => drop(text(ui, "No regular files are open.", 14.0, p.dim)),
        Some(Ok(v)) => {
            text(ui, format!("{} files open. Reading {}, writing {}.", v.len(), q.read_bps.text(|v| fmt::rate(*v, false)), q.write_bps.text(|v| fmt::rate(*v, false))), 13.5, p.dim);
            for f in v.iter().take(300) {
                ui.horizontal(|ui| {
                    left(ui, 90.0, Label::new(RichText::new(f.mode).size(13.0).color(if f.mode == "read" { p.dim } else { p.warn })));
                    num(ui, format!("{:>9}", fmt::bytes(f.pos)), 12.5, p.dim).on_hover_text("Position in the file");
                    ui.add(Label::new(RichText::new(&f.path).size(14.0)).truncate().selectable(true));
                });
            }
        }
    }
}

fn affinity_window(a: &mut App, ui: &mut Ui) {
    let Some((id, name, mut set)) = a.st.procs.affinity.take() else { return };
    let n = a.latest().cpu.cores.len();
    let mut close = false;
    let m = Modal::new(Id::unique("affinity")).show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        title(ui, format!("Processors {name} may use"), 19.0);
        Grid::new("cpus").num_columns(6).show(ui, |ui| {
            for c in 0..n {
                let mut on = set.contains(&c);
                if ui.checkbox(&mut on, c.to_string()).changed() {
                    set.retain(|x| *x != c);
                    if on {
                        set.push(c);
                    }
                }
                if c % 6 == 5 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("All").clicked() {
                set = (0..n).collect();
            }
            if ui.button(t("Cancel")).clicked() {
                close = true;
            }
            if ui.add_enabled(!set.is_empty(), Button::new(t("Apply"))).clicked() {
                match px::set_affinity(id, &set) {
                    Ok(()) => a.say(format!("{name} now uses {} of {n} processors", set.len())),
                    Err(e) => a.fail(e),
                }
                close = true;
            }
        });
    });
    if !close && !m.should_close() {
        a.st.procs.affinity = Some((id, name, set));
    }
}

pub fn app_history(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    ui.horizontal_wrapped(|ui| {
        search(ui, &mut a.st.procs.history_filter, t("Filter"));
        if ui.button(t("Clear history")).clicked() {
            a.ask("Clear app history?", "The totals for every app start again from zero.", "Clear", |a| a.history.clear());
        }
        text(ui, format!("{} {}. {}", t("Since"), fmt::datetime(a.history.since), "Counted while TLIG Benchmark is open."), 13.5, p.dim);
    });
    let (by, asc) = sort_of(&a.settings, "history", ("CPU time", false));
    let mut v: Vec<(String, crate::history::Usage)> = a.history.apps.iter().filter(|x| matches(&a.st.procs.history_filter, &[x.0])).map(|(n, u)| (n.clone(), *u)).collect();
    v.sort_by(|x, y| {
        let o = match by.as_str() {
            "CPU time" => x.1.cpu_s.total_cmp(&y.1.cpu_s),
            "Read" => x.1.read.total_cmp(&y.1.read),
            "Written" => x.1.write.total_cmp(&y.1.write),
            "Network" => x.1.net.total_cmp(&y.1.net),
            _ => y.0.to_lowercase().cmp(&x.0.to_lowercase()).reverse(),
        };
        if asc { o } else { o.reverse() }
    });
    let top = v.iter().map(|x| x.1.cpu_s).fold(1.0, f64::max);
    let icons: Vec<_> = v.iter().map(|x| a.icons.find(&[&x.0]).and_then(|i| i.1)).collect();
    table(ui, &p, &mut a.settings, "history", &[col("Name", 280.0), rcol("CPU time", 120.0), rcol("Read", 120.0), rcol("Written", 120.0), rcol("Network", 120.0)], ("CPU time", false), v.len(), None, |i, c| {
        let u = v[i].1;
        match c {
            "Name" => Cell::App(icons[i].clone(), v[i].0.clone()),
            "CPU time" => Cell::Bar(fmt::uptime(u.cpu_s), (u.cpu_s / top) as f32, p.cpu),
            "Read" => Cell::Num(fmt::bytes(u.read as u64)),
            "Written" => Cell::Num(fmt::bytes(u.write as u64)),
            _ => Cell::Num(fmt::bytes(u.net as u64)),
        }
    }, |_, _| {});
}
