//! The benchmarks. Every test measures work done per second (or time per
//! access), repeats several rounds and reports the median, with the spread.
//! docs/benchmarks.md explains each one and how scores are worked out.

use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::fs::File;
use std::hint::black_box;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Group {
    CpuSingle,
    CpuMulti,
    Memory,
    Disk,
    Gpu,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::CpuSingle, Group::CpuMulti, Group::Memory, Group::Disk, Group::Gpu];
    pub fn name(self) -> &'static str {
        match self {
            Group::CpuSingle => "CPU, one core",
            Group::CpuMulti => "CPU, all cores",
            Group::Memory => "Memory",
            Group::Disk => "Disk",
            Group::Gpu => "Graphics",
        }
    }
}

pub struct Test {
    pub id: &'static str,
    pub group: Group,
    pub name: &'static str,
    pub unit: &'static str,
    /// This result scores 1000 points.
    pub reference: f64,
    pub lower_is_better: bool,
}

const fn t(id: &'static str, group: Group, name: &'static str, unit: &'static str, reference: f64) -> Test {
    Test { id, group, name, unit, reference, lower_is_better: false }
}

use Group::*;
/// Measured on a 2022 eight-core mobile processor with an NVMe drive. Fixed for
/// good from the first release: changing one would make old results lie.
pub const TESTS: [Test; 18] = [
    t("cpu1.int", CpuSingle, "Integer (prime sieve)", "Mnum/s", 3600.0),
    t("cpu1.float", CpuSingle, "Floating point (n-body)", "Msteps/s", 27.0),
    t("cpu1.hash", CpuSingle, "Hashing (SHA-256)", "MB/s", 2200.0),
    t("cpu1.zip", CpuSingle, "Compression (Deflate)", "MB/s", 23.0),
    t("cpuN.int", CpuMulti, "Integer (prime sieve)", "Mnum/s", 26500.0),
    t("cpuN.float", CpuMulti, "Floating point (n-body)", "Msteps/s", 210.0),
    t("cpuN.hash", CpuMulti, "Hashing (SHA-256)", "MB/s", 31000.0),
    t("cpuN.zip", CpuMulti, "Compression (Deflate)", "MB/s", 210.0),
    t("mem.read", Memory, "Read", "GB/s", 40.0),
    t("mem.write", Memory, "Write", "GB/s", 20.0),
    t("mem.copy", Memory, "Copy", "GB/s", 21.0),
    Test { id: "mem.latency", group: Memory, name: "Latency (random access)", unit: "ns", reference: 133.0, lower_is_better: true },
    t("disk.write", Disk, "Sequential write", "MB/s", 3400.0),
    t("disk.read", Disk, "Sequential read", "MB/s", 3700.0),
    // Reads first: random writes leave the file in pieces and the drive busy tidying up.
    t("disk.randread", Disk, "Random read, 4 KB", "IOPS", 19000.0),
    t("disk.randwrite", Disk, "Random write, 4 KB", "IOPS", 34000.0),
    t("gpu.flops", Gpu, "Compute (32-bit float)", "GFLOPS", 3300.0),
    t("gpu.copy", Gpu, "Memory copy", "GB/s", 39.0),
];

pub fn test(id: &str) -> Option<&'static Test> {
    TESTS.iter().find(|t| t.id == id)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Measurement {
    pub id: String,
    pub value: Option<f64>,
    /// Half the gap between the best and worst round, in percent of the median.
    pub spread: f64,
    pub note: String,
}

impl Measurement {
    pub fn score(&self) -> Option<f64> {
        let (t, v) = (test(&self.id)?, self.value.filter(|v| *v > 0.0)?);
        Some(if t.lower_is_better { t.reference / v } else { v / t.reference } * 1000.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Report {
    pub when: f64,
    pub version: String,
    pub cpu: String,
    pub gpu: String,
    pub disk: String,
    /// Conditions that change results, such as the power profile.
    pub conditions: String,
    pub results: Vec<Measurement>,
}

/// Geometric mean: no single test can dominate the score.
fn geomean(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, s) = v.fold((0, 0.0), |(n, s), x| (n + 1, s + x.ln()));
    (n > 0).then(|| (s / n as f64).exp())
}

impl Report {
    pub fn group_score(&self, g: Group) -> Option<f64> {
        geomean(self.results.iter().filter(|m| test(&m.id).is_some_and(|t| t.group == g)).filter_map(Measurement::score))
    }
    /// Only when all five parts ran, so totals are always comparable.
    pub fn total(&self) -> Option<f64> {
        let v: Vec<f64> = Group::ALL.iter().filter_map(|g| self.group_score(*g)).collect();
        (v.len() == Group::ALL.len()).then(|| geomean(v.into_iter())).flatten()
    }
    pub fn csv(&self) -> String {
        let mut s = String::from("part,test,value,unit,spread_percent,score,note\n");
        for m in &self.results {
            if let Some(t) = test(&m.id) {
                let n = |v: Option<f64>| v.map(|v| format!("{v:.2}")).unwrap_or_default();
                s += &format!("\"{}\",\"{}\",{},{},{:.1},{},\"{}\"\n", t.group.name(), t.name, n(m.value), t.unit, m.spread, n(m.score()), m.note.replace('"', "'"));
            }
        }
        s
    }
}

fn store() -> PathBuf {
    crate::paths::data().join("benchmarks.json")
}
pub fn history() -> Vec<Report> {
    std::fs::read(store()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save_history(h: &[Report]) -> Result<(), String> {
    let b = serde_json::to_vec_pretty(h).map_err(|e| e.to_string())?;
    crate::paths::write_atomic(&store(), &b).map_err(|e| format!("Couldn't save the results: {e}"))
}

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub now: Mutex<String>,
    pub results: Mutex<Vec<Measurement>>,
}

#[derive(Clone)]
pub struct Options {
    pub groups: Vec<Group>,
    pub folder: PathBuf,
    pub disk_bytes: u64,
    /// Length of one round.
    pub round: Duration,
    pub rounds: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { groups: Group::ALL.to_vec(), folder: crate::paths::cache(), disk_bytes: 1 << 30, round: Duration::from_millis(500), rounds: 5 }
    }
}

type Res = Result<(Vec<f64>, String), String>;

/// None when cancelled.
pub fn run(o: &Options, p: &Progress) -> Option<Report> {
    let tests: Vec<&Test> = TESTS.iter().filter(|t| o.groups.contains(&t.group)).collect();
    p.total.store(tests.len() as u64, Relaxed);
    let mut gpu = None;
    let mut disk = None;
    let mut r = Report { when: crate::fmt::now(), version: env!("CARGO_PKG_VERSION").into(), ..Default::default() };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    for t in tests {
        if p.cancel.load(Relaxed) {
            return None;
        }
        *crate::engine::lock(&p.now) = format!("{}: {}", t.group.name(), t.name);
        let n = if t.id.starts_with("cpuN") { threads } else { 1 };
        let work = t.id.split('.').nth(1).unwrap_or("");
        let res: Res = match t.group {
            CpuSingle | CpuMulti => Ok((cpu(work, n, o, p), String::new())),
            Memory => Ok((memory(work, threads, o, p), String::new())),
            Disk => {
                if disk.is_none() {
                    disk = Some(DiskTest::new(&o.folder, o.disk_bytes));
                }
                match disk.as_mut().unwrap() {
                    Ok(d) => d.run(work, p),
                    Err(e) => Err(e.clone()),
                }
            }
            Gpu => {
                if gpu.is_none() {
                    gpu = Some(GpuTest::new());
                }
                match gpu.as_ref().unwrap() {
                    Ok(g) => {
                        r.gpu = g.name.clone();
                        g.run(work, o, p)
                    }
                    Err(e) => Err(e.clone()),
                }
            }
        };
        if p.cancel.load(Relaxed) {
            return None;
        }
        let m = match res {
            Ok((v, note)) => summarize(t.id, v, note),
            Err(e) => Measurement { id: t.id.into(), value: None, spread: 0.0, note: e },
        };
        r.results.push(m.clone());
        crate::engine::lock(&p.results).push(m);
        p.done.fetch_add(1, Relaxed);
    }
    Some(r)
}

fn summarize(id: &str, mut v: Vec<f64>, note: String) -> Measurement {
    v.retain(|x| x.is_finite() && *x > 0.0);
    v.sort_by(f64::total_cmp);
    let value = (!v.is_empty()).then(|| if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 });
    let spread = value.map_or(0.0, |m| (v[v.len() - 1] - v[0]) / 2.0 / m * 100.0);
    Measurement { id: id.into(), value, spread, note }
}

/// Runs `make()` on n threads at once. Each returned closure does one unit of
/// work; the result is units per second across all threads, for each round.
fn throughput<W: FnMut()>(n: usize, o: &Options, p: &Progress, make: impl Fn(usize) -> W + Sync) -> Vec<f64> {
    let gate = std::sync::Barrier::new(n);
    let rates = Mutex::new(vec![0.0; o.rounds]);
    std::thread::scope(|s| {
        for i in 0..n {
            let (gate, rates, make) = (&gate, &rates, &make);
            s.spawn(move || {
                let mut w = make(i);
                w(); // Warm up caches and clock speed.
                for r in 0..o.rounds {
                    gate.wait();
                    let start = Instant::now();
                    let mut units = 0u64;
                    while start.elapsed() < o.round && !p.cancel.load(Relaxed) {
                        w();
                        units += 1;
                    }
                    let rate = units as f64 / start.elapsed().as_secs_f64();
                    rates.lock().unwrap()[r] += rate;
                }
            });
        }
    });
    rates.into_inner().unwrap()
}

fn cpu(work: &str, n: usize, o: &Options, p: &Progress) -> Vec<f64> {
    let scale = |v: Vec<f64>, k: f64| v.into_iter().map(|x| x * k).collect();
    match work {
        "int" => {
            const N: usize = 1 << 18;
            let v = throughput(n, o, p, |_| {
                let mut sieve = vec![0u8; N / 2];
                move || {
                    black_box(primes(&mut sieve));
                }
            });
            scale(v, N as f64 / 1e6)
        }
        "float" => {
            let v = throughput(n, o, p, |_| {
                let mut b = bodies();
                move || {
                    for _ in 0..1000 {
                        nbody(&mut b);
                    }
                    black_box(&b);
                }
            });
            scale(v, 1000.0 / 1e6)
        }
        "hash" => {
            const N: usize = 1 << 18;
            let v = throughput(n, o, p, |i| {
                let data = noise(N, i as u64);
                move || {
                    black_box(sha2::Sha256::digest(black_box(&data)));
                }
            });
            scale(v, N as f64 / 1e6)
        }
        _ => {
            const N: usize = 1 << 17;
            let v = throughput(n, o, p, |i| {
                let data = text(N, i as u64);
                move || {
                    let mut e = flate2::write::DeflateEncoder::new(Vec::with_capacity(N / 2), flate2::Compression::default());
                    let _ = e.write_all(black_box(&data));
                    black_box(e.finish().ok());
                }
            });
            scale(v, N as f64 / 1e6)
        }
    }
}

/// Odd-only sieve of Eratosthenes; returns how many primes it found.
fn primes(sieve: &mut [u8]) -> usize {
    sieve.fill(1);
    let n = sieve.len() * 2;
    let mut i = 3;
    while i * i < n {
        if sieve[i / 2] == 1 {
            let mut j = i * i / 2;
            while j < sieve.len() {
                sieve[j] = 0;
                j += i;
            }
        }
        i += 2;
    }
    sieve.iter().map(|s| *s as usize).sum() // Index 0 stands for 2.
}

type Body = [f64; 7];
/// Sun and the four giant planets: x y z vx vy vz mass.
fn bodies() -> [Body; 5] {
    let (m, d) = (4.0 * std::f64::consts::PI * std::f64::consts::PI, 365.24);
    let b = |x, y, z, vx: f64, vy: f64, vz: f64, k: f64| [x, y, z, vx * d, vy * d, vz * d, k * m];
    [
        b(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0),
        b(4.8414, -1.1603, -0.1036, 0.00166, 0.0077, -0.000069, 0.000955),
        b(8.3434, 4.1248, -0.4035, -0.00277, 0.005, 0.000023, 0.000286),
        b(12.8944, -15.1112, -0.2233, 0.00296, 0.00238, -0.00003, 0.0000437),
        b(15.3797, -25.9193, 0.1793, 0.00268, 0.00163, -0.000095, 0.0000515),
    ]
}

fn nbody(b: &mut [Body; 5]) {
    const DT: f64 = 0.001;
    for i in 0..5 {
        for j in i + 1..5 {
            let d = [b[i][0] - b[j][0], b[i][1] - b[j][1], b[i][2] - b[j][2]];
            let r2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + 1e-9;
            let mag = DT / (r2 * r2.sqrt());
            let (mi, mj) = (b[i][6] * mag, b[j][6] * mag);
            for k in 0..3 {
                b[i][k + 3] -= d[k] * mj;
                b[j][k + 3] += d[k] * mi;
            }
        }
    }
    for p in b {
        for k in 0..3 {
            p[k] += DT * p[k + 3];
        }
    }
}

fn next(s: &mut u64) -> u64 {
    // xorshift64*
    *s ^= *s >> 12;
    *s ^= *s << 25;
    *s ^= *s >> 27;
    s.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v = Vec::with_capacity(n + 8);
    while v.len() < n {
        v.extend(next(&mut s).to_le_bytes());
    }
    v.truncate(n);
    v
}

/// Words in random order: compresses about as well as real text.
fn text(n: usize, seed: u64) -> Vec<u8> {
    const W: [&str; 24] = [
        "linux ", "kernel ", "driver ", "the ", "a ", "of ", "process ", "memory ", "scheduler ", "and ", "to ", "in ", "system ", "benchmark ", "file ", "0x7f", "1024 ", "\n", "return ", "struct ", "network ", "if ", "graph ", "is ",
    ];
    let mut s = seed + 77;
    let mut v = Vec::with_capacity(n + 16);
    while v.len() < n {
        v.extend(W[(next(&mut s) >> 32) as usize % W.len()].as_bytes());
    }
    v.truncate(n);
    v
}

fn memory(work: &str, threads: usize, o: &Options, p: &Progress) -> Vec<f64> {
    if work == "latency" {
        return latency(o, p);
    }
    // Far bigger than any cache, split between threads.
    const TOTAL: usize = 512 << 20;
    let n = threads.min(8);
    let words = TOTAL / n / 8;
    let v = throughput(n, o, p, |i| {
        // Touched here, so NUMA machines give each thread its own nearby memory.
        let mut a = vec![i as u64 + 1; words];
        let mut b = if work == "copy" { vec![1u64; words] } else { vec![] };
        let mut k = 0u64;
        move || match work {
            "read" => {
                // Eight sums at once, so the adder isn't the limit.
                let mut s = [0u64; 8];
                for c in black_box(&a[..]).as_chunks::<8>().0 {
                    for j in 0..8 {
                        s[j] = s[j].wrapping_add(c[j]);
                    }
                }
                black_box(s);
            }
            "write" => {
                k += 1;
                a.fill(black_box(k));
                black_box(&a);
            }
            _ => {
                b.copy_from_slice(black_box(&a));
                std::mem::swap(&mut a, &mut b);
                black_box(&b);
            }
        }
    });
    v.into_iter().map(|x| x * (words * 8) as f64 / 1e9).collect()
}

/// Follows a random chain through 256 MB, so no prefetcher can guess ahead.
fn latency(o: &Options, p: &Progress) -> Vec<f64> {
    const LINE: usize = 16; // u32s per 64-byte cache line
    const LINES: usize = (256 << 20) / 64;
    let mut order: Vec<u32> = (0..LINES as u32).collect();
    let mut s = 12345u64;
    for i in (1..LINES).rev() {
        order.swap(i, (next(&mut s) % (i as u64 + 1)) as usize);
    }
    let mut chain = vec![0u32; LINES * LINE];
    for w in 0..LINES {
        chain[order[w] as usize * LINE] = order[(w + 1) % LINES] * LINE as u32;
    }
    drop(order);
    const HOPS: usize = 100_000;
    let v = throughput(1, o, p, |_| {
        let (chain, mut at) = (&chain, 0u32);
        move || {
            for _ in 0..HOPS {
                at = chain[at as usize];
            }
            black_box(at);
        }
    });
    v.into_iter().filter(|r| *r > 0.0).map(|r| 1e9 / (r * HOPS as f64)).collect()
}

/// Page-aligned memory, which direct disk access requires.
struct Aligned(Vec<u8>, usize);
impl Aligned {
    fn new(n: usize) -> Self {
        let v = noise(n + 4096, 99);
        let off = v.as_ptr().align_offset(4096);
        Self(v, off)
    }
    fn get(&mut self, n: usize) -> &mut [u8] {
        &mut self.0[self.1..self.1 + n]
    }
}

struct DiskTest {
    file: File,
    path: PathBuf,
    size: u64,
    direct: bool,
    written: bool,
}

const BLOCK: usize = 4 << 20;

impl DiskTest {
    fn new(folder: &Path, size: u64) -> Result<Self, String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't use {}: {e}", folder.display()))?;
        let (free, _) = crate::diskspace::free_space(folder).ok_or("Couldn't check the free space.")?;
        if free < size * 2 {
            return Err(format!("Needs {} free in {}.", crate::fmt::bytes(size * 2), folder.display()));
        }
        let path = folder.join(format!(".tlig-disk-test-{}", std::process::id()));
        let open = |flags| std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).custom_flags(flags).open(&path);
        // Direct access skips the page cache, but tmpfs and some others don't have it.
        let (file, direct) = match open(libc::O_DIRECT) {
            Ok(f) => (f, true),
            Err(_) => (open(0).map_err(|e| format!("Couldn't write to {}: {e}", folder.display()))?, false),
        };
        Ok(Self { file, path, size, direct, written: false })
    }

    /// Makes sure reads come from the drive even where direct access falls back to the cache.
    fn drop_cache(&self) {
        let _ = self.file.sync_all();
        unsafe {
            libc::posix_fadvise(self.file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
    }

    fn run(&mut self, work: &str, p: &Progress) -> Res {
        let err = |e: std::io::Error| format!("Disk error: {e}");
        let mut buf = Aligned::new(BLOCK);
        let note = if self.direct { "" } else { "This filesystem has no direct access, so caching may help the result." };
        let blocks = self.size / BLOCK as u64;
        let mut rates = vec![];
        if work != "write" && !self.written {
            return Err("The write test has to finish first.".into());
        }
        match work {
            "write" | "read" => {
                // One pass over the file, in four timed parts.
                self.drop_cache();
                for part in 0..4u64 {
                    let start = Instant::now();
                    let (a, b) = (blocks * part / 4, blocks * (part + 1) / 4);
                    for i in a..b {
                        if p.cancel.load(Relaxed) {
                            return Ok((vec![], String::new()));
                        }
                        let b = buf.get(BLOCK);
                        if work == "write" {
                            b[..8].copy_from_slice(&i.to_le_bytes());
                            self.file.write_all_at(b, i * BLOCK as u64).map_err(err)?;
                        } else {
                            self.file.read_exact_at(b, i * BLOCK as u64).map_err(err)?;
                        }
                    }
                    if work == "write" {
                        self.file.sync_data().map_err(err)?;
                    }
                    rates.push(((b - a) * BLOCK as u64) as f64 / 1e6 / start.elapsed().as_secs_f64());
                }
                self.written |= work == "write";
            }
            _ => {
                self.drop_cache();
                unsafe {
                    libc::posix_fadvise(self.file.as_raw_fd(), 0, 0, libc::POSIX_FADV_RANDOM);
                }
                let pages = self.size / 4096;
                // An odd step through a power-of-two range visits every page once: nothing is read twice.
                let range = 1u64 << pages.ilog2();
                let mut at = 7u64;
                for _ in 0..4 {
                    let start = Instant::now();
                    let mut n = 0;
                    while start.elapsed() < Duration::from_millis(600) && !p.cancel.load(Relaxed) {
                        for _ in 0..16 {
                            at = (at.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) & (range - 1);
                            let b = buf.get(4096);
                            if work == "randwrite" {
                                b[..8].copy_from_slice(&at.to_le_bytes());
                                self.file.write_all_at(b, at * 4096).map_err(err)?;
                            } else {
                                self.file.read_exact_at(b, at * 4096).map_err(err)?;
                            }
                            n += 1;
                        }
                    }
                    if work == "randwrite" {
                        self.file.sync_data().map_err(err)?;
                    }
                    rates.push(n as f64 / start.elapsed().as_secs_f64());
                }
            }
        }
        Ok((rates, note.into()))
    }
}

impl Drop for DiskTest {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct GpuTest {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
    software: bool,
}

/// 64 invocations per group, each doing `loops` x 8 fused multiply-adds on vec4s.
const SHADER: &str = r"
struct Params { loops: u32, a: u32, b: u32, c: u32 }
@group(0) @binding(0) var<storage, read_write> out: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> p: Params;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    var x = vec4<f32>(f32(id.x)) * 0.001 + vec4<f32>(0.1, 0.2, 0.3, 0.4);
    var y = x + vec4<f32>(0.5);
    let k = vec4<f32>(0.999);
    for (var i = 0u; i < p.loops; i++) {
        x = fma(x, k, y); y = fma(y, k, -x);
        x = fma(x, k, y); y = fma(y, k, -x);
        x = fma(x, k, y); y = fma(y, k, -x);
        x = fma(x, k, y); y = fma(y, k, -x);
    }
    out[id.x % arrayLength(&out)] = x + y;
}";
const GROUPS: u32 = 16384;

impl GpuTest {
    fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let a = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() }))
            .map_err(|_| "No Vulkan graphics driver was found.".to_owned())?;
        let info = a.get_info();
        let (device, queue) = pollster::block_on(a.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| format!("Couldn't open the GPU: {e}"))?;
        Ok(Self { device, queue, name: info.name, software: info.device_type == wgpu::DeviceType::Cpu })
    }

    fn wait(&self) -> Result<(), String> {
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(Duration::from_secs(20)) }).map(|_| ()).map_err(|e| format!("The GPU stopped responding: {e}"))
    }

    fn buffer(&self, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
    }

    /// Finds an amount of work that takes about 0.3 s, then times it.
    fn timed(&self, rounds: usize, p: &Progress, mut go: impl FnMut(u32) -> f64) -> Result<Vec<f64>, String> {
        let mut amount = 1u32;
        let mut out = vec![];
        while out.len() < rounds && !p.cancel.load(Relaxed) {
            let start = Instant::now();
            let work = go(amount);
            self.wait()?;
            let s = start.elapsed().as_secs_f64();
            if s < 0.2 && amount < 1 << 20 {
                // Small steps: one job that runs for seconds would freeze the desktop.
                amount = ((amount as f64 * (0.3 / s.max(1e-4)).clamp(1.2, 4.0)).ceil()) as u32;
                continue;
            }
            out.push(work / s);
        }
        Ok(out)
    }

    fn run(&self, work: &str, o: &Options, p: &Progress) -> Res {
        use wgpu::BufferUsages as U;
        let note = if self.software { "No GPU driver: this ran on the processor.".to_owned() } else { String::new() };
        if work == "copy" {
            const N: u64 = 128 << 20;
            let (a, b) = (self.buffer(N, U::COPY_SRC | U::COPY_DST), self.buffer(N, U::COPY_SRC | U::COPY_DST));
            let v = self.timed(o.rounds, p, |n| {
                let mut e = self.device.create_command_encoder(&Default::default());
                for i in 0..n {
                    let (s, d) = if i % 2 == 0 { (&a, &b) } else { (&b, &a) };
                    e.copy_buffer_to_buffer(s, 0, d, 0, N);
                }
                self.queue.submit([e.finish()]);
                n as f64 * N as f64 / 1e9
            })?;
            return Ok((v, note));
        }
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pipe = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        let (out, params) = (self.buffer(1 << 20, U::STORAGE), self.buffer(16, U::UNIFORM | U::COPY_DST));
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: out.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() }],
        });
        const LOOPS: u32 = 256;
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&LOOPS.to_le_bytes());
        self.queue.write_buffer(&params, 0, &bytes);
        let v = self.timed(o.rounds, p, |n| {
            let mut e = self.device.create_command_encoder(&Default::default());
            {
                let mut c = e.begin_compute_pass(&Default::default());
                c.set_pipeline(&pipe);
                c.set_bind_group(0, &bind, &[]);
                for _ in 0..n {
                    c.dispatch_workgroups(GROUPS, 1, 1);
                }
            }
            self.queue.submit([e.finish()]);
            // 8 FMAs x 4 lanes x 2 operations each
            n as f64 * GROUPS as f64 * 64.0 * LOOPS as f64 * 64.0 / 1e9
        })?;
        Ok((v, note))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workloads_compute_the_right_answer() {
        assert_eq!(primes(&mut [0; 50]), 25, "primes below 100");
        assert_eq!(primes(&mut vec![0; 500_000]), 78498, "primes below a million");
        let energy = |b: &[Body; 5]| -> f64 {
            let mut e = 0.0;
            for i in 0..5 {
                e += 0.5 * b[i][6] * (b[i][3].powi(2) + b[i][4].powi(2) + b[i][5].powi(2));
                for j in i + 1..5 {
                    e -= b[i][6] * b[j][6] / ((b[i][0] - b[j][0]).powi(2) + (b[i][1] - b[j][1]).powi(2) + (b[i][2] - b[j][2]).powi(2)).sqrt();
                }
            }
            e
        };
        let mut b = bodies();
        let before = energy(&b);
        for _ in 0..10_000 {
            nbody(&mut b);
        }
        assert!(((energy(&b) - before) / before).abs() < 1e-3, "energy is conserved");
    }

    #[test]
    fn scoring() {
        let m = |id: &str, v| Measurement { id: id.into(), value: Some(v), spread: 0.0, note: String::new() };
        assert_eq!(m("mem.read", 80.0).score(), Some(2000.0));
        assert_eq!(m("mem.latency", 66.5).score(), Some(2000.0), "half the latency is twice the score");
        let mut r = Report { results: vec![m("mem.read", 80.0), m("mem.latency", 266.0)], ..Default::default() };
        assert!((r.group_score(Memory).unwrap() - 1000.0).abs() < 1e-6);
        assert_eq!(r.total(), None, "parts are missing");
        r.results = TESTS.iter().map(|t| m(t.id, t.reference)).collect();
        assert!((r.total().unwrap() - 1000.0).abs() < 1e-6);
        assert_eq!(summarize("mem.read", vec![3.0, 1.0, 2.0], String::new()).value, Some(2.0));
        assert_eq!(summarize("mem.read", vec![], String::new()).score(), None);
    }

    #[test]
    fn quick_run_of_everything() {
        let folder = std::env::temp_dir().join(format!("tlig-bench-{}", std::process::id()));
        let o = Options { folder: folder.clone(), disk_bytes: 32 << 20, round: Duration::from_millis(20), rounds: 2, ..Default::default() };
        let p = Progress::default();
        let r = run(&o, &p).unwrap();
        assert_eq!(r.results.len(), TESTS.len());
        for m in r.results.iter().filter(|m| !m.id.starts_with("gpu")) {
            assert!(m.value.is_some_and(|v| v > 0.0), "{m:?}");
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "the test file is removed");
        std::fs::remove_dir_all(folder).unwrap();
        assert!(r.csv().lines().count() == TESTS.len() + 1);
        p.cancel.store(true, Relaxed);
        assert!(run(&o, &p).is_none());
    }
}
