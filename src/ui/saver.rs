//! The screensaver: a tunnel of rings and drifting sparks. Processor load
//! sets the speed, each ring segment is one core, and temperature warms the colors.

use super::theme::{Palette, heading, mix};
use crate::fmt;
use crate::model::Snapshot;
use crate::settings::Settings;
use crate::egui::*;

#[derive(Default)]
pub struct Saver {
    phase: f32,
    load: f32,
    cores: Vec<f32>,
}

/// Repeatable "random" number for a star.
fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ k.wrapping_mul(0x85EB_CA77);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}

impl Saver {
    pub fn show(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, set: &Settings) {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let ease = 1.0 - (-dt * 2.0).exp();
        self.load += (s.cpu.usage.unwrap_or(0.0) / 100.0 - self.load) * ease;
        self.cores.resize(s.cpu.cores.len(), 0.0);
        for (c, n) in self.cores.iter_mut().zip(&s.cpu.cores) {
            *c += (n.usage / 100.0 - *c) * ease;
        }
        self.phase += dt * (0.05 + self.load * 0.55);
        let r = ui.max_rect();
        let g = ui.painter();
        g.rect_filled(r, 0.0, Color32::BLACK);
        // The center drifts, so nothing stays in one place long enough to burn in.
        let t = self.phase;
        let o = r.center() + vec2((t * 0.7).sin() * r.width() * 0.06, (t * 0.9).cos() * r.height() * 0.05);
        let far = r.size().length() * 0.62;
        let heat = ((s.hotspot().unwrap_or(40.0) - 40.0) / 50.0).clamp(0.0, 1.0);
        // Blue when cool, through violet, to orange when hot.
        let base: Color32 = ecolor::Hsva::new((0.56 + heat * 0.5).fract(), 0.72, 1.0, 1.0).into();
        for i in 0..220 {
            let z = (hash(i, 1) + t * (0.4 + hash(i, 2) * 0.6)).fract();
            let a = hash(i, 3) * std::f32::consts::TAU + t * 0.1;
            let d = z * z * far;
            let q = o + Vec2::angled(a) * d;
            let tail = o + Vec2::angled(a) * (d - (2.0 + self.load * 60.0) * z).max(0.0);
            g.line_segment([tail, q], Stroke::new(0.6 + z * 1.8, mix(base, Color32::WHITE, 0.4).gamma_multiply((z * 1.3).min(1.0))));
        }
        let n = self.cores.len().max(1);
        let rings = 9;
        for k in 0..rings {
            let z = ((k as f32 + t.fract() * 2.0) / rings as f32).fract();
            let rad = z * z * far * 0.9 + 6.0;
            let fade = (z * 3.0).min(1.0) * (1.0 - z).powf(0.4);
            let turn = t * 0.25 + k as f32 * 0.35;
            for (i, c) in self.cores.iter().enumerate() {
                let (a, b) = (i as f32 / n as f32, (i as f32 + 0.82) / n as f32);
                let steps = (16 / n).max(3);
                let pts: Vec<Pos2> = (0..=steps).map(|j| o + Vec2::angled(turn + (a + (b - a) * j as f32 / steps as f32) * std::f32::consts::TAU) * rad).collect();
                let col = if *c > 0.75 { mix(base, p.bad, (*c - 0.75) * 4.0) } else { base };
                let w = 1.0 + z * 10.0 * (0.25 + c);
                g.add(Shape::line(pts.clone(), Stroke::new(w * 2.6, col.gamma_multiply(0.16 * fade * (0.5 + c)))));
                g.add(Shape::line(pts, Stroke::new(w, col.gamma_multiply((fade * (0.4 + 0.9 * c)).min(1.0)))));
            }
        }
        let y = r.bottom() - 54.0 + (t * 0.3).sin() * 14.0;
        let x = r.center().x + (t * 0.21).cos() * r.width() * 0.2;
        let line = [
            format!("CPU {}", fmt::opt(s.cpu.usage, |v| format!("{v:.0}%"))),
            format!("MEM {}", fmt::opt(s.mem.pct(), |v| format!("{v:.0}%"))),
            format!("GPU {}", fmt::opt(s.gpu_busy(), |v| format!("{v:.0}%"))),
            fmt::opt(s.hotspot(), |v| fmt::temp(v, set.fahrenheit)),
        ]
        .join("     ");
        g.text(pos2(x, y), Align2::CENTER_CENTER, line, FontId::new(20.0, heading()), mix(base, Color32::WHITE, 0.5).gamma_multiply(0.7));
        ui.ctx().set_cursor_icon(CursorIcon::None);
    }
}
