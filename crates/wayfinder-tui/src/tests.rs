//! Headless tests: parsing/state/tree semantics, plus rendering smoke tests over a
//! range of terminal sizes (including degenerate ones) to catch layout-math panics.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

use crate::app::{App, Focus, Overlay, ViewMode};
use crate::model::{self, TicketState};

// -- Parsing & semantics ---------------------------------------------------

#[test]
fn frontmatter_splits_keys_and_body() {
    let (fm, body) = model::parse_frontmatter(
        "---\ntitle: Hello\nstatus: open\nblocked-by: [a, b]\n---\n\n## Question\nbody line\n",
    );
    assert_eq!(fm.get("title").unwrap(), "Hello");
    assert_eq!(fm.get("status").unwrap(), "open");
    assert!(body.starts_with("## Question"));
    assert!(body.contains("body line"));
}

#[test]
fn no_frontmatter_is_all_body() {
    let (fm, body) = model::parse_frontmatter("# just markdown\ntext\n");
    assert!(fm.is_empty());
    assert!(body.starts_with("# just markdown"));
}

#[test]
fn states_follow_the_blocking_rules() {
    let root = fixture();
    let maps = model::load_root(&root).unwrap();
    let alpha = maps.iter().find(|m| m.slug == "alpha").unwrap();

    let state_of = |slug: &str| {
        let i = alpha.tickets.iter().position(|t| t.slug == slug).unwrap();
        alpha.states[i]
    };
    assert_eq!(state_of("00-root"), TicketState::Frontier); // open, unclaimed, no blockers
    assert_eq!(state_of("01-blocked"), TicketState::Blocked); // blocker 00 still open
    assert_eq!(state_of("02-claimed"), TicketState::Claimed); // has assignee
    assert_eq!(state_of("03-done"), TicketState::Done); // status != open

    // 04 is blocked only by a closed ticket, so it's takeable.
    assert_eq!(state_of("04-ready"), TicketState::Frontier);

    cleanup(&root);
}

#[test]
fn tree_shows_backrefs_and_hides_nothing() {
    let root = fixture();
    let maps = model::load_root(&root).unwrap();
    let alpha = maps.iter().find(|m| m.slug == "alpha").unwrap();

    let rows = model::tree_rows(alpha);
    // Every ticket appears at least once (as full row or backref).
    for i in 0..alpha.tickets.len() {
        assert!(rows.iter().any(|r| r.ticket == i), "ticket {i} missing from tree");
    }
    // A ticket with two blockers is emitted once in full and once as a backref.
    let dual = alpha.tickets.iter().position(|t| t.slug == "05-dual").unwrap();
    let full = rows.iter().filter(|r| r.ticket == dual && !r.backref).count();
    let back = rows.iter().filter(|r| r.ticket == dual && r.backref).count();
    assert_eq!(full, 1);
    assert!(back >= 1);

    cleanup(&root);
}

#[test]
fn map_with_no_tickets_loads() {
    let root = fixture();
    let maps = model::load_root(&root).unwrap();
    let beta = maps.iter().find(|m| m.slug == "beta").unwrap();
    assert!(beta.tickets.is_empty());
    assert!(beta.body.contains("Destination"));
    cleanup(&root);
}

// -- Inline (frontmatter-less) format: `# Title` + `Status:`/`Blocked by: NN` ---------

#[test]
fn inline_format_parses_titles_status_and_numeric_blockers() {
    let root = fixture_inline();
    let maps = model::load_root(&root).unwrap();
    assert_eq!(maps.len(), 1);
    let m = &maps[0];
    assert_eq!(m.title, "The Spec"); // "Wayfinder map:" prefix stripped, H1 used
    assert!(m.body.contains("Destination"));

    let info = |slug: &str| {
        let i = m.tickets.iter().position(|t| t.slug == slug).unwrap();
        (m.tickets[i].title.clone(), m.states[i])
    };
    assert_eq!(info("01-alpha"), ("Alpha".to_string(), TicketState::Done)); // resolved
    assert_eq!(info("02-beta").1, TicketState::Frontier); // "Blocked by: 01", 01 resolved
    assert_eq!(info("03-gamma").1, TicketState::Blocked); // "Blocked by: 04", 04 open
    assert_eq!(info("04-delta").1, TicketState::Frontier); // from research/, unblocked

    // research/ tickets are merged into the same map.
    assert!(m.tickets.iter().any(|t| t.slug == "04-delta"));
    cleanup(&root);
}

#[test]
fn inline_body_strips_the_header() {
    let root = fixture_inline();
    let maps = model::load_root(&root).unwrap();
    let m = &maps[0];
    let t = m.tickets.iter().find(|t| t.slug == "01-alpha").unwrap();
    assert!(t.body.trim_start().starts_with("## Question"));
    assert!(!t.body.contains("Status:")); // inline fields not repeated in the body
    cleanup(&root);
}

#[test]
fn duplicate_slug_across_dirs_keeps_the_issues_copy() {
    let root = fixture_inline();
    let maps = model::load_root(&root).unwrap();
    let m = &maps[0];
    let dups: Vec<_> = m.tickets.iter().filter(|t| t.slug == "05-dup").collect();
    assert_eq!(dups.len(), 1, "the research/ mirror should be deduped away");
    assert_eq!(dups[0].title, "Dup issue"); // issues/ wins over research/
    cleanup(&root);
}

#[test]
fn renders_inline_format_without_panicking() {
    let root = fixture_inline();
    let maps = model::load_root(&root).unwrap();
    let mut app = App::new(root.clone(), maps);
    app.focus = Focus::Tickets;
    render_at(&mut app, 100, 30);
    app.overlay = Overlay::Ticket { ticket: 0, scroll: 0 };
    render_at(&mut app, 100, 30);
    cleanup(&root);
}

// -- Rendering smoke tests -------------------------------------------------

fn render_at(app: &mut App, w: u16, h: u16) {
    let backend = TestBackend::new(w, h);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| crate::ui::draw(f, app)).unwrap();
}

#[test]
fn renders_across_sizes_without_panicking() {
    let root = fixture();
    let maps = model::load_root(&root).unwrap();
    let mut app = App::new(root.clone(), maps);

    for &(w, h) in &[(80u16, 24u16), (120, 40), (40, 12), (20, 8), (10, 4), (1, 1)] {
        render_at(&mut app, w, h);
    }

    // Focus the tickets pane and drive a couple frames (animation clock advances).
    app.focus = Focus::Tickets;
    render_at(&mut app, 100, 30);

    // The graph view, across the same size range including degenerate ones.
    app.view = ViewMode::Graph;
    app.rebuild_rows();
    for &(w, h) in &[(120u16, 40u16), (80, 24), (40, 12), (10, 4), (1, 1)] {
        render_at(&mut app, w, h);
    }
    app.view = ViewMode::Tree;
    app.rebuild_rows();

    // Overlays, including at a cramped size where the centered popup is tiny.
    app.overlay = Overlay::Ticket { ticket: 0, scroll: 0 };
    render_at(&mut app, 100, 30);
    render_at(&mut app, 6, 3);

    app.overlay = Overlay::Map { scroll: 2 };
    render_at(&mut app, 100, 30);
    render_at(&mut app, 6, 3);

    cleanup(&root);
}

#[test]
fn renders_map_titles() {
    let root = fixture();
    let maps = model::load_root(&root).unwrap();
    let mut app = App::new(root.clone(), maps);

    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| crate::ui::draw(f, &mut app)).unwrap();

    let text = buffer_text(terminal.backend());
    assert!(text.contains("Alpha"), "map title should render");
    assert!(text.contains("Wayfinder"), "header should render");

    cleanup(&root);
}

fn buffer_text(backend: &TestBackend) -> String {
    let buf = backend.buffer();
    buf.content().iter().map(|c| c.symbol()).collect()
}

// -- Fixture ---------------------------------------------------------------

fn fixture() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wf-test-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&root);

    // Map "alpha" with a small blocking graph.
    let tdir = root.join("alpha").join("tickets");
    fs::create_dir_all(&tdir).unwrap();
    fs::write(root.join("alpha").join("map.md"), "---\ntitle: Alpha\nlabel: wayfinder:map\n---\n\n## Destination\n\nGet there.\n").unwrap();

    let write = |name: &str, body: &str| fs::write(tdir.join(name), body).unwrap();
    write("00-root.md", "---\ntitle: Root\ntype: grilling\nstatus: open\nassignee:\n---\n\n## Question\nq\n");
    write("01-blocked.md", "---\ntitle: Blocked\ntype: task\nstatus: open\nblocked-by: [00-root]\n---\n\n## Question\nq\n");
    write("02-claimed.md", "---\ntitle: Claimed\nstatus: open\nassignee: someone\n---\n\n## Question\nq\n");
    write("03-done.md", "---\ntitle: Done\nstatus: closed\n---\n\n## Question\nq\n## Resolution\nr\n");
    write("04-ready.md", "---\ntitle: Ready\nstatus: open\nblocked-by: [03-done]\n---\n\n## Question\nq\n");
    write("05-dual.md", "---\ntitle: Dual\nstatus: open\nblocked-by: [00-root, 04-ready]\n---\n\n## Question\nq\n");

    // Map "beta" with no tickets dir at all.
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::write(root.join("beta").join("map.md"), "---\ntitle: Beta\nlabel: wayfinder:map\n---\n\n## Destination\n\nBody only, no tickets.\n").unwrap();

    root
}

/// Inline `.scratch`-style fixture: no frontmatter, `# Title` + `Status:`/`Type:`/
/// `Blocked by: NN` fields, tickets split across `issues/` and `research/`.
fn fixture_inline() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wf-inline-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&root);

    let map = root.join("spec");
    let issues = map.join("issues");
    let research = map.join("research");
    fs::create_dir_all(&issues).unwrap();
    fs::create_dir_all(&research).unwrap();

    fs::write(
        map.join("map.md"),
        "# Wayfinder map: The Spec\n\n## Destination\n\nA written spec.\n",
    )
    .unwrap();

    let iw = |name: &str, body: &str| fs::write(issues.join(name), body).unwrap();
    iw("01-alpha.md", "# Alpha\n\nStatus: resolved\nType: grilling\n\n## Question\nq\n");
    iw("02-beta.md", "# Beta\n\nStatus: open\nType: task\nBlocked by: 01\n\n## Question\nq\n");
    iw("03-gamma.md", "# Gamma\n\nStatus: open\nBlocked by: 04\n\n## Question\nq\n");
    iw("05-dup.md", "# Dup issue\n\nStatus: resolved\n\n## Question\nq\n");

    let rw = |name: &str, body: &str| fs::write(research.join(name), body).unwrap();
    rw("04-delta.md", "# Delta\n\nStatus: open\nType: research\n\n## Question\nq\n");
    // Same filename as an issues/ ticket — the writeup that mirrors it; must dedup.
    rw("05-dup.md", "# Dup research\n\nStatus: open\n\n## Question\nq\n");

    root
}

fn cleanup(root: &Path) {
    let _ = fs::remove_dir_all(root);
}

// ===========================================================================
// Filesystem-level contract: how a folder on disk maps to loaded maps.
// ===========================================================================

fn unique_root(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static C: AtomicU32 = AtomicU32::new(0);
    let id = C.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wf-{}-{}-{}", tag, std::process::id(), id));
    let _ = fs::remove_dir_all(&root);
    root
}

fn write_file(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn dir_without_map_md_is_skipped() {
    let root = unique_root("nomap");
    write_file(&root.join("good/map.md"), "# Good\n\n## Destination\nd\n");
    write_file(&root.join("good/issues/01-a.md"), "# A\n\nStatus: open\n\n## Question\nq\n");
    // A folder with tickets but no map.md is not a map.
    write_file(&root.join("orphan/issues/01-x.md"), "# X\n\nStatus: open\n\n## Question\nq\n");

    let maps = model::load_root(&root).unwrap();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].slug, "good");
    cleanup(&root);
}

#[test]
fn tickets_ordered_by_number_across_dirs() {
    let root = unique_root("order");
    write_file(&root.join("m/map.md"), "# M\n\n## Destination\nd\n");
    write_file(&root.join("m/tickets/02-b.md"), "# B\n\nStatus: open\n\n## Question\nq\n");
    write_file(&root.join("m/issues/01-a.md"), "# A\n\nStatus: open\n\n## Question\nq\n");
    write_file(&root.join("m/research/03-c.md"), "# C\n\nStatus: open\n\n## Question\nq\n");

    let maps = model::load_root(&root).unwrap();
    let slugs: Vec<&str> = maps[0].tickets.iter().map(|t| t.slug.as_str()).collect();
    assert_eq!(slugs, ["01-a", "02-b", "03-c"]);
    cleanup(&root);
}

#[test]
fn empty_root_loads_zero_maps() {
    let root = unique_root("empty");
    fs::create_dir_all(&root).unwrap();
    let maps = model::load_root(&root).unwrap();
    assert!(maps.is_empty());
    cleanup(&root);
}

#[test]
fn crlf_frontmatter_ticket_loads() {
    let root = unique_root("crlf");
    write_file(&root.join("m/map.md"), "# M\n\n## Destination\nd\n");
    write_file(
        &root.join("m/tickets/01-a.md"),
        "---\r\ntitle: CR Title\r\nstatus: open\r\n---\r\n\r\n## Question\r\nq\r\n",
    );
    let maps = model::load_root(&root).unwrap();
    let t = &maps[0].tickets[0];
    assert_eq!(t.title, "CR Title");
    assert!(t.body.contains("## Question"));
    cleanup(&root);
}

#[test]
fn map_title_prefers_frontmatter_then_h1() {
    let root = unique_root("title");
    // Frontmatter title wins over any H1 in the body.
    write_file(&root.join("fm/map.md"), "---\ntitle: FM Title\n---\n\n# H1 Body\n\n## Destination\nd\n");
    // No frontmatter: the H1 is the title, with the `Wayfinder map:` label stripped.
    write_file(&root.join("h1/map.md"), "# Wayfinder map: Just H1\n\n## Destination\nd\n");

    let maps = model::load_root(&root).unwrap();
    let fm = maps.iter().find(|m| m.slug == "fm").unwrap();
    let h1 = maps.iter().find(|m| m.slug == "h1").unwrap();
    assert_eq!(fm.title, "FM Title");
    assert_eq!(h1.title, "Just H1");
    cleanup(&root);
}

#[test]
fn status_vocabulary_maps_to_states() {
    let root = unique_root("vocab");
    write_file(&root.join("m/map.md"), "# M\n\n## Destination\nd\n");
    let w = |n: &str, body: &str| write_file(&root.join("m/issues").join(n), body);
    w("01-a.md", "# A\n\nStatus: needs-triage\n\n## Question\nq\n");
    w("02-b.md", "# B\n\nStatus: ready-for-agent\n\n## Question\nq\n");
    w("03-c.md", "# C\n\nStatus: resolved\n\n## Question\nq\n");

    let maps = model::load_root(&root).unwrap();
    let m = &maps[0];
    let st = |slug: &str| m.states[m.tickets.iter().position(|t| t.slug == slug).unwrap()];
    // Open-ish, unblocked statuses are all takeable; only resolved is done.
    assert_eq!(st("01-a"), TicketState::Frontier);
    assert_eq!(st("02-b"), TicketState::Frontier);
    assert_eq!(st("03-c"), TicketState::Done);
    cleanup(&root);
}

// ===========================================================================
// App behavior contract: navigation, focus, view, overlays, reload.
// ===========================================================================

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn overlay_scroll(app: &App) -> u16 {
    match app.overlay {
        Overlay::Ticket { scroll, .. } | Overlay::Map { scroll } => scroll,
        Overlay::None => 0,
    }
}

fn app_from(root: &Path) -> App {
    let maps = model::load_root(root).unwrap();
    App::new(root.to_path_buf(), maps)
}

#[test]
fn navigation_selects_and_clamps() {
    let root = fixture();
    let mut app = app_from(&root);
    app.focus = Focus::Tickets;
    let last = app.rows.len() - 1;

    app.on_key(key(KeyCode::Up)); // already at top
    assert_eq!(app.ticket_state.selected(), Some(0));
    app.on_key(key(KeyCode::Char('G')));
    assert_eq!(app.ticket_state.selected(), Some(last));
    app.on_key(key(KeyCode::Down)); // already at bottom
    assert_eq!(app.ticket_state.selected(), Some(last));
    app.on_key(key(KeyCode::Char('g')));
    assert_eq!(app.ticket_state.selected(), Some(0));
    cleanup(&root);
}

#[test]
fn focus_toggles_between_panes() {
    let root = fixture();
    let mut app = app_from(&root);
    assert_eq!(app.focus, Focus::Tickets); // default
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.focus, Focus::Maps);
    app.on_key(key(KeyCode::Right));
    assert_eq!(app.focus, Focus::Tickets);
    app.on_key(key(KeyCode::Left));
    assert_eq!(app.focus, Focus::Maps);
    cleanup(&root);
}

#[test]
fn view_toggle_rebuilds_rows() {
    let root = fixture();
    let mut app = app_from(&root);
    assert_eq!(app.view, ViewMode::Tree);
    let tree_len = app.rows.len();
    let ticket_count = app.current_map().unwrap().tickets.len();
    // The tree has a back-reference row for the two-blocker ticket, so it's longer.
    assert!(tree_len > ticket_count);

    app.on_key(key(KeyCode::Char('v')));
    assert_eq!(app.view, ViewMode::Flat);
    assert_eq!(app.rows.len(), ticket_count); // flat view: one row per ticket

    // `v` cycles on through the graph view and back to the tree.
    app.on_key(key(KeyCode::Char('v')));
    assert_eq!(app.view, ViewMode::Graph);
    app.on_key(key(KeyCode::Char('v')));
    assert_eq!(app.view, ViewMode::Tree);
    cleanup(&root);
}

#[test]
fn graph_nav_moves_between_bands_and_opens_ticket() {
    // alpha's blocking graph spans three bands: 00-root (band 0, bottom) → 01-blocked
    // (band 1), and 05-dual sits deepest (band 2, top). Pressing up must climb to a deeper
    // band, and Enter opens the highlighted node.
    let root = fixture();
    let mut app = app_from(&root);
    app.focus = Focus::Tickets;
    app.view = ViewMode::Graph;
    app.rebuild_rows();

    // Start on a bottom-band (root) node.
    app.graph_sel = {
        let m = app.current_map().unwrap();
        Some(m.tickets.iter().position(|t| t.slug == "00-root").unwrap())
    };

    let band_of = |app: &App, ticket: usize| crate::graph::layout(app.current_map().unwrap()).nodes[ticket].band;
    let start_band = band_of(&app, app.graph_sel.unwrap());

    app.on_key(key(KeyCode::Char('k'))); // up one band = deeper in the blocking graph
    let moved = app.graph_sel.unwrap();
    assert!(band_of(&app, moved) > start_band, "up should climb to a deeper band");
    assert_eq!(app.current_ticket(), Some(moved), "current_ticket follows the graph cursor");

    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::Ticket { ticket, .. } if ticket == moved));
    cleanup(&root);
}

#[test]
fn enter_opens_and_esc_closes_overlays() {
    let root = fixture();
    let mut app = app_from(&root);

    app.focus = Focus::Tickets;
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::Ticket { .. }));
    app.on_key(key(KeyCode::Esc));
    assert!(matches!(app.overlay, Overlay::None));

    app.focus = Focus::Maps;
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::Map { .. }));
    app.on_key(key(KeyCode::Esc));

    // `m` opens the map body from either pane.
    app.focus = Focus::Tickets;
    app.on_key(key(KeyCode::Char('m')));
    assert!(matches!(app.overlay, Overlay::Map { .. }));
    cleanup(&root);
}

#[test]
fn overlay_scroll_clamps_both_ends() {
    let root = fixture();
    let mut app = app_from(&root);
    app.focus = Focus::Tickets;
    app.on_key(key(KeyCode::Char('m'))); // map body: enough lines to scroll

    assert_eq!(overlay_scroll(&app), 0);
    app.on_key(key(KeyCode::Up)); // can't go above the top
    assert_eq!(overlay_scroll(&app), 0);
    app.on_key(key(KeyCode::Char('G')));
    let bottom = overlay_scroll(&app);
    assert!(bottom > 0);
    app.on_key(key(KeyCode::Down)); // can't go past the bottom
    assert_eq!(overlay_scroll(&app), bottom);
    app.on_key(key(KeyCode::Char('g')));
    assert_eq!(overlay_scroll(&app), 0);
    cleanup(&root);
}

#[test]
fn reload_preserves_ticket_selection_by_slug() {
    let root = fixture();
    let mut app = app_from(&root);
    app.focus = Focus::Tickets;
    app.on_key(key(KeyCode::Char('G'))); // move off the first row

    let before = {
        let m = app.current_map().unwrap();
        m.tickets[app.current_ticket().unwrap()].slug.clone()
    };
    app.reload();
    let after = {
        let m = app.current_map().unwrap();
        m.tickets[app.current_ticket().unwrap()].slug.clone()
    };
    assert_eq!(before, after);
    assert!(app.last_reload.is_some());
    cleanup(&root);
}

#[test]
fn quit_keys_set_the_flag() {
    let root = fixture();

    let mut app = app_from(&root);
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.should_quit);

    let mut app = app_from(&root);
    app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(app.should_quit);
    cleanup(&root);
}

#[test]
fn claimed_icon_cycles_thinking_frames() {
    // A claimed (assigned) ticket animates only its glyph — a Claude-Code-style sparkle.
    // Sample the glyph at two moments; the frame must have advanced.
    let root = unique_root("thinkicon");
    write_file(&root.join("m/map.md"), "# M\n\n## Destination\nd\n");
    write_file(
        &root.join("m/issues/00-x.md"),
        "# Being worked on\n\nStatus: open\nAssignee: dorian\n\n## Question\nq\n",
    );
    let mut app = app_from(&root);
    app.focus = Focus::Tickets;

    // The sparkle frames, minus "·" (which is also the note separator, so ambiguous).
    const SPARKLE: [&str; 5] = ["✢", "✳", "✶", "✻", "✽"];

    let glyph_at = |app: &mut App, secs: f32| -> String {
        app.start = Instant::now() - Duration::from_secs_f32(secs);
        let mut term = Terminal::new(TestBackend::new(100, 10)).unwrap();
        term.draw(|f| crate::ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer();
        let (w, h) = (buf.area().width, buf.area().height);
        for y in 0..h {
            for x in 0..w {
                let s = buf[(x, y)].symbol();
                if SPARKLE.contains(&s) {
                    return s.to_string();
                }
            }
        }
        String::new()
    };

    // Frame period is ~220ms; these two moments land on different, non-"·" frames.
    let g0 = glyph_at(&mut app, 0.30); // frame 1 -> ✢
    let g1 = glyph_at(&mut app, 0.80); // frame 3 -> ✶
    assert!(SPARKLE.contains(&g0.as_str()), "claimed glyph should be a sparkle, got {g0:?}");
    assert!(SPARKLE.contains(&g1.as_str()), "claimed glyph should be a sparkle, got {g1:?}");
    assert_ne!(g0, g1, "the thinking icon should advance frames over time");

    // The ticket text itself must NOT be amber/animated — it stays calm.
    // (Only the single glyph cell is warm.)
    cleanup(&root);
}
