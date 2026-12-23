//! App names and icons from installed .desktop files, loaded in the background.

use crate::linux::startup::key;
use crate::egui::{ColorImage, Context, TextureHandle};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct Entry {
    name: String,
    icon: Option<usize>,
}

struct Loaded {
    by_key: HashMap<String, Entry>,
    images: Vec<ColorImage>,
}

#[derive(Default)]
pub struct AppIcons {
    job: crate::jobs::Job<Loaded>,
    by_key: HashMap<String, Entry>,
    textures: Vec<TextureHandle>,
}

impl AppIcons {
    pub fn poll(&mut self, ctx: &Context) {
        self.job.refresh(ctx, std::time::Duration::from_secs(600), load);
        if let Some(l) = self.job.value.take() {
            self.textures = l.images.into_iter().enumerate().map(|(i, img)| ctx.load_texture(format!("app-{i}"), img, Default::default())).collect();
            self.by_key = l.by_key;
        }
    }
    /// Tries each name (program, icon name, app id) and returns the app's own name and icon.
    pub fn find(&self, keys: &[&str]) -> Option<(&str, Option<TextureHandle>)> {
        let e = keys.iter().filter(|k| !k.is_empty()).find_map(|k| self.by_key.get(&k.to_lowercase()))?;
        Some((&e.name, e.icon.and_then(|i| self.textures.get(i)).cloned()))
    }
}

fn load() -> Loaded {
    let home = crate::paths::home();
    let shares: Vec<PathBuf> = vec![
        home.join(".local/share"),
        home.join(".local/share/flatpak/exports/share"),
        "/var/lib/flatpak/exports/share".into(),
        "/usr/local/share".into(),
        "/usr/share".into(),
        "/var/lib/snapd/desktop".into(),
    ];
    let mut l = Loaded { by_key: HashMap::new(), images: vec![] };
    let mut done: HashMap<String, Option<usize>> = HashMap::new();
    for s in &shares {
        for p in crate::linux::dir(s.join("applications")).into_iter().filter(|p| p.extension().is_some_and(|e| e == "desktop")).take(2000) {
            let Ok(t) = std::fs::read_to_string(&p) else { continue };
            let Some(name) = key(&t, "Name") else { continue };
            let icon = key(&t, "Icon").unwrap_or("").to_owned();
            let i = *done.entry(icon.clone()).or_insert_with(|| {
                let img = find_icon(&shares, &icon).and_then(|p| decode(&p))?;
                l.images.push(img);
                Some(l.images.len() - 1)
            });
            let e = Entry { name: name.into(), icon: i };
            let id = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            let exec = key(&t, "Exec").map(program).unwrap_or_default().to_lowercase();
            let wm = key(&t, "StartupWMClass").unwrap_or("").to_lowercase();
            let hidden = key(&t, "NoDisplay") == Some("true");
            // Launchers all start the same program (web apps, terminal commands): their name isn't the program's.
            let shared = ["xdg-terminal-exec", "sh", "bash", "env", "flatpak", "python", "python3", "omarchy-launch-webapp"].contains(&exec.as_str()) || key(&t, "Exec").is_some_and(|e| e.contains("--app="));
            for k in [id.clone(), id.rsplit('.').next().unwrap_or("").into(), wm, if shared { String::new() } else { exec }] {
                if !k.is_empty() && (!hidden || !l.by_key.contains_key(&k)) {
                    l.by_key.entry(k).or_insert_with(|| e.clone());
                }
            }
        }
    }
    l
}

/// "env X=1 /usr/bin/foo --bar %U" -> "foo"
fn program(exec: &str) -> String {
    exec.split_whitespace()
        .map(|w| w.trim_matches('"'))
        .find(|w| *w != "env" && !w.contains('=') && !w.starts_with('-'))
        .and_then(|w| w.rsplit('/').next())
        .unwrap_or("")
        .to_owned()
}

fn find_icon(shares: &[PathBuf], icon: &str) -> Option<PathBuf> {
    if icon.is_empty() {
        return None;
    }
    if icon.starts_with('/') {
        return Some(icon.into());
    }
    for s in shares {
        for theme in ["hicolor", "Yaru", "Adwaita", "breeze"] {
            for size in ["48x48", "64x64", "scalable", "128x128", "256x256", "32x32", "512x512"] {
                for ext in ["png", "svg"] {
                    let p = s.join("icons").join(theme).join(size).join("apps").join(format!("{icon}.{ext}"));
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    ["png", "svg"].iter().map(|e| PathBuf::from(format!("/usr/share/pixmaps/{icon}.{e}"))).find(|p| p.is_file())
}

fn decode(p: &Path) -> Option<ColorImage> {
    if std::fs::metadata(p).ok()?.len() > 8 << 20 {
        return None;
    }
    let b = std::fs::read(p).ok()?;
    let img = if p.extension().is_some_and(|e| e == "svg") {
        let i = egui_extras::image::load_svg_bytes(&b, &Default::default()).ok()?;
        let [w, h] = i.resolution();
        image::RgbaImage::from_raw(w as u32, h as u32, i.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect())?
    } else {
        image::load_from_memory(&b).ok()?.to_rgba8()
    };
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let k = 48.0 / w.max(h) as f32;
    let s = image::imageops::resize(&img, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle);
    Some(ColorImage::from_rgba_unmultiplied([s.width() as usize, s.height() as usize], &s))
}

#[cfg(test)]
mod tests {
    #[test]
    fn exec_lines() {
        assert_eq!(super::program("env A=1 \"/usr/bin/foo\" --bar %U"), "foo");
        assert_eq!(super::program("steam %U"), "steam");
        assert_eq!(super::program(""), "");
    }
}
