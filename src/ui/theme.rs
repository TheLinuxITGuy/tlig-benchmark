//! Colors, fonts and text sizes.

use crate::settings::{Settings, Tint};
use crate::egui;
use crate::egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, ecolor::Hsva};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub cpu: Color32,
    pub kernel: Color32,
    pub mem: Color32,
    pub gpu: Color32,
    pub npu: Color32,
    pub disk: Color32,
    pub net: Color32,
    pub power: Color32,
    pub temp: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub glow: bool,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const DARK: Palette = Palette {
    dark: true,
    bg: c(0x0b0e13),
    panel: c(0x10141b),
    card: c(0x151a23),
    line: c(0x283142),
    text: c(0xe9eef6),
    dim: c(0x94a1b5),
    accent: c(0x5b9bff),
    cpu: c(0x4ade80),
    kernel: c(0xf87171),
    mem: c(0xc084fc),
    gpu: c(0x60a5fa),
    npu: c(0xf472b6),
    disk: c(0x2dd4bf),
    net: c(0x38bdf8),
    power: c(0xfacc15),
    temp: c(0xfb923c),
    good: c(0x4ade80),
    warn: c(0xfbbf24),
    bad: c(0xf87171),
    glow: true,
};

const LIGHT: Palette = Palette {
    dark: false,
    bg: c(0xf4f6f9),
    panel: c(0xe9edf3),
    card: c(0xffffff),
    line: c(0xc9d1dd),
    text: c(0x161b24),
    dim: c(0x55617a),
    accent: c(0x1f5fd1),
    cpu: c(0x15803d),
    kernel: c(0xc81e1e),
    mem: c(0x8b2fd6),
    gpu: c(0x1d5fd6),
    npu: c(0xbe1f73),
    disk: c(0x0b7a70),
    net: c(0x0472a8),
    power: c(0x926200),
    temp: c(0xb84a0a),
    good: c(0x15803d),
    warn: c(0x926200),
    bad: c(0xc81e1e),
    glow: false,
};

impl Palette {
    pub fn new(s: &Settings, system: Option<&Palette>) -> Self {
        let mut p = match s.tint {
            Tint::System => *system.unwrap_or(&DARK),
            Tint::Light => LIGHT,
            Tint::Dark => DARK,
            Tint::Green => mono(0.36, 0.75),
            Tint::Amber => mono(0.11, 0.85),
            Tint::Blue => mono(0.58, 0.72),
            Tint::Red => mono(0.0, 0.75),
            Tint::Purple => mono(0.77, 0.6),
            Tint::Mono => mono(0.0, 0.0),
        };
        if s.saturation != 7 {
            let k = s.saturation as f32 / 7.0;
            p.each(|c| {
                let mut h = Hsva::from(*c);
                h.s = (h.s * k).clamp(0.0, 1.0);
                *c = h.into();
            });
        }
        if s.high_contrast {
            let (ink, paper) = if p.dark { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
            (p.bg, p.panel, p.card, p.text, p.dim, p.line) = (paper, paper, paper, ink, ink, ink);
            p.glow = false;
        }
        p.glow &= s.glow;
        p
    }

    fn each(&mut self, mut f: impl FnMut(&mut Color32)) {
        for c in [
            &mut self.bg, &mut self.panel, &mut self.card, &mut self.line, &mut self.text, &mut self.dim, &mut self.accent, &mut self.cpu, &mut self.kernel, &mut self.mem, &mut self.gpu, &mut self.npu,
            &mut self.disk, &mut self.net, &mut self.power, &mut self.temp, &mut self.good, &mut self.warn, &mut self.bad,
        ] {
            f(c);
        }
    }

    pub fn load(&self, pct: f32) -> Color32 {
        if pct >= 90.0 { self.bad } else if pct >= 70.0 { self.warn } else { self.good }
    }

    pub fn apply(&self, ctx: &egui::Context, text_size: u16) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = self.bg;
        v.window_fill = self.card;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.extreme_bg_color = mix(self.bg, if self.dark { Color32::BLACK } else { Color32::WHITE }, 0.4);
        v.faint_bg_color = mix(self.bg, self.text, 0.035);
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = mix(self.bg, self.accent, 0.38);
        v.selection.stroke = Stroke::new(1.0, self.text);
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.bad;
        let r = CornerRadius::same(6);
        let w = &mut v.widgets;
        for (s, amount, line) in [(&mut w.noninteractive, 0.0, self.line), (&mut w.inactive, 0.09, self.line), (&mut w.hovered, 0.16, self.dim), (&mut w.active, 0.24, self.accent), (&mut w.open, 0.12, self.dim)] {
            s.bg_fill = mix(self.card, self.text, amount);
            s.weak_bg_fill = s.bg_fill;
            s.bg_stroke = Stroke::new(1.0, line);
            s.fg_stroke = Stroke::new(1.0, self.text);
            s.corner_radius = r;
            s.expansion = 0.0;
        }
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = r;
        // Keyboard focus must be easy to see.
        v.widgets.active.bg_stroke = Stroke::new(2.0, self.accent);
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.text_styles = [
                (TextStyle::Small, FontId::proportional(12.5)),
                (TextStyle::Body, FontId::proportional(14.5)),
                (TextStyle::Button, FontId::proportional(14.5)),
                (TextStyle::Monospace, FontId::monospace(13.0)),
                (TextStyle::Heading, FontId::new(24.0, heading())),
            ]
            .into();
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.spacing.button_padding = egui::vec2(10.0, 5.0);
            s.spacing.interact_size.y = 26.0;
            s.spacing.scroll = egui::style::ScrollStyle::solid();
            s.spacing.scroll.bar_width = 8.0;
            s.interaction.selectable_labels = false;
        });
        ctx.set_zoom_factor(text_size as f32 / 100.0);
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

/// One phosphor color. Readings differ in brightness instead of hue.
fn mono(h: f32, s: f32) -> Palette {
    let k = |s2: f32, v: f32| -> Color32 { Hsva::new(h, s * s2, v, 1.0).into() };
    // Hsva is linear, so dark values here are smaller than they look.
    let mut p = Palette {
        dark: true,
        bg: k(0.9, 0.006),
        panel: k(0.9, 0.009),
        card: k(0.9, 0.013),
        line: k(0.8, 0.06),
        text: k(0.25, 0.86),
        dim: k(0.5, 0.36),
        accent: k(0.9, 0.65),
        ..DARK
    };
    (p.cpu, p.kernel, p.mem, p.gpu, p.npu, p.disk, p.net, p.power, p.temp) =
        (k(0.9, 0.8), k(0.7, 0.32), k(0.85, 0.7), k(0.8, 0.6), k(0.8, 0.55), k(0.9, 0.7), k(0.85, 0.62), k(0.7, 0.9), k(0.6, 0.82));
    (p.good, p.warn, p.bad) = (k(0.9, 0.7), k(0.6, 0.85), k(0.2, 1.0));
    p
}

/// Follows the current Omarchy theme and notices when it changes.
#[derive(Default)]
pub struct SystemTheme {
    pub palette: Option<Palette>,
    text: String,
    checked: Option<std::time::Instant>,
}

impl SystemTheme {
    /// True when the colors changed.
    pub fn poll(&mut self) -> bool {
        if self.checked.is_some_and(|c| c.elapsed().as_secs() < 2) {
            return false;
        }
        self.checked = Some(std::time::Instant::now());
        let text = [crate::paths::state_home(), crate::paths::config_home()].iter().find_map(|d| std::fs::read_to_string(d.join("omarchy/current/theme/colors.toml")).ok()).unwrap_or_default();
        if text == self.text {
            return false;
        }
        self.palette = omarchy(&text);
        self.text = text;
        true
    }
}

fn omarchy(t: &str) -> Option<Palette> {
    let get = |k: &str| -> Option<Color32> {
        let v = t.lines().find_map(|l| {
            let (a, b) = l.split_once('=')?;
            (a.trim() == k).then(|| b.trim().trim_matches('"'))
        })?;
        Color32::from_hex(v).ok()
    };
    let (bg, text) = (get("background")?, get("foreground")?);
    let dark = luma(bg) < luma(text);
    let base = if dark { DARK } else { LIGHT };
    // Themes reuse colors freely; a reading must still stand out from the background.
    let pick = |keys: &[&str], or: Color32| keys.iter().filter_map(|k| get(k)).find(|c| contrast(*c, bg) >= 3.0).map_or(or, |mut c| {
        // Themes pick these for large blocks of color; here they are also text.
        for _ in 0..12 {
            if contrast(c, bg) >= 5.0 {
                break;
            }
            c = mix(c, text, 0.1);
        }
        c
    });
    Some(Palette {
        dark,
        bg,
        panel: get("dark_background").or(get("color0")).unwrap_or(mix(bg, Color32::BLACK, 0.2)),
        card: get("lighter_background").unwrap_or(mix(bg, text, 0.05)),
        line: mix(bg, text, 0.2),
        text,
        dim: mix(bg, text, 0.68),
        accent: pick(&["accent", "blue", "color4"], base.accent),
        cpu: pick(&["bright_green", "green", "color2"], base.cpu),
        kernel: pick(&["red", "bright_red", "color1"], base.kernel),
        mem: pick(&["bright_magenta", "magenta", "color5"], base.mem),
        gpu: pick(&["bright_blue", "blue", "color4"], base.gpu),
        npu: pick(&["bright_magenta", "color13"], base.npu),
        disk: pick(&["cyan", "color6"], base.disk),
        net: pick(&["bright_cyan", "blue", "color14"], base.net),
        power: pick(&["yellow", "color3"], base.power),
        temp: pick(&["orange", "bright_yellow", "color11"], base.temp),
        good: pick(&["green", "bright_green", "color2"], base.good),
        warn: pick(&["yellow", "color3"], base.warn),
        bad: pick(&["red", "bright_red", "color1"], base.bad),
        glow: dark,
    })
}

fn luma(c: Color32) -> f32 {
    let [r, g, b, _] = egui::Rgba::from(c).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luma(a) + 0.05, luma(b) + 0.05);
    a.max(b) / a.min(b)
}

pub fn heading() -> FontFamily {
    FontFamily::Name("heading".into())
}
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let mut add = |n: &str, b: &'static [u8]| f.font_data.insert(n.into(), Arc::new(FontData::from_static(b)));
    add("barlow", include_bytes!("../../assets/fonts/Barlow-Regular.ttf"));
    add("barlow-bold", include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf"));
    add("chakra", include_bytes!("../../assets/fonts/ChakraPetch-SemiBold.ttf"));
    add("plex", include_bytes!("../../assets/fonts/IBMPlexMono-Medium.ttf"));
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    // The defaults stay behind ours for symbols and scripts these fonts lack.
    let rest = f.families[&FontFamily::Proportional].clone();
    let with = |first: &str| -> Vec<String> { std::iter::once(first.to_owned()).chain(rest.clone()).collect() };
    f.families.insert(heading(), with("chakra"));
    f.families.insert(bold(), with("barlow-bold"));
    f.families.insert(FontFamily::Proportional, with("barlow"));
    f.families.get_mut(&FontFamily::Monospace).unwrap().splice(0..0, ["plex".into(), "phosphor".into()]);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tint_is_readable() {
        for tint in Tint::ALL {
            for hc in [false, true] {
                let p = Palette::new(&Settings { tint, high_contrast: hc, ..Default::default() }, None);
                for (n, c, min) in [("text", p.text, 7.0), ("dim", p.dim, 4.5), ("cpu", p.cpu, 3.0), ("kernel", p.kernel, 3.0), ("mem", p.mem, 3.0), ("power", p.power, 3.0), ("accent", p.accent, 3.0)] {
                    for (b, bg) in [("bg", p.bg), ("panel", p.panel), ("card", p.card)] {
                        assert!(contrast(c, bg) >= min, "{tint:?} {n} on {b}: {:.1}", contrast(c, bg));
                    }
                }
            }
        }
    }

    #[test]
    fn omarchy_colors() {
        let p = omarchy("mode = \"dark\"\naccent = \"#faa968\"\nbackground = \"#05182e\"\nforeground = \"#f6dcac\"\nred = \"#06192f\"\n").unwrap();
        assert!(p.dark);
        assert_eq!(p.accent, c(0xfaa968));
        assert_eq!(p.bad, DARK.bad, "an unreadable theme color is replaced");
        assert!(omarchy("").is_none());
    }
}
