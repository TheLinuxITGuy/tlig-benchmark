//! Popout skins: a JSON file and a few pictures. A skin can change how the
//! popout looks and nothing else. docs/skins.md is the reference.

use serde::Deserialize;
use std::path::{Path, PathBuf};

const MAX_MANIFEST: u64 = 256 << 10;
const MAX_IMAGE: u64 = 8 << 20;
const MAX_ENTRIES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    /// #RGB, #RGBA, #RRGGBB, #RRGGBBAA, "clear" or "none".
    pub fn parse(s: &str) -> Option<Self> {
        if s == "clear" || s == "none" {
            return Some(Self([0; 4]));
        }
        let h = s.strip_prefix('#').filter(|h| h.is_ascii())?;
        let wide = match h.len() {
            3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => h.to_owned(),
            _ => return None,
        };
        let mut c = [255; 4];
        for (i, v) in c.iter_mut().enumerate().take(wide.len() / 2) {
            *v = u8::from_str_radix(&wide[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(c))
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("\"{s}\" isn't a color")))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Channel {
    Cpu,
    Memory,
    Gpu,
    Thermal,
    Disk,
    Network,
    Power,
}

impl Channel {
    pub const ALL: [Channel; 7] = [Channel::Cpu, Channel::Memory, Channel::Gpu, Channel::Thermal, Channel::Disk, Channel::Network, Channel::Power];
    pub fn short(self) -> &'static str {
        ["CPU", "MEM", "GPU", "TEMP", "DISK", "NET", "PWR"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Bars,
    Gauge,
    Graph,
    Vertical,
    Rows,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Tile,
}

macro_rules! part {
    ($(#[$m:meta])* $name:ident { $($f:ident : $t:ty = $d:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        pub struct $name { $(pub $f: $t),* }
        impl Default for $name { fn default() -> Self { Self { $($f: $d),* } } }
    };
}

part!(Metrics { corner_radius: f32 = 12.0, tile_corner_radius: f32 = 7.0, border_width: f32 = 1.0, padding: f32 = 10.0, header_gap: f32 = 8.0, section_spacing: f32 = 8.0 });
part!(Header { visible: bool = true, title: Option<String> = None, show_controls: bool = true });
part!(Surfaces { window: Option<Rgba> = None, tile: Option<Rgba> = None, border: Option<Rgba> = None, image: Option<String> = None, image_fit: Fit = Fit::Fill });
part!(Ink { primary: Option<Rgba> = None, secondary: Option<Rgba> = None, cpu: Option<Rgba> = None, memory: Option<Rgba> = None, gpu: Option<Rgba> = None, thermal: Option<Rgba> = None, disk: Option<Rgba> = None, network: Option<Rgba> = None, power: Option<Rgba> = None });
part!(Typography { size: f32 = 12.0, monospaced: bool = false, heading: bool = false });
part!(Meters {
    style: Style = Style::Bars, segments: u32 = 14, columns: u32 = 2, unlit: f32 = 0.18, height: f32 = 34.0, shows_grid: bool = false,
    start_angle: f32 = 135.0, sweep_angle: f32 = 270.0, major_ticks: u32 = 6, arc_width: f32 = 4.0, needle: bool = true
});
part!(Show { processes: bool = true, footer: bool = true, process_count: u32 = 5 });
part!(Glow { radius: f32 = 6.0 });

#[derive(Clone, Debug, Deserialize, Default, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Shape {
    #[default]
    Rectangle,
    Circle,
    Ellipse,
    Capsule,
    /// Regular polygon, or your own outline in 0..1 coordinates.
    Polygon {
        #[serde(default)]
        sides: u32,
        #[serde(default)]
        points: Vec<[f32; 2]>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skin {
    pub format: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub metrics: Metrics,
    #[serde(default)]
    pub header: Header,
    #[serde(default)]
    pub surfaces: Surfaces,
    #[serde(default)]
    pub ink: Ink,
    #[serde(default)]
    pub typography: Typography,
    #[serde(default)]
    pub meters: Meters,
    #[serde(default = "quadrants")]
    pub quadrants: Vec<Channel>,
    #[serde(default)]
    pub show: Show,
    #[serde(default)]
    pub glow: Glow,
    #[serde(default)]
    pub shape: Shape,
    #[serde(skip)]
    pub folder: Option<PathBuf>,
}

fn quadrants() -> Vec<Channel> {
    vec![Channel::Cpu, Channel::Memory, Channel::Gpu, Channel::Thermal]
}

fn cl(v: &mut f32, lo: f32, hi: f32) {
    *v = if v.is_finite() { v.clamp(lo, hi) } else { lo };
}

impl Skin {
    pub fn parse(json: &[u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Version {
            format: u32,
        }
        let v: Version = serde_json::from_slice(json).map_err(|e| format!("is not a valid skin ({e})"))?;
        if v.format != 1 {
            return Err(format!("was written for another version (format {})", v.format));
        }
        let mut s: Skin = serde_json::from_slice(json).map_err(|e| format!("is not a valid skin ({e})"))?;
        if s.id.is_empty() || s.id.chars().count() > 64 || s.name.trim().is_empty() {
            return Err("is not a valid skin (it needs a name, and an id of up to 64 characters)".into());
        }
        s.name = s.name.chars().take(48).collect();
        if let Some(t) = &mut s.header.title {
            *t = t.chars().take(32).collect();
        }
        let m = &mut s.metrics;
        cl(&mut m.corner_radius, 0.0, 40.0);
        cl(&mut m.tile_corner_radius, 0.0, 24.0);
        cl(&mut m.border_width, 0.0, 6.0);
        for v in [&mut m.padding, &mut m.header_gap, &mut m.section_spacing] {
            cl(v, 0.0, 80.0);
        }
        cl(&mut s.typography.size, 5.0, 24.0);
        let m = &mut s.meters;
        m.segments = m.segments.clamp(4, 48);
        m.columns = m.columns.clamp(1, 4);
        m.major_ticks = m.major_ticks.clamp(2, 13);
        cl(&mut m.unlit, 0.0, 1.0);
        cl(&mut m.height, 16.0, 120.0);
        cl(&mut m.start_angle, 0.0, 360.0);
        cl(&mut m.sweep_angle, 90.0, 330.0);
        cl(&mut m.arc_width, 0.0, 8.0);
        cl(&mut s.glow.radius, 0.0, 24.0);
        s.show.process_count = s.show.process_count.clamp(1, 12);
        s.quadrants.truncate(7);
        if s.quadrants.is_empty() {
            s.quadrants = quadrants();
        }
        if let Shape::Polygon { sides, points } = &mut s.shape {
            points.truncate(64);
            for p in points.iter_mut().flatten() {
                cl(p, 0.0, 1.0);
            }
            if points.len() < 3 {
                points.clear();
                *sides = (*sides).clamp(3, 24);
            }
        }
        Ok(s)
    }

    /// The background picture, checked before it is decoded.
    pub fn image(&self) -> Option<Result<image::RgbaImage, String>> {
        let (dir, name) = (self.folder.as_ref()?, self.surfaces.image.as_ref()?);
        Some(load_image(dir, name))
    }
}

fn load_image(dir: &Path, name: &str) -> Result<image::RgbaImage, String> {
    // A plain file name only: no folders, no "..", and no links leading elsewhere.
    if Path::new(name).file_name().is_none_or(|f| f != name) {
        return Err("names a picture outside its own folder".into());
    }
    let p = dir.join(name);
    let m = std::fs::symlink_metadata(&p).map_err(|_| format!("is missing its picture {name}"))?;
    if !m.is_file() {
        return Err("names a picture outside its own folder".into());
    }
    let big = || "has a picture too large to display".to_owned();
    if m.len() > MAX_IMAGE {
        return Err(big());
    }
    let bytes = std::fs::read(&p).map_err(|_| "could not be read".to_owned())?;
    let r = || image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|_| "could not be read".to_owned());
    let (w, h) = r()?.into_dimensions().map_err(|_| "has a picture that can't be read".to_owned())?;
    if w > 4096 || h > 4096 || w as u64 * h as u64 > 4_000_000 {
        return Err(big());
    }
    Ok(r()?.decode().map_err(|_| "has a picture that can't be read".to_owned())?.to_rgba8())
}

const BUILT_IN: [&str; 7] = [
    include_str!("../assets/skins/default.json"),
    include_str!("../assets/skins/dials.json"),
    include_str!("../assets/skins/traces.json"),
    include_str!("../assets/skins/rows.json"),
    include_str!("../assets/skins/columns.json"),
    include_str!("../assets/skins/terminal.json"),
    include_str!("../assets/skins/porthole.json"),
];

/// Built-in skins, then the user's, plus a message for each one that failed.
pub fn load(folder: &Path) -> (Vec<Skin>, Vec<String>) {
    let mut skins: Vec<Skin> = BUILT_IN.iter().map(|j| Skin::parse(j.as_bytes()).expect("built-in skin")).collect();
    let mut errors = vec![];
    for p in crate::linux::dir(folder).into_iter().take(MAX_ENTRIES) {
        let file = crate::linux::file_name(&p);
        let known = file.ends_with(".tligskin") || file.ends_with(".json");
        if !known || file.starts_with('.') {
            continue;
        }
        match read(&p) {
            Ok(s) if skins.iter().any(|k| k.id == s.id || k.name == s.name) => errors.push(format!("{file} repeats an existing skin name or id")),
            Ok(s) => skins.push(s),
            Err(e) => errors.push(format!("{file} {e}")),
        }
    }
    (skins, errors)
}

fn read(p: &Path) -> Result<Skin, String> {
    let (json, folder) = if p.is_dir() { (p.join("skin.json"), Some(p.to_owned())) } else { (p.to_owned(), None) };
    let m = std::fs::metadata(&json).map_err(|_| if folder.is_some() { "has no skin.json" } else { "could not be read" }.to_owned())?;
    if m.len() > MAX_MANIFEST {
        return Err("is not a valid skin (over 256 KB)".into());
    }
    let mut s = Skin::parse(&std::fs::read(&json).map_err(|_| "could not be read".to_owned())?)?;
    s.folder = folder;
    if let Some(Err(e)) = s.image() {
        return Err(e);
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(Rgba::parse("#fff"), Some(Rgba([255; 4])));
        assert_eq!(Rgba::parse("#11223344"), Some(Rgba([0x11, 0x22, 0x33, 0x44])));
        assert_eq!(Rgba::parse("clear"), Some(Rgba([0; 4])));
        for bad in ["fff", "#ff", "#gggggg", "#é1", ""] {
            assert_eq!(Rgba::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn values_are_clamped() {
        let s = Skin::parse(br#"{"format":1,"id":"x","name":"X","metrics":{"cornerRadius":900},"meters":{"style":"gauge","segments":1,"sweepAngle":10},"quadrants":[],"shape":{"kind":"polygon","sides":99}}"#).unwrap();
        assert_eq!((s.metrics.corner_radius, s.meters.segments, s.meters.sweep_angle, s.quadrants.len()), (40.0, 4, 90.0, 4));
        assert_eq!(s.shape, Shape::Polygon { sides: 24, points: vec![] });
        assert!(Skin::parse(br#"{"format":2,"id":"x","name":"X"}"#).unwrap_err().contains("another version"));
        assert!(Skin::parse(br#"{"format":1,"id":"x","name":"X","ink":{"cpu":"red"}}"#).is_err());
    }

    #[test]
    fn folders_and_escapes() {
        let d = std::env::temp_dir().join(format!("tlig-skins-{}", std::process::id()));
        let mk = |n: &str, json: &str| {
            std::fs::create_dir_all(d.join(n)).unwrap();
            std::fs::write(d.join(n).join("skin.json"), json).unwrap();
        };
        mk("ok.tligskin", r#"{"format":1,"id":"ok","name":"OK","surfaces":{"image":"p.png"}}"#);
        image::RgbaImage::new(4, 4).save(d.join("ok.tligskin/p.png")).unwrap();
        mk("up.tligskin", r#"{"format":1,"id":"up","name":"Up","surfaces":{"image":"../ok.tligskin/p.png"}}"#);
        mk("link.tligskin", r#"{"format":1,"id":"link","name":"Link","surfaces":{"image":"l.png"}}"#);
        std::os::unix::fs::symlink(d.join("ok.tligskin/p.png"), d.join("link.tligskin/l.png")).unwrap();
        mk("dup.tligskin", r#"{"format":1,"id":"default","name":"Mine"}"#);
        std::fs::create_dir_all(d.join("none.tligskin")).unwrap();
        let (skins, errors) = load(&d);
        assert_eq!(skins.len(), BUILT_IN.len() + 1);
        assert_eq!(errors.len(), 4, "{errors:?}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
