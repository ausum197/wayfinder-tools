//! All rendering. Every frame is a pure function of `App` plus the animation clock,
//! so colors that move (focus border, frontier wave, selection shimmer, live dot) are
//! just recomputed here from `app.elapsed()`.

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, Focus, Overlay, ViewMode};
use crate::model::{Map, Row, TicketState};
use crate::theme::*;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    f.render_widget(Block::new().style(Style::default().bg(color(BG))), area);

    let [header, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)])
            .areas(area);

    render_header(f, header, app);

    if app.show_maps {
        let [maps_area, tickets_area] =
            Layout::horizontal([Constraint::Length(32), Constraint::Min(0)]).areas(body);
        render_maps(f, maps_area, app);
        render_content(f, tickets_area, app);
    } else {
        render_content(f, body, app);
    }

    render_footer(f, footer, app);

    if !matches!(app.overlay, Overlay::None) {
        render_overlay(f, area, app);
    }
}

// ---------------------------------------------------------------------------
// Header & footer
// ---------------------------------------------------------------------------

fn render_header(f: &mut Frame, area: Rect, app: &App) {
    let e = app.elapsed();
    let [left, right] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(22)]).areas(area);

    let mut left_spans = shimmer("✦ Wayfinder", e);
    left_spans.push(Span::styled(
        format!("  {}", short_path(app)),
        Style::default().fg(color(FAINT)),
    ));
    f.render_widget(
        Paragraph::new(Line::from(left_spans)).style(Style::default().bg(color(BG))),
        left,
    );

    // Live indicator, with a one-shot "updated" flash after a reload.
    let dot = lerp(FRONTIER_DIM, FRONTIER_HI, pulse(e, 1.6));
    let mut spans = vec![
        Span::styled("● ", Style::default().fg(dot)),
        Span::styled("live", Style::default().fg(color(MUTED))),
    ];
    if let Some(t) = app.last_reload {
        let age = t.elapsed().as_secs_f32();
        if age < 1.6 {
            let c = lerp(FAINT, ACCENT_HI, fade_out(age, 1.6));
            spans.push(Span::styled(" · updated", Style::default().fg(c)));
        }
    }
    f.render_widget(
        Paragraph::new(Line::from(spans))
            .alignment(Alignment::Right)
            .style(Style::default().bg(color(BG))),
        right,
    );
}

fn render_footer(f: &mut Frame, area: Rect, app: &App) {
    let move_hint: &[(&str, &str)] = if app.view == ViewMode::Graph {
        &[("↑↓", "level"), ("←→", "sibling")]
    } else {
        &[("↑↓", "move")]
    };
    let tail: &[(&str, &str)] = &[
        ("⇥", "pane"),
        ("↵", "open"),
        ("m", "map"),
        ("t", if app.show_maps { "hide maps" } else { "show maps" }),
        ("v", "view"),
        ("r", "reload"),
        ("q", "quit"),
    ];
    let non_overlay: Vec<(&str, &str)> =
        move_hint.iter().chain(tail.iter()).copied().collect();
    let hints: &[(&str, &str)] = if matches!(app.overlay, Overlay::None) {
        &non_overlay
    } else {
        &[("↑↓", "scroll"), ("g/G", "ends"), ("Esc", "close")]
    };

    let mut spans = Vec::new();
    for (i, (k, d)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled("   ", Style::default().fg(color(FAINT))));
        }
        spans.push(Span::styled(*k, Style::default().fg(color(ACCENT))));
        spans.push(Span::styled(format!(" {d}"), Style::default().fg(color(MUTED))));
    }
    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(color(BG))),
        area,
    );
}

// ---------------------------------------------------------------------------
// Maps pane
// ---------------------------------------------------------------------------

fn render_maps(f: &mut Frame, area: Rect, app: &mut App) {
    let e = app.elapsed();
    let focused = app.focus == Focus::Maps;
    let block = pane_block("Maps", focused);

    if app.maps.is_empty() {
        f.render_widget(
            Paragraph::new("no maps found")
                .style(Style::default().fg(color(MUTED)))
                .block(block),
            area,
        );
        return;
    }

    let selected = app.map_state.selected();
    let items: Vec<ListItem> = app
        .maps
        .iter()
        .enumerate()
        .map(|(i, m)| map_item(m, Some(i) == selected, focused, e))
        .collect();

    let list = List::new(items)
        .block(block)
        .highlight_style(selection_bg(focused, e));
    f.render_stateful_widget(list, area, &mut app.map_state);
}

fn map_item(m: &Map, selected: bool, focused: bool, e: f32) -> ListItem<'static> {
    let c = m.counts();
    let bar = bar_span(selected, focused, e);

    let title_style = if selected {
        Style::default().fg(color(FG)).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color(FG))
    };
    let title = Line::from(vec![
        bar.clone(),
        Span::styled(format!(" {}", m.title), title_style),
    ]);

    let count = |glyph: &str, n: usize, cols: (Rgb, Rgb)| {
        Span::styled(
            format!("{glyph}{n} "),
            Style::default().fg(if n == 0 { color(FAINT) } else { lerp(cols.0, cols.1, 0.5) }),
        )
    };
    let counts = Line::from(vec![
        bar,
        Span::raw(" "),
        count("●", c.frontier, (FRONTIER_DIM, FRONTIER_HI)),
        count("◐", c.claimed, (CLAIMED_DIM, CLAIMED_HI)),
        count("○", c.blocked, (BLOCKED_DIM, BLOCKED_HI)),
        count("✓", c.done, (DONE_DIM, DONE_HI)),
    ]);

    ListItem::new(Text::from(vec![title, counts]))
}

// ---------------------------------------------------------------------------
// Tickets pane
// ---------------------------------------------------------------------------

/// Route the right-hand pane to the list views or the graph, depending on the view mode.
fn render_content(f: &mut Frame, area: Rect, app: &mut App) {
    if app.view == ViewMode::Graph {
        render_graph(f, area, app);
    } else {
        render_tickets(f, area, app);
    }
}

fn render_tickets(f: &mut Frame, area: Rect, app: &mut App) {
    let e = app.elapsed();
    let focused = app.focus == Focus::Tickets;

    let title = match (app.current_map(), app.view) {
        (Some(m), ViewMode::Tree) => format!("{}  ·  tree", m.title),
        (Some(m), ViewMode::Flat) => format!("{}  ·  frontier", m.title),
        // Graph is drawn by `render_graph`; this arm only satisfies exhaustiveness.
        (Some(m), ViewMode::Graph) => m.title.clone(),
        (None, _) => "Tickets".to_string(),
    };
    let block = pane_block(&title, focused);

    // Empty states.
    if app.current_map().is_none() {
        f.render_widget(
            Paragraph::new("Select a map on the left.")
                .style(Style::default().fg(color(MUTED)))
                .block(block),
            area,
        );
        return;
    }
    if app.rows.is_empty() {
        f.render_widget(
            Paragraph::new(Text::from(vec![
                Line::from(Span::styled(
                    "This map has no tickets.",
                    Style::default().fg(color(FG)),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    "Press m or ↵ to read the map body.",
                    Style::default().fg(color(MUTED)),
                )),
            ]))
            .block(block),
            area,
        );
        return;
    }

    let selected = app.ticket_state.selected();
    let items: Vec<ListItem> = {
        let map = app.current_map().unwrap();
        app.rows
            .iter()
            .enumerate()
            .map(|(i, row)| ticket_item(map, row, Some(i) == selected, focused, e))
            .collect()
    };

    let list = List::new(items)
        .block(block)
        .highlight_style(selection_bg(focused, e));
    f.render_stateful_widget(list, area, &mut app.ticket_state);
}

fn ticket_item(
    map: &Map,
    row: &Row,
    selected: bool,
    focused: bool,
    e: f32,
) -> ListItem<'static> {
    let t = &map.tickets[row.ticket];
    let state = map.states[row.ticket];
    let bar = bar_span(selected, focused, e);
    let indent = "  ".repeat(row.depth);
    if row.backref {
        // A claimed ticket has no static glyph a reader ever sees — its identity is the
        // sparkle. So a backref sparkles too (seeded by ticket, so it pulses in sync with
        // the full row above), just dimmed to stay a calm pointer rather than showing the
        // bare ◐, which would otherwise surface only here.
        let glyph = if state == TicketState::Claimed {
            thinking_glyph(e, row.ticket).0
        } else {
            state.glyph().to_string()
        };
        return ListItem::new(Line::from(vec![
            bar,
            Span::raw(format!(" {indent}")),
            Span::styled(glyph, Style::default().fg(lerp_static(state, 0.35))),
            Span::styled(
                format!(" {} ↩", t.slug),
                Style::default().fg(color(FAINT)),
            ),
        ]));
    }

    // Claimed = being worked on: only the glyph animates, as a Claude-Code-style
    // "thinking" sparkle. The rest of the row stays calm and readable.
    let (glyph, glyph_col) = if state == TicketState::Claimed {
        thinking_glyph(e, row.ticket)
    } else {
        (state.glyph().to_string(), state_color(state))
    };

    let slug_col = if state == TicketState::Done { FAINT } else { FG };
    let mut spans = vec![
        bar,
        Span::raw(format!(" {indent}")),
        Span::styled(glyph, Style::default().fg(glyph_col)),
        Span::raw(" "),
        Span::styled(t.slug.clone(), Style::default().fg(color(slug_col))),
        Span::styled(format!("  {}", t.title), Style::default().fg(color(MUTED))),
    ];
    if let Some(note) = ticket_note(map, row.ticket, state) {
        spans.push(Span::styled(
            format!("  · {note}"),
            Style::default().fg(color(FAINT)),
        ));
    }
    ListItem::new(Line::from(spans))
}

fn ticket_note(map: &Map, ticket: usize, state: TicketState) -> Option<String> {
    match state {
        TicketState::Frontier => {
            let n = map.dependents(ticket);
            (n > 0).then(|| format!("unblocks {n}"))
        }
        TicketState::Claimed => {
            let a = &map.tickets[ticket].assignee;
            (!a.is_empty()).then(|| format!("@{a}"))
        }
        TicketState::Blocked => Some(format!("waits on {}", map.pending_blockers(ticket).len())),
        TicketState::Done => None,
    }
}

// ---------------------------------------------------------------------------
// Graph view
// ---------------------------------------------------------------------------

/// One character of the graph canvas. The grid is painted (edges, then the selected
/// node's edges on top, then the nodes) and finally sliced to the viewport.
#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    fg: Color,
    bg: Color,
    bold: bool,
}

/// A fixed-size character grid the graph is drawn onto before being sliced to the pane.
struct Canvas {
    cells: Vec<Cell>,
    w: usize,
    h: usize,
    def: Cell,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        let def = Cell { ch: ' ', fg: color(FAINT), bg: color(PANEL), bold: false };
        Canvas { cells: vec![def; w * h], w, h, def }
    }

    /// Overwrite a cell outright — used for nodes, which sit on top of the edges.
    fn set(&mut self, x: usize, y: usize, ch: char, fg: Color, bold: bool, bg: Color) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x] = Cell { ch, fg, bg, bold };
        }
    }

    /// Paint an edge cell. With `force` false it only fills blanks, so already-drawn
    /// corners and crossings survive; the bright pass forces its cells over the dim ones.
    fn plot(&mut self, x: u16, y: u16, ch: char, fg: Color, force: bool) {
        let (x, y) = (x as usize, y as usize);
        if x < self.w && y < self.h {
            let c = &mut self.cells[y * self.w + x];
            if force || c.ch == ' ' {
                c.ch = ch;
                c.fg = fg;
            }
        }
    }
}

fn render_graph(f: &mut Frame, area: Rect, app: &mut App) {
    let e = app.elapsed();
    let focused = app.focus == Focus::Tickets;
    let title = match app.current_map() {
        Some(m) => format!("{}  ·  graph", m.title),
        None => "Graph".to_string(),
    };
    let block = pane_block(&title, focused);

    if app.current_map().is_none() {
        f.render_widget(
            Paragraph::new("Select a map on the left.")
                .style(Style::default().fg(color(MUTED)))
                .block(block),
            area,
        );
        return;
    }
    let map = app.current_map().unwrap();
    if map.tickets.is_empty() {
        f.render_widget(
            Paragraph::new(Text::from(vec![
                Line::from(Span::styled(
                    "This map has no tickets.",
                    Style::default().fg(color(FG)),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    "Press m or ↵ to read the map body.",
                    Style::default().fg(color(MUTED)),
                )),
            ]))
            .block(block),
            area,
        );
        return;
    }

    let lay = crate::graph::layout(map);
    let mut canvas = Canvas::new(lay.width as usize, lay.height as usize);

    // Edges: every blocker → dependent, dim. Then redraw the selected node's own edges
    // bright and on top, so its blockers and dependents stand out.
    for ed in &lay.edges {
        draw_edge(&mut canvas, &lay.nodes[ed.from], &lay.nodes[ed.to], color(FAINT), false);
    }
    if let Some(s) = app.graph_sel {
        for ed in &lay.edges {
            if ed.from == s || ed.to == s {
                let c = lerp(ACCENT_DIM, ACCENT, 0.9);
                draw_edge(&mut canvas, &lay.nodes[ed.from], &lay.nodes[ed.to], c, true);
            }
        }
    }

    // Nodes, stamped on top of the edges.
    for nd in &lay.nodes {
        let t = nd.ticket;
        let state = map.states[t];
        let selected = app.graph_sel == Some(t);
        let (glyph, gcol) = if state == TicketState::Claimed {
            thinking_glyph(e, t)
        } else {
            (state.glyph().to_string(), state_color(state))
        };
        let slug_col = if selected {
            color(ACCENT_HI)
        } else if state == TicketState::Done {
            color(FAINT)
        } else {
            color(FG)
        };
        let nbg = if selected {
            lerp(BG, ACCENT_DIM, 0.4 + 0.4 * pulse(e, 1.6))
        } else {
            color(PANEL)
        };

        let y = nd.y as usize;
        let x0 = nd.x as usize;
        // Paint the node's background band first.
        for dx in 0..nd.w as usize {
            canvas.set(x0 + dx, y, ' ', slug_col, false, nbg);
        }
        // Column 0 is the selection bar; then glyph, a space, then the slug.
        let (bar_col, bar_ch) = if selected {
            (lerp(ACCENT, ACCENT_HI, pulse(e, 1.3)), '▌')
        } else {
            (nbg, ' ')
        };
        canvas.set(x0, y, bar_ch, bar_col, selected, nbg);
        if let Some(g) = glyph.chars().next() {
            canvas.set(x0 + 1, y, g, gcol, selected, nbg);
        }
        let slug = &map.tickets[t].slug;
        let start = x0 + 3;
        let avail = (x0 + nd.w as usize).saturating_sub(start);
        for (i, ch) in slug.chars().take(avail).enumerate() {
            canvas.set(start + i, y, ch, slug_col, selected, nbg);
        }
    }

    // Viewport: keep the selected node visible, then slice the grid to the inner area.
    let vw = area.width.saturating_sub(2) as usize;
    let vh = area.height.saturating_sub(2) as usize;
    let (mut sx, mut sy) = (app.graph_scroll.0 as usize, app.graph_scroll.1 as usize);
    if let Some(s) = app.graph_sel {
        let nd = lay.nodes[s];
        let (nx, ny, nw) = (nd.x as usize, nd.y as usize, nd.w as usize);
        if nx < sx {
            sx = nx;
        }
        if nx + nw > sx + vw {
            sx = (nx + nw).saturating_sub(vw);
        }
        if ny < sy {
            sy = ny;
        }
        if ny + 1 > sy + vh {
            sy = (ny + 1).saturating_sub(vh);
        }
    }
    sx = sx.min(canvas.w.saturating_sub(vw));
    sy = sy.min(canvas.h.saturating_sub(vh));
    app.graph_scroll = (sx as u16, sy as u16);

    // Center the canvas on any axis where it's smaller than the pane; on an axis where it
    // overflows the pad is zero and the scroll offset takes over.
    let pad_x = vw.saturating_sub(canvas.w) / 2;
    let pad_y = vh.saturating_sub(canvas.h) / 2;

    let lines = slice_grid(&canvas, sx, sy, vw, vh, pad_x, pad_y);
    f.render_widget(Paragraph::new(Text::from(lines)).block(block), area);
}

/// Draw a blocker → dependent edge, rising from the blocker (lower) to the dependent it
/// unblocks (higher): up out of `a`'s top, across a horizontal bus just beneath `b`, then
/// up into `b` with an arrow head. Ports sit under each node's state glyph.
fn draw_edge(canvas: &mut Canvas, a: &crate::graph::GNode, b: &crate::graph::GNode, fg: Color, force: bool) {
    let pbx = a.x + 1; // blocker port, under its glyph
    let pdx = b.x + 1; // dependent port
    let by = a.y; // blocker label row (lower on screen = larger y)
    let dy = b.y; // dependent label row (higher = smaller y)

    // Straight shot when the two ports share a column: no bus needed.
    if pbx == pdx {
        for y in (dy + 2)..by {
            canvas.plot(pbx, y, '│', fg, force);
        }
        canvas.plot(pdx, dy + 1, '▲', fg, true);
        return;
    }

    let bus = dy + 2; // horizontal bus two rows below the dependent
    // Blocker-side riser: from just below the bus corner down to just above the blocker.
    for y in (bus + 1)..by {
        canvas.plot(pbx, y, '│', fg, force);
    }
    for x in pbx.min(pdx)..=pbx.max(pdx) {
        canvas.plot(x, bus, '─', fg, force);
    }
    // Corners and arrow always land, even over a co-routed edge's marks.
    let (blocker_corner, dep_corner) = if pdx > pbx { ('╭', '╯') } else { ('╮', '╰') };
    canvas.plot(pbx, bus, blocker_corner, fg, true);
    canvas.plot(pdx, bus, dep_corner, fg, true);
    canvas.plot(pdx, dy + 1, '▲', fg, true);
}

/// Slice the canvas to the viewport and coalesce runs of same-styled cells into spans.
/// `pad_x`/`pad_y` inset the content to center it when the canvas is smaller than the pane.
fn slice_grid(
    canvas: &Canvas,
    sx: usize,
    sy: usize,
    vw: usize,
    vh: usize,
    pad_x: usize,
    pad_y: usize,
) -> Vec<Line<'static>> {
    let style_of = |fg: Color, bg: Color, bold: bool| {
        let mut s = Style::default().fg(fg).bg(bg);
        if bold {
            s = s.add_modifier(Modifier::BOLD);
        }
        s
    };
    let mut lines = Vec::with_capacity(vh);
    for row in 0..vh {
        // `row - pad_y` maps a viewport row to a canvas row; rows inside the top pad have
        // no canvas cell and fall through to the default (blank) cell.
        let gy = (row + sy).wrapping_sub(pad_y);
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut buf = String::new();
        let mut cur: Option<(Color, Color, bool)> = None;
        for col in 0..vw {
            let gx = (col + sx).wrapping_sub(pad_x);
            let cell = if col + sx >= pad_x && row + sy >= pad_y && gx < canvas.w && gy < canvas.h {
                canvas.cells[gy * canvas.w + gx]
            } else {
                canvas.def
            };
            let key = (cell.fg, cell.bg, cell.bold);
            if cur != Some(key) {
                if let Some((fg, bg, bold)) = cur {
                    spans.push(Span::styled(std::mem::take(&mut buf), style_of(fg, bg, bold)));
                }
                cur = Some(key);
            }
            buf.push(cell.ch);
        }
        if let Some((fg, bg, bold)) = cur {
            spans.push(Span::styled(buf, style_of(fg, bg, bold)));
        }
        lines.push(Line::from(spans));
    }
    lines
}

// ---------------------------------------------------------------------------
// Detail overlay
// ---------------------------------------------------------------------------

fn render_overlay(f: &mut Frame, area: Rect, app: &App) {
    let rect = centered(area, 82, 84);
    f.render_widget(Clear, rect);

    let (title, lines, scroll) = match &app.overlay {
        Overlay::Ticket { ticket, scroll } => {
            let map = app.current_map().unwrap();
            let (title, lines) = ticket_lines(map, *ticket);
            (title, lines, *scroll)
        }
        Overlay::Map { scroll } => {
            let map = app.current_map().unwrap();
            let (title, lines) = map_lines(map);
            (title, lines, *scroll)
        }
        Overlay::None => return,
    };

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color(ACCENT)))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(color(ACCENT_HI))
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(Span::styled(
            " ↑↓ scroll · Esc close ",
            Style::default().fg(color(MUTED)),
        )))
        .style(Style::default().bg(color(BG)));

    let para = Paragraph::new(Text::from(lines))
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    f.render_widget(para, rect);
}

fn ticket_lines(map: &Map, ticket: usize) -> (String, Vec<Line<'static>>) {
    let t = &map.tickets[ticket];
    let state = map.states[ticket];
    let scol = lerp_static(state, 0.7);
    let mut lines: Vec<Line<'static>> = Vec::new();

    lines.push(Line::from(Span::styled(
        t.title.clone(),
        Style::default()
            .fg(color(ACCENT_HI))
            .add_modifier(Modifier::BOLD),
    )));

    let status_word = if t.status.is_empty() {
        state.label().to_string()
    } else {
        t.status.clone()
    };
    let mut meta = vec![
        Span::styled(format!("{} ", state.glyph()), Style::default().fg(scol)),
        Span::styled(status_word, Style::default().fg(scol)),
    ];
    if !t.ttype.as_str().is_empty() {
        meta.push(sep());
        meta.push(Span::styled(
            t.ttype.as_str().to_string(),
            Style::default().fg(color(MUTED)),
        ));
    }
    if !t.assignee.is_empty() {
        meta.push(sep());
        meta.push(Span::styled(
            format!("@{}", t.assignee),
            Style::default().fg(lerp(CLAIMED_DIM, CLAIMED_HI, 0.7)),
        ));
    }
    meta.push(sep());
    meta.push(Span::styled(t.slug.clone(), Style::default().fg(color(FAINT))));
    lines.push(Line::from(meta));

    if !t.blocked_by.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("blocked-by: {}", t.blocked_by.join(", ")),
            Style::default().fg(color(MUTED)),
        )));
        let pending = map.pending_blockers(ticket);
        if !pending.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("waiting on: {}", pending.join(", ")),
                Style::default().fg(lerp(BLOCKED_DIM, BLOCKED_HI, 0.9)),
            )));
        }
    }
    let dep = map.dependents(ticket);
    if dep > 0 {
        lines.push(Line::from(Span::styled(
            format!("closing this unblocks {dep} ticket(s)"),
            Style::default().fg(lerp(FRONTIER_DIM, FRONTIER_HI, 0.7)),
        )));
    }

    lines.push(divider());
    lines.extend(body_lines(&t.body));
    (t.title.clone(), lines)
}

fn map_lines(map: &Map) -> (String, Vec<Line<'static>>) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let c = map.counts();
    lines.push(Line::from(Span::styled(
        map.title.clone(),
        Style::default()
            .fg(color(ACCENT_HI))
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(vec![
        Span::styled(
            format!("● {} takeable", c.frontier),
            Style::default().fg(lerp(FRONTIER_DIM, FRONTIER_HI, 0.6)),
        ),
        sep(),
        Span::styled(
            format!("◐ {} claimed", c.claimed),
            Style::default().fg(lerp(CLAIMED_DIM, CLAIMED_HI, 0.6)),
        ),
        sep(),
        Span::styled(
            format!("○ {} blocked", c.blocked),
            Style::default().fg(lerp(BLOCKED_DIM, BLOCKED_HI, 0.7)),
        ),
        sep(),
        Span::styled(
            format!("✓ {} closed", c.done),
            Style::default().fg(lerp(DONE_DIM, DONE_HI, 0.6)),
        ),
    ]));
    lines.push(divider());
    lines.extend(body_lines(&map.body));
    (map.title.clone(), lines)
}

/// Light markdown styling for a body: headings, code fences, bullets, table rows.
fn body_lines(text: &str) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let mut in_code = false;
    for raw in text.lines() {
        let line = raw.to_string();
        let trimmed = raw.trim_start();

        if trimmed.starts_with("```") {
            in_code = !in_code;
            out.push(Line::from(Span::styled(
                line,
                Style::default().fg(color(FAINT)),
            )));
            continue;
        }
        if in_code {
            out.push(Line::from(Span::styled(
                line,
                Style::default().fg(color(ACCENT)),
            )));
            continue;
        }

        let style = if trimmed.starts_with("### ") {
            Style::default()
                .fg(color(ACCENT))
                .add_modifier(Modifier::BOLD)
        } else if trimmed.starts_with("## ") {
            Style::default()
                .fg(color(ACCENT_HI))
                .add_modifier(Modifier::BOLD)
        } else if trimmed.starts_with("# ") {
            Style::default()
                .fg(color(ACCENT_HI))
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else if trimmed.starts_with('|') {
            Style::default().fg(color(MUTED))
        } else if trimmed.starts_with('>') {
            Style::default()
                .fg(color(MUTED))
                .add_modifier(Modifier::ITALIC)
        } else {
            Style::default().fg(color(FG))
        };
        out.push(Line::from(Span::styled(line, style)));
    }
    out
}

// ---------------------------------------------------------------------------
// Shared bits
// ---------------------------------------------------------------------------

/// A pane frame with a rounded border. Static — the focused pane just gets a brighter,
/// solid accent edge.
fn pane_block(title: &str, focused: bool) -> Block<'static> {
    let border = if focused { color(ACCENT) } else { color(FAINT) };
    let title_style = if focused {
        Style::default()
            .fg(color(ACCENT_HI))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color(MUTED))
    };
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .title(Span::styled(format!(" {title} "), title_style))
        .style(Style::default().bg(color(PANEL)))
}

/// The animated left edge of a selected row: a bright bar when its pane is focused,
/// a dim one otherwise, a single space when the row isn't selected.
fn bar_span(selected: bool, focused: bool, e: f32) -> Span<'static> {
    if !selected {
        return Span::raw(" ");
    }
    let c = if focused {
        lerp(ACCENT, ACCENT_HI, pulse(e, 1.3))
    } else {
        color(MUTED)
    };
    Span::styled("▌", Style::default().fg(c))
}

/// Background for the highlighted list row — a teal that breathes when focused.
fn selection_bg(focused: bool, e: f32) -> Style {
    let bg = if focused {
        lerp(BG, ACCENT_DIM, 0.55 + 0.4 * pulse(e, 1.6))
    } else {
        color((0x20, 0x27, 0x33))
    };
    Style::default().bg(bg).add_modifier(Modifier::BOLD)
}

/// Static glyph color for a ticket state. (Claimed glyphs animate separately, via
/// `thinking_glyph`.)
fn state_color(state: TicketState) -> ratatui::style::Color {
    match state {
        TicketState::Frontier => lerp(FRONTIER_DIM, FRONTIER_HI, 0.7),
        TicketState::Claimed => lerp(CLAIMED_DIM, CLAIMED_HI, 0.7),
        TicketState::Blocked => lerp(BLOCKED_DIM, BLOCKED_HI, 0.5),
        TicketState::Done => lerp(DONE_DIM, DONE_HI, 0.5),
    }
}

/// A static blend for a state's color pair — used where nothing should move.
fn lerp_static(state: TicketState, t: f32) -> ratatui::style::Color {
    match state {
        TicketState::Frontier => lerp(FRONTIER_DIM, FRONTIER_HI, t),
        TicketState::Claimed => lerp(CLAIMED_DIM, CLAIMED_HI, t),
        TicketState::Blocked => lerp(BLOCKED_DIM, BLOCKED_HI, t),
        TicketState::Done => lerp(DONE_DIM, DONE_HI, t),
    }
}

fn sep() -> Span<'static> {
    Span::styled("  ·  ", Style::default().fg(color(FAINT)))
}

fn divider() -> Line<'static> {
    Line::from(Span::styled(
        "─".repeat(48),
        Style::default().fg(color(FAINT)),
    ))
}

/// The six frames Claude Code cycles for its "thinking" indicator: an interpunct that
/// grows into a heavy teardrop asterisk, echoing Anthropic's sparkle mark.
const THINKING_FRAMES: [&str; 6] = ["·", "✢", "✳", "✶", "✻", "✽"];

/// Claude-Code-style "thinking" sparkle for a claimed (in-progress) ticket's glyph: steps
/// through `THINKING_FRAMES` and pulses amber, brighter as the sparkle grows. `seed`
/// offsets the phase so multiple claimed rows don't pulse in lockstep.
fn thinking_glyph(e: f32, seed: usize) -> (String, ratatui::style::Color) {
    let fps = 4.5; // gentle: ~220ms per frame, full sparkle cycle ~1.3s
    let frame = ((e * fps) as usize).wrapping_add(seed * 2) % THINKING_FRAMES.len();
    let grow = frame as f32 / (THINKING_FRAMES.len() - 1) as f32;
    let col = lerp(CLAIMED_DIM, CLAIMED_HI, 0.3 + 0.7 * grow);
    (THINKING_FRAMES[frame].to_string(), col)
}

/// Each character of `text` colored by a wave that drifts sideways over time.
fn shimmer(text: &str, e: f32) -> Vec<Span<'static>> {
    text.chars()
        .enumerate()
        .map(|(i, ch)| {
            let c = lerp(ACCENT_DIM, ACCENT_HI, wave(e * 1.1, 1.6, i));
            Span::styled(
                ch.to_string(),
                Style::default().fg(c).add_modifier(Modifier::BOLD),
            )
        })
        .collect()
}

fn short_path(app: &App) -> String {
    let p = app.root.display().to_string();
    if let Some(home) = std::env::var_os("HOME") {
        let home = home.to_string_lossy().to_string();
        if let Some(rest) = p.strip_prefix(&home) {
            return format!("~{rest}");
        }
    }
    p
}

fn centered(area: Rect, pw: u16, ph: u16) -> Rect {
    let w = ((area.width as u32 * pw as u32) / 100) as u16;
    let h = ((area.height as u32 * ph as u32) / 100) as u16;
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}
