//! `wayfinder-html` — generate a static HTML view of local Wayfinder maps.
//!
//! One-shot by default (write the site and exit, for scripts / CI); `--watch` keeps
//! running, regenerating on change and live-reloading open browsers. See the
//! companion-binaries spec §4 for the full contract.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use wayfinder_core::model;
use wayfinder_html::{serve, site, theme};

/// Generate a static HTML view (index + per-map decision trees) of local Wayfinder maps.
#[derive(Parser, Debug)]
#[command(name = "wayfinder-html", version, about, long_about = None)]
struct Cli {
    /// Path to the maps folder, or a project directory that contains a `.scratch/` or
    /// `.wayfinder/`. Defaults to the current directory.
    path: Option<PathBuf>,

    /// Explicit maps folder (alias for the positional PATH).
    #[arg(short, long, value_name = "DIR")]
    dir: Option<PathBuf>,

    /// Output directory (default: `<maps-root>/site/`).
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,

    /// Regenerate just this map's tree (plus a refreshed index). Ignored under `--watch`.
    #[arg(long, value_name = "SLUG")]
    map: Option<String>,

    /// Colour theme: default, gruvbox, catppuccin, tokyo-night, nord, vitesse.
    #[arg(long, value_name = "NAME", default_value = theme::DEFAULT)]
    theme: String,

    /// Keep running: regenerate on change and live-reload open browsers.
    #[arg(long)]
    watch: bool,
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
    if maps.is_empty() {
        eprintln!("no maps found under {}", root.display());
        return ExitCode::FAILURE;
    }

    // Unknown --map is an error before we touch the filesystem.
    if let Some(slug) = &cli.map {
        if !maps.iter().any(|m| &m.slug == slug) {
            eprintln!("unknown map: {slug}");
            return ExitCode::FAILURE;
        }
    }

    // Validate the initial theme up front so a typo fails before any files are written.
    if !theme::is_valid(&cli.theme) {
        eprintln!("unknown theme: {} (choose one of: {})", cli.theme, theme::NAMES.join(", "));
        return ExitCode::FAILURE;
    }

    let out_dir = cli.out.unwrap_or_else(|| root.join("site"));

    if cli.watch {
        if let Err(e) = serve::run(root, out_dir, cli.theme) {
            eprintln!("wayfinder-html: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    let result = match &cli.map {
        Some(slug) => site::generate_one(&maps, slug, &root, &out_dir, false, &cli.theme),
        None => site::generate_full(&maps, &root, &out_dir, false, &cli.theme),
    };

    match result {
        Ok(files) => {
            println!(
                "wayfinder-html: wrote {} file{} to {}",
                files.len(),
                if files.len() == 1 { "" } else { "s" },
                out_dir.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wayfinder-html: {e}");
            ExitCode::FAILURE
        }
    }
}
