//! Native Linux readings from /proc and /sys. Nothing here needs root.

pub mod apps;
pub mod connections;
pub mod gpu;
pub mod netdiag;
pub mod power;
pub mod procs;
pub mod services;
pub mod startup;
pub mod sysinfo;
pub mod users;
pub mod drivers;

use crate::model::*;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

pub fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_owned())
}

pub fn read_num<T: std::str::FromStr>(p: impl AsRef<Path>) -> Option<T> {
    read(p)?.parse().ok()
}

pub fn dir(p: impl AsRef<Path>) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Runs a program and returns its output, or a readable error.
pub fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { format!("{cmd} is not installed") } else { format!("{cmd}: {e}") })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if e.is_empty() { format!("{cmd} failed ({})", out.status) } else { e })
    }
}

/// "0-3,8" -> [0,1,2,3,8]
pub fn cpu_list(s: &str) -> Vec<usize> {
    let mut v = vec![];
    for part in s.trim().split(',') {
        match part.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    v.extend(a..=b.min(a + 65536));
                }
            }
            None => v.extend(part.parse::<usize>()),
        }
    }
    v
}

#[derive(Clone, Copy, Default)]
struct Ticks {
    total: u64,
    idle: u64,
    kernel: u64,
}

fn parse_ticks(line: &str) -> Option<Ticks> {
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 7 {
        return None;
    }
    // Guest time is already inside user time, so only the first eight count.
    Some(Ticks { total: v.iter().take(8).sum(), idle: v[3] + v[4], kernel: v[2] + v[5] + v[6] })
}

fn ticks_pct(a: Ticks, b: Ticks) -> Option<(f32, f32)> {
    let d = b.total.checked_sub(a.total).filter(|d| *d > 0)? as f32;
    let idle = b.idle.saturating_sub(a.idle) as f32;
    Some((((d - idle) / d * 100.0).clamp(0.0, 100.0), (b.kernel.saturating_sub(a.kernel) as f32 / d * 100.0).clamp(0.0, 100.0)))
}

pub struct Sampler {
    generation: u64,
    last: Option<Instant>,
    cpu: Vec<Ticks>,
    cpu_total: Ticks,
    ctx: u64,
    kinds: Vec<(CoreKind, u32)>,
    disks: HashMap<String, [u64; 6]>,
    nets: HashMap<String, (u64, u64)>,
    pages: Option<(u64, u64)>,
    procs: procs::ProcSampler,
    gpus: gpu::GpuSampler,
    power: power::PowerSampler,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            generation: 0,
            last: None,
            cpu: vec![],
            cpu_total: Ticks::default(),
            ctx: 0,
            kinds: vec![],
            disks: HashMap::new(),
            nets: HashMap::new(),
            pages: None,
            procs: procs::ProcSampler::new(),
            gpus: gpu::GpuSampler::new(),
            power: power::PowerSampler::new(),
        }
    }

    pub fn sample(&mut self, include_self: bool) -> Snapshot {
        let now = Instant::now();
        let dt = self.last.map(|l| (now - l).as_secs_f32()).filter(|d| *d > 0.01);
        self.last = Some(now);
        self.generation += 1;
        let (cpu, total_ticks) = self.sample_cpu(dt);
        let mut procs = self.procs.sample(dt, total_ticks);
        let mut s = Snapshot {
            t: crate::fmt::now(),
            generation: self.generation,
            cpu,
            mem: self.sample_mem(dt),
            pressure: pressure(),
            disks: self.sample_disks(dt),
            nets: self.sample_nets(dt),
            ..Default::default()
        };
        s.cpu.processes = procs.iter().filter(|p| !p.facts.kernel).count() as u32;
        s.cpu.threads = procs.iter().map(|p| p.threads).sum();
        (s.temps, s.fans) = sensors();
        s.gpus = self.gpus.sample(dt, &s.temps);
        s.npus = self.gpus.sample_npus(dt);
        s.power = self.power.sample(dt, &s.gpus);
        if !include_self {
            let me = std::process::id() as i32;
            procs.retain(|p| p.pid != me);
        }
        s.procs = procs;
        s
    }

    fn sample_cpu(&mut self, dt: Option<f32>) -> (Cpu, u64) {
        let mut cpu = Cpu::default();
        let stat = fs::read_to_string("/proc/stat").unwrap_or_default();
        let mut cores = vec![];
        let mut delta = 0;
        for line in stat.lines() {
            if line.starts_with("cpu ") {
                if let Some(t) = parse_ticks(line) {
                    if dt.is_some() && let Some((u, k)) = ticks_pct(self.cpu_total, t) {
                        cpu.usage = Some(u);
                        cpu.kernel = Some(k);
                    }
                    delta = t.total.saturating_sub(self.cpu_total.total);
                    self.cpu_total = t;
                }
            } else if let Some(rest) = line.strip_prefix("cpu") {
                let idx: usize = rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
                if let Some(t) = parse_ticks(line) {
                    cores.push((idx, t));
                }
            } else if let Some(n) = line.strip_prefix("ctxt ").and_then(|n| n.parse::<u64>().ok()) {
                if let Some(dt) = dt {
                    cpu.ctx_per_s = Some(n.saturating_sub(self.ctx) as f32 / dt);
                }
                self.ctx = n;
            }
        }
        if self.kinds.len() != cores.len() {
            self.kinds = core_kinds(&cores.iter().map(|c| c.0).collect::<Vec<_>>());
        }
        // The list shrinks or grows when a core is taken offline: start over then.
        let comparable = self.cpu.len() == cores.len() && dt.is_some();
        for (i, (idx, t)) in cores.iter().enumerate() {
            let (usage, kernel) = if comparable { ticks_pct(self.cpu[i], *t).unwrap_or((0.0, 0.0)) } else { (0.0, 0.0) };
            let mhz = read_num::<f32>(format!("/sys/devices/system/cpu/cpu{idx}/cpufreq/scaling_cur_freq")).map(|k| k / 1000.0);
            let (kind, node) = self.kinds[i];
            cpu.cores.push(Core { usage, kernel, mhz, kind, node });
        }
        self.cpu = cores.into_iter().map(|c| c.1).collect();
        let f: Vec<f32> = cpu.cores.iter().filter_map(|c| c.mhz).collect();
        cpu.mhz = (!f.is_empty()).then(|| f.iter().sum::<f32>() / f.len() as f32);
        cpu.max_mhz = read_num::<f32>("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").map(|k| k / 1000.0);
        cpu.load = read("/proc/loadavg").and_then(|l| {
            let v: Vec<f32> = l.split(' ').take(3).filter_map(|x| x.parse().ok()).collect();
            v.try_into().ok()
        });
        cpu.uptime = read("/proc/uptime").and_then(|u| u.split(' ').next()?.parse().ok()).unwrap_or(0.0);
        (cpu, delta)
    }

    fn sample_mem(&mut self, dt: Option<f32>) -> Memory {
        let text = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let m: HashMap<&str, u64> = text
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(':')?;
                Some((k, v.split_whitespace().next()?.parse::<u64>().ok()? * 1024))
            })
            .collect();
        let g = |k: &str| m.get(k).copied().unwrap_or(0);
        let mut mem = Memory {
            total: g("MemTotal"),
            available: g("MemAvailable"),
            used: g("MemTotal").saturating_sub(g("MemAvailable")),
            free: g("MemFree"),
            cached: g("Cached") + g("SReclaimable"),
            buffers: g("Buffers"),
            dirty: g("Dirty"),
            slab: g("Slab"),
            anon: g("AnonPages"),
            shared: g("Shmem"),
            committed: g("Committed_AS"),
            commit_limit: g("CommitLimit"),
            swap_total: g("SwapTotal"),
            swap_used: g("SwapTotal").saturating_sub(g("SwapFree")),
            ..Default::default()
        };
        let mut z = (m.get("Zswapped").copied().unwrap_or(0), m.get("Zswap").copied().unwrap_or(0));
        let mut has = z.0 > 0;
        for d in dir("/sys/block").iter().filter(|d| file_name(d).starts_with("zram")) {
            if let Some(s) = read(d.join("mm_stat")) {
                let v: Vec<u64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if v.len() > 2 {
                    z.0 += v[0];
                    z.1 += v[2];
                    has = true;
                }
            }
        }
        mem.compressed = has.then_some(z);
        let vm = fs::read_to_string("/proc/vmstat").unwrap_or_default();
        let get = |k: &str| vm.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(' ')?.parse::<u64>().ok());
        if let (Some(i), Some(o)) = (get("pgpgin"), get("pgpgout")) {
            if let (Some((pi, po)), Some(dt)) = (self.pages, dt) {
                mem.page_in_bps = Some(i.saturating_sub(pi) as f32 * 1024.0 / dt);
                mem.page_out_bps = Some(o.saturating_sub(po) as f32 * 1024.0 / dt);
            }
            self.pages = Some((i, o));
        }
        mem
    }

    fn sample_disks(&mut self, dt: Option<f32>) -> Vec<Disk> {
        let mut out = vec![];
        for d in dir("/sys/block") {
            let name = file_name(&d);
            // Only real drives: dm, md, loop, zram and optical sit on top of those or aren't storage.
            if !d.join("device").exists() || name.starts_with("sr") || name.starts_with("loop") {
                continue;
            }
            let Some(stat) = read(d.join("stat")) else { continue };
            let v: Vec<u64> = stat.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() < 11 || read_num::<u64>(d.join("size")).unwrap_or(0) == 0 {
                continue;
            }
            // reads, read sectors, read ms, writes, write sectors, busy ms
            let cur = [v[0], v[2], v[3] + v[7], v[4], v[6], v[9]];
            let mut disk = Disk { name: name.clone(), read_total: cur[1] * 512, write_total: cur[4] * 512, ..Default::default() };
            if let (Some(p), Some(dt)) = (self.disks.get(&name), dt) {
                let df = |i: usize| cur[i].saturating_sub(p[i]) as f32;
                disk.read_bps = Some(df(1) * 512.0 / dt);
                disk.write_bps = Some(df(4) * 512.0 / dt);
                disk.busy = Some((df(5) / (dt * 10.0)).clamp(0.0, 100.0));
                let ops = df(0) + df(3);
                disk.response_ms = (ops > 0.0).then(|| df(2) / ops);
            }
            self.disks.insert(name, cur);
            out.push(disk);
        }
        out
    }

    fn sample_nets(&mut self, dt: Option<f32>) -> Vec<Net> {
        let text = fs::read_to_string("/proc/net/dev").unwrap_or_default();
        let mut out = vec![];
        for line in text.lines().skip(2) {
            let Some((name, rest)) = line.split_once(':') else { continue };
            let name = name.trim().to_owned();
            if name == "lo" {
                continue;
            }
            let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() < 9 {
                continue;
            }
            let (rx, tx) = (v[0], v[8]);
            let mut n = Net {
                physical: Path::new(&format!("/sys/class/net/{name}/device")).exists(),
                name: name.clone(),
                rx_total: rx,
                tx_total: tx,
                ..Default::default()
            };
            if let (Some((pr, pt)), Some(dt)) = (self.nets.get(&name), dt) {
                n.rx_bps = Some(rx.saturating_sub(*pr) as f32 / dt);
                n.tx_bps = Some(tx.saturating_sub(*pt) as f32 / dt);
            }
            self.nets.insert(name, (rx, tx));
            out.push(n);
        }
        out.sort_by_key(|n| (!n.physical, n.name.clone()));
        out
    }
}

fn core_kinds(cpus: &[usize]) -> Vec<(CoreKind, u32)> {
    let list = |p: &str| read(p).map(|s| cpu_list(&s)).unwrap_or_default();
    let (p, e) = (list("/sys/devices/cpu_core/cpus"), list("/sys/devices/cpu_atom/cpus"));
    // ARM (and hybrid AMD) describe cores by relative capacity instead.
    let cap: Vec<Option<u32>> = cpus.iter().map(|c| read_num(format!("/sys/devices/system/cpu/cpu{c}/cpu_capacity"))).collect();
    let max = cap.iter().flatten().max().copied();
    let min = cap.iter().flatten().min().copied();
    let mut nodes = HashMap::new();
    for d in dir("/sys/devices/system/node") {
        if let Some(n) = file_name(&d).strip_prefix("node").and_then(|n| n.parse::<u32>().ok()) {
            for c in list(&format!("{}/cpulist", d.display())) {
                nodes.insert(c, n);
            }
        }
    }
    cpus.iter()
        .zip(cap)
        .map(|(c, cap)| {
            let kind = if e.contains(c) {
                CoreKind::Efficiency
            } else if p.contains(c) && !e.is_empty() {
                CoreKind::Performance
            } else {
                match (cap, max, min) {
                    (Some(c), Some(max), Some(min)) if (min as f32) < max as f32 * 0.8 => {
                        if c as f32 >= max as f32 * 0.8 { CoreKind::Performance } else { CoreKind::Efficiency }
                    }
                    _ => CoreKind::Standard,
                }
            };
            (kind, nodes.get(c).copied().unwrap_or(0))
        })
        .collect()
}

fn pressure() -> Option<Pressure> {
    let avg = |k: &str| -> Option<f32> {
        let s = read(format!("/proc/pressure/{k}"))?;
        s.lines().next()?.split_whitespace().find_map(|w| w.strip_prefix("avg10=")?.parse().ok())
    };
    Some(Pressure { cpu: avg("cpu")?, memory: avg("memory")?, io: avg("io")? })
}

fn sensors() -> (Vec<Temp>, Vec<Fan>) {
    let (mut temps, mut fans) = (vec![], vec![]);
    for h in dir("/sys/class/hwmon") {
        let chip = read(h.join("name")).unwrap_or_default();
        let is_cpu = matches!(chip.as_str(), "k10temp" | "zenpower" | "coretemp" | "cpu_thermal" | "cputhermal" | "scpi_sensors");
        for f in dir(&h) {
            let name = file_name(&f);
            let Some(base) = name.strip_suffix("_input") else { continue };
            let label = read(h.join(format!("{base}_label")));
            if base.starts_with("temp") {
                // Drivers report nonsense for unconnected sensors; those aren't measurements.
                let Some(c) = read_num::<f32>(&f).map(|v| v / 1000.0).filter(|c| *c > -40.0 && *c < 200.0 && *c != 0.0) else { continue };
                temps.push(Temp {
                    chip: chip.clone(),
                    label: label.unwrap_or_else(|| if base == "temp1" { chip.clone() } else { format!("{chip} {}", &base[4..]) }),
                    celsius: c,
                    critical: read_num::<f32>(h.join(format!("{base}_crit"))).map(|v| v / 1000.0).filter(|c| *c > 30.0 && *c < 200.0),
                    cpu: is_cpu,
                });
            } else if base.starts_with("fan") && let Some(rpm) = read_num::<f32>(&f) {
                fans.push(Fan { label: label.unwrap_or_else(|| format!("{chip} {base}")), rpm });
            }
        }
    }
    if !temps.iter().any(|t| t.cpu) {
        for z in dir("/sys/class/thermal").iter().filter(|z| file_name(z).starts_with("thermal_zone")) {
            let kind = read(z.join("type")).unwrap_or_default();
            if (kind.contains("cpu") || kind == "x86_pkg_temp" || kind == "soc-thermal")
                && let Some(c) = read_num::<f32>(z.join("temp")).map(|v| v / 1000.0).filter(|c| *c > 0.0 && *c < 200.0)
            {
                temps.push(Temp { chip: "thermal".into(), label: kind, celsius: c, critical: None, cpu: true });
            }
        }
    }
    (temps, fans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_lists() {
        assert_eq!(cpu_list("0-3,8\n"), [0, 1, 2, 3, 8]);
        assert!(cpu_list("").is_empty());
    }

    #[test]
    fn usage_from_ticks() {
        let a = parse_ticks("cpu 100 0 50 800 50 0 0 0 0 0").unwrap();
        let b = parse_ticks("cpu 150 0 75 850 75 0 0 0 0 0").unwrap();
        let (u, k) = ticks_pct(a, b).unwrap();
        assert!((u - 50.0).abs() < 0.1, "{u}");
        assert!((k - 16.66).abs() < 0.1, "{k}");
        assert!(ticks_pct(b, b).is_none());
    }

    #[test]
    fn samples_this_machine() {
        let mut s = Sampler::new();
        assert_eq!(s.sample(true).cpu.usage, None, "nothing to compare with yet");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let snap = s.sample(true);
        assert!(snap.cpu.usage.is_some());
        assert!(snap.mem.total > snap.mem.used && snap.mem.used > 0);
        let me = snap.procs.iter().find(|p| p.pid == std::process::id() as i32).expect("own process");
        assert!(me.mem > 0 && me.start > 0);
        assert!(me.read_bps.get().is_some(), "own I/O is readable");
    }
}
