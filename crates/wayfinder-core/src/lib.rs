//! `wayfinder-core` — the shared Wayfinder domain: maps, tickets, their computed
//! state, and the blocking graph. A std-only, zero-dependency leaf crate depended on
//! by the TUI, the `wayfinder-ls` overview, and the `wayfinder-html` generator.
//!
//! Everything the tools need is re-exported through the `model` module — no tool
//! re-parses the maps.

pub mod model;
