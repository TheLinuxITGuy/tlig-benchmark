//! Draws every page offscreen with made-up readings, at several sizes and themes.
//! Set TLIG_SHOTS to a folder to keep the pictures.

use eframe::egui::{self, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use tlig::bench::{Measurement, Report, TESTS};
use tlig::diskspace::{Node, Scan};
use tlig::engine::Shared;
use tlig::linux::{apps, connections, drivers, services, startup, sysinfo, users};
use tlig::model::*;
use tlig::settings::{Settings, Tint};
use tlig::ui::{App, Page, popout::Popout, saver::Saver};

const T0: f64 = 1_766_400_000.0;

fn wave(t: f64, period: f64, phase: f64) -> f32 {
    ((t / period + phase) * std::f64::consts::TAU).sin() as f32 * 0.5 + 0.5
}

#[allow(clippy::too_many_arguments)]
fn proc(pid: i32, ppid: i32, name: &str, app: Option<&str>, cpu: f32, mb: u64, disk: f32, net: f32, gpu: f32) -> Proc {
    let root = ppid == 2 || pid < 600;
    Proc {
        pid,
        ppid,
        start: pid as u64 * 100,
        facts: Arc::new(ProcFacts {
            name: name.into(),
            cmdline: if ppid == 2 { String::new() } else { format!("/usr/bin/{name} --example") },
            exe: if ppid == 2 { String::new() } else { format!("/usr/bin/{name}") },
            user: if root { "root" } else { "sam" }.into(),
            uid: if root { 0 } else { unsafe { libc::geteuid() } },
            kernel: ppid == 2 || pid == 2,
            app: app.map(Into::into),
        }),
        state: if cpu > 5.0 { 'R' } else { 'S' },
        cpu,
        mem: mb << 20,
        threads: 1 + (pid % 37) as u32,
        nice: if name == "btrfs-cleaner" { 5 } else { 0 },
        cpu_time: cpu as f64 * 90.0,
        faults: pid as u64 * 311,
        read_bps: if root { Reading::Denied("/proc".into()) } else { Reading::Ok(disk * 0.7) },
        write_bps: if root { Reading::Denied("/proc".into()) } else { Reading::Ok(disk * 0.3) },
        net_bps: Reading::Ok(net),
        gpu: if root { Reading::Unsupported } else { Reading::Ok(gpu) },
    }
}

fn snapshot(i: u64) -> Snapshot {
    let t = T0 + i as f64;
    let busy = 18.0 + wave(t, 47.0, 0.0) * 30.0 + if i % 70 > 52 { 34.0 } else { 0.0 } + wave(t, 5.0, 0.3) * 7.0;
    let cores: Vec<Core> = (0..16)
        .map(|c| {
            let u = (busy * (0.45 + wave(t, 9.0 + c as f64, c as f64 * 0.17) * 1.1)).min(100.0);
            Core { usage: u, kernel: u * 0.22, mhz: Some(1400.0 + u * 32.0), kind: if c < 8 { CoreKind::Performance } else { CoreKind::Efficiency }, node: 0 }
        })
        .collect();
    let gpu = 12.0 + wave(t, 31.0, 0.4) * 55.0;
    let (rx, tx) = (4e5 + wave(t, 23.0, 0.1).powi(3) * 1.4e7, 6e4 + wave(t, 17.0, 0.6).powi(4) * 2.4e6);
    let (rd, wr) = (2e6 + wave(t, 41.0, 0.2).powi(5) * 4.2e8, 1e6 + wave(t, 29.0, 0.7).powi(4) * 1.8e8);
    let k = busy / 60.0;
    Snapshot {
        t,
        generation: i + 1,
        cpu: Cpu { usage: Some(busy), kernel: Some(busy * 0.22), cores, mhz: Some(1900.0 + busy * 24.0), max_mhz: Some(4700.0), load: Some([busy / 9.0, 3.2, 2.6]), processes: 431, threads: 2718, ctx_per_s: Some(14_300.0 + busy * 210.0), uptime: 273_912.0 + i as f64 },
        mem: Memory {
            total: 32 << 30,
            used: (11.6e9 + wave(t, 90.0, 0.0) as f64 * 1.9e9) as u64,
            available: 20 << 30,
            free: 5 << 30,
            cached: 14 << 30,
            buffers: 300 << 20,
            dirty: 12 << 20,
            slab: 900 << 20,
            anon: 9 << 30,
            shared: 1 << 30,
            committed: 19 << 30,
            commit_limit: 48 << 30,
            swap_total: 16 << 30,
            swap_used: 1 << 30,
            compressed: Some((1 << 30, 280 << 20)),
            page_in_bps: Some(rd * 0.8),
            page_out_bps: Some(wr * 0.8),
        },
        pressure: Some(Pressure { cpu: k * 4.0, memory: 0.0, io: 0.6 }),
        disks: vec![
            Disk { name: "nvme0n1".into(), read_bps: Some(rd), write_bps: Some(wr), busy: Some((rd + wr) / 7e6), response_ms: Some(0.12 + k * 0.1), read_total: 814 << 30, write_total: 1220 << 30 },
            Disk { name: "sda".into(), read_bps: Some(0.0), write_bps: Some(3e5), busy: Some(1.4), response_ms: Some(6.2), read_total: 90 << 30, write_total: 41 << 30 },
        ],
        nets: vec![
            Net { name: "wlan0".into(), physical: true, rx_bps: Some(rx), tx_bps: Some(tx), rx_total: 38 << 30, tx_total: 6 << 30 },
            Net { name: "eth0".into(), physical: true, rx_bps: Some(0.0), tx_bps: Some(0.0), rx_total: 0, tx_total: 0 },
            Net { name: "tun0".into(), physical: false, rx_bps: Some(rx * 0.2), tx_bps: Some(tx * 0.2), rx_total: 2 << 30, tx_total: 1 << 30 },
        ],
        gpus: vec![Gpu { name: "Radeon RX 7800 XT".into(), driver: "amdgpu".into(), busy: Reading::Ok(gpu), vram_used: Some(5 << 30), vram_total: Some(16 << 30), shared_used: Some(420 << 20), shared_total: Some(15 << 30), mhz: Some(900.0 + gpu * 15.0), mem_mhz: Some(2425.0), watts: Some(24.0 + gpu * 1.7), temp: Some(44.0 + gpu * 0.25), fan_rpm: Some(640.0 + gpu * 8.0) }],
        npus: vec![],
        temps: vec![
            Temp { chip: "k10temp".into(), label: "Tctl".into(), celsius: 46.0 + busy * 0.42, critical: Some(100.0), cpu: true },
            Temp { chip: "amdgpu".into(), label: "edge".into(), celsius: 44.0 + gpu * 0.25, critical: Some(105.0), cpu: false },
            Temp { chip: "nvme".into(), label: "Composite".into(), celsius: 41.0 + k * 5.0, critical: Some(84.8), cpu: false },
        ],
        fans: vec![Fan { label: "CPU fan".into(), rpm: 900.0 + busy * 12.0 }, Fan { label: "Case fan".into(), rpm: 720.0 }],
        power: Power {
            watts: Reading::Ok(14.0 + busy * 0.62),
            source: "CPU package".into(),
            domains: vec![("CPU package".into(), 14.0 + busy * 0.62), ("CPU cores".into(), 6.0 + busy * 0.5)],
            on_ac: Some(true),
            batteries: vec![Battery { name: "BAT0".into(), percent: 83.0, status: "Charging".into(), watts: Some(31.0), health: Some(94.0), cycles: Some(112), full_wh: Some(67.4) }],
            profile: Some("balanced".into()),
            governor: Some("powersave".into()),
            driver: Some("amd-pstate-epp".into()),
            preference: Some("balance_performance".into()),
            boost: Some(true),
        },
        procs: vec![
            proc(1, 0, "systemd", None, 0.1, 14, 0.0, 0.0, 0.0),
            proc(2, 0, "kthreadd", None, 0.0, 0, 0.0, 0.0, 0.0),
            proc(71, 2, "kworker/u64:3", None, 0.6 * k, 0, 0.0, 0.0, 0.0),
            proc(402, 1, "systemd-journald", None, 0.1, 48, 0.0, 0.0, 0.0),
            proc(511, 1, "NetworkManager", None, 0.1, 22, 0.0, 2e3, 0.0),
            proc(900, 1, "compositor", None, 3.1 * k, 310, 0.0, 0.0, gpu * 0.18),
            proc(1400, 900, "firefox", Some("app-firefox"), 9.0 * k, 1240, 1e6, rx * 0.7, gpu * 0.1),
            proc(1466, 1400, "firefox", Some("app-firefox"), 5.2 * k, 860, 0.0, 0.0, 0.0),
            proc(1490, 1400, "firefox", Some("app-firefox"), 1.2 * k, 430, 0.0, 0.0, 0.0),
            proc(2100, 900, "blender", Some("app-blender"), 21.0 * k, 3870, rd * 0.6, 0.0, gpu * 0.55),
            proc(2500, 900, "code", Some("app-code"), 2.4 * k, 940, 2e5, 3e3, 1.0),
            proc(2533, 2500, "rust-analyzer", Some("app-code"), 6.8 * k, 2210, 4e6, 0.0, 0.0),
            proc(3100, 900, "obs", Some("app-obs"), 5.5 * k, 620, wr * 0.8, tx * 0.8, gpu * 0.12),
            proc(3600, 1, "pipewire", None, 0.7 * k, 34, 0.0, 0.0, 0.0),
            proc(3711, 1, "syncthing", None, 0.5 * k, 120, 6e5, 9e4, 0.0),
        ],
    }
}

fn facts() -> sysinfo::Facts {
    let s = |t: &str, r: &[(&str, &str)]| sysinfo::Section { title: t.into(), rows: r.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    sysinfo::Facts {
        sections: vec![
            s("Operating system", &[("Name", "Example Linux"), ("Kernel", "7.3.10"), ("Desktop", "Hyprland (Wayland)"), ("Started", "3 days ago")]),
            s("Computer", &[("Model", "Example Desktop"), ("Firmware", "1.08"), ("Secure Boot", "Off")]),
            s("Processor", &[("Model", "Example 8 Core Processor"), ("Cores", "8"), ("Threads", "16"), ("Features", "AVX2, AVX512, AES, SHA, FMA")]),
            s("Memory", &[("Installed", "32 GB"), ("Type", "DDR5"), ("Speed", "6400 MT/s")]),
            s("Graphics", &[("Model", "Radeon RX 7800 XT"), ("Driver", "amdgpu"), ("Vulkan", "1.4")]),
            s("Storage", &[("nvme0n1", "2.0 TB NVMe SSD"), ("sda", "4.0 TB hard disk")]),
        ],
        cpu: sysinfo::CpuFacts { model: "Example 8 Core Processor".into(), sockets: 1, cores: 8, threads: 16, l1: Some(512 << 10), l2: Some(8 << 20), l3: Some(32 << 20), virtualization: "AMD-V".into(), hypervisor: None, features: vec!["AVX2", "AES", "SHA"] },
        memory: sysinfo::MemoryFacts { modules: vec![sysinfo::MemoryModule { size: 16 << 30, kind: "DDR5".into(), form: "DIMM".into(), speed: 6400, maker: "Example".into(), part: "EX16".into(), slot: "A2".into() }; 2], slots: 4, denied: false, missing: false },
        disks: vec![sysinfo::DiskFacts { name: "nvme0n1".into(), model: "Example NVMe 2TB".into(), size: 2_000_000_000_000, kind: "NVMe SSD".into(), removable: false, system: true, mounts: vec![sysinfo::Mount { path: "/".into(), fs: "btrfs".into(), size: 1_990_000_000_000, used: 870_000_000_000 }], smart: Ok(vec![("Power on hours".into(), "2,114".into()), ("Spare".into(), "100%".into())]), healthy: Some(true) }],
        nets: vec![sysinfo::NetFacts { name: "wlan0".into(), kind: "Wi-Fi".into(), mac: "02:00:00:00:00:01".into(), ipv4: vec!["192.0.2.20/24".into()], ipv6: vec!["2001:db8::20/64".into()], speed: Some("1200 Mbit/s".into()), up: true, wifi: vec![("Network".into(), "Example".into()), ("Signal".into(), "78%".into())], driver: "iwlwifi".into() }],
    }
}

fn report(k: f64, when: f64) -> Report {
    Report {
        when,
        version: "1.0.0".into(),
        cpu: "Example 8 Core Processor".into(),
        gpu: "Radeon RX 7800 XT".into(),
        disk: "/home".into(),
        conditions: "balanced profile, 46 °C at start".into(),
        results: TESTS.iter().enumerate().map(|(i, t)| {
            let f = k * (1.1 + (i as f64 * 1.7).sin() * 0.45);
            Measurement { id: t.id.into(), value: Some(if t.lower_is_better { t.reference / f } else { t.reference * f }), spread: 1.0 + (i % 5) as f64, note: String::new() }
        }).collect(),
    }
}

fn folder(name: &str, gb: f64, children: Vec<Node>) -> Node {
    Node { name: name.into(), size: (gb * 1e9) as u64, files: (gb * 700.0) as u64, dir: true, children }
}

fn fill(a: &mut App) {
    a.facts.value = Some(Ok(facts()));
    a.history.since = T0 - 6e5;
    for (n, k) in [("firefox", 9.0), ("blender", 22.0), ("obs", 5.0), ("syncthing", 2.0)] {
        a.history.apps.insert(n.into(), tlig::history::Usage { cpu_s: k * 811.0, read: k * 9.1e8, write: k * 3.3e8, net: k * 2.2e8 });
    }
    let svc = |n: &str, d: &str, state: &str, detail: &str, up: &str, user| services::Service { name: format!("{n}.service"), description: d.into(), state: state.into(), detail: detail.into(), startup: up.into(), user };
    a.st.services.job.value = Some(Ok(vec![
        svc("bluetooth", "Bluetooth service", "active", "running", "enabled", false),
        svc("cups", "Printing", "active", "running", "enabled", false),
        svc("backup", "Nightly backup", "failed", "failed", "enabled", false),
        svc("pipewire", "Sound", "active", "running", "enabled", true),
        svc("sshd", "Remote login", "inactive", "dead", "disabled", false),
    ]));
    a.st.services.selected = Some("backup.service".into());
    a.st.services.view = "All".into();
    a.st.services.detail.value = Some(("backup.service".into(), Ok("Dec 22 03:00:01 example systemd[1]: Starting Nightly backup...\nDec 22 03:00:02 example backup[811]: The backup disk isn't connected.\nDec 22 03:00:02 example systemd[1]: backup.service: Failed with result 'exit-code'.".into())));
    let up = |n: &str, on, other| startup::StartupApp { id: format!("{n}.desktop"), name: n.into(), exec: format!("/usr/bin/{n}"), enabled: on, other_desktop: other, system: n.len().is_multiple_of(2), ..Default::default() };
    a.st.startup.job.value = Some(Ok(vec![up("syncthing", true, false), up("nextcloud", true, false), up("steam", false, false), up("gnome-keyring", true, true)]));
    a.st.startup.selected = Some("steam.desktop".into());
    let ses = |id: &str, user: &str, kind: &str, remote: &str, current| users::Session { id: id.into(), user: user.into(), uid: 1000, seat: if remote.is_empty() { "seat0" } else { "" }.into(), tty: "tty1".into(), class: "user".into(), remote: remote.into(), kind: kind.into(), since: "09:14".into(), current };
    a.st.sessions.job.value = Some(Ok(vec![ses("1", "sam", "wayland", "", true), ses("7", "alex", "ssh", "192.0.2.44", false)]));
    let con = |p: &str, port, ip: [u8; 4], rip: [u8; 4], rport, x: connections::Exposure| connections::Connection { proto: "TCP", local: IpAddr::V4(Ipv4Addr::from(ip)), local_port: port, remote: IpAddr::V4(Ipv4Addr::from(rip)), remote_port: rport, state: if rport == 0 { "Listening" } else { "Established" }, uid: 0, pid: (!p.is_empty()).then_some(1400), process: p.into(), exposure: x };
    use connections::Exposure::*;
    a.st.connections.job.value = Some(Ok(vec![
        con("syncthing", 22000, [0; 4], [0; 4], 0, Network),
        con("", 22, [0; 4], [0; 4], 0, Network),
        con("node", 5173, [127, 0, 0, 1], [0; 4], 0, Local),
        con("", 631, [127, 0, 0, 1], [0; 4], 0, Local),
        con("obs", 4455, [192, 0, 2, 20], [0; 4], 0, Lan),
        con("firefox", 51234, [192, 0, 2, 20], [198, 51, 100, 7], 443, None),
    ]));
    let app = |n: &str, d: &str, mb: u64, s, req: &[&str]| apps::App { id: n.to_lowercase(), name: n.into(), version: "4.2.1".into(), description: d.into(), size: Some(mb << 20), installed: String::new(), source: s, desktop: true, required_by: req.iter().map(|s| s.to_string()).collect() };
    a.st.apps.job.value = Some(Ok(vec![
        app("Blender", "3D creation suite", 1130, apps::Source::Pacman, &[]),
        app("Firefox", "Web browser", 265, apps::Source::Pacman, &[]),
        app("OBS Studio", "Recording and live streaming", 410, apps::Source::Flatpak, &[]),
        app("GIMP", "Image editor", 188, apps::Source::Flatpak, &[]),
        app("mpv", "Media player", 9, apps::Source::Pacman, &["celluloid"]),
    ]));
    a.st.apps.selected = Some("mpv".into());
    let dev = |n: &str, v: &str, c, d: &str| drivers::Device { address: "0000:03:00.0".into(), name: n.into(), vendor: v.into(), class: c, driver: d.into() };
    a.st.drivers.job.value = Some(Ok(drivers::Drivers {
        devices: vec![dev("Navi 32 [Radeon RX 7800 XT]", "AMD", "Display", "amdgpu"), dev("Wi-Fi 6E AX210", "Intel", "Network", "iwlwifi"), dev("Fingerprint reader", "Example", "Input", ""), dev("Host bridge", "AMD", "Bridge", "")],
        modules: vec![drivers::Module { name: "amdgpu".into(), size: 14 << 20, users: 22, used_by: String::new(), taint: String::new() }],
    }));
    a.st.bench.history = vec![report(1.08, T0), report(1.0, T0 - 9e5)];
    let videos = folder("Videos", 212.0, vec![folder("Raw footage", 140.0, vec![folder("July", 90.0, vec![]), folder("August", 50.0, vec![])]), folder("Exports", 72.0, vec![])]);
    let games = folder("Games", 164.0, vec![folder("Big Adventure", 98.0, vec![]), folder("Racer", 66.0, vec![])]);
    let mut kids = vec![videos, games, folder("Pictures", 61.0, vec![folder("2025", 40.0, vec![]), folder("2024", 21.0, vec![])]), folder(".cache", 22.0, vec![folder("builds", 14.0, vec![])]), folder("Documents", 9.0, vec![]), folder("Music", 31.0, vec![])];
    kids.push(Node { name: "disk-image.iso".into(), size: 6_200_000_000, files: 1, dir: false, children: vec![] });
    kids.sort_by_key(|k| std::cmp::Reverse(k.size));
    let size = kids.iter().map(|k| k.size).sum();
    a.st.disk.scan = Some(Arc::new(Scan { root: "/home/sam".into(), tree: Node { name: "sam".into(), size, files: 381_220, dir: true, children: kids }, largest: vec![("/home/sam/disk-image.iso".into(), 6_200_000_000)], denied: 3, seconds: 4.2, when: T0 }));
}

fn harness(size: Vec2, s: Settings, page: Page) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(size).with_max_steps(8).wgpu().build_eframe(move |cc| {
        let shared = Arc::new(Shared::default());
        for i in 0..130 {
            shared.publish(snapshot(i));
        }
        let mut a = App::with(&cc.egui_ctx, s, shared, None);
        fill(&mut a);
        a.open(page);
        a
    });
    h.run_steps(6);
    h
}

fn shot<A>(h: &mut Harness<A>, name: &str) {
    let img = h.render().expect("draws");
    // A blank picture means nothing was laid out.
    let first = *img.get_pixel(0, 0);
    assert!(img.pixels().filter(|p| **p != first).count() > 2000, "{name} is blank");
    if let Some(d) = std::env::var_os("TLIG_SHOTS") {
        let d = std::path::PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        img.save(d.join(format!("{name}.png"))).unwrap();
    }
}

fn dark() -> Settings {
    Settings { tint: Tint::Dark, language: "en".into(), ..Default::default() }
}

#[test]
fn every_page_draws() {
    for (p, name, _) in Page::ALL {
        let mut h = harness(vec2(1280.0, 840.0), dark(), p);
        h.get_all_by_label(name).next().expect(name);
        shot(&mut h, &format!("page-{}", name.to_lowercase().replace([' ', '&'], "-")));
    }
}

/// The smallest window with the largest text is where things break first.
#[test]
fn every_page_fits_a_small_window() {
    for (p, name, _) in Page::ALL {
        let mut h = harness(vec2(720.0, 480.0), Settings { text_size: if p == Page::Summary { 200 } else { 125 }, ..dark() }, p);
        shot(&mut h, &format!("small-{}", name.to_lowercase().replace([' ', '&'], "-")));
    }
}

#[test]
fn every_theme_draws() {
    for t in Tint::ALL {
        let mut h = harness(vec2(1280.0, 840.0), Settings { tint: t, ..Default::default() }, Page::Summary);
        shot(&mut h, &format!("tint-{}", t.name().to_lowercase().replace(' ', "-")));
    }
    let mut h = harness(vec2(1280.0, 840.0), Settings { high_contrast: true, ..dark() }, Page::Performance);
    shot(&mut h, "contrast");
}

/// A computer with no sensors, GPU or disks must say so, not show zeros.
#[test]
fn missing_hardware_draws_on_every_page() {
    for (p, name, _) in Page::ALL {
        let mut h = Harness::builder().with_size(vec2(1000.0, 700.0)).with_max_steps(8).wgpu().build_eframe(move |cc| {
            let shared = Arc::new(Shared::default());
            shared.publish(Snapshot { t: T0, generation: 1, ..Default::default() });
            let mut a = App::with(&cc.egui_ctx, dark(), shared, None);
            a.open(p);
            a
        });
        h.run_steps(4);
        shot(&mut h, &format!("empty-{}", name.to_lowercase().replace([' ', '&'], "-")));
    }
}

#[test]
fn every_skin_draws() {
    for k in tlig::ui::popout::skins().0 {
        let size = std::rc::Rc::new(std::cell::Cell::new(Vec2::ZERO));
        let got = size.clone();
        let s = Settings { skin: k.id.clone(), ..dark() };
        let mut h = Harness::builder().with_size(vec2(300.0, 420.0)).with_max_steps(8).wgpu().build_ui_state(
            |ui, p: &mut Option<Popout>| {
                let p = p.get_or_insert_with(|| {
                    let mut p = Popout::new(ui.ctx(), s.clone(), false);
                    p.now = Arc::new(snapshot(120));
                    p.hist = Arc::new((40..121).map(|i| Arc::new(snapshot(i))).collect());
                    p
                });
                got.set(p.show(ui));
            },
            None,
        );
        h.run_steps(4);
        assert!(size.get().y < 640.0, "{} is {size:?}", k.id);
        // The test window adds a margin that the real one does not have.
        h.set_size(size.get() + Vec2::splat(16.0));
        h.run_steps(4);
        shot(&mut h, &format!("skin-{}", k.id));
    }
}

#[test]
fn screensaver_draws() {
    let set = Settings::default();
    let p = tlig::ui::theme::Palette::new(&dark(), None);
    let mut h = Harness::builder().with_size(vec2(1280.0, 720.0)).with_max_steps(200).wgpu().build_ui_state(
        |ui, s: &mut Option<Saver>| match s {
            Some(s) => s.show(ui, &p, &snapshot(120), &set),
            // New fonts are ready one frame after they are set.
            None => {
                ui.ctx().set_fonts(tlig::ui::theme::fonts());
                *s = Some(Saver::default());
            }
        },
        None,
    );
    h.run_steps(120);
    shot(&mut h, "screensaver");
}

#[test]
fn ending_a_process_asks_first() {
    let mut h = harness(vec2(1280.0, 840.0), dark(), Page::Processes);
    h.state_mut().st.procs.select(ProcId { pid: 2100, start: 210_000 });
    h.run_steps(3);
    h.get_by_label("End").click();
    h.run_steps(3);
    assert!(h.state().confirm.is_some());
    shot(&mut h, "confirm");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().confirm.is_none());
}

#[test]
fn every_language_draws() {
    for (code, _) in tlig::i18n::LANGUAGES {
        for page in [Page::Summary, Page::Settings] {
            let mut h = harness(vec2(1280.0, 840.0), Settings { language: code.into(), ..dark() }, page);
            shot(&mut h, &format!("lang-{code}-{}", page.name().to_lowercase()));
        }
    }
}

#[test]
fn phone_page_draws() {
    let mut h = harness(vec2(1280.0, 840.0), dark(), Page::Phone);
    let a = h.state_mut();
    // Port 0 lets the system choose one that is free.
    let r = tlig::remote::Remote::start(a.shared.clone(), 0).expect("starts");
    r.open_pairing();
    a.settings.remote = true;
    a.remote = Some(r);
    h.run_steps(4);
    h.get_by_label("Paired devices");
    shot(&mut h, "phone-open");
}

#[test]
fn settings_show_the_channel() {
    for (name, size) in [("channel", vec2(1280.0, 840.0)), ("channel-small", vec2(720.0, 480.0))] {
        let mut h = harness(size, dark(), Page::Settings);
        h.run_steps(3);
        h.get_by_label("The Linux IT Guy on YouTube").scroll_to_me();
        h.run_steps(20);
        h.get_by_label("The Linux IT Guy logo");
        shot(&mut h, name);
    }
}
