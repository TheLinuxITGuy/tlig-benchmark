//! Apps that start when you log in (XDG autostart).

use super::dir;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupApp {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub exec: String,
    pub icon: String,
    pub enabled: bool,
    /// Skipped on this desktop by OnlyShowIn or NotShowIn.
    pub other_desktop: bool,
    pub path: PathBuf,
    /// Installed for every user; turning it off writes a personal override.
    pub system: bool,
}

/// Reads one key from the [Desktop Entry] group.
pub fn key<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == "[Desktop Entry]";
        } else if inside && let Some((k, v)) = l.split_once('=') && k.trim_end() == key {
            return Some(v.trim_start());
        }
    }
    None
}

fn user_dir() -> PathBuf {
    crate::paths::config_home().join("autostart")
}

pub fn list() -> Result<Vec<StartupApp>, String> {
    Ok(scan(&user_dir(), Path::new("/etc/xdg/autostart"), &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()))
}

fn scan(user: &Path, system: &Path, desktop: &str) -> Vec<StartupApp> {
    let mut m = BTreeMap::new();
    for (d, sys) in [(system, true), (user, false)] {
        for p in dir(d).into_iter().filter(|p| p.extension().is_some_and(|e| e == "desktop")) {
            let Ok(t) = std::fs::read_to_string(&p) else { continue };
            let id = super::file_name(&p);
            let g = |k: &str| key(&t, k).unwrap_or("").to_owned();
            let on = |k: &str| key(&t, k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
            let here = |k: &str| key(&t, k).map(|v| v.split(';').any(|d| !d.is_empty() && desktop.split(':').any(|c| c == d)));
            let mut a = StartupApp {
                name: g("Name"),
                comment: g("Comment"),
                exec: g("Exec"),
                icon: g("Icon"),
                enabled: !on("Hidden") && key(&t, "X-GNOME-Autostart-enabled") != Some("false"),
                other_desktop: here("OnlyShowIn") == Some(false) || here("NotShowIn") == Some(true),
                path: p,
                system: sys,
                id: id.clone(),
            };
            // A personal override often holds only "Hidden=true"; keep the real name.
            if let Some(StartupApp { name, comment, exec, icon, .. }) = m.get(&id) {
                for (mine, theirs) in [(&mut a.name, name), (&mut a.comment, comment), (&mut a.exec, exec), (&mut a.icon, icon)] {
                    if mine.is_empty() {
                        *mine = String::clone(theirs);
                    }
                }
            }
            if a.name.is_empty() {
                a.name = id.trim_end_matches(".desktop").into();
            }
            m.insert(id, a);
        }
    }
    let mut v: Vec<_> = m.into_values().collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

pub fn set_enabled(a: &StartupApp, on: bool) -> Result<(), String> {
    write_override(&user_dir(), a, on)
}

fn write_override(user: &Path, a: &StartupApp, on: bool) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Couldn't save the change: {e}");
    let text = std::fs::read_to_string(&a.path).map_err(err)?;
    let mut out = vec![];
    let mut inside = false;
    let mut done = false;
    for l in text.lines() {
        if l.trim().starts_with('[') {
            inside = l.trim() == "[Desktop Entry]";
            out.push(l.to_owned());
            if inside && !done {
                out.push(format!("Hidden={}", !on));
                done = true;
            }
            continue;
        }
        let k = l.split('=').next().unwrap_or("").trim();
        if inside && (k == "Hidden" || (on && k == "X-GNOME-Autostart-enabled")) {
            continue;
        }
        out.push(l.to_owned());
    }
    if !done {
        return Err(format!("{} isn't a valid desktop file.", a.path.display()));
    }
    std::fs::create_dir_all(user).map_err(err)?;
    let dest = user.join(&a.id);
    // Replace a link instead of writing through it into someone else's file.
    let tmp = user.join(format!(".{}.tmp", a.id));
    std::fs::write(&tmp, out.join("\n") + "\n").map_err(err)?;
    std::fs::rename(&tmp, &dest).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_without_touching_the_system_file() {
        let root = std::env::temp_dir().join(format!("tlig-startup-{}", std::process::id()));
        let (u, s) = (root.join("user"), root.join("sys"));
        std::fs::create_dir_all(&s).unwrap();
        let original = "[Desktop Entry]\nName=Thing\nExec=thing --bg\nOnlyShowIn=GNOME;\n[Desktop Action x]\nName=Other\n";
        std::fs::write(s.join("thing.desktop"), original).unwrap();
        let v = scan(&u, &s, "Hyprland");
        assert_eq!((v[0].name.as_str(), v[0].enabled, v[0].other_desktop, v[0].system), ("Thing", true, true, true));
        write_override(&u, &v[0], false).unwrap();
        let v = scan(&u, &s, "GNOME");
        assert_eq!((v.len(), v[0].enabled, v[0].other_desktop, v[0].exec.as_str()), (1, false, false, "thing --bg"));
        write_override(&u, &v[0], true).unwrap();
        assert!(scan(&u, &s, "GNOME")[0].enabled);
        assert_eq!(std::fs::read_to_string(s.join("thing.desktop")).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }
}
