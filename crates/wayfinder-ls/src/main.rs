//! `wayfinder-ls` — a one-shot terminal overview of local Wayfinder maps: a stanza
//! per map showing its state at a glance. Reads maps through `wayfinder-core`; it
//! never re-parses files itself. See the companion-binaries spec (§3) for the
//! exact output contract, implemented in [`wayfinder_ls::render`].

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use wayfinder_core::model;
use wayfinder_ls::{render, Options};

/// A one-shot text overview of local Wayfinder maps.
#[derive(Parser, Debug)]
#[command(name = "wayfinder-ls", version, about, long_about = None)]
struct Cli {
    /// Path to the wayfinder folder, or a project directory that contains one.
    /// Defaults to the current directory. The folder need not be named `.wayfinder`:
    /// any directory holding `<slug>/map.md` subfolders works.
    path: Option<PathBuf>,

    /// Explicit wayfinder folder (alias for the positional PATH).
    #[arg(short, long, value_name = "DIR")]
    dir: Option<PathBuf>,

    /// Print only this map's stanza, with an uncapped `next` list.
    #[arg(long, value_name = "SLUG")]
    map: Option<String>,

    /// Replace `next` with every ticket, grouped takeable/claimed/blocked/done.
    #[arg(short = 'a', long)]
    all: bool,

    /// Append each printed ticket's `.md` path (relative to the cwd).
    #[arg(long)]
    links: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let input = cli.dir.or(cli.path);

    let root = match model::resolve_root(input) {
        Ok(root) => root,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let maps = match model::load_root(&root) {
        Ok(maps) => maps,
        Err(e) => {
            eprintln!("failed to read wayfinder maps in {}: {e}", root.display());
            return ExitCode::FAILURE;
        }
    };

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&w| w > 0)
        .unwrap_or(80);
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();

    let opts = Options {
        map: cli.map,
        all: cli.all,
        links: cli.links,
        width,
    };

    match render(&maps, &root, &cwd, &opts, color) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
