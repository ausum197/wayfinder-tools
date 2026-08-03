//! wayfinder — a live, animated terminal UI for local Wayfinder maps.
//!
//! Reads the `.wayfinder/` folder of markdown maps and tickets, renders them with
//! colored, animated state, and reloads automatically when the files change on disk.

mod app;
mod graph;
mod theme;
mod ui;

// The model and the filesystem watcher now live in shared workspace crates. Re-import
// them under their familiar names so `crate::model` keeps resolving across modules.
use wayfinder_core::model;
use wayfinder_watch as watch;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use app::App;

/// A live, animated terminal UI for local Wayfinder maps.
#[derive(Parser, Debug)]
#[command(name = "wayfinder", version, about, long_about = None)]
struct Cli {
    /// Path to the wayfinder folder, or a project directory that contains one.
    /// Defaults to the current directory. The folder need not be named `.wayfinder`:
    /// any directory holding `<slug>/map.md` subfolders works.
    path: Option<PathBuf>,

    /// Explicit wayfinder folder (overrides the positional path).
    #[arg(short, long, value_name = "DIR")]
    dir: Option<PathBuf>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let input = cli.dir.or(cli.path);
    let root = resolve_root(input)?;

    let maps = model::load_root(&root)
        .with_context(|| format!("failed to read wayfinder maps in {}", root.display()))?;

    // Live reload: keep the watcher alive for the whole run; ignore if it can't start.
    let watch = watch::spawn(&root);

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, App::new(root, maps), watch.as_ref().map(|(_, rx)| rx));
    ratatui::restore();
    result
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    mut app: App,
    reload_rx: Option<&std::sync::mpsc::Receiver<Vec<PathBuf>>>,
) -> Result<()> {
    // ~30 fps: fast enough for smooth pulses, cheap enough to idle politely.
    let frame = Duration::from_millis(33);

    while !app.should_quit {
        terminal.draw(|f| ui::draw(f, &mut app))?;

        // Drain any filesystem events into a single debounced reload.
        if let Some(rx) = reload_rx {
            let mut dirty = false;
            while rx.try_recv().is_ok() {
                dirty = true;
            }
            if dirty {
                app.mark_dirty();
            }
        }
        app.maybe_reload();

        if event::poll(frame)? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.on_key(key);
                }
            }
        }
    }
    Ok(())
}

/// Work out which folder holds the maps. Delegates to the shared
/// [`model::resolve_root`] so the TUI, `wayfinder-ls`, and `wayfinder-html` all resolve
/// roots identically; adds an anyhow context on failure.
fn resolve_root(input: Option<PathBuf>) -> Result<PathBuf> {
    model::resolve_root(input).map_err(anyhow::Error::from)
}
