//! TLIG Benchmark: a free system monitor, flight recorder and benchmark.

// Drawing functions take a position, a size, a color and a value each; bundling them hides more than it helps.
#![allow(clippy::too_many_arguments, clippy::new_without_default)]

pub mod diskspace;
pub mod engine;
pub mod fmt;
pub mod history;
pub mod jobs;
pub mod linux;
pub mod model;
pub mod paths;
pub mod recorder;
pub mod settings;
pub use eframe::egui;
pub mod bench;
pub mod skins;
pub mod remote;
pub mod update;
pub mod tray;
pub mod i18n;
pub mod ui;
