//! The data every page, recording and remote view is built from.
//!
//! Rule: a value that was not measured is never shown as zero. Anything a
//! machine might not provide is a [`Reading`], which says why it is missing.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Reading<T> {
    Ok(T),
    /// The hardware or driver doesn't offer this.
    #[default]
    Unsupported,
    /// It exists, but this user can't read it. Holds the path or reason.
    Denied(String),
    /// Needs two samples; the first hasn't been compared yet.
    Pending,
}

impl<T: Copy> Reading<T> {
    pub fn get(&self) -> Option<T> {
        match self {
            Reading::Ok(v) => Some(*v),
            _ => None,
        }
    }
}

impl<T> Reading<T> {
    pub fn from_opt(v: Option<T>) -> Self {
        v.map_or(Reading::Unsupported, Reading::Ok)
    }
    pub fn text(&self, f: impl FnOnce(&T) -> String) -> String {
        match self {
            Reading::Ok(v) => f(v),
            Reading::Unsupported => "Unsupported".into(),
            Reading::Denied(_) => "Access restricted".into(),
            Reading::Pending => "Measuring…".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CoreKind {
    #[default]
    Standard,
    Performance,
    Efficiency,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Core {
    /// 0..=100, including kernel time.
    pub usage: f32,
    pub kernel: f32,
    pub mhz: Option<f32>,
    pub kind: CoreKind,
    pub node: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Cpu {
    pub usage: Option<f32>,
    pub kernel: Option<f32>,
    pub cores: Vec<Core>,
    pub mhz: Option<f32>,
    pub max_mhz: Option<f32>,
    pub load: Option<[f32; 3]>,
    pub processes: u32,
    pub threads: u32,
    pub ctx_per_s: Option<f32>,
    pub uptime: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub free: u64,
    pub cached: u64,
    pub buffers: u64,
    pub dirty: u64,
    pub slab: u64,
    pub anon: u64,
    pub shared: u64,
    pub committed: u64,
    pub commit_limit: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    /// zram/zswap: (bytes before compression, bytes after).
    pub compressed: Option<(u64, u64)>,
    pub page_in_bps: Option<f32>,
    pub page_out_bps: Option<f32>,
}

impl Memory {
    pub fn pct(&self) -> Option<f32> {
        (self.total > 0).then(|| self.used as f32 / self.total as f32 * 100.0)
    }
}

/// Pressure stall information: share of the last 10 s in which work waited.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default)]
pub struct Pressure {
    pub cpu: f32,
    pub memory: f32,
    pub io: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Disk {
    pub name: String,
    pub read_bps: Option<f32>,
    pub write_bps: Option<f32>,
    pub busy: Option<f32>,
    pub response_ms: Option<f32>,
    pub read_total: u64,
    pub write_total: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Net {
    pub name: String,
    /// Real hardware. Bridges, VPNs and containers are left out of the
    /// combined total so the same traffic isn't counted twice.
    pub physical: bool,
    pub rx_bps: Option<f32>,
    pub tx_bps: Option<f32>,
    pub rx_total: u64,
    pub tx_total: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Gpu {
    pub name: String,
    pub driver: String,
    pub busy: Reading<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub shared_used: Option<u64>,
    pub shared_total: Option<u64>,
    pub mhz: Option<f32>,
    pub mem_mhz: Option<f32>,
    pub watts: Option<f32>,
    pub temp: Option<f32>,
    pub fan_rpm: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Npu {
    pub name: String,
    pub busy: Reading<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Temp {
    pub chip: String,
    pub label: String,
    pub celsius: f32,
    pub critical: Option<f32>,
    pub cpu: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Fan {
    pub label: String,
    pub rpm: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Battery {
    pub name: String,
    pub percent: f32,
    pub status: String,
    pub watts: Option<f32>,
    /// Full charge now compared with when it was new.
    pub health: Option<f32>,
    pub cycles: Option<u32>,
    pub full_wh: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Power {
    pub watts: Reading<f32>,
    /// What `watts` covers, e.g. "CPU package" or "Whole system (battery)".
    pub source: String,
    pub domains: Vec<(String, f32)>,
    pub on_ac: Option<bool>,
    pub batteries: Vec<Battery>,
    pub profile: Option<String>,
    pub governor: Option<String>,
    pub driver: Option<String>,
    pub preference: Option<String>,
    pub boost: Option<bool>,
}

/// Facts about a process that never change while it runs.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct ProcFacts {
    pub name: String,
    pub cmdline: String,
    pub exe: String,
    pub user: String,
    pub uid: u32,
    /// Kernel thread, not a program.
    pub kernel: bool,
    /// Desktop app this process belongs to, if any.
    pub app: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    /// Start time. PID + start identifies a process even after its PID is reused.
    pub start: u64,
    pub facts: Arc<ProcFacts>,
    pub state: char,
    /// Percent of the whole machine.
    pub cpu: f32,
    pub mem: u64,
    pub threads: u32,
    pub nice: i32,
    pub cpu_time: f64,
    pub faults: u64,
    pub read_bps: Reading<f32>,
    pub write_bps: Reading<f32>,
    /// TCP only: Linux doesn't count UDP per process.
    pub net_bps: Reading<f32>,
    pub gpu: Reading<f32>,
}

impl Proc {
    pub fn id(&self) -> ProcId {
        ProcId { pid: self.pid, start: self.start }
    }
    pub fn disk_bps(&self) -> Option<f32> {
        Some(self.read_bps.get()? + self.write_bps.get()?)
    }
    pub fn state_name(&self) -> &'static str {
        match self.state {
            'R' => "running",
            'S' | 'I' => "sleeping",
            'D' => "waiting (disk)",
            'Z' => "zombie",
            'T' | 't' => "suspended",
            _ => "unknown",
        }
    }
    /// Relative energy demand, an estimate from CPU, GPU and disk use.
    pub fn energy_score(&self) -> f32 {
        self.cpu
            + self.gpu.get().unwrap_or(0.0) * 0.8
            + self.disk_bps().unwrap_or(0.0) / 100e6
            + self.net_bps.get().unwrap_or(0.0) / 100e6
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProcId {
    pub pid: i32,
    pub start: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Snapshot {
    /// Seconds since 1970.
    pub t: f64,
    pub generation: u64,
    pub cpu: Cpu,
    pub mem: Memory,
    pub pressure: Option<Pressure>,
    pub disks: Vec<Disk>,
    pub nets: Vec<Net>,
    pub gpus: Vec<Gpu>,
    pub npus: Vec<Npu>,
    pub temps: Vec<Temp>,
    pub fans: Vec<Fan>,
    pub power: Power,
    pub procs: Vec<Proc>,
}

fn sum(it: impl Iterator<Item = Option<f32>>) -> Option<f32> {
    it.fold(None, |a, v| match (a, v) {
        (Some(a), Some(v)) => Some(a + v),
        (a, None) => a,
        (None, v) => v,
    })
}

impl Snapshot {
    pub fn cpu_temp(&self) -> Option<f32> {
        self.temps.iter().filter(|t| t.cpu).map(|t| t.celsius).reduce(f32::max)
    }
    /// The CPU sensor if there is one, otherwise the hottest sensor.
    pub fn hotspot(&self) -> Option<f32> {
        self.cpu_temp().or_else(|| self.temps.iter().map(|t| t.celsius).reduce(f32::max))
    }
    pub fn disk_read(&self) -> Option<f32> {
        sum(self.disks.iter().map(|d| d.read_bps))
    }
    pub fn disk_write(&self) -> Option<f32> {
        sum(self.disks.iter().map(|d| d.write_bps))
    }
    pub fn disk_bps(&self) -> Option<f32> {
        Some(self.disk_read()? + self.disk_write()?)
    }
    /// The busiest disk, because one saturated disk is what slows you down.
    pub fn disk_busy(&self) -> Option<f32> {
        self.disks.iter().filter_map(|d| d.busy).reduce(f32::max)
    }
    pub fn net_rx(&self) -> Option<f32> {
        sum(self.nets.iter().filter(|n| n.physical).map(|n| n.rx_bps))
    }
    pub fn net_tx(&self) -> Option<f32> {
        sum(self.nets.iter().filter(|n| n.physical).map(|n| n.tx_bps))
    }
    pub fn net_bps(&self) -> Option<f32> {
        Some(self.net_rx()? + self.net_tx()?)
    }
    pub fn gpu_busy(&self) -> Option<f32> {
        self.gpus.iter().filter_map(|g| g.busy.get()).reduce(f32::max)
    }
    pub fn watts(&self) -> Option<f32> {
        self.power.watts.get()
    }
    pub fn thermal_state(&self) -> &'static str {
        let critical = self.temps.iter().find(|t| t.cpu && t.critical.is_some()).and_then(|t| t.critical);
        match (self.hotspot(), critical.unwrap_or(100.0)) {
            (None, _) => "Unknown",
            (Some(t), c) if t >= c - 5.0 => "Critical",
            (Some(t), c) if t >= c - 15.0 => "Elevated",
            _ => "Nominal",
        }
    }
    pub fn top_by_cpu(&self, n: usize) -> Vec<&Proc> {
        let mut v: Vec<&Proc> = self.procs.iter().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
        v.truncate(n);
        v
    }
    /// A copy that keeps only the busiest processes, for history and recordings.
    pub fn slim(&self, keep: usize) -> Snapshot {
        let mut keepers: Vec<Proc> = self.top_by_cpu(keep).into_iter().cloned().collect();
        let mut by_mem: Vec<&Proc> = self.procs.iter().collect();
        by_mem.sort_by_key(|p| std::cmp::Reverse(p.mem));
        for p in by_mem.into_iter().take(keep / 2) {
            if !keepers.iter().any(|k| k.id() == p.id()) {
                keepers.push(p.clone());
            }
        }
        Snapshot {
            t: self.t,
            generation: self.generation,
            cpu: self.cpu.clone(),
            mem: self.mem.clone(),
            pressure: self.pressure,
            disks: self.disks.clone(),
            nets: self.nets.clone(),
            gpus: self.gpus.clone(),
            npus: self.npus.clone(),
            temps: self.temps.clone(),
            fans: self.fans.clone(),
            power: self.power.clone(),
            procs: keepers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_is_not_zero() {
        let s = Snapshot::default();
        assert_eq!(s.disk_bps(), None);
        assert_eq!(s.gpu_busy(), None);
        assert_eq!(s.watts(), None);
        assert_eq!(s.thermal_state(), "Unknown");
    }

    #[test]
    fn virtual_interfaces_are_not_counted_twice() {
        let n = |physical, v| Net { physical, rx_bps: Some(v), tx_bps: Some(0.0), ..Default::default() };
        let s = Snapshot { nets: vec![n(true, 10.0), n(false, 10.0)], ..Default::default() };
        assert_eq!(s.net_bps(), Some(10.0));
    }
}
