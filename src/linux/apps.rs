//! Installed software: pacman, dpkg, rpm, Flatpak, Snap and AppImages.

use super::run;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Source {
    Pacman,
    Dpkg,
    Rpm,
    Flatpak,
    Snap,
    AppImage,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Pacman => "Pacman",
            Source::Dpkg => "Debian package",
            Source::Rpm => "RPM",
            Source::Flatpak => "Flatpak",
            Source::Snap => "Snap",
            Source::AppImage => "AppImage",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub size: Option<u64>,
    pub installed: String,
    pub source: Source,
    /// Shows up in the app launcher, unlike libraries and tools.
    pub desktop: bool,
    /// Other packages that need this one.
    pub required_by: Vec<String>,
}

/// "9.59 MiB" -> bytes
fn size(s: &str) -> Option<u64> {
    let s = s.replace(['\u{a0}', '?'], " ");
    let mut w = s.split_whitespace();
    let n: f64 = w.next()?.replace(',', ".").parse().ok()?;
    let m = match w.next().unwrap_or("B") {
        "B" | "bytes" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1048576.0,
        "GiB" => 1073741824.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => return None,
    };
    Some((n * m) as u64)
}

fn desktop_files() -> Vec<String> {
    super::dir("/usr/share/applications")
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter(|p| std::fs::read_to_string(p).is_ok_and(|t| super::startup::key(&t, "NoDisplay") != Some("true")))
        .map(|p| p.display().to_string())
        .collect()
}

pub fn list() -> Result<Vec<App>, String> {
    let have = |c: &str| ["/usr/bin/", "/bin/", "/usr/local/bin/"].iter().any(|d| std::path::Path::new(&format!("{d}{c}")).exists());
    let files = desktop_files();
    let args = |first: &[&'static str]| -> Vec<String> { first.iter().map(|s| s.to_string()).chain(files.iter().cloned()).collect() };
    // Owner lookups exit with an error when any one file has no owner, but still print the rest.
    let owners = |cmd: &str, first: &[&'static str]| -> String {
        if files.is_empty() {
            return String::new();
        }
        std::process::Command::new(cmd).args(args(first)).env("LC_ALL", "C").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let mut v = vec![];
    if have("pacman") {
        let d: HashSet<String> = owners("pacman", &["-Qqo"]).lines().map(str::to_owned).collect();
        v.extend(pacman(&run("pacman", &["-Qi"])?, &d));
    } else if have("dpkg-query") {
        let d: HashSet<String> = owners("dpkg-query", &["-S"]).lines().filter_map(|l| Some(l.split_once(": ")?.0.split([',', ':']).next()?.to_owned())).collect();
        v.extend(table(&run("dpkg-query", &["-W", "-f", "${db:Status-Abbrev}\t${Package}\t${Version}\t${Installed-Size}\t${binary:Summary}\n"])?, Source::Dpkg, 1024, &d));
    } else if have("rpm") {
        let d: HashSet<String> = owners("rpm", &["-qf", "--qf", "%{NAME}\\n"]).lines().map(str::to_owned).collect();
        v.extend(table(&run("rpm", &["-qa", "--qf", "ii\t%{NAME}\t%{VERSION}-%{RELEASE}\t%{SIZE}\t%{SUMMARY}\n"])?, Source::Rpm, 1, &d));
    }
    if have("flatpak")
        && let Ok(s) = run("flatpak", &["list", "--app", "--columns=application,name,version,size,description"])
    {
        v.extend(s.lines().filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some(App {
                id: f.first().filter(|i| i.contains('.'))?.to_string(),
                name: f.get(1)?.to_string(),
                version: f.get(2).unwrap_or(&"").to_string(),
                size: f.get(3).and_then(|s| size(s)),
                description: f.get(4).unwrap_or(&"").to_string(),
                installed: String::new(),
                source: Source::Flatpak,
                desktop: true,
                required_by: vec![],
            })
        }));
    }
    if have("snap")
        && let Ok(s) = run("snap", &["list"])
    {
        v.extend(s.lines().skip(1).filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let file = format!("/var/lib/snapd/snaps/{}_{}.snap", f.first()?, f.get(2)?);
            Some(App {
                id: f[0].into(),
                name: f[0].into(),
                version: f[1].into(),
                size: std::fs::metadata(file).ok().map(|m| m.len()),
                description: String::new(),
                installed: String::new(),
                source: Source::Snap,
                desktop: !f.last().is_some_and(|n| n.contains("base") || n.contains("snapd")),
                required_by: vec![],
            })
        }));
    }
    let home = crate::paths::home();
    for d in ["Applications", "AppImages", ".local/bin", "Downloads"] {
        for p in super::dir(home.join(d)).into_iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"))) {
            v.push(App {
                id: p.display().to_string(),
                name: p.file_stem().unwrap_or_default().to_string_lossy().into(),
                version: String::new(),
                size: p.metadata().ok().map(|m| m.len()),
                description: format!("In ~/{d}"),
                installed: String::new(),
                source: Source::AppImage,
                desktop: true,
                required_by: vec![],
            });
        }
    }
    v.sort_by_key(|a| std::cmp::Reverse(a.size));
    Ok(v)
}

fn pacman(s: &str, desktop: &HashSet<String>) -> Vec<App> {
    s.split("\n\n")
        .filter_map(|b| {
            let g = |k: &str| b.lines().find_map(|l| l.strip_prefix(k).and_then(|r| Some(r.trim_start().strip_prefix(':')?.trim().to_owned()))).unwrap_or_default();
            let id = g("Name");
            (!id.is_empty()).then(|| App {
                desktop: desktop.contains(&id),
                name: id.clone(),
                version: g("Version"),
                description: g("Description"),
                size: size(&g("Installed Size")),
                installed: g("Install Date"),
                source: Source::Pacman,
                required_by: g("Required By").split_whitespace().filter(|r| *r != "None").map(str::to_owned).collect(),
                id,
            })
        })
        .collect()
}

fn table(s: &str, source: Source, unit: u64, desktop: &HashSet<String>) -> Vec<App> {
    s.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 5 && f[0].starts_with("ii")).then(|| App {
                id: f[1].into(),
                name: f[1].into(),
                version: f[2].into(),
                size: f[3].parse::<u64>().ok().map(|s| s * unit),
                description: f[4].into(),
                installed: String::new(),
                source,
                desktop: desktop.contains(f[1]),
                required_by: vec![],
            })
        })
        .collect()
}

/// The exact command an uninstall runs, shown before you confirm.
/// Each one refuses if other software still needs the package.
pub fn uninstall_command(a: &App) -> Vec<String> {
    let c: &[&str] = match a.source {
        Source::Pacman => &["pkexec", "pacman", "-R", "--noconfirm", "--"],
        Source::Dpkg => &["pkexec", "dpkg", "--remove", "--"],
        Source::Rpm => &["pkexec", "rpm", "-e", "--"],
        Source::Flatpak => &["flatpak", "uninstall", "-y", "--"],
        Source::Snap => &["pkexec", "snap", "remove"],
        Source::AppImage => &["gio", "trash", "--"],
    };
    c.iter().map(|s| s.to_string()).chain([a.id.clone()]).collect()
}

pub fn uninstall(a: &App) -> Result<(), String> {
    let c = uninstall_command(a);
    let args: Vec<&str> = c[1..].iter().map(String::as_str).collect();
    run(&c[0], &args).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacman_blocks() {
        let s = "Name            : bash\nVersion         : 5.3\nDescription     : A shell: the shell\nRequired By     : a  b\nInstalled Size  : 9.50 MiB\n\nName            : x\nRequired By     : None\nInstalled Size  : 10.00 B\n\n";
        let v = pacman(s, &["x".to_owned()].into());
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].description.as_str(), v[0].size, v[0].desktop), ("A shell: the shell", Some(9961472), false));
        assert_eq!(v[0].required_by, ["a", "b"]);
        assert!(v[1].required_by.is_empty() && v[1].desktop);
    }

    #[test]
    fn dpkg_table() {
        let v = table("ii \tvim\t9.1\t4000\tVi IMproved\nrc \told\t1\t5\tgone\n", Source::Dpkg, 1024, &HashSet::new());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].size, Some(4096000));
    }
}
