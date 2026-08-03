//! The rendering core of `wayfinder-ls`, split out as a pure library so the exact
//! text contract (§3 of the companion-binaries spec) can be exercised by tests
//! without a real terminal. `main.rs` only parses args, resolves/loads maps
//! through `wayfinder-core::model`, decides colour, and prints [`render`]'s output.

use std::path::{Component, Path, PathBuf};

use wayfinder_core::model::{Map, TicketState};

/// What to render, independent of terminal/colour concerns (those are decided by
/// the caller and passed in separately as `color`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Print only this map's stanza (uncapped `next`), dropping the global header.
    pub map: Option<String>,
    /// Replace `next` with every ticket, grouped by state (including done).
    pub all: bool,
    /// Append each printed ticket's `.md` path (relative to `cwd`), dimmed.
    pub links: bool,
    /// Terminal width used for right-aligning the slug and truncating the
    /// destination line. Callers default this to the `COLUMNS` env var, else 80.
    pub width: usize,
}

// ANSI SGR codes — hand-written, no colour crate. Palette: done = green,
// takeable = amber/yellow, claimed = blue, blocked = grey/bright-black.
const RESET: &str = "\x1b[0m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const GREY: &str = "\x1b[90m";
const DIM: &str = "\x1b[2m";

fn colorize(s: &str, code: &str, color: bool) -> String {
    if color {
        format!("{code}{s}{RESET}")
    } else {
        s.to_string()
    }
}

const MAX_NEXT: usize = 5;

/// The per-call context every rendering helper needs, bundled so signatures
/// stay small: where the maps root and the caller's cwd are (for `--links` /
/// the header's `<dir>`), what was asked for, and whether colour is on.
struct Ctx<'a> {
    root: &'a Path,
    cwd: &'a Path,
    opts: &'a Options,
    color: bool,
}

/// Render the overview. `root` is the resolved maps root (as returned by
/// `model::resolve_root`); `cwd` is the directory paths are shown relative to.
/// `color` gates both ANSI colour *and* the progress-bar glyph — the spec ties
/// bar visibility to the same TTY-and-`NO_COLOR` condition that gates colour, so
/// a single bool drives both (see §3.3 / the non-TTY bar rule).
pub fn render(
    maps: &[Map],
    root: &Path,
    cwd: &Path,
    opts: &Options,
    color: bool,
) -> Result<String, String> {
    let ctx = Ctx { root, cwd, opts, color };

    if maps.is_empty() {
        return Err(format!("no maps found under {}", dir_display(root, cwd)));
    }

    if let Some(slug) = &opts.map {
        let map = maps
            .iter()
            .find(|m| &m.slug == slug)
            .ok_or_else(|| format!("no such map: {slug}"))?;
        let mut out = String::new();
        render_stanza(&mut out, map, &ctx, true);
        return Ok(out);
    }

    let mut out = String::new();
    let total_tickets: usize = maps.iter().map(|m| m.tickets.len()).sum();
    let total_done: usize = maps.iter().map(|m| m.counts().done).sum();
    let plural = if maps.len() == 1 { "" } else { "s" };
    out.push_str(&format!(
        "Wayfinder — {} effort{plural} under {}    {total_done}/{total_tickets} resolved\n\n",
        maps.len(),
        dir_display(root, cwd),
    ));

    for (i, map) in maps.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        render_stanza(&mut out, map, &ctx, false);
    }

    Ok(out)
}

fn render_stanza(out: &mut String, map: &Map, ctx: &Ctx, uncapped: bool) {
    let width = ctx.opts.width;

    // Line 1 — title left, slug right-aligned to the terminal width.
    let title_len = map.title.chars().count();
    let slug_len = map.slug.chars().count();
    out.push_str(&map.title);
    if title_len + slug_len + 2 <= width {
        out.push_str(&" ".repeat(width - title_len - slug_len));
    } else {
        out.push_str("  ");
    }
    out.push_str(&map.slug);
    out.push('\n');

    // Line 2 — the one-line destination, truncated to the terminal width.
    let dest = destination(&map.body);
    out.push_str("  ");
    out.push_str(&truncate_with_ellipsis(&dest, width.saturating_sub(2)));
    out.push('\n');

    // Line 3 — progress bar (TTY/colour only) + tally.
    let counts = map.counts();
    let total = map.tickets.len();
    out.push_str("  ");
    if ctx.color {
        out.push_str(&render_bar(counts.done, total));
        out.push_str("  ");
    }
    out.push_str(&render_tally(&counts, total, ctx.color));
    out.push('\n');

    if ctx.opts.all {
        render_groups(out, map, ctx);
    } else {
        render_next(out, map, ctx, uncapped);
    }
}

fn render_bar(done: usize, total: usize) -> String {
    let filled = if total == 0 {
        0
    } else {
        (((done as f64) / (total as f64)) * 10.0).round().min(10.0) as usize
    };
    let empty = 10 - filled;
    format!(
        "[{}{}{}{}]",
        GREEN,
        "█".repeat(filled),
        RESET,
        "░".repeat(empty)
    )
}

fn render_tally(counts: &wayfinder_core::model::Counts, total: usize, color: bool) -> String {
    let mut parts = vec![colorize(
        &format!("{}/{total} resolved", counts.done),
        GREEN,
        color,
    )];
    if counts.frontier > 0 {
        parts.push(colorize(&format!("{} takeable", counts.frontier), YELLOW, color));
    }
    if counts.claimed > 0 {
        parts.push(colorize(&format!("{} claimed", counts.claimed), BLUE, color));
    }
    if counts.blocked > 0 {
        parts.push(colorize(&format!("{} blocked", counts.blocked), GREY, color));
    }
    parts.join("   ")
}

fn render_next(out: &mut String, map: &Map, ctx: &Ctx, uncapped: bool) {
    let takeable: Vec<usize> = (0..map.tickets.len())
        .filter(|&i| map.states[i] == TicketState::Frontier)
        .collect();
    if takeable.is_empty() {
        return;
    }

    out.push_str("  next\n");
    let shown = if uncapped {
        takeable.len()
    } else {
        takeable.len().min(MAX_NEXT)
    };
    for &i in &takeable[..shown] {
        render_ticket_row(out, map, i, ctx, None);
    }
    if !uncapped && takeable.len() > MAX_NEXT {
        out.push_str(&format!("    +{} more\n", takeable.len() - MAX_NEXT));
    }
}

fn render_groups(out: &mut String, map: &Map, ctx: &Ctx) {
    const GROUPS: [(&str, TicketState); 4] = [
        ("takeable", TicketState::Frontier),
        ("claimed", TicketState::Claimed),
        ("blocked", TicketState::Blocked),
        ("done", TicketState::Done),
    ];

    for (label, state) in GROUPS {
        out.push_str("  ");
        out.push_str(label);
        out.push('\n');

        let idxs: Vec<usize> = (0..map.tickets.len())
            .filter(|&i| map.states[i] == state)
            .collect();
        if idxs.is_empty() {
            out.push_str("    - (none yet)\n");
            continue;
        }
        for i in idxs {
            let note = if state == TicketState::Blocked {
                let pending = map.pending_blockers(i);
                if pending.is_empty() {
                    None
                } else {
                    Some(pending.join(", "))
                }
            } else {
                None
            };
            render_ticket_row(out, map, i, ctx, note.as_deref());
        }
    }
}

fn render_ticket_row(out: &mut String, map: &Map, idx: usize, ctx: &Ctx, blocked_note: Option<&str>) {
    let ticket = &map.tickets[idx];
    out.push_str("    - ");
    out.push_str(leading_digits(&ticket.slug));
    out.push(' ');
    out.push_str(&ticket.title);
    if let Some(note) = blocked_note {
        out.push_str(&format!(" (blocked by {note})"));
    }
    if ctx.opts.links {
        if let Some(path) = ticket_path(ctx.root, &map.slug, &ticket.slug) {
            let rel = relative_from(ctx.cwd, &path);
            out.push_str("  ");
            out.push_str(&colorize(&rel.to_string_lossy(), DIM, ctx.color));
        }
    }
    out.push('\n');
}

/// The zero-padded numeric slug prefix (`02-overview-shape` -> `02`), the ticket
/// id shown with no leading `#`.
fn leading_digits(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    &s[..end]
}

/// The map's one-line destination: the first prose paragraph after the
/// `## Destination` heading, with its hard-wrapped source lines joined and
/// whitespace collapsed into a single line (matches the reference
/// `index.html`'s `dest-line`, which does the same paragraph join before its
/// own width truncation). Not a `Map` field — parsed fresh from the
/// already-loaded body, no re-reading of files.
fn destination(body: &str) -> String {
    let mut lines = body.lines();
    let found = lines.by_ref().any(|l| l.trim() == "## Destination");
    if !found {
        return String::new();
    }

    let mut collected: Vec<&str> = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            if collected.is_empty() {
                continue; // blank lines before the paragraph starts
            }
            break; // blank line ends the paragraph
        }
        if t.starts_with('#') {
            break; // ran into the next heading with no prose in between
        }
        collected.push(t);
    }

    collected.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Truncate to at most `max` characters, replacing the tail with a single `…`
/// when truncation happens (so the result is never longer than `max` chars).
fn truncate_with_ellipsis(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let keep = s.chars().take(max - 1).collect::<String>();
    format!("{keep}…")
}

/// Where a ticket's markdown file actually lives on disk. Tickets can be under
/// `tickets/`, `issues/`, or `research/` (mirrors the load order in
/// `model::load_map`) — check each rather than assuming.
fn ticket_path(root: &Path, map_slug: &str, ticket_slug: &str) -> Option<PathBuf> {
    for sub in ["tickets", "issues", "research"] {
        let candidate = root.join(map_slug).join(sub).join(format!("{ticket_slug}.md"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The maps root, shown relative to `cwd` when possible, with a trailing `/`.
fn dir_display(root: &Path, cwd: &Path) -> String {
    let rel = relative_from(cwd, root);
    let s = rel.to_string_lossy().to_string();
    let s = if s.is_empty() { ".".to_string() } else { s };
    if s.ends_with('/') {
        s
    } else {
        format!("{s}/")
    }
}

/// `target` expressed relative to `base`, via a plain component diff (both are
/// expected to be absolute paths, as `model::resolve_root` and `current_dir`
/// both hand back). No filesystem access, no external crate.
fn relative_from(base: &Path, target: &Path) -> PathBuf {
    let base_comps: Vec<Component> = base.components().collect();
    let target_comps: Vec<Component> = target.components().collect();

    let common = base_comps
        .iter()
        .zip(target_comps.iter())
        .take_while(|(a, b)| a == b)
        .count();

    let mut result = PathBuf::new();
    for _ in common..base_comps.len() {
        result.push("..");
    }
    for c in &target_comps[common..] {
        result.push(c.as_os_str());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_digits_extracts_numeric_prefix() {
        assert_eq!(leading_digits("02-overview-shape"), "02");
        assert_eq!(leading_digits("09-html-view"), "09");
    }

    #[test]
    fn destination_joins_the_first_paragraphs_hard_wrapped_lines() {
        // Mirrors the reference index.html's dest-line, which joins the
        // paragraph's source-wrapped lines rather than stopping at the first one.
        let body = "## Destination\n\nFirst line here,\nsecond line joined in.\n\n## Notes\nignored\n";
        assert_eq!(destination(body), "First line here, second line joined in.");
    }

    #[test]
    fn destination_stops_at_the_blank_line_ending_the_paragraph() {
        let body = "## Destination\n\nFirst paragraph only.\n\nSecond paragraph excluded.\n";
        assert_eq!(destination(body), "First paragraph only.");
    }

    #[test]
    fn destination_collapses_internal_whitespace() {
        let body = "## Destination\n\nFirst   line   here.\n";
        assert_eq!(destination(body), "First line here.");
    }

    #[test]
    fn destination_missing_heading_is_empty() {
        assert_eq!(destination("## Notes\nsomething\n"), "");
    }

    #[test]
    fn truncate_keeps_short_strings() {
        assert_eq!(truncate_with_ellipsis("hello", 10), "hello");
    }

    #[test]
    fn truncate_adds_ellipsis_when_over() {
        assert_eq!(truncate_with_ellipsis("hello world", 8), "hello w…");
        assert_eq!(truncate_with_ellipsis("hello world", 8).chars().count(), 8);
    }

    #[test]
    fn relative_from_strips_common_prefix() {
        let base = Path::new("/a/b/c");
        let target = Path::new("/a/b/c/d/e.md");
        assert_eq!(relative_from(base, target), PathBuf::from("d/e.md"));
    }

    #[test]
    fn relative_from_climbs_when_needed() {
        let base = Path::new("/a/b/x");
        let target = Path::new("/a/b/c/d.md");
        assert_eq!(relative_from(base, target), PathBuf::from("../c/d.md"));
    }
}
