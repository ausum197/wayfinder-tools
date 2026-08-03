//! Text-snapshot integration tests for `wayfinder_ls::render`, run against the
//! small checked-in fixture maps root under `tests/fixtures/`. All tests force
//! `color = false` (the piped/`NO_COLOR` path) so assertions are exact and stable.

use std::path::PathBuf;

use wayfinder_core::model::{self, Map};
use wayfinder_ls::{render, Options};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn root_dir() -> PathBuf {
    fixtures_dir().join("root")
}

fn load_maps() -> Vec<Map> {
    model::load_root(&root_dir()).expect("fixture root should load")
}

fn only(maps: &[Map], slug: &str) -> Vec<Map> {
    vec![maps.iter().find(|m| m.slug == slug).cloned().expect("fixture map present")]
}

fn opts(map: Option<&str>, all: bool, links: bool) -> Options {
    Options {
        map: map.map(str::to_string),
        all,
        links,
        width: 80,
    }
}

/// `cwd` used across tests: the fixtures dir itself, so the maps root shows up
/// as `root/` and ticket links as `root/<map>/<subdir>/<ticket>.md` — the same
/// shape as the spec's own examples.
fn cwd() -> PathBuf {
    fixtures_dir()
}

// -- default view -----------------------------------------------------------

#[test]
fn default_view_single_map_stanza() {
    let maps = load_maps();
    let o = opts(Some("demo-map"), false, false);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    // --map drops the global header — output is exactly one stanza.
    let pad = " ".repeat(80 - "Demo Map".len() - "demo-map".len());
    let expected = format!(
        "Demo Map{pad}demo-map\n\
         \x20\x20A small demo map used to exercise every ticket state.\n\
         \x20\x201/5 resolved   1 takeable   1 claimed   2 blocked\n\
         \x20\x20next\n\
         \x20\x20\x20\x20- 01 Alpha task\n"
    );
    assert_eq!(out, expected);
}

#[test]
fn default_view_zero_ticket_map_has_no_next_block() {
    let maps = load_maps();
    let empty = only(&maps, "empty-map");
    let o = opts(None, false, false);
    let out = render(&empty, &root_dir(), &cwd(), &o, false).unwrap();

    assert!(out.starts_with("Wayfinder — 1 effort under root/    0/0 resolved\n\n"));
    assert!(out.contains("Empty Map"));
    assert!(out.contains("  A map with zero tickets, to exercise the zero-ticket edge case.\n"));
    assert!(out.contains("  0/0 resolved\n"), "tally should be just 0/0 resolved:\n{out}");
    assert!(!out.contains("next"), "zero takeable tickets should omit the next block:\n{out}");
}

#[test]
fn default_view_header_sums_across_maps() {
    let maps = load_maps();
    let o = opts(None, false, false);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    // big-map(0/7) + demo-map(1/5) + empty-map(0/0) = 1/12, three maps total.
    assert!(
        out.starts_with("Wayfinder — 3 efforts under root/    1/12 resolved\n\n"),
        "unexpected header:\n{out}"
    );
}

// -- +N more cap --------------------------------------------------------

#[test]
fn next_list_caps_at_five_with_overflow_line() {
    let maps = load_maps();
    let big = only(&maps, "big-map");
    let o = opts(None, false, false); // no --map: capped behaviour applies
    let out = render(&big, &root_dir(), &cwd(), &o, false).unwrap();

    let next_section = out.split("  next\n").nth(1).expect("next section present");
    let lines: Vec<&str> = next_section.lines().collect();
    assert_eq!(
        lines,
        vec![
            "    - 01 Task One",
            "    - 02 Task Two",
            "    - 03 Task Three",
            "    - 04 Task Four",
            "    - 05 Task Five",
            "    +2 more",
        ]
    );
}

#[test]
fn map_flag_uncaps_the_next_list() {
    let maps = load_maps();
    let o = opts(Some("big-map"), false, false);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    for n in ["One", "Two", "Three", "Four", "Five", "Six", "Seven"] {
        assert!(out.contains(&format!("Task {n}")), "missing Task {n} in:\n{out}");
    }
    assert!(
        !out.lines().any(|l| l.trim_start().starts_with('+')),
        "uncapped --map output should have no +N more line:\n{out}"
    );
}

// -- --all grouping -----------------------------------------------------

#[test]
fn all_flag_groups_by_state_with_blocked_annotations() {
    let maps = load_maps();
    let o = opts(Some("demo-map"), true, false);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    let expected_tail = "\
  takeable
    - 01 Alpha task
  claimed
    - 02 Beta task
  blocked
    - 03 Gamma task (blocked by 01)
    - 05 Epsilon task (blocked by 99 (missing))
  done
    - 04 Delta task
";
    assert!(out.ends_with(expected_tail), "got:\n{out}");
}

#[test]
fn all_flag_prints_none_yet_for_empty_groups() {
    let maps = load_maps();
    let empty = only(&maps, "empty-map");
    let o = opts(None, true, false);
    let out = render(&empty, &root_dir(), &cwd(), &o, false).unwrap();

    for heading in ["  takeable\n", "  claimed\n", "  blocked\n", "  done\n"] {
        assert!(out.contains(heading), "missing {heading:?} in:\n{out}");
    }
    assert_eq!(out.matches("- (none yet)").count(), 4);
}

// -- --links --------------------------------------------------------------

#[test]
fn links_flag_appends_cwd_relative_md_path() {
    let maps = load_maps();
    let o = opts(Some("demo-map"), false, true);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    assert!(
        out.contains("    - 01 Alpha task  root/demo-map/issues/01-alpha.md\n"),
        "got:\n{out}"
    );
}

#[test]
fn links_flag_applies_to_every_group_under_all() {
    let maps = load_maps();
    let o = opts(Some("demo-map"), true, true);
    let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();

    assert!(out.contains("- 01 Alpha task  root/demo-map/issues/01-alpha.md"));
    assert!(out.contains("- 02 Beta task  root/demo-map/issues/02-beta.md"));
    assert!(out.contains(
        "- 03 Gamma task (blocked by 01)  root/demo-map/issues/03-gamma.md"
    ));
    assert!(out.contains("- 04 Delta task  root/demo-map/issues/04-delta.md"));
}

// -- errors -----------------------------------------------------------------

#[test]
fn unknown_map_slug_is_an_error() {
    let maps = load_maps();
    let o = opts(Some("does-not-exist"), false, false);
    let err = render(&maps, &root_dir(), &cwd(), &o, false).unwrap_err();
    assert!(err.contains("does-not-exist"), "got: {err}");
}

#[test]
fn no_maps_found_is_an_error() {
    let empty_root = fixtures_dir().join("empty-root");
    let maps = model::load_root(&empty_root).expect("empty-root itself loads fine");
    assert!(maps.is_empty());

    let o = opts(None, false, false);
    let err = render(&maps, &empty_root, &cwd(), &o, false).unwrap_err();
    assert!(err.starts_with("no maps found under"), "got: {err}");
}

// -- colour off means no ANSI at all ----------------------------------------

#[test]
fn color_false_output_never_contains_ansi_escapes() {
    let maps = load_maps();
    let combos = [
        opts(None, false, false),
        opts(None, true, false),
        opts(None, false, true),
        opts(None, true, true),
        opts(Some("demo-map"), false, false),
        opts(Some("demo-map"), true, true),
        opts(Some("big-map"), false, false),
    ];
    for o in combos {
        let out = render(&maps, &root_dir(), &cwd(), &o, false).unwrap();
        assert!(!out.contains('\u{1b}'), "found ESC byte with opts {o:?}:\n{out}");
    }
}
