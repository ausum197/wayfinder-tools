//! Golden-HTML and output-policy tests for the generator (spec §5).
//!
//! Goldens are generated over the frozen fixture maps root and checked in under
//! `tests/golden/`. Output content depends only on the maps and the root's final path
//! component (`root/`), never on the output location, so the goldens are stable.

use std::fs;
use std::path::{Path, PathBuf};

use wayfinder_core::model;
use wayfinder_html::{site, theme};

/// The initial theme used by the golden tests (goldens start on the default theme).
fn pal() -> &'static str {
    theme::DEFAULT
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/root")
}

fn golden(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read golden {}: {e}", p.display()))
}

fn out_dir(tag: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(tag);
    let _ = fs::remove_dir_all(&d);
    d
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn full_site_matches_goldens_byte_for_byte() {
    let root = fixture_root();
    let maps = model::load_root(&root).unwrap();
    let out = out_dir("golden_full");

    site::generate_full(&maps, &root, &out, false, pal()).unwrap();

    assert_eq!(read(&out.join("index.html")), golden("index.html"), "index.html");
    assert_eq!(read(&out.join("alpha/tree.html")), golden("alpha_tree.html"), "alpha tree");
    assert_eq!(read(&out.join("beta/tree.html")), golden("beta_tree.html"), "beta tree");
}

#[test]
fn board_geometry_is_the_longest_path_layout() {
    // The decisive property ticket 05 proved: columns are longest-path depth, viewBox is
    // computed from the fixed reference geometry, and each blocking relation draws a bezier.
    let alpha = golden("alpha_tree.html");
    // A 01→02→03 chain (three columns) plus a claimed root in column 0 → two rows deep.
    assert!(alpha.contains(r#"viewBox="0 0 1120 310""#), "alpha viewBox");
    assert!(alpha.contains(">NO PREREQUISITES</text>"));
    assert!(alpha.contains(">DEPTH 1</text>"));
    assert!(alpha.contains(">DEPTH 2</text>"));
    // The 02→03 edge: source right edge to target left edge, midpoint control point.
    assert!(alpha.contains(r#"<path d="M700,86 C757,86 757,86 814,86""#), "02→03 edge");
    // The blocked leaf keeps the dashed stroke and its "waits on" line.
    assert!(alpha.contains(r#"stroke-dasharray="5 4""#));
    assert!(alpha.contains("task · waits on 02"));
}

#[test]
fn inline_md_renders_code_and_escapes() {
    // A backticked span in a title becomes <code>…</code> in the card and next list.
    let index = golden("index.html");
    assert!(index.contains("<code>alpha</code>"), "dest-line inline code");
    assert!(index.contains("<code>middle</code>"), "next-list inline code");
    // Nothing is emitted raw: no stray backticks survive in the rendered prose.
    assert!(!index.contains("`alpha`"));
}

#[test]
fn claimed_ticket_renders_across_board_and_index() {
    // The claimed root exercises the claim palette on the board, the claimed tally on the
    // index card, and the claimed styling in the "pick up next" list.
    let alpha = golden("alpha_tree.html");
    assert!(alpha.contains(">CLAIMED</text>"), "board CLAIMED node label");
    assert!(alpha.contains("var(--claim-bg)"), "board claim node fill");

    let index = golden("index.html");
    assert!(index.contains("<b>1</b> claimed"), "index claimed tally");
    assert!(index.contains(r#"<a href="../alpha/issues/04-claimed.md" class="claimed">"#),
        "claimed ticket flagged in the next list");
}

#[test]
fn settled_map_reads_as_resolved() {
    let index = golden("index.html");
    assert!(index.contains(r#"<div class="effort settled">"#), "beta is settled");
    assert!(index.contains("Every ticket resolved."));
}

#[test]
fn pages_embed_the_switcher_and_every_theme() {
    let root = fixture_root();
    let maps = model::load_root(&root).unwrap();
    let out = out_dir("themed");

    site::generate_full(&maps, &root, &out, false, "gruvbox").unwrap();
    let index = read(&out.join("index.html"));

    // Every palette is embedded so the reader can switch live: the default block plus a
    // data-theme block per named theme.
    assert!(index.contains("--bg:#fbfaf8"), "default palette present");
    assert!(index.contains(r#":root[data-theme="gruvbox"]"#), "gruvbox block present");
    assert!(index.contains("--bg:#282828"), "gruvbox palette present");
    // The switcher control and its options.
    assert!(index.contains(r#"<select id="wf-theme""#), "switcher select");
    assert!(index.contains(r#"<option value="vitesse">Vitesse</option>"#), "switcher options");
    // --theme picks the initial selection, applied by the pre-paint script.
    assert!(index.contains(r#"||"gruvbox""#), "initial theme baked into pre-paint script");
    // Layout untouched.
    assert!(index.contains(r#"<div class="grid">"#));
}

#[test]
fn full_gen_prunes_orphaned_map_dirs() {
    let root = fixture_root();
    let maps = model::load_root(&root).unwrap();
    let out = out_dir("prune");

    site::generate_full(&maps, &root, &out, false, pal()).unwrap();
    // Plant a stale map dir shaped like our own output.
    let ghost = out.join("ghost");
    fs::create_dir_all(&ghost).unwrap();
    fs::write(ghost.join("tree.html"), "stale").unwrap();

    // A full regen removes the orphan but keeps the real maps.
    site::generate_full(&maps, &root, &out, false, pal()).unwrap();
    assert!(!ghost.exists(), "orphan map dir pruned");
    assert!(out.join("alpha/tree.html").is_file());
    assert!(out.join("beta/tree.html").is_file());
}

#[test]
fn scoped_regen_leaves_other_trees_untouched() {
    let root = fixture_root();
    let maps = model::load_root(&root).unwrap();
    let out = out_dir("scoped");

    site::generate_full(&maps, &root, &out, false, pal()).unwrap();
    // Tamper with beta's tree; a scoped alpha regen must not touch it.
    let beta = out.join("beta/tree.html");
    fs::write(&beta, "SENTINEL").unwrap();

    site::generate_one(&maps, "alpha", &root, &out, false, pal()).unwrap();

    assert_eq!(read(&beta), "SENTINEL", "beta tree untouched by --map alpha");
    assert_eq!(read(&out.join("alpha/tree.html")), golden("alpha_tree.html"), "alpha regenerated");
}

#[test]
fn unknown_map_is_an_error() {
    let root = fixture_root();
    let maps = model::load_root(&root).unwrap();
    let out = out_dir("unknown");
    assert!(site::generate_one(&maps, "nope", &root, &out, false, pal()).is_err());
}
