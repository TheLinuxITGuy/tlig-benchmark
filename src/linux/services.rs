//! System services: systemd, OpenRC, runit or dinit, whichever is running.

use super::{dir, file_name, read, run};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Init {
    Systemd,
    OpenRc,
    Runit,
    Dinit,
    Unknown,
}

pub fn init() -> Init {
    if Path::new("/run/systemd/system").exists() {
        Init::Systemd
    } else if Path::new("/run/openrc").exists() {
        Init::OpenRc
    } else if Path::new("/run/runit").exists() || Path::new("/etc/runit/runsvdir").exists() {
        Init::Runit
    } else if Path::new("/run/dinitctl").exists() {
        Init::Dinit
    } else {
        Init::Unknown
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    pub name: String,
    pub description: String,
    pub state: String,
    pub detail: String,
    /// enabled, disabled, static...
    pub startup: String,
    /// Runs in the user's own session, so changing it needs no password.
    pub user: bool,
}

pub fn list() -> Result<Vec<Service>, String> {
    match init() {
        Init::Systemd => {
            let mut v = systemd(false)?;
            v.extend(systemd(true).unwrap_or_default());
            Ok(v)
        }
        Init::OpenRc => Ok(openrc(&run("rc-status", &["--all", "--nocolor"])?)),
        Init::Runit => Ok(dir("/run/runit/service")
            .into_iter()
            .chain(dir("/var/service"))
            .map(|d| Service {
                name: file_name(&d),
                state: read(d.join("supervise/stat")).unwrap_or_else(|| "unknown".into()),
                startup: "enabled".into(),
                ..Default::default()
            })
            .collect()),
        Init::Dinit => Ok(run("dinitctl", &["list"])?
            .lines()
            .filter_map(|l| {
                let (st, name) = l.split_once(']')?;
                Some(Service {
                    name: name.split_whitespace().next()?.into(),
                    state: if st.contains("[[+") || st.contains("{+") { "active".into() } else { "inactive".into() },
                    ..Default::default()
                })
            })
            .collect()),
        Init::Unknown => Err("No supported service manager is running. TLIG Benchmark knows systemd, OpenRC, runit and dinit.".into()),
    }
}

fn systemd(user: bool) -> Result<Vec<Service>, String> {
    let scope = if user { "--user" } else { "--system" };
    let units = run("systemctl", &[scope, "list-units", "--type=service", "--all", "--output=json", "--no-pager"])?;
    let files = run("systemctl", &[scope, "list-unit-files", "--type=service", "--output=json", "--no-pager"]).unwrap_or_default();
    Ok(parse_systemd(&units, &files, user))
}

fn parse_systemd(units: &str, files: &str, user: bool) -> Vec<Service> {
    let arr = |s: &str| serde_json::from_str::<Vec<serde_json::Value>>(s).unwrap_or_default();
    let g = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
    let mut startup: std::collections::BTreeMap<String, String> = arr(files).iter().map(|f| (g(f, "unit_file"), g(f, "state"))).collect();
    let mut v: Vec<Service> = arr(units)
        .iter()
        .filter(|u| u["load"] != "not-found")
        .map(|u| {
            let name = g(u, "unit");
            Service { startup: startup.remove(&name).unwrap_or_default(), description: g(u, "description"), state: g(u, "active"), detail: g(u, "sub"), name, user }
        })
        .collect();
    // Installed but not loaded, so list-units leaves them out.
    v.extend(startup.into_iter().map(|(name, startup)| Service { name, startup, state: "inactive".into(), detail: "dead".into(), user, ..Default::default() }));
    v
}

fn openrc(s: &str) -> Vec<Service> {
    let mut level = String::new();
    let mut v = vec![];
    for l in s.lines() {
        if let Some(r) = l.strip_prefix("Runlevel: ") {
            level = r.trim().into();
        } else if let Some((name, st)) = l.trim().split_once('[') {
            v.push(Service { name: name.trim().into(), state: st.trim_matches([']', ' ']).into(), startup: level.clone(), ..Default::default() });
        }
    }
    v
}

pub const ACTIONS: [&str; 5] = ["start", "stop", "restart", "enable", "disable"];

/// systemd asks for the password itself through polkit; others go through pkexec.
pub fn act(s: &Service, action: &str) -> Result<(), String> {
    debug_assert!(ACTIONS.contains(&action));
    let n = s.name.as_str();
    match init() {
        Init::Systemd => run("systemctl", &[if s.user { "--user" } else { "--system" }, action, "--", n]),
        Init::OpenRc => match action {
            "enable" => run("pkexec", &["rc-update", "add", n]),
            "disable" => run("pkexec", &["rc-update", "del", n]),
            _ => run("pkexec", &["rc-service", n, action]),
        },
        Init::Runit => match action {
            "enable" | "disable" => Err("Enable or disable runit services by linking them in your service directory.".into()),
            _ => run("pkexec", &["sv", action, n]),
        },
        Init::Dinit => run("pkexec", &["dinitctl", action, n]),
        Init::Unknown => Err("No supported service manager is running.".into()),
    }
    .map(|_| ())
}

pub fn log(s: &Service) -> Result<String, String> {
    if init() != Init::Systemd {
        return Err("Logs are only available with systemd.".into());
    }
    run("journalctl", &[if s.user { "--user-unit" } else { "--unit" }, &s.name, "-n", "80", "--no-pager", "-o", "short"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_json() {
        let u = r#"[{"unit":"a.service","load":"loaded","active":"active","sub":"running","description":"A"},{"unit":"gone.service","load":"not-found","active":"inactive","sub":"dead","description":""}]"#;
        let f = r#"[{"unit_file":"a.service","state":"enabled","preset":null},{"unit_file":"b.service","state":"disabled","preset":null}]"#;
        let v = parse_systemd(u, f, false);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].startup.as_str()), ("a.service", "enabled"));
        assert_eq!((v[1].name.as_str(), v[1].state.as_str()), ("b.service", "inactive"));
    }

    #[test]
    fn openrc_status() {
        let v = openrc("Runlevel: default\n sshd                     [  started  ]\n cronie     [  stopped  ]\n");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].state.as_str(), v[0].startup.as_str()), ("sshd", "started", "default"));
    }
}
