//! System info, Startup apps, Users, Services, Connections, Installed apps, Drivers.

use super::*;
use crate::fmt;
use crate::linux::connections::{Exposure, port_name};
use egui_phosphor::regular as ph;
use std::time::Duration;

/// Loading and error states every list shares. True when there is data to show.
fn ready<T>(ui: &mut Ui, a: &crate::ui::theme::Palette, j: &Job<Result<T, String>>) -> bool {
    match &j.value {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                text(ui, t("Loading…"), 14.0, a.dim);
            });
            false
        }
        Some(Err(e)) => {
            notice(ui, a, a.bad, e);
            false
        }
        Some(Ok(_)) => true,
    }
}

fn dir(o: std::cmp::Ordering, asc: bool) -> std::cmp::Ordering {
    if asc { o } else { o.reverse() }
}

pub fn system_info(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.facts.refresh(&a.ctx.clone(), Duration::from_secs(60), crate::linux::sysinfo::gather);
    }
    if !ready(ui, &p, &a.facts) {
        return;
    }
    let s = a.facts().unwrap().sections.clone();
    let mut copied = false;
    if ui.button(format!("{}  {}", ph::COPY, t("Copy everything"))).clicked() {
        let all: String = s.iter().map(|x| format!("{}\n{}\n", x.title, x.rows.iter().map(|(k, v)| format!("  {k}: {v}\n")).collect::<String>())).collect();
        ui.ctx().copy_text(all);
        copied = true;
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let w = ui.available_width() - 4.0;
        let n = if w > 820.0 { 2 } else { 1 };
        let cw = (w - 10.0 * (n as f32 - 1.0)) / n as f32;
        // Fill whichever column is shorter.
        let mut cols: Vec<(usize, Vec<&lx::sysinfo::Section>)> = vec![(0, vec![]); n];
        for x in &s {
            let c = cols.iter_mut().min_by_key(|c| c.0).unwrap();
            c.0 += x.rows.len() + 3;
            c.1.push(x);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (_, list) in cols {
                ui.vertical(|ui| {
                    ui.set_width(cw);
                    for x in list {
                        card(&p).show(ui, |ui| {
                            ui.set_width(cw - 26.0);
                            title(ui, t(&x.title), 17.0);
                            facts(ui, &p, &x.title, &x.rows);
                        });
                    }
                });
            }
        });
    });
    if copied {
        a.say("Copied");
    }
}

pub fn startup(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.startup.job.refresh(&a.ctx.clone(), Duration::from_secs(20), lx::startup::list);
    }
    text(ui, "Apps that open when you log in. Turning one off only affects your account.", 14.0, p.dim);
    if !ready(ui, &p, &a.st.startup.job) {
        return;
    }
    let mut v = a.st.startup.job.value.as_ref().unwrap().as_ref().unwrap().clone();
    let (by, asc) = sort_of(&a.settings, "startup", ("Name", true));
    v.sort_by(|x, y| {
        dir(
            match by.as_str() {
                "Status" => x.enabled.cmp(&y.enabled),
                "Installed for" => x.system.cmp(&y.system),
                "Command" => x.exec.cmp(&y.exec),
                _ => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
            },
            asc,
        )
    });
    let sel = a.st.startup.selected.clone();
    let at = v.iter().position(|x| Some(&x.id) == sel.as_ref());
    let mut change = None;
    ui.horizontal_wrapped(|ui| {
        let on = at.map(|i| v[i].enabled);
        if ui.add_enabled(on == Some(true), Button::new(t("Turn off"))).clicked() || ui.add_enabled(on == Some(false), Button::new(t("Turn on"))).clicked() {
            change = at;
        }
    });
    let icons: Vec<_> = v.iter().map(|x| a.icons.find(&[x.id.trim_end_matches(".desktop"), &x.icon]).and_then(|i| i.1)).collect();
    let c = table(ui, &p, &mut a.settings, "startup", &[col("Name", 250.0), col("Status", 150.0), col("Installed for", 110.0), col("Command", 420.0)], ("Name", true), v.len(), at, |i, c| {
        let x = &v[i];
        match c {
            "Name" => Cell::App(icons[i].clone(), x.name.clone()),
            "Status" if !x.enabled => Cell::Dim(t("Off").into()),
            "Status" if x.other_desktop => Cell::Dim("Not on this desktop".into()),
            "Status" => Cell::Tone(t("On").into(), p.good),
            "Installed for" => Cell::Dim(if x.system { "Everyone" } else { "You" }.into()),
            _ => Cell::Dim(x.exec.clone()),
        }
    }, |ui, i| {
        if ui.button(t(if v[i].enabled { "Turn off" } else { "Turn on" })).clicked() {
            change = Some(i);
        }
    });
    if let Some(c) = c {
        a.st.startup.selected = Some(v[c.row].id.clone());
        if c.double {
            change = Some(c.row);
        }
    }
    if let Some(i) = change {
        let x = v[i].clone();
        match lx::startup::set_enabled(&x, !x.enabled) {
            Ok(()) => a.say(format!("{} {} start when you log in", x.name, if x.enabled { "won't" } else { "will" })),
            Err(e) => a.fail(e),
        }
        a.st.startup.job.stale();
    }
}

pub fn users(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.sessions.job.refresh(&a.ctx.clone(), Duration::from_secs(10), lx::users::list);
    }
    let s = a.latest();
    let mut by: std::collections::BTreeMap<(u32, String), (f32, u64, u32)> = Default::default();
    for q in &s.procs {
        let e = by.entry((q.facts.uid, q.facts.user.clone())).or_default();
        e.0 += q.cpu;
        e.1 += q.mem;
        e.2 += 1;
    }
    let mut act = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        title(ui, t("Signed in"), 18.0);
        if ready(ui, &p, &a.st.sessions.job) {
            let v = a.st.sessions.job.value.as_ref().unwrap().as_ref().unwrap();
            if v.is_empty() {
                text(ui, "Nobody is signed in.", 14.0, p.dim);
            }
            for x in v {
                card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        text(ui, ph::USER_CIRCLE, 26.0, p.accent);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                title(ui, &x.user, 16.0);
                                if x.current {
                                    badge(ui, t("This session"), p.good);
                                }
                            });
                            let from = if x.remote.is_empty() { String::new() } else { format!("   from {}", x.remote) };
                            text(ui, format!("{}   {}{}   since {}", x.kind, [x.seat.as_str(), &x.tty].join(" "), from, x.since), 13.5, p.dim);
                        });
                        if !x.id.is_empty() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                for n in ["Sign out", "Lock"] {
                                    if ui.button(t(n)).clicked() {
                                        act = Some((x.clone(), n));
                                    }
                                }
                            });
                        }
                    });
                });
            }
        }
        ui.add_space(8.0);
        title(ui, t("What each account is using"), 18.0);
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by(|x, y| y.1.0.total_cmp(&x.1.0).then(y.1.1.cmp(&x.1.1)));
        for ((uid, name), (cpu, mem, n)) in v {
            ui.horizontal(|ui| {
                left(ui, 150.0, Label::new(&name)).on_hover_text(format!("UID {uid}"));
                meter(ui, &p, &name, Some(cpu), &fmt::pct(cpu), p.cpu, vec2(180.0, 12.0), false);
                num(ui, format!("{:>6}", fmt::pct(cpu)), 13.0, p.cpu);
                num(ui, format!("{:>9}", fmt::bytes(mem)), 13.0, p.mem);
                text(ui, format!("{n} {}", if n == 1 { t("process") } else { t("processes") }), 13.5, p.dim);
            });
        }
        text(ui, "Memory that processes share is counted for each of them, so these add up to more than the total in use.", 13.0, p.dim);
    });
    match act {
        Some((x, "Lock")) => a.go("Locked", move || lx::users::lock(&x)),
        Some((x, _)) => {
            let body = format!("Every app {} has open in this session will close{}. Unsaved work will be lost.", x.user, if x.current { ", including this one" } else { "" });
            a.ask(format!("Sign out {}?", x.user), body, "Sign out", move |a| a.go("Signed out", move || lx::users::sign_out(&x)));
        }
        None => {}
    }
}

pub fn services(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.services.job.refresh(&a.ctx.clone(), Duration::from_secs(10), lx::services::list);
    }
    if !ready(ui, &p, &a.st.services.job) {
        return;
    }
    let all = a.st.services.job.value.as_ref().unwrap().as_ref().unwrap().clone();
    if a.st.services.view.is_empty() {
        a.st.services.view = "Running".into();
    }
    let failed = all.iter().filter(|s| s.state == "failed").count();
    ui.horizontal_wrapped(|ui| {
        for v in ["Running", "Failed", "All"] {
            let n = if v == "Failed" && failed > 0 { format!("{} ({failed})", t(v)) } else { t(v).into() };
            if ui.selectable_label(a.st.services.view == v, n).clicked() {
                a.st.services.view = v.into();
            }
        }
        search(ui, &mut a.st.services.filter, t("Name or description"));
    });
    let st = &a.st.services;
    let running = |s: &lx::services::Service| s.state == "active" || s.state == "started" || s.state == "run";
    let mut v: Vec<_> = all.into_iter().filter(|s| matches(&st.filter, &[&s.name, &s.description]) && match st.view.as_str() { "Running" => running(s) && s.detail != "exited", "Failed" => s.state == "failed", _ => true }).collect();
    let (by, asc) = sort_of(&a.settings, "services", ("Name", true));
    v.sort_by(|x, y| {
        dir(
            match by.as_str() {
                "Status" => x.state.cmp(&y.state).then(x.detail.cmp(&y.detail)),
                "Starts" => x.startup.cmp(&y.startup),
                "Runs for" => x.user.cmp(&y.user),
                "Description" => x.description.cmp(&y.description),
                _ => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
            },
            asc,
        )
    });
    let id = |s: &lx::services::Service| format!("{}{}", if s.user { "user:" } else { "" }, s.name);
    let at = v.iter().position(|s| Some(id(s)) == st.selected);
    let mut act: Option<(usize, &'static str)> = None;
    if let Some(s) = at.map(|i| v[i].clone()) {
        let key = id(&s);
        drawer(ui, &p, "service", 200.0, |ui| {
            ui.horizontal(|ui| {
                title(ui, &s.name, 17.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (x, n) in [("disable", "Disable"), ("enable", "Enable"), ("restart", "Restart"), ("stop", "Stop"), ("start", "Start")] {
                        let ok = match x {
                            "start" => !running(&s),
                            "stop" | "restart" => running(&s),
                            "enable" => s.startup == "disabled",
                            _ => s.startup == "enabled",
                        };
                        if ui.add_enabled(ok, Button::new(t(n))).clicked() {
                            act = at.map(|i| (i, x));
                        }
                    }
                });
            });
            a.st.services.detail.poll();
            if a.st.services.detail.value.as_ref().is_none_or(|d| d.0 != key) && a.st.live {
                let ctx = a.ctx.clone();
                a.st.services.detail.start(&ctx, move || (key, lx::services::log(&s)));
            }
            ScrollArea::both().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| match &a.st.services.detail.value {
                Some((_, Ok(l))) => drop(ui.add(Label::new(RichText::new(if l.trim().is_empty() { "No log entries." } else { l.trim_end() }).monospace().size(12.0)).extend().selectable(true))),
                Some((_, Err(e))) => drop(text(ui, e, 14.0, p.dim)),
                None => drop(ui.spinner()),
            });
        });
    }
    let c = table(ui, &p, &mut a.settings, "services", &[col("Name", 290.0), col("Status", 140.0), col("Starts", 100.0), col("Runs for", 90.0), col("Description", 400.0)], ("Name", true), v.len(), at, |i, c| {
        let s = &v[i];
        match c {
            "Name" => Cell::Text(s.name.trim_end_matches(".service").into()),
            "Status" => {
                let l = if s.detail.is_empty() { s.state.clone() } else { format!("{} ({})", s.state, s.detail) };
                if running(s) { Cell::Tone(l, p.good) } else if s.state == "failed" { Cell::Tone(l, p.bad) } else { Cell::Dim(l) }
            }
            "Starts" => Cell::Dim(s.startup.clone()),
            "Runs for" => Cell::Dim(if s.user { "You" } else { "System" }.into()),
            _ => Cell::Dim(s.description.clone()),
        }
    }, |ui, i| {
        for (x, n) in [("start", "Start"), ("stop", "Stop"), ("restart", "Restart"), ("enable", "Enable"), ("disable", "Disable")] {
            if ui.button(t(n)).clicked() {
                act = Some((i, x));
            }
        }
    });
    if let Some(c) = c {
        a.st.services.selected = Some(id(&v[c.row]));
    }
    if let Some((i, x)) = act {
        let s = v[i].clone();
        let run = move |a: &mut App| {
            let done = format!("{}: {x} done", s.name);
            a.st.services.detail.value = None;
            a.go(done, move || lx::services::act(&s, x));
        };
        if ["stop", "restart", "disable"].contains(&x) {
            let n = &v[i].name;
            let what = match x {
                "stop" => "Things that depend on it may stop working until it starts again.",
                "restart" => "It will be unavailable for a moment.",
                _ => "It won't start by itself next time. It keeps running until then.",
            };
            let verb = format!("{}{}", x[..1].to_uppercase(), &x[1..]);
            a.ask(format!("{verb} {n}?"), what, verb, run);
        } else {
            run(a);
        }
    }
}

pub fn connections(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.connections.job.refresh(&a.ctx.clone(), Duration::from_secs(3), lx::connections::list);
    }
    if !ready(ui, &p, &a.st.connections.job) {
        return;
    }
    let all = a.st.connections.job.value.as_ref().unwrap().as_ref().unwrap().clone();
    let st = &mut a.st.connections;
    if st.view.is_empty() {
        st.view = "Open ports".into();
    }
    let open = all.iter().filter(|c| c.exposure == Exposure::Network).map(|c| (c.local_port, &c.proto[..3])).collect::<std::collections::BTreeSet<_>>().len();
    ui.horizontal_wrapped(|ui| {
        for v in ["Open ports", "Connected", "All"] {
            if ui.selectable_label(st.view == v, t(v)).clicked() {
                st.view = v.into();
            }
        }
        search(ui, &mut st.filter, t("Program, address or port"));
    });
    if st.view == "Open ports" {
        if open > 0 {
            notice(ui, &p, p.warn, &format!("{} from other computers. Your firewall or router may still block them: this page shows what programs offer, not what gets through.", if open == 1 { "1 port accepts connections".into() } else { format!("{open} ports accept connections") }));
        } else {
            notice(ui, &p, p.good, "No program accepts connections from every network.");
        }
    }
    let mut v: Vec<_> = all
        .into_iter()
        .filter(|c| match st.view.as_str() {
            "Open ports" => c.exposure != Exposure::None,
            "Connected" => c.exposure == Exposure::None && c.remote_port != 0,
            _ => true,
        })
        .filter(|c| matches(&st.filter, &[&c.process, &c.local.to_string(), &c.remote.to_string(), &c.local_port.to_string(), &c.remote_port.to_string(), port_name(c.local_port), port_name(c.remote_port)]))
        .collect();
    let (by, asc) = sort_of(&a.settings, "connections", ("Reachable from", true));
    v.sort_by(|x, y| {
        dir(
            match by.as_str() {
                "Program" => x.process.to_lowercase().cmp(&y.process.to_lowercase()),
                "Protocol" => x.proto.cmp(y.proto),
                "Local address" => x.local.cmp(&y.local),
                "Port" => x.local_port.cmp(&y.local_port),
                "Remote address" => (x.remote, x.remote_port).cmp(&(y.remote, y.remote_port)),
                "Status" => x.state.cmp(y.state),
                _ => x.exposure.cmp(&y.exposure).then(x.local_port.cmp(&y.local_port)),
            },
            asc,
        )
    });
    let users: std::collections::HashMap<u32, String> = a.latest().procs.iter().map(|q| (q.facts.uid, q.facts.user.clone())).collect();
    let icons: Vec<_> = v.iter().map(|x| a.icons.find(&[&x.process]).and_then(|i| i.1)).collect();
    let mut goto = None;
    let cols = [col("Program", 200.0), rcol("Port", 70.0), col("Service", 130.0), col("Reachable from", 150.0), col("Protocol", 80.0), col("Local address", 190.0), col("Remote address", 230.0), col("Status", 120.0)];
    table(ui, &p, &mut a.settings, "connections", &cols, ("Reachable from", true), v.len(), None, |i, c| {
        let x = &v[i];
        let port = |ip: std::net::IpAddr, n: u16| std::net::SocketAddr::new(ip, n).to_string();
        match c {
            "Program" if x.process.is_empty() => Cell::Dim(format!("Another user ({})", users.get(&x.uid).cloned().unwrap_or_else(|| x.uid.to_string()))),
            "Program" => Cell::App(icons[i].clone(), x.process.clone()),
            "Port" => Cell::Num(x.local_port.to_string()),
            "Service" => Cell::Dim(match port_name(x.local_port) { "" => port_name(x.remote_port), n => n }.into()),
            "Reachable from" => match x.exposure {
                Exposure::Network => Cell::Tone("Any network".into(), p.warn),
                Exposure::Lan => Cell::Tone("Local network".into(), p.text),
                Exposure::Local => Cell::Tone("This computer only".into(), p.good),
                Exposure::Temporary => Cell::Dim("Temporary (UDP)".into()),
                Exposure::None => Cell::Dim("—".into()),
            },
            "Protocol" => Cell::Dim(x.proto.into()),
            "Local address" => Cell::Text(x.local.to_string()),
            "Remote address" => if x.remote_port == 0 { Cell::Dim("—".into()) } else { Cell::Text(port(x.remote, x.remote_port)) },
            _ => Cell::Dim(x.state.into()),
        }
    }, |ui, i| {
        let x = &v[i];
        if x.pid.is_some() && ui.button(t("Go to process")).clicked() {
            goto = x.pid;
        }
        if ui.button(t("Copy address")).clicked() {
            ui.ctx().copy_text(if x.remote_port == 0 { x.local.to_string() } else { x.remote.to_string() });
        }
    });
    if let Some(q) = goto.and_then(|pid| a.latest().procs.iter().find(|q| q.pid == pid).map(|q| q.id())) {
        a.st.procs.select(q);
        a.open(Page::Processes);
    }
}

pub fn apps(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.apps.job.refresh(&a.ctx.clone(), Duration::from_secs(300), lx::apps::list);
    }
    if !ready(ui, &p, &a.st.apps.job) {
        return;
    }
    let all = a.st.apps.job.value.as_ref().unwrap().as_ref().unwrap().clone();
    let st = &mut a.st.apps;
    if st.view.is_empty() {
        st.view = "Apps".into();
    }
    ui.horizontal_wrapped(|ui| {
        for v in ["Apps", "All packages"] {
            if ui.selectable_label(st.view == v, t(v)).clicked() {
                st.view = v.into();
            }
        }
        search(ui, &mut st.filter, t("Name or description"));
        if ui.button(ph::ARROWS_CLOCKWISE).on_hover_text("Refresh").clicked() {
            st.job.stale();
        }
    });
    let mut v: Vec<_> = all.into_iter().filter(|x| (st.view != "Apps" || x.desktop) && matches(&st.filter, &[&x.name, &x.description])).collect();
    let (by, asc) = sort_of(&a.settings, "apps", ("Size", false));
    v.sort_by(|x, y| {
        dir(
            match by.as_str() {
                "Size" => x.size.cmp(&y.size),
                "Version" => x.version.cmp(&y.version),
                "Source" => x.source.cmp(&y.source),
                "Description" => x.description.cmp(&y.description),
                _ => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
            },
            asc,
        )
    });
    let at = v.iter().position(|x| Some(&x.id) == st.selected.as_ref());
    let sum: u64 = v.iter().filter_map(|x| x.size).sum();
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(at.is_some() && !a.busy(), Button::new(format!("{}  {}", ph::TRASH, t("Uninstall…")))).clicked() {
            remove = at;
        }
        text(ui, format!("{} {}, {}", v.len(), t("items"), fmt::bytes(sum)), 13.5, p.dim);
        if let Some(x) = at.map(|i| &v[i]).filter(|x| !x.required_by.is_empty()) {
            text(ui, format!("{} needs it: {}", x.required_by.len(), x.required_by.iter().take(4).cloned().collect::<Vec<_>>().join(", ")), 13.5, p.warn);
        }
    });
    let top = v.iter().filter_map(|x| x.size).max().unwrap_or(1) as f32;
    let icons: Vec<_> = v.iter().map(|x| a.icons.find(&[&x.id, &x.name, x.id.trim_end_matches("-bin")]).and_then(|i| i.1)).collect();
    let c = table(ui, &p, &mut a.settings, "apps", &[col("Name", 240.0), rcol("Size", 110.0), col("Version", 150.0), col("Source", 100.0), col("Description", 420.0)], ("Size", false), v.len(), at, |i, c| {
        let x = &v[i];
        match c {
            "Name" => Cell::App(icons[i].clone(), x.name.clone()),
            "Size" => x.size.map_or(Cell::Dim("—".into()), |s| Cell::Bar(fmt::bytes(s), s as f32 / top, p.disk)),
            "Version" => Cell::Dim(x.version.clone()),
            "Source" => Cell::Dim(x.source.name().into()),
            _ => Cell::Dim(x.description.clone()),
        }
    }, |ui, i| {
        if ui.button(t("Uninstall…")).clicked() {
            remove = Some(i);
        }
    });
    if let Some(c) = c {
        a.st.apps.selected = Some(v[c.row].id.clone());
    }
    if let Some(x) = remove.map(|i| v[i].clone()) {
        if !x.required_by.is_empty() {
            a.fail(format!("{} can't be removed: {} still needs it.", x.name, x.required_by[0]));
            return;
        }
        let cmd = lx::apps::uninstall_command(&x).join(" ");
        a.ask(format!("Uninstall {}?", x.name), format!("This runs:\n{cmd}\n\nYour files and settings for it stay. If other software needs it, nothing is removed."), "Uninstall", move |a| {
            a.go(format!("Uninstalled {}", x.name), move || lx::apps::uninstall(&x));
        });
    }
}

pub fn drivers(a: &mut App, ui: &mut Ui) {
    let p = a.palette;
    if a.st.live {
        a.st.drivers.job.refresh(&a.ctx.clone(), Duration::from_secs(60), lx::drivers::list);
    }
    if !ready(ui, &p, &a.st.drivers.job) {
        return;
    }
    let d = a.st.drivers.job.value.as_ref().unwrap().as_ref().unwrap().clone();
    let st = &mut a.st.drivers;
    if st.view.is_empty() {
        st.view = "Devices".into();
    }
    ui.horizontal_wrapped(|ui| {
        for v in ["Devices", "Kernel modules"] {
            if ui.selectable_label(st.view == v, t(v)).clicked() {
                st.view = v.into();
            }
        }
        search(ui, &mut st.filter, t("Filter"));
    });
    if st.view == "Devices" {
        let mut v: Vec<_> = d.devices.into_iter().filter(|x| matches(&st.filter, &[&x.name, &x.vendor, &x.driver, x.class])).collect();
        let (by, asc) = sort_of(&a.settings, "devices", ("Type", true));
        v.sort_by(|x, y| {
            dir(
                match by.as_str() {
                    "Driver" => x.driver.cmp(&y.driver),
                    "Maker" => x.vendor.cmp(&y.vendor),
                    "Device" => x.name.cmp(&y.name),
                    "Address" => x.address.cmp(&y.address),
                    _ => x.class.cmp(y.class).then(x.name.cmp(&y.name)),
                },
                asc,
            )
        });
        table(ui, &p, &mut a.settings, "devices", &[col("Device", 380.0), col("Driver", 150.0), col("Type", 140.0), col("Maker", 260.0), col("Address", 120.0)], ("Type", true), v.len(), None, |i, c| {
            let x = &v[i];
            match c {
                "Device" => Cell::Text(x.name.clone()),
                // Bridges and memory controllers work without one.
                "Driver" if x.driver.is_empty() => if ["Bridge", "Memory", "System", "Encryption", "Signal processing", "Other"].contains(&x.class) { Cell::Dim("Not needed".into()) } else { Cell::Tone("No driver".into(), p.warn) },
                "Driver" => Cell::Tone(x.driver.clone(), p.good),
                "Type" => Cell::Dim(x.class.into()),
                "Maker" => Cell::Dim(x.vendor.clone()),
                _ => Cell::Dim(x.address.clone()),
            }
        }, |_, _| {});
        return;
    }
    let mut v: Vec<_> = d.modules.into_iter().filter(|x| matches(&st.filter, &[&x.name, &x.used_by])).collect();
    let (by, asc) = sort_of(&a.settings, "modules", ("Name", true));
    v.sort_by(|x, y| {
        dir(
            match by.as_str() {
                "Size" => x.size.cmp(&y.size),
                "In use by" => x.users.cmp(&y.users),
                "Origin" => x.taint.cmp(&y.taint),
                _ => x.name.cmp(&y.name),
            },
            asc,
        )
    });
    let at = v.iter().position(|x| Some(&x.name) == a.st.drivers.selected.as_ref());
    if let Some(n) = at.map(|i| v[i].name.clone()) {
        let dt = &mut a.st.drivers.detail;
        dt.poll();
        if dt.value.as_ref().is_none_or(|d| d.0 != n) && a.st.live {
            let ctx = a.ctx.clone();
            let m = n.clone();
            dt.start(&ctx, move || {
                let r = lx::drivers::module_info(&m);
                (m, r)
            });
        }
        drawer(ui, &p, "module", 190.0, |ui| {
            title(ui, &n, 17.0);
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match &a.st.drivers.detail.value {
                Some((_, Ok(s))) => {
                    let rows: Vec<(String, String)> = s.lines().filter_map(|l| l.split_once(':')).filter(|(k, _)| ["filename", "version", "license", "description", "author", "firmware", "depends", "vermagic", "parm"].contains(k)).map(|(k, v)| (k.into(), v.trim().into())).collect();
                    facts(ui, &p, "modinfo", &rows);
                }
                Some((_, Err(e))) => drop(text(ui, e, 14.0, p.dim)),
                None => drop(ui.spinner()),
            });
        });
    }
    let c = table(ui, &p, &mut a.settings, "modules", &[col("Name", 220.0), rcol("Size", 100.0), col("In use by", 380.0), col("Origin", 180.0)], ("Name", true), v.len(), at, |i, c| {
        let x = &v[i];
        match c {
            "Name" => Cell::Text(x.name.clone()),
            "Size" => Cell::Num(fmt::bytes(x.size)),
            "In use by" => Cell::Dim(match (x.users, x.used_by.is_empty()) { (0, _) => "—".into(), (n, true) => format!("{n}"), (_, false) => x.used_by.clone() }),
            _ => if x.taint.is_empty() { Cell::Dim("Kernel".into()) } else { Cell::Tone(if x.taint.contains('P') { "Proprietary" } else { "Outside the kernel" }.into(), p.warn) },
        }
    }, |_, _| {});
    if let Some(c) = c {
        a.st.drivers.selected = Some(v[c.row].name.clone());
    }
}
