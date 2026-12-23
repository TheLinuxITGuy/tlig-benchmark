//! Power draw, batteries and frequency policy.

use super::{dir, file_name, read, read_num};
use crate::model::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const RAPL_HINT: &str = "/sys/class/powercap/*/energy_uj";

pub struct PowerSampler {
    domains: Vec<(String, PathBuf, u64, Option<u64>)>,
    profile: Option<String>,
    checked: Option<Instant>,
}

impl PowerSampler {
    pub fn new() -> Self {
        let domains = dir("/sys/class/powercap")
            .into_iter()
            .filter(|d| d.join("energy_uj").exists())
            .map(|d| {
                let name = read(d.join("name")).unwrap_or_else(|| file_name(&d));
                (name, d.join("energy_uj"), read_num(d.join("max_energy_range_uj")).unwrap_or(u64::MAX), None)
            })
            .collect();
        Self { domains, profile: None, checked: None }
    }

    pub fn sample(&mut self, dt: Option<f32>, gpus: &[Gpu]) -> Power {
        let mut p = Power::default();
        let mut denied = None;
        let mut pending = false;
        for (name, path, max, last) in &mut self.domains {
            let cur = match std::fs::read_to_string(&*path) {
                Ok(s) => s.trim().parse::<u64>().ok(),
                Err(e) => {
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        denied = Some(path.display().to_string());
                    }
                    None
                }
            };
            match (cur, *last, dt) {
                (Some(c), Some(l), Some(dt)) => {
                    // The counter wraps around at max.
                    let d = if c >= l { c - l } else { max.saturating_sub(l) + c };
                    p.domains.push((name.clone(), d as f32 / 1e6 / dt));
                }
                (Some(_), ..) => pending = true,
                _ => {}
            }
            *last = cur;
        }
        self.batteries(&mut p);
        let packages: Vec<f32> = p.domains.iter().filter(|d| d.0.starts_with("package")).map(|d| d.1).collect();
        // On AMD APUs the graphics driver reports the power of the whole chip.
        let apu = gpus.iter().find(|g| g.driver == "amdgpu" && g.shared_total > g.vram_total).and_then(|g| g.watts);
        let battery: Option<f32> = p.batteries.iter().filter(|b| b.status == "Discharging").filter_map(|b| b.watts).reduce(|a, b| a + b);
        (p.watts, p.source) = if let Some(w) = battery {
            (Reading::Ok(w), "Whole computer (battery)".into())
        } else if !packages.is_empty() {
            (Reading::Ok(packages.iter().sum()), "CPU package (RAPL)".into())
        } else if let Some(w) = apu {
            (Reading::Ok(w), "Processor chip (amdgpu)".into())
        } else if pending {
            (Reading::Pending, "CPU package (RAPL)".into())
        } else if let Some(path) = denied {
            (Reading::Denied(path), "CPU package (RAPL)".into())
        } else {
            (Reading::Unsupported, String::new())
        };
        let cf = PathBuf::from("/sys/devices/system/cpu/cpu0/cpufreq");
        p.governor = read(cf.join("scaling_governor"));
        p.driver = read(cf.join("scaling_driver"));
        p.preference = read(cf.join("energy_performance_preference"));
        p.boost = read_num::<u8>("/sys/devices/system/cpu/cpufreq/boost")
            .map(|b| b == 1)
            .or_else(|| read_num::<u8>("/sys/devices/system/cpu/intel_pstate/no_turbo").map(|b| b == 0));
        if self.checked.is_none_or(|c| c.elapsed() > Duration::from_secs(15)) {
            self.checked = Some(Instant::now());
            self.profile = read("/sys/firmware/acpi/platform_profile").or_else(|| super::run("powerprofilesctl", &["get"]).ok().map(|s| s.trim().to_owned()));
        }
        p.profile = self.profile.clone();
        p
    }

    fn batteries(&self, p: &mut Power) {
        for s in dir("/sys/class/power_supply") {
            let kind = read(s.join("type")).unwrap_or_default();
            if kind == "Mains" || kind == "USB" {
                if let Some(on) = read_num::<u8>(s.join("online")) {
                    p.on_ac = Some(p.on_ac.unwrap_or(false) || on == 1);
                }
                continue;
            }
            // "Device" scope is a mouse, keyboard or headset.
            if kind != "Battery" || read(s.join("scope")).as_deref() == Some("Device") {
                continue;
            }
            let n = |f: &str| read_num::<f32>(s.join(f));
            let volts = n("voltage_now").map(|v| v / 1e6);
            let design_v = n("voltage_min_design").map(|v| v / 1e6).or(volts);
            let wh = |e: &str, c: &str| n(e).map(|v| v / 1e6).or_else(|| Some(n(c)? / 1e6 * design_v?));
            let full = wh("energy_full", "charge_full");
            let design = wh("energy_full_design", "charge_full_design");
            p.batteries.push(Battery {
                name: read(s.join("model_name")).filter(|m| !m.is_empty()).unwrap_or_else(|| file_name(&s)),
                percent: n("capacity").unwrap_or(0.0),
                status: read(s.join("status")).unwrap_or_default(),
                watts: n("power_now").map(|v| v.abs() / 1e6).or_else(|| Some(n("current_now")?.abs() / 1e6 * volts?)),
                health: full.zip(design).filter(|(_, d)| *d > 0.0).map(|(f, d)| f / d * 100.0),
                cycles: n("cycle_count").map(|c| c as u32).filter(|c| *c > 0),
                full_wh: full,
            });
        }
        if p.on_ac.is_none() && p.batteries.is_empty() {
            p.on_ac = Some(true); // A desktop has nothing else to run from.
        }
    }
}
