//! Turn the shared model into the two rendered pages (spec §4.3): the efforts
//! `index.html` grid and a per-map `tree.html`. HTML/CSS live in the askama templates
//! under `templates/`; this module computes the values they interpolate — tallies,
//! destinations, next-up lists, and the CWD-correct relative links — and injects the
//! Rust-built SVG board from [`crate::layout`].

use std::path::Path;

use askama::Template;
use wayfinder_core::model::{Map, TicketState};

use crate::inline::inline_md;
use crate::layout;
use crate::theme;

/// The longest a card's one-line destination runs before it is ellipsised.
const DEST_MAX: usize = 150;

// ---- index.html -----------------------------------------------------------

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage {
    watch: bool,
    themes_css: String,
    theme_options: String,
    initial_theme: String,
    nmaps: usize,
    root_label: String,
    resolved: usize,
    total: usize,
    open: usize,
    efforts: Vec<Effort>,
}

struct Effort {
    slug_label: String,
    title: String,       // inline_md → rendered |safe
    title_plain: String, // aria-label, auto-escaped
    href_tree: String,
    has_dest: bool,
    dest: String, // inline_md → rendered |safe
    settled: bool,
    bar_pct: u32,
    done: usize,
    total: usize,
    frontier: usize,
    claimed: usize,
    blocked: usize,
    show_frontier: bool,
    show_claimed: bool,
    show_blocked: bool,
    has_next: bool,
    next: Vec<NextItem>,
    none_msg: String,
}

struct NextItem {
    id: String,
    href: String,
    title: String, // inline_md → rendered |safe
    claimed: bool,
}

// ---- tree.html ------------------------------------------------------------

#[derive(Template)]
#[template(path = "tree.html")]
struct TreePage {
    watch: bool,
    themes_css: String,
    theme_options: String,
    initial_theme: String,
    title: String,       // inline_md → |safe
    title_plain: String, // <title> tag, auto-escaped
    slug: String,
    map_path: String,
    total: usize,
    done: usize,
    frontier: usize,
    claimed: usize,
    blocked: usize,
    show_frontier: bool,
    show_claimed: bool,
    show_blocked: bool,
    vb_w: i32,
    vb_h: i32,
    board: String, // Rust-built SVG → |safe
}

// ---- assembly -------------------------------------------------------------

/// A short, CWD-independent label for the maps root — its final path component with a
/// trailing slash (e.g. `.scratch/`), matching the reference chrome.
pub fn root_label(root: &Path) -> String {
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    format!("{name}/")
}

/// Render `index.html` over all maps. `initial_theme` is the theme shown before the
/// reader picks another with the in-page switcher.
pub fn render_index(
    maps: &[Map],
    root: &Path,
    watch: bool,
    initial_theme: &str,
) -> Result<String, askama::Error> {
    let label = root_label(root);
    let total: usize = maps.iter().map(|m| m.tickets.len()).sum();
    let resolved: usize = maps.iter().map(|m| m.counts().done).sum();

    let efforts = maps.iter().map(|m| effort(m, &label, root)).collect();

    IndexPage {
        watch,
        themes_css: theme::stylesheet(),
        theme_options: theme::options_html(),
        initial_theme: initial_theme.to_string(),
        nmaps: maps.len(),
        root_label: label,
        resolved,
        total,
        open: total - resolved,
        efforts,
    }
    .render()
}

/// Render one map's `tree.html`. `initial_theme` is the theme shown before the reader
/// picks another with the in-page switcher.
pub fn render_tree(
    map: &Map,
    root: &Path,
    watch: bool,
    initial_theme: &str,
) -> Result<String, askama::Error> {
    let c = map.counts();
    let b = layout::board(map);
    TreePage {
        watch,
        themes_css: theme::stylesheet(),
        theme_options: theme::options_html(),
        initial_theme: initial_theme.to_string(),
        title: inline_md(&map.title),
        title_plain: plain(&map.title),
        slug: map.slug.clone(),
        map_path: format!("{}{}/map.md", root_label(root), map.slug),
        total: map.tickets.len(),
        done: c.done,
        frontier: c.frontier,
        claimed: c.claimed,
        blocked: c.blocked,
        show_frontier: c.frontier > 0,
        show_claimed: c.claimed > 0,
        show_blocked: c.blocked > 0,
        vb_w: b.vb_w,
        vb_h: b.vb_h,
        board: b.svg,
    }
    .render()
}

fn effort(m: &Map, root_label: &str, root: &Path) -> Effort {
    let c = m.counts();
    let total = m.tickets.len();
    let bar_pct = if total == 0 {
        0
    } else {
        ((c.done as f64 / total as f64) * 100.0).round() as u32
    };

    // "Pick up next": takeable first, then claimed (someone's already on those).
    let mut next: Vec<NextItem> = Vec::new();
    for (i, t) in m.tickets.iter().enumerate() {
        let claimed = match m.states[i] {
            TicketState::Frontier => false,
            TicketState::Claimed => true,
            _ => continue,
        };
        next.push(NextItem {
            id: ticket_id(&t.slug),
            href: format!("../{}", rel_to_root(&t.path, root, &m.slug, &t.slug)),
            title: inline_md(&t.title),
            claimed,
        });
    }
    // Frontier before claimed, each in file order.
    next.sort_by_key(|n| n.claimed);

    let none_msg = if total > 0 && c.done == total {
        "Every ticket resolved.".to_string()
    } else {
        "Nothing takeable right now.".to_string()
    };

    let dest = destination(&m.body);

    Effort {
        slug_label: format!("{root_label}{}/", m.slug),
        title: inline_md(&m.title),
        title_plain: plain(&m.title),
        href_tree: format!("{}/tree.html", m.slug),
        has_dest: dest.is_some(),
        dest: dest.map(|d| inline_md(&d)).unwrap_or_default(),
        settled: total > 0 && c.done == total,
        bar_pct,
        done: c.done,
        total,
        frontier: c.frontier,
        claimed: c.claimed,
        blocked: c.blocked,
        show_frontier: c.frontier > 0,
        show_claimed: c.claimed > 0,
        show_blocked: c.blocked > 0,
        has_next: !next.is_empty(),
        next,
        none_msg,
    }
}

/// Plain-text form of a title (backticks stripped) for attribute / `<title>` contexts,
/// where askama's auto-escaping handles the rest.
fn plain(s: &str) -> String {
    s.replace('`', "")
}

/// The zero-padded numeric id of a ticket — the leading digits of its slug (`02`, `09`).
fn ticket_id(slug: &str) -> String {
    let digits: String = slug.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        slug.split('-').next().unwrap_or(slug).to_string()
    } else {
        digits
    }
}

/// The ticket's path relative to the maps root, as a forward-slash URL fragment
/// (`wallet-tui/issues/05-reveal-without-a-verb.md`). Falls back to reconstructing it
/// from the slugs if the recorded path is empty or not under the root.
fn rel_to_root(path: &Path, root: &Path, map_slug: &str, ticket_slug: &str) -> String {
    if let Ok(rel) = path.strip_prefix(root) {
        let s = rel.to_string_lossy().replace('\\', "/");
        if !s.is_empty() {
            return s;
        }
    }
    format!("{map_slug}/issues/{ticket_slug}.md")
}

/// The one-line destination for a card: the first paragraph under `## Destination`,
/// whitespace-collapsed and ellipsised to [`DEST_MAX`] chars. `None` if the map has no
/// Destination section or it is empty.
fn destination(body: &str) -> Option<String> {
    let mut lines = body.lines();
    let mut found = false;
    for l in lines.by_ref() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix("## ") {
            if rest.trim().eq_ignore_ascii_case("destination") {
                found = true;
                break;
            }
        }
    }
    if !found {
        return None;
    }

    let mut para: Vec<&str> = Vec::new();
    for l in lines {
        let t = l.trim();
        if t.starts_with("## ") {
            break;
        }
        if t.starts_with("<!--") {
            continue;
        }
        if t.is_empty() {
            if para.is_empty() {
                continue;
            }
            break; // first paragraph ends at the first blank line after content
        }
        para.push(t);
    }
    if para.is_empty() {
        return None;
    }

    let collapsed: String = para.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    Some(truncate(&collapsed, DEST_MAX))
}

/// Truncate to at most `max` chars on a word boundary, appending `…` when cut.
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    if let Some(idx) = out.rfind(' ') {
        out.truncate(idx);
    }
    out.push('…');
    out
}
