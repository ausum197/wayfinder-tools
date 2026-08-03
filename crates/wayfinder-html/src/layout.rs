//! Pure-Rust layered (Sugiyama-lite) layout for the SVG decision-tree board
//! (spec §4.4), ported from the `proto_svg_layout` prototype that ticket 05 blessed.
//!
//! Columns are the **longest-path blocking depth** ([`model::depths`], *not* the
//! `tree_rows` DFS depth); rows are ticket file order within a column; edges are one
//! cubic bezier per `blocked_by` relation. Geometry matches the reference `tree.html`
//! exactly (`NODE 260×92`, `COLSTEP 380`, `ROWSTEP 118`, margins 40/60), so the board
//! reproduces the hand-drawn reference — the control-point x sits at the true gap
//! midpoint (377) where the hand file rounded to 380.
//!
//! The layout emits the inner content of the `<g id="vp">` group (column headers, then
//! edges under nodes, then nodes); the askama `tree.html` template supplies the chrome
//! and injects `VB = { w, h }` from [`Board::vb_w`] / [`Board::vb_h`].

use wayfinder_core::model::{self, Map, TicketState};

use crate::inline::esc;

// Board geometry, lifted from the reference tree.html.
const LEFT: i32 = 60;
const TOP: i32 = 40;
const NODE_W: i32 = 260;
const NODE_H: i32 = 92;
const COLSTEP: i32 = 380; // NODE_W + 120 gap
const ROWSTEP: i32 = 118; // NODE_H + 26 gap
const ARROW_GAP: i32 = 6;
const MARGIN_R: i32 = 40;
const MARGIN_B: i32 = 60;

fn col_x(c: usize) -> i32 {
    LEFT + c as i32 * COLSTEP
}
fn row_y(r: usize) -> i32 {
    TOP + r as i32 * ROWSTEP
}
fn node_cy(r: usize) -> i32 {
    row_y(r) + NODE_H / 2
}

/// The rendered board: the `<g id="vp">` inner SVG plus the computed viewBox extent.
pub struct Board {
    pub svg: String,
    pub vb_w: i32,
    pub vb_h: i32,
}

fn state_class(s: TicketState) -> (&'static str, &'static str) {
    // (css-var prefix, uppercase state label matching the reference)
    match s {
        TicketState::Done => ("done", "RESOLVED"),
        TicketState::Frontier => ("open", "FRONTIER"),
        TicketState::Claimed => ("claim", "CLAIMED"),
        TicketState::Blocked => ("block", "BLOCKED"),
    }
}

/// Word-wrap a title to at most two lines of ~26 chars, ellipsising any overflow.
fn wrap2(title: &str) -> Vec<String> {
    const MAX: usize = 26;
    let mut lines: Vec<String> = vec![String::new()];
    for word in title.split_whitespace() {
        let cur = lines.last_mut().unwrap();
        if cur.is_empty() {
            *cur = word.to_string();
        } else if cur.len() + 1 + word.len() <= MAX {
            cur.push(' ');
            cur.push_str(word);
        } else if lines.len() < 2 {
            lines.push(word.to_string());
        } else {
            let last = lines.last_mut().unwrap();
            last.push('…');
            break;
        }
    }
    lines
}

/// Lay out `map`'s tickets into the board SVG.
pub fn board(map: &Map) -> Board {
    let depth = model::depths(map);
    let ncols = depth.iter().copied().max().map(|m| m + 1).unwrap_or(1);

    // Row within each column, in file order.
    let mut row_of = vec![0usize; map.tickets.len()];
    let mut per_col = vec![0usize; ncols];
    for i in 0..map.tickets.len() {
        let c = depth[i];
        row_of[i] = per_col[c];
        per_col[c] += 1;
    }
    let maxrows = per_col.iter().copied().max().unwrap_or(1);

    let vb_w = LEFT + (ncols as i32 - 1) * COLSTEP + NODE_W + MARGIN_R;
    let vb_h = TOP + (maxrows as i32 - 1) * ROWSTEP + NODE_H + MARGIN_B;

    let mut svg = String::new();

    // Column headers.
    for c in 0..ncols {
        let label = match c {
            0 => "NO PREREQUISITES".to_string(),
            n => format!("DEPTH {n}"),
        };
        svg += &format!(
            "    <text class=\"col-head\" x=\"{}\" y=\"24\">{}</text>\n",
            col_x(c),
            label
        );
    }

    // Edges — one cubic bezier per blocking relation, drawn under the nodes.
    svg += "\n    <!-- edges -->\n";
    for i in 0..map.tickets.len() {
        for src in model::resolved_blockers(map, i) {
            let (sc, sr) = (depth[src], row_of[src]);
            let (dc, dr) = (depth[i], row_of[i]);
            let sx = col_x(sc) + NODE_W;
            let sy = node_cy(sr);
            let ex = col_x(dc) - ARROW_GAP;
            let ey = node_cy(dr);
            let mx = (sx + ex) / 2;
            let done = matches!(map.states[src], TicketState::Done);
            let (stroke, marker) = if done {
                ("var(--edge-done)", "url(#ard)")
            } else {
                ("var(--edge)", "url(#ar)")
            };
            svg += &format!(
                "    <path d=\"M{sx},{sy} C{mx},{sy} {mx},{ey} {ex},{ey}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"2\" marker-end=\"{marker}\"/>\n"
            );
        }
    }

    // Nodes.
    svg += "\n    <!-- nodes -->\n";
    for i in 0..map.tickets.len() {
        let t = &map.tickets[i];
        let s = map.states[i];
        let (cls, label) = state_class(s);
        let (c, r) = (depth[i], row_of[i]);
        let x = col_x(c);
        let y = row_y(r);
        let dash = if s == TicketState::Blocked {
            " stroke-dasharray=\"5 4\""
        } else {
            ""
        };
        let num = t.slug.split('-').next().unwrap_or(&t.slug);
        let lines = wrap2(&t.title);

        svg += "    <g>\n";
        svg += &format!(
            "      <rect x=\"{x}\" y=\"{y}\" width=\"{NODE_W}\" height=\"{NODE_H}\" rx=\"10\" fill=\"var(--{cls}-bg)\" stroke=\"var(--{cls}-line)\" stroke-width=\"1.5\"{dash}/>\n"
        );
        svg += &format!(
            "      <text class=\"n-id\"    x=\"{}\" y=\"{}\" fill=\"var(--{cls}-ink)\">#{}</text>\n",
            x + 16, y + 24, esc(num)
        );
        svg += &format!(
            "      <text class=\"n-state\" x=\"{}\" y=\"{}\" fill=\"var(--{cls}-ink)\" text-anchor=\"end\">{}</text>\n",
            x + NODE_W - 16, y + 24, label
        );
        for (k, line) in lines.iter().enumerate() {
            svg += &format!(
                "      <text class=\"n-title\" x=\"{}\" y=\"{}\" fill=\"var(--ink)\">{}</text>\n",
                x + 16, y + 48 + k as i32 * 18, esc(line)
            );
        }
        // Type line, plus "waits on …" for blocked nodes.
        let mut typ = t.ttype.as_str().to_string();
        if s == TicketState::Blocked {
            let pending = map.pending_blockers(i);
            if !pending.is_empty() {
                let nums: Vec<String> = pending
                    .iter()
                    .map(|p| p.split('-').next().unwrap_or(p).to_string())
                    .collect();
                typ = format!("{typ} · waits on {}", nums.join(", "));
            }
        }
        svg += &format!(
            "      <text class=\"n-type\"  x=\"{}\" y=\"{}\" fill=\"var(--muted)\">{}</text>\n",
            x + 16, y + NODE_H - 9, esc(&typ)
        );
        svg += "    </g>\n";
    }

    Board { svg, vb_w, vb_h }
}
