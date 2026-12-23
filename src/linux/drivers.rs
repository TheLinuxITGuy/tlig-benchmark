//! Devices, the driver each one uses, and loaded kernel modules.

use super::{dir, file_name, read, run};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub address: String,
    pub name: String,
    pub vendor: String,
    pub class: &'static str,
    pub driver: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub name: String,
    pub size: u64,
    pub users: u32,
    pub used_by: String,
    /// Built outside the kernel tree, or proprietary.
    pub taint: String,
}

#[derive(Clone, Debug, Default)]
pub struct Drivers {
    pub devices: Vec<Device>,
    pub modules: Vec<Module>,
}

pub fn list() -> Result<Drivers, String> {
    let ids = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"].iter().find_map(|p| std::fs::read(p).ok()).unwrap_or_default();
    let ids = index(&String::from_utf8_lossy(&ids));
    let mut devices = vec![];
    for d in dir("/sys/bus/pci/devices") {
        let hex = |f: &str| read(d.join(f)).unwrap_or_default().trim_start_matches("0x").to_owned();
        let (v, dev, class) = (hex("vendor"), hex("device"), hex("class"));
        devices.push(Device {
            address: file_name(&d),
            name: ids.get(&format!("{v}{dev}")).cloned().unwrap_or_else(|| format!("Device {v}:{dev}")),
            vendor: ids.get(&v).cloned().unwrap_or_default(),
            class: class_name(&class),
            driver: std::fs::read_link(d.join("driver")).map(|p| file_name(&p)).unwrap_or_default(),
        });
    }
    let mut modules: Vec<Module> = read("/proc/modules").unwrap_or_default().lines().filter_map(module).collect();
    modules.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Drivers { devices, modules })
}

fn module(l: &str) -> Option<Module> {
    let f: Vec<&str> = l.split_whitespace().collect();
    Some(Module {
        name: f.first()?.to_string(),
        size: f.get(1)?.parse().ok()?,
        users: f.get(2)?.parse().unwrap_or(0),
        used_by: f.get(3)?.trim_matches(['-', ',']).replace(',', ", "),
        taint: f.get(6).unwrap_or(&"").trim_matches(['(', ')']).into(),
    })
}

/// vendor -> name and vendor+device -> name
fn index(s: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut vendor = "";
    for l in s.lines() {
        if l.starts_with("C ") {
            break; // Device classes start here.
        }
        if l.starts_with(['#']) || l.starts_with("\t\t") {
            continue;
        }
        if let Some((id, n)) = l.strip_prefix('\t').and_then(|l| l.split_once("  ")) {
            m.insert(format!("{vendor}{id}"), n.to_owned());
        } else if let Some((id, n)) = l.split_once("  ") {
            vendor = id;
            m.insert(id.to_owned(), n.to_owned());
        }
    }
    m
}

fn class_name(c: &str) -> &'static str {
    match c.get(..2).unwrap_or("") {
        "01" => "Storage",
        "02" => "Network",
        "03" => "Display",
        "04" => "Multimedia",
        "05" => "Memory",
        "06" => "Bridge",
        "07" => "Communication",
        "08" => "System",
        "09" => "Input",
        "0c" => "Serial bus / USB",
        "0d" => "Wireless",
        "10" => "Encryption",
        "11" => "Signal processing",
        "12" => "Accelerator",
        _ => "Other",
    }
}

pub fn module_info(name: &str) -> Result<String, String> {
    run("modinfo", &["--", name])
}

#[cfg(test)]
mod tests {
    #[test]
    fn pci_ids() {
        let m = super::index("# c\n1002  AMD\n\t1681  Rembrandt [Radeon 680M]\n\t\t1002 0001  Sub\nC 00  Unclassified\n");
        assert_eq!(m["1002"], "AMD");
        assert_eq!(m["10021681"], "Rembrandt [Radeon 680M]");
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn modules() {
        let m = super::module("nvidia 100 3 nvidia_drm,nvidia_modeset, Live 0x0 (POE)").unwrap();
        assert_eq!((m.users, m.used_by.as_str(), m.taint.as_str()), (3, "nvidia_drm, nvidia_modeset", "POE"));
    }
}
