//! Output layout, write policy, and pruning (spec §4.1–4.2).
//!
//! Everything lands in a dedicated `<maps-root>/site/` dir (overridable with `--out`),
//! never written in place beside a `map.md` — several map folders already hold
//! hand-authored `tree.html` files an in-place gen would clobber. The generator only
//! ever creates, overwrites, or removes files matching its own output shape
//! (`index.html`, `<slug>/tree.html`), so pointing `--out` at a populated folder is safe
//! with no marker file, and re-reading the maps root never mistakes output for a map.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use wayfinder_core::model::Map;

use crate::render;

fn to_io(e: askama::Error) -> io::Error {
    io::Error::other(format!("template render failed: {e}"))
}

/// Full-site generation: `index.html` + every `<slug>/tree.html`, pruning the dirs of
/// maps that no longer exist. Overwrites silently — `site/` is disposable output.
pub fn generate_full(
    maps: &[Map],
    root: &Path,
    out_dir: &Path,
    watch: bool,
    initial_theme: &str,
) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir)?;
    let mut written = Vec::new();

    let index = render::render_index(maps, root, watch, initial_theme).map_err(to_io)?;
    let index_path = out_dir.join("index.html");
    fs::write(&index_path, index)?;
    written.push(index_path);

    for m in maps {
        written.push(write_tree(m, root, out_dir, watch, initial_theme)?);
    }

    prune(maps, out_dir)?;
    Ok(written)
}

/// Scoped regen (`--map <slug>`): just that map's tree plus a refreshed index (keeps the
/// grid's counts honest). No pruning — a targeted write only.
pub fn generate_one(
    maps: &[Map],
    slug: &str,
    root: &Path,
    out_dir: &Path,
    watch: bool,
    initial_theme: &str,
) -> io::Result<Vec<PathBuf>> {
    let map = maps
        .iter()
        .find(|m| m.slug == slug)
        .ok_or_else(|| io::Error::other(format!("unknown map: {slug}")))?;

    fs::create_dir_all(out_dir)?;
    let mut written = Vec::new();

    let index = render::render_index(maps, root, watch, initial_theme).map_err(to_io)?;
    let index_path = out_dir.join("index.html");
    fs::write(&index_path, index)?;
    written.push(index_path);

    written.push(write_tree(map, root, out_dir, watch, initial_theme)?);
    Ok(written)
}

fn write_tree(
    map: &Map,
    root: &Path,
    out_dir: &Path,
    watch: bool,
    initial_theme: &str,
) -> io::Result<PathBuf> {
    let dir = out_dir.join(&map.slug);
    fs::create_dir_all(&dir)?;
    let tree = render::render_tree(map, root, watch, initial_theme).map_err(to_io)?;
    let path = dir.join("tree.html");
    fs::write(&path, tree)?;
    Ok(path)
}

/// Remove the output of maps that no longer exist, touching only our own output shape:
/// delete each orphan dir's `tree.html`, then the dir itself **only if it is now empty**
/// (`remove_dir` refuses a non-empty dir, so anything the user parked there survives).
fn prune(maps: &[Map], out_dir: &Path) -> io::Result<()> {
    let keep: HashSet<&str> = maps.iter().map(|m| m.slug.as_str()).collect();
    for entry in fs::read_dir(out_dir)? {
        let p = entry?.path();
        if !p.is_dir() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if keep.contains(name) {
            continue;
        }
        let tree = p.join("tree.html");
        if tree.is_file() {
            fs::remove_file(&tree)?;
        }
        let _ = fs::remove_dir(&p); // succeeds only when the dir is now empty
    }
    Ok(())
}
