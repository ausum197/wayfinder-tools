//! The wayfinder domain: maps, tickets, their computed state, and the blocking graph.
//!
//! This mirrors the semantics of the reference shell tracker (`lib.sh`, `tree.sh`,
//! `frontier.sh`) that ships inside a `.wayfinder/` folder, so the TUI shows exactly
//! what those scripts would: same state rules, same tree shape, same ordering.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The four states a ticket can be in, computed from its own frontmatter plus the
/// status of the tickets it is blocked by. Matches `state()` in the reference `lib.sh`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TicketState {
    /// Open, unclaimed, every blocker closed — takeable now.
    Frontier,
    /// Open with an assignee.
    Claimed,
    /// Open but at least one blocker is not yet closed (or missing).
    Blocked,
    /// Not open — resolved.
    Done,
}

impl TicketState {
    /// The single glyph the reference tree uses for this state.
    pub fn glyph(self) -> &'static str {
        match self {
            TicketState::Frontier => "●",
            TicketState::Claimed => "◐",
            TicketState::Blocked => "○",
            TicketState::Done => "✓",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TicketState::Frontier => "takeable",
            TicketState::Claimed => "claimed",
            TicketState::Blocked => "blocked",
            TicketState::Done => "closed",
        }
    }
}

/// The wayfinder ticket type label (`wayfinder:<type>`), kept as-is when unknown.
#[derive(Clone, Debug)]
pub enum TicketType {
    Research,
    Prototype,
    Grilling,
    Task,
    Other(String),
    None,
}

impl TicketType {
    fn parse(raw: &str) -> Self {
        match raw.trim() {
            "" => TicketType::None,
            "research" => TicketType::Research,
            "prototype" => TicketType::Prototype,
            "grilling" => TicketType::Grilling,
            "task" => TicketType::Task,
            other => TicketType::Other(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            TicketType::Research => "research",
            TicketType::Prototype => "prototype",
            TicketType::Grilling => "grilling",
            TicketType::Task => "task",
            TicketType::Other(s) => s,
            TicketType::None => "",
        }
    }
}

/// One ticket: a child issue of a map, stored as `tickets/NN-slug.md`.
#[derive(Clone, Debug)]
pub struct Ticket {
    pub slug: String,
    pub title: String,
    pub ttype: TicketType,
    pub status: String,
    pub assignee: String,
    pub blocked_by: Vec<String>,
    /// The markdown body after the header (`## Question`, `## Resolution`, …).
    pub body: String,
    /// The ticket file on disk (`<root>/<map>/issues/NN-slug.md` or the `tickets/` /
    /// `research/` variant). Consumers relativise this for links; empty when the ticket
    /// was constructed in-memory (tests).
    pub path: PathBuf,
}

/// One map: a `.wayfinder/<slug>/` folder with a `map.md` and an optional `tickets/` dir.
#[derive(Clone, Debug)]
pub struct Map {
    pub slug: String,
    pub title: String,
    /// The markdown body after the frontmatter (Destination, Notes, Decisions so far, …).
    pub body: String,
    pub tickets: Vec<Ticket>,
    /// Computed state per ticket, parallel to `tickets`.
    pub states: Vec<TicketState>,
}

/// Tallies of ticket states for the map list.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub frontier: usize,
    pub claimed: usize,
    pub blocked: usize,
    pub done: usize,
}

impl Map {
    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for s in &self.states {
            match s {
                TicketState::Frontier => c.frontier += 1,
                TicketState::Claimed => c.claimed += 1,
                TicketState::Blocked => c.blocked += 1,
                TicketState::Done => c.done += 1,
            }
        }
        c
    }

    /// The ticket a blocker token refers to. A token may be a full slug
    /// (`01-name-the-roles`) or just a numeric prefix (`04`, `4`).
    fn find_blocker(&self, token: &str) -> Option<usize> {
        self.tickets
            .iter()
            .position(|t| blocker_matches(&t.slug, token))
    }

    /// Blockers of ticket `idx` not yet resolved (or pointing nowhere), as display tokens.
    /// Missing blockers are returned as `"<token> (missing)"` so the detail view can flag them.
    pub fn pending_blockers(&self, idx: usize) -> Vec<String> {
        let mut out = Vec::new();
        for b in &self.tickets[idx].blocked_by {
            match self.find_blocker(b) {
                None => out.push(format!("{b} (missing)")),
                Some(bi) => {
                    if !is_resolved(&self.tickets[bi].status) {
                        out.push(b.clone());
                    }
                }
            }
        }
        out
    }

    /// Number of tickets directly blocked by `idx` — how much closing it unblocks.
    pub fn dependents(&self, idx: usize) -> usize {
        let slug = &self.tickets[idx].slug;
        self.tickets
            .iter()
            .filter(|t| t.blocked_by.iter().any(|b| blocker_matches(slug, b)))
            .count()
    }
}

/// A single rendered line of the ticket view: which ticket, how deep in the blocking
/// graph, and whether this is a back-reference (`↩`) to a ticket already shown in full.
#[derive(Clone, Copy)]
pub struct Row {
    pub depth: usize,
    pub ticket: usize,
    pub backref: bool,
}

/// The blocking graph, flattened depth-first into rows — the shape `tree.sh` prints.
///
/// Roots are tickets with no blockers; a ticket hangs off each blocker it names, shown
/// in full the first time and as a back-reference afterwards. Any ticket left unreachable
/// (a missing or cyclic blocker) is appended at the root so nothing is ever hidden.
pub fn tree_rows(map: &Map) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut emitted: HashSet<usize> = HashSet::new();

    for i in 0..map.tickets.len() {
        if map.tickets[i].blocked_by.is_empty() {
            walk(map, i, 0, &mut emitted, &mut rows);
        }
    }
    // Orphans: tickets whose blockers are missing or form a cycle never got walked.
    for i in 0..map.tickets.len() {
        if !emitted.contains(&i) {
            walk(map, i, 0, &mut emitted, &mut rows);
        }
    }
    rows
}

fn walk(map: &Map, i: usize, depth: usize, emitted: &mut HashSet<usize>, rows: &mut Vec<Row>) {
    if emitted.contains(&i) {
        rows.push(Row { depth, ticket: i, backref: true });
        return;
    }
    emitted.insert(i);
    rows.push(Row { depth, ticket: i, backref: false });

    let slug = &map.tickets[i].slug;
    for (j, t) in map.tickets.iter().enumerate() {
        if t.blocked_by.iter().any(|b| blocker_matches(slug, b)) {
            walk(map, j, depth + 1, emitted, rows);
        }
    }
}

/// A flat view ordered like `frontier.sh`: takeable first (most-unblocking first),
/// then claimed, blocked, and closed — each group in file order.
pub fn flat_rows(map: &Map) -> Vec<Row> {
    let mut idx: Vec<usize> = (0..map.tickets.len()).collect();
    idx.sort_by(|&a, &b| {
        let rank = |i: usize| match map.states[i] {
            // Frontier sorts by how much it unblocks (more first); reuse a big base so
            // frontier always precedes the others.
            TicketState::Frontier => (0i64, -(map.dependents(i) as i64)),
            TicketState::Claimed => (1, 0),
            TicketState::Blocked => (2, 0),
            TicketState::Done => (3, 0),
        };
        rank(a).cmp(&rank(b)).then_with(|| a.cmp(&b))
    });
    idx.into_iter()
        .map(|i| Row { depth: 0, ticket: i, backref: false })
        .collect()
}

// ---------------------------------------------------------------------------
// Loading & parsing
// ---------------------------------------------------------------------------

/// Split a `---`-delimited YAML-ish frontmatter block off the top of a markdown file.
/// Returns the key/value pairs and the remaining body. Mirrors the awk `meta()` helper:
/// only the first block counts, keys are `key: value`, and non-`key:` lines are ignored.
/// The source ticket indices that block ticket `idx` — resolvable blockers only (a
/// token matching no ticket is dropped). This is the edge set the HTML board draws.
pub fn resolved_blockers(map: &Map, idx: usize) -> Vec<usize> {
    map.tickets[idx]
        .blocked_by
        .iter()
        .filter_map(|tok| map.tickets.iter().position(|t| blocker_matches(&t.slug, tok)))
        .collect()
}

/// Longest-path blocking depth for every ticket: `0` for a root (no resolvable
/// blocker), else `1 + max(depth of its blockers)`. This is the column assignment for
/// the HTML decision-tree board, and is deliberately **not** the `tree_rows` /
/// `flat_rows` DFS depth — that depth depends on child-iteration order and is not the
/// longest path. A missing blocker contributes nothing (dropped by
/// [`resolved_blockers`]); a cycle is broken at the revisited node — that back-edge is
/// treated as a root — so the computation always terminates and stays bounded.
pub fn depths(map: &Map) -> Vec<usize> {
    let n = map.tickets.len();
    let mut depth = vec![usize::MAX; n];

    fn go(map: &Map, i: usize, depth: &mut [usize], stack: &mut Vec<usize>) -> usize {
        if depth[i] != usize::MAX {
            return depth[i];
        }
        if stack.contains(&i) {
            return 0; // cycle: break it, treat as a root
        }
        stack.push(i);
        let d = resolved_blockers(map, i)
            .into_iter()
            .map(|b| go(map, b, depth, stack) + 1)
            .max()
            .unwrap_or(0);
        stack.pop();
        depth[i] = d;
        d
    }

    for i in 0..n {
        let mut stack = Vec::new();
        go(map, i, &mut depth, &mut stack);
    }
    depth
}

pub fn parse_frontmatter(text: &str) -> (HashMap<String, String>, String) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut fm = HashMap::new();
    let mut lines = text.lines();

    match lines.next() {
        Some(first) if first.trim_end() == "---" => {}
        _ => return (fm, text.to_string()),
    }

    let mut body_lines: Vec<&str> = Vec::new();
    let mut closed = false;
    for line in lines {
        if !closed {
            if line.trim_end() == "---" {
                closed = true;
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                fm.insert(k.trim().to_string(), v.trim().to_string());
            }
        } else {
            body_lines.push(line);
        }
    }

    if !closed {
        // No closing `---`: treat the whole file as body, no frontmatter.
        return (HashMap::new(), text.to_string());
    }

    // Drop a single leading blank line so bodies start on their real first line.
    let body = body_lines.join("\n");
    let body = body.strip_prefix('\n').unwrap_or(&body).to_string();
    (fm, body)
}

/// Parse a `[a, b, c]` or bare `a, b, c` list into trimmed, non-empty items.
fn parse_list(raw: &str) -> Vec<String> {
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A status that counts as resolved for both a ticket's own state and for satisfying
/// another ticket's blocker. Covers both tracker vocabularies (`closed`, `resolved`, …).
fn is_resolved(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "closed" | "resolved" | "done" | "complete" | "completed"
    )
}

/// A status that itself declares a claim, independent of any `assignee` field. Some
/// tickets signal a claim by writing `status: claimed` (or an in-progress synonym)
/// rather than by setting an assignee, so the status alone must mark the ticket Claimed.
fn is_claimed_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "claimed" | "in-progress" | "in progress" | "in_progress" | "wip"
    )
}


fn leading_digits(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    &s[..end]
}

/// Does ticket `slug` satisfy blocker `token`? `token` may be the exact slug, a slug
/// prefix, or a numeric ticket number (`04`, `4`) matching the slug's `NN-` prefix.
fn blocker_matches(slug: &str, token: &str) -> bool {
    let token = token.trim();
    if token.is_empty() {
        return false;
    }
    if slug == token {
        return true;
    }
    if let Some(rest) = slug.strip_prefix(token) {
        if rest.starts_with('-') {
            return true;
        }
    }
    // Numeric match: unpadded/padded ticket numbers (`4` vs `04-...`).
    let (sp, tp) = (leading_digits(slug), leading_digits(token));
    if !sp.is_empty() && tp == token {
        if let (Ok(a), Ok(b)) = (sp.parse::<u32>(), tp.parse::<u32>()) {
            let tail = &slug[sp.len()..];
            return a == b && (tail.is_empty() || tail.starts_with('-'));
        }
    }
    false
}

/// The first level-1 markdown heading (`# Title`), used as a title when there's no
/// frontmatter. Ignores `##`+ headings.
fn first_h1(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let t = l.trim_start();
        (t.starts_with("# ")).then(|| t[2..].trim().to_string())
    })
}

/// Strip a leading `Wayfinder map:` label some map titles carry.
fn clean_map_title(t: &str) -> String {
    let t = t.trim();
    for p in ["Wayfinder map:", "Wayfinder Map:", "wayfinder map:"] {
        if let Some(rest) = t.strip_prefix(p) {
            return rest.trim().to_string();
        }
    }
    t.to_string()
}

/// The inline `Key: value` header fields of a frontmatter-less ticket — the lines
/// between the `# Title` and the first `## Section`. Keys are lowercased.
fn inline_fields(raw: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in raw.lines() {
        let l = line.trim();
        if l.starts_with("## ") {
            break;
        }
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        match l.split_once(':') {
            Some((k, v)) => {
                m.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
            // A non-field, non-heading line means the body has begun — stop scanning.
            None => break,
        }
    }
    m
}

/// The body of a frontmatter-less ticket: everything from the first `## Section` on,
/// so the `# Title` and inline fields (already shown in the detail header) aren't repeated.
fn inline_body(raw: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut started = false;
    for line in raw.lines() {
        if !started && line.trim_start().starts_with("## ") {
            started = true;
        }
        if started {
            out.push(line);
        }
    }
    if started {
        out.join("\n")
    } else {
        raw.to_string()
    }
}

/// Load every map under a wayfinder root: each direct subdirectory containing a `map.md`,
/// matching the reference tracker's `maps()` (`$ROOT/*/map.md`).
pub fn load_root(root: &Path) -> io::Result<Vec<Map>> {
    let mut maps = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        if !dir.join("map.md").is_file() {
            continue;
        }
        if let Some(map) = load_map(&dir)? {
            maps.push(map);
        }
    }
    maps.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(maps)
}

/// True if `dir` has at least one subdirectory containing a `map.md` — i.e. it is
/// itself a maps root.
pub fn has_maps(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("map.md").is_file() {
            return true;
        }
    }
    false
}

/// Work out which folder holds the maps, identically for all three tools (the TUI,
/// the `wayfinder-ls` overview, and the `wayfinder-html` generator). Accepts the maps
/// folder itself, a project directory containing a `.scratch/` or `.wayfinder/`, or a
/// differently-named folder that directly holds `<slug>/map.md` subdirectories.
/// `None` defaults to the current directory.
pub fn resolve_root(input: Option<PathBuf>) -> io::Result<PathBuf> {
    let base = input.unwrap_or_else(|| PathBuf::from("."));
    let base = base.canonicalize().map_err(|e| {
        io::Error::new(e.kind(), format!("path does not exist: {}", base.display()))
    })?;

    if !base.is_dir() {
        return Err(io::Error::other(format!("not a directory: {}", base.display())));
    }

    // The folder itself already holds maps.
    if has_maps(&base) {
        return Ok(base);
    }

    // A conventional subfolder — default to `.scratch`, then `.wayfinder`. Prefer one
    // that actually holds maps; otherwise fall back to whichever exists (may be empty).
    let candidates = [base.join(".scratch"), base.join(".wayfinder")];
    if let Some(d) = candidates.iter().find(|d| d.is_dir() && has_maps(d)) {
        return Ok(d.clone());
    }
    if let Some(d) = candidates.iter().find(|d| d.is_dir()) {
        return Ok(d.clone());
    }

    Err(io::Error::other(format!(
        "no wayfinder maps found in {}\n\
         point me at a .scratch / .wayfinder folder, a project containing one, or a folder of <slug>/map.md dirs",
        base.display()
    )))
}

fn load_map(dir: &Path) -> io::Result<Option<Map>> {
    let slug = match dir.file_name().and_then(|s| s.to_str()) {
        Some(s) => s.to_string(),
        None => return Ok(None),
    };

    let raw = fs::read_to_string(dir.join("map.md"))?;
    let (fm, body) = parse_frontmatter(&raw);
    let title = fm
        .get("title")
        .cloned()
        .filter(|t| !t.is_empty())
        .or_else(|| first_h1(&body))
        .map(|t| clean_map_title(&t))
        .unwrap_or_else(|| slug.clone());

    // Tickets can live under `tickets/`, `issues/`, or `research/` depending on the
    // tracker variant. Gather from all, ordered by the ticket's `NN-` filename. When the
    // same filename appears in more than one dir (a `research/` writeup mirroring its
    // `issues/` ticket), the earlier dir wins so the ticket isn't double-counted.
    let mut collected: Vec<(String, usize, PathBuf)> = Vec::new();
    for (prio, sub) in ["tickets", "issues", "research"].iter().enumerate() {
        let d = dir.join(sub);
        if d.is_dir() {
            for e in fs::read_dir(&d)? {
                let p = e?.path();
                if p.extension().map(|x| x == "md").unwrap_or(false) {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    collected.push((name, prio, p));
                }
            }
        }
    }
    collected.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut seen: HashSet<String> = HashSet::new();
    let mut tickets = Vec::new();
    for (name, _, path) in collected {
        if !seen.insert(name) {
            continue;
        }
        if let Some(t) = load_ticket(&path) {
            tickets.push(t);
        }
    }

    let states = compute_states(&tickets);

    Ok(Some(Map {
        slug,
        title,
        body,
        tickets,
        states,
    }))
}

/// Load a ticket in either tracker format: `---` frontmatter, or a frontmatter-less
/// file with a `# Title` and inline `Status:` / `Type:` / `Blocked by:` header fields.
fn load_ticket(path: &Path) -> Option<Ticket> {
    let slug = path.file_stem()?.to_str()?.to_string();
    let raw = fs::read_to_string(path).ok()?;

    let has_frontmatter = raw
        .lines()
        .next()
        .map(|l| l.trim_end() == "---")
        .unwrap_or(false);

    let (title, ttype, status, assignee, blocked_by, body) = if has_frontmatter {
        let (fm, body) = parse_frontmatter(&raw);
        (
            fm.get("title")
                .cloned()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| slug.clone()),
            TicketType::parse(fm.get("type").map(|s| s.as_str()).unwrap_or("")),
            fm.get("status")
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "open".to_string()),
            fm.get("assignee").cloned().unwrap_or_default(),
            fm.get("blocked-by").map(|v| parse_list(v)).unwrap_or_default(),
            body,
        )
    } else {
        let f = inline_fields(&raw);
        let blocked = f
            .get("blocked by")
            .or_else(|| f.get("blocked-by"))
            .map(|v| parse_list(v))
            .unwrap_or_default();
        (
            first_h1(&raw).unwrap_or_else(|| slug.clone()),
            TicketType::parse(f.get("type").map(|s| s.as_str()).unwrap_or("")),
            f.get("status")
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "open".to_string()),
            f.get("assignee")
                .or_else(|| f.get("owner"))
                .cloned()
                .unwrap_or_default(),
            blocked,
            inline_body(&raw),
        )
    };

    Some(Ticket {
        slug,
        title,
        ttype,
        status,
        assignee,
        blocked_by,
        body,
        path: path.to_path_buf(),
    })
}

/// Compute each ticket's state, matching the reference tracker semantics across both
/// formats: resolved status → Done; assignee set → Claimed; any unresolved/missing
/// blocker → Blocked; otherwise Frontier (takeable).
fn compute_states(tickets: &[Ticket]) -> Vec<TicketState> {
    let find = |token: &str| tickets.iter().position(|t| blocker_matches(&t.slug, token));

    tickets
        .iter()
        .map(|t| {
            if is_resolved(&t.status) {
                return TicketState::Done;
            }
            // A claim can come from the status itself (`status: claimed`) or from an
            // assignee being set — the status is authoritative, the assignee a fallback.
            if is_claimed_status(&t.status) || !t.assignee.is_empty() {
                return TicketState::Claimed;
            }
            for b in &t.blocked_by {
                match find(b) {
                    None => return TicketState::Blocked,
                    Some(bi) => {
                        if !is_resolved(&tickets[bi].status) {
                            return TicketState::Blocked;
                        }
                    }
                }
            }
            TicketState::Frontier
        })
        .collect()
}

// ===========================================================================
// Contract tests for the pure parsing / graph layer.
//
// These pin the *format contract* at the function level: what frontmatter,
// inline headers, blocker tokens, statuses, and blocking graphs are guaranteed
// to parse into. Living in-module so they can exercise the private helpers.
// ===========================================================================
#[cfg(test)]
mod contract {
    use super::*;

    // -- parse_frontmatter --------------------------------------------------

    #[test]
    fn fm_basic_keys_and_body() {
        let (fm, body) = parse_frontmatter("---\ntitle: Hi\nstatus: open\n---\n\n## Question\nx\n");
        assert_eq!(fm["title"], "Hi");
        assert_eq!(fm["status"], "open");
        assert!(body.starts_with("## Question"));
        // Exactly one leading blank line is dropped, not the content line.
        assert!(body.contains("\nx"));
    }

    #[test]
    fn fm_bom_prefix_is_tolerated() {
        let (fm, _) = parse_frontmatter("\u{feff}---\ntitle: X\n---\nbody\n");
        assert_eq!(fm.get("title").map(String::as_str), Some("X"));
    }

    #[test]
    fn fm_crlf_line_endings() {
        let (fm, body) = parse_frontmatter("---\r\ntitle: X\r\n---\r\n\r\nbody\r\n");
        assert_eq!(fm["title"], "X");
        assert!(body.starts_with("body"));
    }

    #[test]
    fn fm_unclosed_block_is_all_body() {
        // No closing `---`: nothing is treated as frontmatter.
        let (fm, body) = parse_frontmatter("---\ntitle: X\nnever closes\n");
        assert!(fm.is_empty());
        assert!(body.contains("title: X"));
    }

    #[test]
    fn fm_value_may_contain_colons() {
        let (fm, _) = parse_frontmatter("---\ntitle: a: b: c\n---\n");
        assert_eq!(fm["title"], "a: b: c");
    }

    #[test]
    fn fm_empty_value_is_empty_string() {
        let (fm, _) = parse_frontmatter("---\nassignee:\n---\n");
        assert_eq!(fm["assignee"], "");
    }

    #[test]
    fn fm_only_first_delimited_block_counts() {
        let (fm, body) = parse_frontmatter("---\ntitle: X\n---\nbody\n---\nmore\n");
        assert_eq!(fm["title"], "X");
        assert!(body.contains("more")); // a later `---` is ordinary body
    }

    #[test]
    fn fm_absent_is_all_body() {
        let (fm, body) = parse_frontmatter("# heading\ntext\n");
        assert!(fm.is_empty());
        assert!(body.starts_with("# heading"));
    }

    // -- parse_list ---------------------------------------------------------

    #[test]
    fn list_bracketed_and_bare() {
        assert_eq!(parse_list("[a, b, c]"), ["a", "b", "c"]);
        assert_eq!(parse_list("04, 05, 06"), ["04", "05", "06"]);
    }

    #[test]
    fn list_empty_and_trailing_comma() {
        assert!(parse_list("[]").is_empty());
        assert!(parse_list("").is_empty());
        assert_eq!(parse_list("a, b,"), ["a", "b"]); // empty trailing item filtered
    }

    #[test]
    fn list_single_item() {
        assert_eq!(parse_list("01-foo"), ["01-foo"]);
    }

    // -- is_resolved --------------------------------------------------------

    #[test]
    fn resolved_vocabulary() {
        for s in ["closed", "resolved", "done", "Complete", "COMPLETED", "  resolved  "] {
            assert!(is_resolved(s), "{s:?} should be resolved");
        }
    }

    #[test]
    fn unresolved_vocabulary() {
        for s in ["open", "needs-triage", "ready-for-agent", "ready-for-human", "", "wip"] {
            assert!(!is_resolved(s), "{s:?} should not be resolved");
        }
    }

    // -- leading_digits / blocker_matches ----------------------------------

    #[test]
    fn leading_digits_prefix() {
        assert_eq!(leading_digits("04-error-model"), "04");
        assert_eq!(leading_digits("12"), "12");
        assert_eq!(leading_digits("foo"), "");
    }

    #[test]
    fn blocker_exact_slug() {
        assert!(blocker_matches("01-name-the-roles", "01-name-the-roles"));
    }

    #[test]
    fn blocker_numeric_prefix_both_paddings() {
        assert!(blocker_matches("04-error-model", "04")); // padded token
        assert!(blocker_matches("04-error-model", "4")); // unpadded token
        assert!(blocker_matches("4-error-model", "04")); // unpadded slug
    }

    #[test]
    fn blocker_bare_number_slug() {
        assert!(blocker_matches("05", "05"));
        assert!(blocker_matches("05", "5"));
    }

    #[test]
    fn blocker_no_false_positive_on_number() {
        assert!(!blocker_matches("12-foo", "1")); // 1 != 12
        assert!(!blocker_matches("1-foo", "12"));
        assert!(!blocker_matches("04-a", "05")); // different ticket
    }

    #[test]
    fn blocker_empty_or_whitespace_token() {
        assert!(!blocker_matches("01-foo", ""));
        assert!(!blocker_matches("01-foo", "   "));
        assert!(blocker_matches("04-foo", " 04 ")); // token is trimmed
    }

    // -- first_h1 / clean_map_title ----------------------------------------

    #[test]
    fn first_h1_finds_level_one_only() {
        assert_eq!(first_h1("# Hello\nx").as_deref(), Some("Hello"));
        assert_eq!(first_h1("## Section\n# Real\n").as_deref(), Some("Real"));
        assert_eq!(first_h1("no heading\n"), None);
        assert_eq!(first_h1("#   Spaced  \n").as_deref(), Some("Spaced"));
    }

    #[test]
    fn clean_map_title_strips_label() {
        assert_eq!(clean_map_title("Wayfinder map: regtest support"), "regtest support");
        assert_eq!(clean_map_title("Wallet TUI"), "Wallet TUI");
    }

    // -- inline_fields / inline_body ---------------------------------------

    #[test]
    fn inline_fields_captures_header_only() {
        let f = inline_fields(
            "# Title\n\nStatus: open\nType: grilling\nBlocked by: 04, 05\n\n## Question\nbody\n",
        );
        assert_eq!(f["status"], "open");
        assert_eq!(f["type"], "grilling");
        assert_eq!(f["blocked by"], "04, 05");
        assert!(!f.contains_key("question")); // scanning stops at `## `
    }

    #[test]
    fn inline_fields_lowercases_keys_preserves_values() {
        let f = inline_fields("# T\n\nSTATUS: Resolved\nParent: ../map.md\n\n## Q\n");
        assert_eq!(f["status"], "Resolved");
        assert_eq!(f["parent"], "../map.md");
    }

    #[test]
    fn inline_fields_stop_at_prose_line() {
        // A non-field, non-heading line ends the header region.
        let f = inline_fields("# T\n\nStatus: open\nsome prose\nType: grilling\n\n## Q\n");
        assert_eq!(f["status"], "open");
        assert!(!f.contains_key("type"));
    }

    #[test]
    fn inline_body_from_first_section() {
        let b = inline_body("# T\n\nStatus: open\n\n## Question\nq\n## Resolution\nr\n");
        assert!(b.starts_with("## Question"));
        assert!(b.contains("## Resolution"));
        assert!(!b.contains("Status:")); // header not repeated in the body
    }

    #[test]
    fn inline_body_without_section_keeps_all() {
        let b = inline_body("# T\n\njust prose\n");
        assert!(b.contains("just prose"));
    }

    // -- graph: compute_states / tree_rows / flat_rows ----------------------

    fn tk(slug: &str, status: &str, assignee: &str, blocked: &[&str]) -> Ticket {
        Ticket {
            slug: slug.to_string(),
            title: slug.to_string(),
            ttype: TicketType::None,
            status: status.to_string(),
            assignee: assignee.to_string(),
            blocked_by: blocked.iter().map(|s| s.to_string()).collect(),
            body: String::new(),
            path: PathBuf::new(),
        }
    }

    fn mk(tickets: Vec<Ticket>) -> Map {
        let states = compute_states(&tickets);
        Map {
            slug: "m".into(),
            title: "m".into(),
            body: String::new(),
            tickets,
            states,
        }
    }

    fn state_of(m: &Map, slug: &str) -> TicketState {
        let i = m.tickets.iter().position(|t| t.slug == slug).unwrap();
        m.states[i]
    }

    #[test]
    fn states_cover_every_rule() {
        let m = mk(vec![
            tk("00-a", "open", "", &[]),         // frontier
            tk("01-b", "open", "", &["00-a"]),   // blocked (00 open)
            tk("02-c", "open", "someone", &[]),  // claimed
            tk("03-d", "closed", "", &[]),       // done
            tk("04-e", "open", "", &["03-d"]),   // frontier (blocker closed)
            tk("05-f", "open", "", &["99"]),     // blocked (blocker missing)
        ]);
        assert_eq!(state_of(&m, "00-a"), TicketState::Frontier);
        assert_eq!(state_of(&m, "01-b"), TicketState::Blocked);
        assert_eq!(state_of(&m, "02-c"), TicketState::Claimed);
        assert_eq!(state_of(&m, "03-d"), TicketState::Done);
        assert_eq!(state_of(&m, "04-e"), TicketState::Frontier);
        assert_eq!(state_of(&m, "05-f"), TicketState::Blocked);
    }

    // -- longest-path depth() (HTML board columns) --------------------------

    fn depth_of(m: &Map, slug: &str) -> usize {
        let i = m.tickets.iter().position(|t| t.slug == slug).unwrap();
        depths(m)[i]
    }

    #[test]
    fn depth_roots_are_zero() {
        let m = mk(vec![tk("00-a", "open", "", &[]), tk("01-b", "open", "", &[])]);
        assert_eq!(depth_of(&m, "00-a"), 0);
        assert_eq!(depth_of(&m, "01-b"), 0);
    }

    #[test]
    fn depth_follows_a_chain() {
        let m = mk(vec![
            tk("00-a", "open", "", &[]),
            tk("01-b", "open", "", &["00-a"]),
            tk("02-c", "open", "", &["01-b"]),
        ]);
        assert_eq!(depth_of(&m, "00-a"), 0);
        assert_eq!(depth_of(&m, "01-b"), 1);
        assert_eq!(depth_of(&m, "02-c"), 2);
    }

    #[test]
    fn depth_is_the_longest_path_not_the_first() {
        // c is blocked by both a (root) and b (depth 1); the longest path wins → 2.
        let m = mk(vec![
            tk("00-a", "open", "", &[]),
            tk("01-b", "open", "", &["00-a"]),
            tk("02-c", "open", "", &["00-a", "01-b"]),
        ]);
        assert_eq!(depth_of(&m, "02-c"), 2);
    }

    #[test]
    fn depth_cycle_terminates_and_stays_bounded() {
        let m = mk(vec![
            tk("a", "open", "", &["b"]),
            tk("b", "open", "", &["a"]),
        ]);
        // The point is that a cycle cannot hang and cannot produce an unbounded column:
        // the back-edge to the already-visiting node is treated as a root, so every
        // depth stays within the ticket count.
        let d = depths(&m);
        assert!(d.iter().all(|&x| x <= m.tickets.len()));
    }

    #[test]
    fn depth_missing_blocker_resolves_to_root() {
        let m = mk(vec![tk("09-x", "open", "", &["99-nope"])]);
        assert_eq!(depth_of(&m, "09-x"), 0);
    }

    #[test]
    fn status_claimed_marks_claimed_without_assignee() {
        // A ticket can declare its claim through the status alone, with no assignee and
        // even with every blocker resolved (which would otherwise read as Frontier).
        let m = mk(vec![
            tk("03-x", "resolved", "", &[]),
            tk("04-y", "closed", "", &[]),
            tk("05-z", "claimed", "", &["03", "04"]),
            tk("06-w", "in-progress", "", &[]),
        ]);
        assert_eq!(state_of(&m, "05-z"), TicketState::Claimed);
        assert_eq!(state_of(&m, "06-w"), TicketState::Claimed);
    }

    #[test]
    fn resolved_blocker_by_number_unblocks() {
        let blocked = mk(vec![
            tk("05", "open", "", &[]),
            tk("07", "open", "", &[]),
            tk("09", "open", "", &["05", "07"]),
        ]);
        assert_eq!(state_of(&blocked, "09"), TicketState::Blocked);

        let ready = mk(vec![
            tk("05", "resolved", "", &[]),
            tk("07", "resolved", "", &[]),
            tk("09", "open", "", &["5", "7"]), // unpadded tokens still resolve
        ]);
        assert_eq!(state_of(&ready, "09"), TicketState::Frontier);
    }

    #[test]
    fn cycle_does_not_hang_and_hides_nothing() {
        let m = mk(vec![
            tk("a", "open", "", &["b"]),
            tk("b", "open", "", &["a"]),
        ]);
        assert_eq!(state_of(&m, "a"), TicketState::Blocked);
        assert_eq!(state_of(&m, "b"), TicketState::Blocked);
        let rows = tree_rows(&m);
        // Both appear (via the orphan pass), each in full exactly once.
        for i in 0..m.tickets.len() {
            assert_eq!(rows.iter().filter(|r| r.ticket == i && !r.backref).count(), 1);
        }
    }

    #[test]
    fn tree_roots_are_unblocked_and_multiblocker_backrefs() {
        let m = mk(vec![
            tk("00-a", "open", "", &[]),
            tk("01-b", "open", "", &[]),
            tk("02-c", "open", "", &["00-a", "01-b"]), // two parents
        ]);
        let rows = tree_rows(&m);
        let c = m.tickets.iter().position(|t| t.slug == "02-c").unwrap();
        assert_eq!(rows.iter().filter(|r| r.ticket == c && !r.backref).count(), 1);
        assert!(rows.iter().filter(|r| r.ticket == c && r.backref).count() >= 1);
        // Every ticket is represented at least once.
        for i in 0..m.tickets.len() {
            assert!(rows.iter().any(|r| r.ticket == i));
        }
    }

    #[test]
    fn flat_rows_order_is_state_then_dependents() {
        let m = mk(vec![
            tk("00-a", "open", "", &[]),        // frontier, dependents 2
            tk("01-b", "open", "", &[]),        // frontier, dependents 0
            tk("02-c", "open", "", &["00-a"]),  // blocked
            tk("03-d", "open", "", &["00-a"]),  // blocked
            tk("04-e", "closed", "", &[]),      // done
            tk("05-f", "open", "who", &[]),     // claimed
        ]);
        let order: Vec<&str> = flat_rows(&m)
            .iter()
            .map(|r| m.tickets[r.ticket].slug.as_str())
            .collect();
        assert_eq!(order, ["00-a", "01-b", "05-f", "02-c", "03-d", "04-e"]);
    }

    #[test]
    fn dependents_and_pending_and_counts() {
        let m = mk(vec![
            tk("00-a", "open", "", &[]),
            tk("01-b", "open", "", &["00-a"]),
            tk("02-c", "open", "", &["00-a", "99"]),
        ]);
        let a = m.tickets.iter().position(|t| t.slug == "00-a").unwrap();
        assert_eq!(m.dependents(a), 2);

        let c = m.tickets.iter().position(|t| t.slug == "02-c").unwrap();
        let pending = m.pending_blockers(c);
        assert!(pending.iter().any(|p| p == "00-a")); // open blocker
        assert!(pending.iter().any(|p| p.contains("99") && p.contains("missing")));

        let counts = m.counts();
        assert_eq!(counts.frontier, 1); // 00-a
        assert_eq!(counts.blocked, 2); // 01-b, 02-c
    }
}
