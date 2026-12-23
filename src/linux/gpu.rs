//! GPUs and NPUs. AMD and Intel come from sysfs, NVIDIA from its own library.

use super::{dir, file_name, read, read_num};
use crate::model::*;
use std::path::PathBuf;

struct Card {
    dev: PathBuf,
    name: String,
    driver: String,
    /// Counter of idle milliseconds, where the driver has one.
    idle: Vec<PathBuf>,
    last_idle: Option<Vec<u64>>,
    hwmon: Option<PathBuf>,
}

pub struct GpuSampler {
    cards: Vec<Card>,
    nvml: Option<nvml_wrapper::Nvml>,
    npus: Vec<(String, PathBuf, Option<u64>)>,
}

/// Looks a PCI device up in the system's pci.ids.
pub fn pci_name(vendor: &str, device: &str) -> Option<String> {
    let text = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"].iter().find_map(|p| std::fs::read(p).ok())?;
    let text = String::from_utf8_lossy(&text);
    let (v, d) = (vendor.trim_start_matches("0x"), device.trim_start_matches("0x"));
    let mut in_vendor = false;
    for l in text.lines() {
        if l.starts_with(v) {
            in_vendor = true;
        } else if in_vendor && !l.starts_with(['\t', '#']) {
            return None;
        } else if in_vendor && let Some(n) = l.strip_prefix('\t').and_then(|l| l.strip_prefix(d)) {
            return Some(n.trim().to_owned());
        }
    }
    None
}

/// "Rembrandt [Radeon 680M]" -> "Radeon 680M"
fn marketing(name: &str) -> String {
    match (name.find('['), name.rfind(']')) {
        (Some(a), Some(b)) if b > a => name[a + 1..b].to_owned(),
        _ => name.to_owned(),
    }
}

impl GpuSampler {
    pub fn new() -> Self {
        let mut cards = vec![];
        for c in dir("/sys/class/drm") {
            let n = file_name(&c);
            if !n.strip_prefix("card").is_some_and(|r| r.chars().all(|c| c.is_ascii_digit())) {
                continue;
            }
            let dev = c.join("device");
            let driver = std::fs::read_link(dev.join("driver")).map(|p| file_name(&p)).unwrap_or_default();
            // NVIDIA's own driver is read through NVML below.
            if driver == "nvidia" || driver.is_empty() || driver == "simple-framebuffer" {
                continue;
            }
            let vendor = read(dev.join("vendor")).unwrap_or_default();
            let brand = match vendor.as_str() {
                "0x1002" => "AMD ",
                "0x8086" => "Intel ",
                "0x10de" => "NVIDIA ",
                _ => "",
            };
            let name = read(dev.join("device")).and_then(|d| pci_name(&vendor, &d)).map(|n| marketing(&n)).unwrap_or_else(|| format!("{driver} graphics"));
            let mut idle: Vec<PathBuf> = dir(c.join("gt")).iter().map(|g| g.join("rc6_residency_ms")).filter(|p| p.exists()).collect();
            if idle.is_empty() {
                idle = [c.join("power/rc6_residency_ms"), dev.join("tile0/gt0/gtidle/idle_residency_ms")].into_iter().filter(|p| p.exists()).collect();
            }
            cards.push(Card {
                name: if brand.is_empty() || name.starts_with(brand.trim()) { name } else { format!("{brand}{name}") },
                driver,
                idle,
                last_idle: None,
                hwmon: dir(dev.join("hwmon")).into_iter().next(),
                dev: if dev.join("gpu_busy_percent").exists() { dev } else { c },
            });
        }
        let has_nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
        let mut npus = vec![];
        for a in dir("/sys/class/accel") {
            let dev = a.join("device");
            let name = match (read(dev.join("vendor")), read(dev.join("device"))) {
                (Some(v), Some(d)) => pci_name(&v, &d).map(|n| marketing(&n)),
                _ => None,
            };
            npus.push((name.unwrap_or_else(|| "Neural processor".into()), dev.join("npu_busy_time_us"), None));
        }
        Self { cards, nvml: has_nvidia.then(|| nvml_wrapper::Nvml::init().ok()).flatten(), npus }
    }

    pub fn sample(&mut self, dt: Option<f32>, _temps: &[Temp]) -> Vec<Gpu> {
        let mut out: Vec<Gpu> = self.cards.iter_mut().map(|c| c.sample(dt)).collect();
        if let Some(n) = &self.nvml {
            for i in 0..n.device_count().unwrap_or(0) {
                use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
                let Ok(d) = n.device_by_index(i) else { continue };
                let mem = d.memory_info().ok();
                out.push(Gpu {
                    name: d.name().unwrap_or_else(|_| "NVIDIA GPU".into()),
                    driver: "nvidia".into(),
                    busy: Reading::from_opt(d.utilization_rates().ok().map(|u| u.gpu as f32)),
                    vram_used: mem.as_ref().map(|m| m.used),
                    vram_total: mem.as_ref().map(|m| m.total),
                    mhz: d.clock_info(Clock::Graphics).ok().map(|m| m as f32),
                    mem_mhz: d.clock_info(Clock::Memory).ok().map(|m| m as f32),
                    watts: d.power_usage().ok().map(|m| m as f32 / 1000.0),
                    temp: d.temperature(TemperatureSensor::Gpu).ok().map(|t| t as f32),
                    ..Default::default()
                });
            }
        }
        out
    }

    pub fn sample_npus(&mut self, dt: Option<f32>) -> Vec<Npu> {
        self.npus
            .iter_mut()
            .map(|(name, path, last)| {
                let cur = read_num::<u64>(&*path);
                let busy = match (cur, *last, dt) {
                    (None, _, _) => Reading::Unsupported,
                    (Some(c), Some(l), Some(dt)) => Reading::Ok((c.saturating_sub(l) as f32 / (dt * 1e4)).clamp(0.0, 100.0)),
                    _ => Reading::Pending,
                };
                *last = cur;
                Npu { name: name.clone(), busy }
            })
            .collect()
    }
}

/// The active line of a pp_dpm file: "1: 1600Mhz *"
fn dpm(p: PathBuf) -> Option<f32> {
    let s = read(p)?;
    let l = s.lines().find(|l| l.trim_end().ends_with('*'))?;
    l.split_once(':')?.1.to_ascii_lowercase().split("mhz").next()?.trim().parse().ok()
}

impl Card {
    fn sample(&mut self, dt: Option<f32>) -> Gpu {
        let d = &self.dev;
        let hw = |f: &str| self.hwmon.as_ref().and_then(|h| read_num::<f32>(h.join(f)));
        let mut busy = Reading::from_opt(read_num::<f32>(d.join("gpu_busy_percent")));
        if !self.idle.is_empty() && busy.get().is_none() {
            let cur: Vec<u64> = self.idle.iter().filter_map(read_num).collect();
            busy = match (&self.last_idle, dt) {
                // The least idle engine decides: that's the one limiting you.
                (Some(l), Some(dt)) if l.len() == cur.len() && !cur.is_empty() => {
                    let idle = cur.iter().zip(l).map(|(c, l)| c.saturating_sub(*l) as f32 / (dt * 1000.0)).fold(1.0f32, f32::min);
                    Reading::Ok(((1.0 - idle) * 100.0).clamp(0.0, 100.0))
                }
                _ if cur.is_empty() => Reading::Unsupported,
                _ => Reading::Pending,
            };
            self.last_idle = Some(cur);
        }
        Gpu {
            name: self.name.clone(),
            driver: self.driver.clone(),
            busy,
            vram_used: read_num(d.join("mem_info_vram_used")),
            vram_total: read_num(d.join("mem_info_vram_total")),
            shared_used: read_num(d.join("mem_info_gtt_used")),
            shared_total: read_num(d.join("mem_info_gtt_total")),
            mhz: hw("freq1_input")
                .map(|h| h / 1e6)
                .or_else(|| dpm(d.join("pp_dpm_sclk")))
                .or_else(|| read_num(d.join("gt_act_freq_mhz")))
                .or_else(|| read_num(d.join("device/tile0/gt0/freq0/act_freq"))),
            mem_mhz: dpm(d.join("pp_dpm_mclk")),
            watts: hw("power1_average").or_else(|| hw("power1_input")).map(|u| u / 1e6),
            temp: hw("temp1_input").map(|m| m / 1000.0),
            fan_rpm: hw("fan1_input"),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(super::marketing("Rembrandt [Radeon 680M]"), "Radeon 680M");
        assert_eq!(super::marketing("Arc A770"), "Arc A770");
    }
}
