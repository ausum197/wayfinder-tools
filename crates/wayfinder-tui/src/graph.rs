//! Geometry for the graph view: a bottom-up, layered layout of the blocking DAG.
//!
//! This is pure positioning — no colors, no glyphs, no animation. `ui.rs` takes the
//! [`GraphLayout`] and paints it onto a character grid; `app.rs` uses the same node
//! positions to move the selection between nodes. Keeping it here means both agree on
//! exactly where every ticket sits.
//!
//! Bands come from [`model::depths`] (longest blocking path). Depth `0` — the roots /
//! takeable tickets — sits at the **bottom**; each deeper (more-blocked) band stacks
//! **above** it, so edges always rise from a blocker to the ticket it unblocks. Within a
//! band, nodes are ordered by the average x of their blockers (a one-pass barycenter) to
//! keep edges short, then each band is centered horizontally against the widest one.

use wayfinder_core::model::{self, Map};

/// Character width of a node cell: glyph + space + up to 20 slug chars.
pub const NODE_W: u16 = 22;
/// Blank columns between neighbouring nodes in a band.
pub const COL_GAP: u16 = 4;
/// Vertical rows per band: one label row plus two routing rows beneath it (the arrow and
/// the horizontal bus that carries edges sideways to their target column).
pub const BAND_H: u16 = 3;

/// A placed ticket. `nodes` is indexed by ticket index, so `nodes[t]` is ticket `t`.
/// `band` is the ticket's depth; band 0 is the bottom row.
#[derive(Clone, Copy)]
pub struct GNode {
    pub ticket: usize,
    pub band: usize,
    pub x: u16,
    pub y: u16,
    pub w: u16,
}

/// A blocking edge, drawn blocker → dependent (left → right).
#[derive(Clone, Copy)]
pub struct GEdge {
    pub from: usize,
    pub to: usize,
}

pub struct GraphLayout {
    /// One node per ticket, indexed by ticket index.
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
    pub width: u16,
    pub height: u16,
}

/// Lay each band's members out left-to-right, one node width plus a gap apart.
fn assign_x(nodes: &mut [GNode], members: &[Vec<usize>]) {
    for band in members {
        let mut x = 0u16;
        for &t in band {
            nodes[t].x = x;
            x += NODE_W + COL_GAP;
        }
    }
}

pub fn layout(map: &Map) -> GraphLayout {
    let n = map.tickets.len();
    let mut nodes: Vec<GNode> = (0..n)
        .map(|t| GNode { ticket: t, band: 0, x: 0, y: 0, w: NODE_W })
        .collect();
    if n == 0 {
        return GraphLayout { nodes, edges: Vec::new(), width: 0, height: 0 };
    }

    let depth = model::depths(map);
    let bands = depth.iter().copied().max().unwrap_or(0) + 1;
    let top = bands - 1;

    // Group tickets into bands in file order. Deeper bands sit higher up: band `d`'s label
    // row is `(top - d) * BAND_H`, so band 0 lands at the bottom.
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); bands];
    for t in 0..n {
        let d = depth[t];
        members[d].push(t);
        nodes[t].band = d;
        nodes[t].y = (top - d) as u16 * BAND_H;
    }
    assign_x(&mut nodes, &members);

    // One barycenter pass, bottom → up: order each band by the mean x of its blockers (all
    // in lower, already-placed bands). Nodes with no resolvable blocker keep file order at
    // the right of the band.
    for d in 1..bands {
        let key = |t: usize| -> f32 {
            let bs = model::resolved_blockers(map, t);
            if bs.is_empty() {
                f32::MAX
            } else {
                bs.iter().map(|&b| nodes[b].x as f32).sum::<f32>() / bs.len() as f32
            }
        };
        members[d].sort_by(|&a, &b| {
            key(a)
                .partial_cmp(&key(b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(&b))
        });
        assign_x(&mut nodes, &members);
    }

    // Center every band horizontally against the widest, so narrow bands don't hug the
    // left and edges stay roughly plumb.
    let band_w = |m: &Vec<usize>| m.len() as u16 * (NODE_W + COL_GAP);
    let max_w = members.iter().map(band_w).max().unwrap_or(0);
    for band in &members {
        let off = (max_w - band_w(band)) / 2;
        for &t in band {
            nodes[t].x += off;
        }
    }

    let width = nodes.iter().map(|nd| nd.x + nd.w).max().unwrap_or(0);
    let height = top as u16 * BAND_H + 1; // bottom band's label row needs no rows beneath it

    let mut edges = Vec::new();
    for d in 0..n {
        for b in model::resolved_blockers(map, d) {
            edges.push(GEdge { from: b, to: d });
        }
    }

    GraphLayout { nodes, edges, width, height }
}
