//! `wayfinder-html` — a static-site generator for local Wayfinder maps (spec §4).
//!
//! Reads the maps through `wayfinder-core`, writes `index.html` + per-map `tree.html`
//! into a dedicated `site/` dir, and exits — or, under `--watch`, regenerates on change
//! and live-reloads open browsers via a localhost SSE helper. HTML/CSS live in editable
//! askama templates; the SVG decision-tree board is laid out in Rust.
//!
//! The pieces:
//! - [`inline`] — the backtick-only inline-markdown escaper.
//! - [`layout`] — the pure-Rust longest-path SVG board.
//! - [`render`] — map → rendered `index.html` / `tree.html`.
//! - [`site`] — output location, write policy, and pruning.
//! - [`serve`] — watch mode and the SSE live-reload helper.

pub mod inline;
pub mod layout;
pub mod render;
pub mod serve;
pub mod site;
pub mod theme;
