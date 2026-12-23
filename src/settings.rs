//! Preferences, saved as JSON in ~/.config/tlig-benchmark/settings.json.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Tint {
    /// Colors from the current Omarchy theme, or Dark on other desktops.
    #[default]
    System,
    Light,
    Dark,
    Green,
    Amber,
    Blue,
    Red,
    Purple,
    Mono,
}

impl Tint {
    pub const ALL: [Tint; 9] = [Tint::System, Tint::Light, Tint::Dark, Tint::Green, Tint::Amber, Tint::Blue, Tint::Red, Tint::Purple, Tint::Mono];
    pub fn name(self) -> &'static str {
        ["Match system", "Light", "Dark", "Green", "Amber", "Blue", "Red", "Purple", "Mono"][self as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub tint: Tint,
    /// 0 (gray) to 10 (vivid).
    pub saturation: u8,
    pub fahrenheit: bool,
    pub bits: bool,
    /// 100..=200
    pub text_size: u16,
    pub interval_ms: u64,
    pub frame_rate: u16,
    pub history_s: u32,
    pub high_contrast: bool,
    pub glow: bool,
    pub row_highlights: bool,
    pub include_self: bool,
    pub kernel_threads: bool,
    pub close_to_tray: bool,
    pub check_updates: bool,
    pub remote: bool,
    pub remote_port: u16,
    pub skin: String,
    pub popout_on_top: bool,
    pub page: String,
    pub device: String,
    pub sidebar: bool,
    pub cpu_view: String,
    pub process_view: String,
    /// table -> (column, ascending)
    pub sort: BTreeMap<String, (String, bool)>,
    /// table -> hidden columns
    pub hidden: BTreeMap<String, Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            tint: Tint::System,
            saturation: 7,
            fahrenheit: false,
            bits: false,
            text_size: 100,
            interval_ms: 1000,
            frame_rate: 30,
            history_s: 120,
            high_contrast: false,
            glow: true,
            row_highlights: true,
            include_self: true,
            kernel_threads: false,
            close_to_tray: false,
            check_updates: false,
            remote: false,
            remote_port: 8686,
            skin: "default".into(),
            popout_on_top: true,
            page: "Summary".into(),
            device: "cpu".into(),
            sidebar: true,
            cpu_view: "Logical processors".into(),
            process_view: "Apps".into(),
            sort: BTreeMap::new(),
            hidden: BTreeMap::new(),
        }
    }
}

impl Settings {
    fn path() -> std::path::PathBuf {
        crate::paths::config().join("settings.json")
    }
    pub fn load() -> Self {
        let mut s: Settings = std::fs::read(Self::path()).ok().and_then(|b| Self::parse(&b)).unwrap_or_default();
        s.clamp();
        s
    }
    /// One bad value falls back to its default instead of losing every setting.
    fn parse(b: &[u8]) -> Option<Self> {
        let mine: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(b).ok()?;
        let mut all = serde_json::to_value(Settings::default()).ok()?;
        for (k, v) in mine {
            let mut next = all.clone();
            next[k.as_str()] = v;
            if serde_json::from_value::<Settings>(next.clone()).is_ok() {
                all = next;
            }
        }
        serde_json::from_value(all).ok()
    }
    fn clamp(&mut self) {
        self.saturation = self.saturation.min(10);
        self.text_size = self.text_size.clamp(100, 200);
        self.interval_ms = self.interval_ms.clamp(250, 10_000);
        self.frame_rate = self.frame_rate.clamp(1, 240);
        self.history_s = self.history_s.clamp(30, 3600);
        self.remote_port = self.remote_port.max(1024);
    }
    pub fn save(&self) -> Result<(), String> {
        let b = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        crate::paths::write_atomic(&Self::path(), &b).map_err(|e| format!("Couldn't save settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bad_value_keeps_the_rest() {
        let s = Settings::parse(br#"{"fahrenheit":true,"tint":"Plaid","text_size":"big","bits":true,"unknown":1}"#).unwrap();
        assert!(s.fahrenheit && s.bits);
        assert_eq!((s.tint, s.text_size), (Tint::System, 100));
        assert!(Settings::parse(b"nope").is_none());
    }
}
