//! App history: what each app has used in total while TLIG Benchmark ran.

use crate::model::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub cpu_s: f64,
    pub read: f64,
    pub write: f64,
    pub net: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppHistory {
    pub since: f64,
    pub apps: BTreeMap<String, Usage>,
    #[serde(skip)]
    last: f64,
}

impl AppHistory {
    fn path() -> std::path::PathBuf {
        crate::paths::data().join("app-history.json")
    }
    pub fn load() -> Self {
        let mut h: Self = std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if h.since == 0.0 {
            h.since = crate::fmt::now();
        }
        h
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = crate::paths::write_atomic(&Self::path(), &b);
        }
    }
    pub fn clear(&mut self) {
        *self = Self { since: crate::fmt::now(), ..Default::default() };
        self.save();
    }
    pub fn add(&mut self, s: &Snapshot) {
        let dt = s.t - self.last;
        let first = self.last == 0.0;
        self.last = s.t;
        // After sleep the gap is huge, and the last rate says nothing about it.
        if first || dt <= 0.0 || dt > 30.0 {
            return;
        }
        let cores = s.cpu.cores.len().max(1) as f64;
        for p in s.procs.iter().filter(|p| !p.facts.kernel) {
            let add = Usage {
                cpu_s: p.cpu as f64 / 100.0 * cores * dt,
                read: p.read_bps.get().unwrap_or(0.0) as f64 * dt,
                write: p.write_bps.get().unwrap_or(0.0) as f64 * dt,
                net: p.net_bps.get().unwrap_or(0.0) as f64 * dt,
            };
            if add == Usage::default() {
                continue;
            }
            let u = self.apps.entry(p.facts.name.clone()).or_default();
            u.cpu_s += add.cpu_s;
            u.read += add.read;
            u.write += add.write;
            u.net += add.net;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn adds_up_and_ignores_sleep() {
        let facts = std::sync::Arc::new(ProcFacts { name: "x".into(), ..Default::default() });
        let mut s = Snapshot { t: 10.0, procs: vec![Proc { facts, cpu: 50.0, read_bps: Reading::Ok(100.0), write_bps: Reading::Ok(0.0), ..Default::default() }], ..Default::default() };
        s.cpu.cores = vec![Core::default(); 2];
        let mut h = AppHistory::default();
        h.add(&s);
        assert!(h.apps.is_empty());
        s.t = 12.0;
        h.add(&s);
        s.t = 5000.0;
        h.add(&s);
        assert_eq!(h.apps["x"], Usage { cpu_s: 2.0, read: 200.0, write: 0.0, net: 0.0 });
    }
}
