//! Colors and the small bit of math that makes them move.
//!
//! Everything animated is a function of one number: seconds since the app started.
//! A frame recomputes colors from that clock, so the same helpers drive the focus
//! border, the frontier "wave", the selected-row shimmer, and the live indicator.

use ratatui::style::Color;

pub type Rgb = (u8, u8, u8);

// Base surface + text.
pub const BG: Rgb = (0x0d, 0x11, 0x17);
pub const PANEL: Rgb = (0x12, 0x17, 0x20);
pub const FG: Rgb = (0xc9, 0xd1, 0xd9);
pub const MUTED: Rgb = (0x6e, 0x76, 0x81);
pub const FAINT: Rgb = (0x44, 0x4c, 0x56);

// Accent (focus / brand) — teal.
pub const ACCENT_DIM: Rgb = (0x0f, 0x4c, 0x47);
pub const ACCENT: Rgb = (0x2d, 0xd4, 0xbf);
pub const ACCENT_HI: Rgb = (0x9c, 0xf6, 0xe9);

// Per-state color pairs: dim base → bright edge.
pub const FRONTIER_DIM: Rgb = (0x14, 0x6c, 0x38);
pub const FRONTIER_HI: Rgb = (0x5e, 0xf7, 0x8f);

pub const CLAIMED_DIM: Rgb = (0x8a, 0x5a, 0x0c);
pub const CLAIMED_HI: Rgb = (0xfd, 0xe0, 0x47);

pub const BLOCKED_DIM: Rgb = (0x2c, 0x33, 0x3d);
pub const BLOCKED_HI: Rgb = (0x76, 0x80, 0x8c);

pub const DONE_DIM: Rgb = (0x1c, 0x3a, 0x52);
pub const DONE_HI: Rgb = (0x56, 0xc7, 0xf5);

pub fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

/// Linear blend between two colors, `t` clamped to `0..=1`.
pub fn lerp(a: Rgb, b: Rgb, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// A smooth 0→1→0 pulse. `secs` is the animation clock, `period` the full cycle length.
pub fn pulse(secs: f32, period: f32) -> f32 {
    let phase = (secs / period) * std::f32::consts::TAU;
    0.5 - 0.5 * phase.cos()
}

/// A pulse whose phase is offset per row, so a column of glyphs ripples like a wave
/// instead of blinking in unison.
pub fn wave(secs: f32, period: f32, index: usize) -> f32 {
    pulse(secs + index as f32 * 0.13, period)
}

/// Ease a one-shot fade from `1.0` down to `0.0` over `dur` seconds. Used for the
/// "updated" flash after a reload.
pub fn fade_out(age: f32, dur: f32) -> f32 {
    (1.0 - age / dur).clamp(0.0, 1.0)
}
