//! Where files live.

use std::path::PathBuf;

const APP: &str = "tlig-benchmark";

pub fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| ".".into())
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

pub fn config_home() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home)
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        xdg("XDG_CONFIG_HOME", ".config")
    }
}

pub fn config() -> PathBuf {
    config_home().join(APP)
}

pub fn data() -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) { config() } else { xdg("XDG_DATA_HOME", ".local/share").join(APP) }
}

pub fn state_home() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state")
}

pub fn cache() -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) { config().join("cache") } else { xdg("XDG_CACHE_HOME", ".cache").join(APP) }
}

pub fn recordings() -> PathBuf {
    data().join("recordings")
}

pub fn skins() -> PathBuf {
    data().join("skins")
}

/// Writes a file so a crash can't leave half of it behind.
pub fn write_atomic(p: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, p)
}
