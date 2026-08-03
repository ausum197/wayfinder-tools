//! Application state and input handling. Holds the loaded maps, what's selected and
//! focused, the animation clock, and the reload bookkeeping.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;

use crate::model::{self, Map, Row};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Maps,
    Tickets,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    Tree,
    Flat,
    /// The blocking DAG laid out left-to-right in columns by blocking depth.
    Graph,
}

/// A modal layer drawn on top of the panes. When present it captures all input.
pub enum Overlay {
    None,
    /// A ticket's full body (`## Question` / `## Resolution`), by ticket index.
    Ticket { ticket: usize, scroll: u16 },
    /// The current map's body (Destination, Notes, Decisions so far, …).
    Map { scroll: u16 },
}

pub struct App {
    pub root: PathBuf,
    pub maps: Vec<Map>,
    pub rows: Vec<Row>,

    pub focus: Focus,
    pub view: ViewMode,
    pub overlay: Overlay,
    /// Whether the Maps pane (map selector) is visible.
    pub show_maps: bool,

    pub map_state: ListState,
    pub ticket_state: ListState,
    /// Selected ticket in the graph view (index into the current map's tickets). The
    /// graph doesn't use `rows`, so it carries its own cursor.
    pub graph_sel: Option<usize>,
    /// Top-left scroll offset of the graph canvas, kept in sync with `graph_sel`.
    pub graph_scroll: (u16, u16),

    pub start: Instant,
    pub last_reload: Option<Instant>,
    /// When a filesystem event has been seen but not yet applied — debounces mid-write reads.
    pub pending_reload: Option<Instant>,

    pub should_quit: bool,
}

impl App {
    pub fn new(root: PathBuf, maps: Vec<Map>) -> Self {
        let mut map_state = ListState::default();
        if !maps.is_empty() {
            map_state.select(Some(0));
        }
        let mut app = App {
            root,
            maps,
            rows: Vec::new(),
            focus: Focus::Tickets,
            view: ViewMode::Tree,
            overlay: Overlay::None,
            show_maps: true,
            map_state,
            ticket_state: ListState::default(),
            graph_sel: None,
            graph_scroll: (0, 0),
            start: Instant::now(),
            last_reload: None,
            pending_reload: None,
            should_quit: false,
        };
        app.rebuild_rows();
        app
    }

    pub fn elapsed(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    pub fn map_index(&self) -> Option<usize> {
        self.map_state.selected().filter(|&i| i < self.maps.len())
    }

    pub fn current_map(&self) -> Option<&Map> {
        self.map_index().map(|i| &self.maps[i])
    }

    /// Ticket index of the currently highlighted ticket: the graph cursor in graph view,
    /// else the selected tree/flat row.
    pub fn current_ticket(&self) -> Option<usize> {
        if self.view == ViewMode::Graph {
            return self.graph_sel;
        }
        let row = self.ticket_state.selected()?;
        self.rows.get(row).map(|r| r.ticket)
    }

    /// Recompute the visible ticket rows for the selected map and view, keeping the
    /// selection in bounds.
    pub fn rebuild_rows(&mut self) {
        self.rows = match (self.current_map(), self.view) {
            (Some(m), ViewMode::Tree) => model::tree_rows(m),
            (Some(m), ViewMode::Flat) => model::flat_rows(m),
            // The graph view carries its own cursor and doesn't use `rows`.
            (Some(_), ViewMode::Graph) | (None, _) => Vec::new(),
        };
        if self.rows.is_empty() {
            self.ticket_state.select(None);
        } else {
            let sel = self
                .ticket_state
                .selected()
                .unwrap_or(0)
                .min(self.rows.len() - 1);
            self.ticket_state.select(Some(sel));
        }

        // Keep the graph cursor in range for the current map.
        self.graph_sel = match self.current_map() {
            Some(m) if !m.tickets.is_empty() => {
                Some(self.graph_sel.unwrap_or(0).min(m.tickets.len() - 1))
            }
            _ => None,
        };
    }

    // -- Reloading ---------------------------------------------------------

    /// A filesystem event arrived; schedule a reload shortly after so we don't read a
    /// half-written file.
    pub fn mark_dirty(&mut self) {
        self.pending_reload = Some(Instant::now() + Duration::from_millis(120));
    }

    /// Apply a scheduled reload if its debounce window has passed.
    pub fn maybe_reload(&mut self) {
        if let Some(at) = self.pending_reload {
            if Instant::now() >= at {
                self.pending_reload = None;
                self.reload();
            }
        }
    }

    /// Re-read every map from disk, preserving the map/ticket selection by slug so the
    /// cursor doesn't jump when a file changes.
    pub fn reload(&mut self) {
        let prev_map_slug = self.current_map().map(|m| m.slug.clone());
        let prev_ticket_slug = self
            .current_ticket()
            .and_then(|i| self.current_map().map(|m| m.tickets[i].slug.clone()));
        let prev_overlay_ticket_slug = match &self.overlay {
            Overlay::Ticket { ticket, .. } => self
                .current_map()
                .and_then(|m| m.tickets.get(*ticket))
                .map(|t| t.slug.clone()),
            _ => None,
        };

        let maps = match model::load_root(&self.root) {
            Ok(m) => m,
            Err(_) => return, // transient error mid-write; keep the last good state
        };
        self.maps = maps;

        // Restore map selection.
        let map_idx = prev_map_slug
            .and_then(|slug| self.maps.iter().position(|m| m.slug == slug))
            .or(if self.maps.is_empty() { None } else { Some(0) });
        self.map_state.select(map_idx);

        self.rebuild_rows();

        // Restore ticket selection within the (possibly changed) rows, and point the graph
        // cursor at the same ticket.
        if let (Some(slug), Some(m)) = (prev_ticket_slug, self.current_map()) {
            if let Some(tidx) = m.tickets.iter().position(|t| t.slug == slug) {
                self.graph_sel = Some(tidx);
                if let Some(rowi) = self.rows.iter().position(|r| r.ticket == tidx) {
                    self.ticket_state.select(Some(rowi));
                }
            }
        }

        // Keep an open ticket overlay pointed at the same ticket if it still exists.
        if let (Overlay::Ticket { ticket, scroll }, Some(slug), Some(m)) =
            (&self.overlay, prev_overlay_ticket_slug, self.current_map())
        {
            let scroll = *scroll;
            let _ = ticket;
            match m.tickets.iter().position(|t| t.slug == slug) {
                Some(tidx) => self.overlay = Overlay::Ticket { ticket: tidx, scroll },
                None => self.overlay = Overlay::None,
            }
        }

        self.last_reload = Some(Instant::now());
    }

    // -- Input -------------------------------------------------------------

    pub fn on_key(&mut self, key: KeyEvent) {
        // Ctrl-C always quits.
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c'))
        {
            self.should_quit = true;
            return;
        }

        if !matches!(self.overlay, Overlay::None) {
            self.on_key_overlay(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Tab | KeyCode::BackTab => self.toggle_focus(),
            KeyCode::Left | KeyCode::Char('h') if self.in_graph_nav() => self.graph_move(-1, 0),
            KeyCode::Right | KeyCode::Char('l') if self.in_graph_nav() => self.graph_move(1, 0),
            KeyCode::Left | KeyCode::Char('h') if self.show_maps => self.focus = Focus::Maps,
            KeyCode::Right | KeyCode::Char('l') => self.focus = Focus::Tickets,
            KeyCode::Down | KeyCode::Char('j') if self.in_graph_nav() => self.graph_move(0, 1),
            KeyCode::Up | KeyCode::Char('k') if self.in_graph_nav() => self.graph_move(0, -1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Char('g') => self.jump(true),
            KeyCode::Char('G') => self.jump(false),
            KeyCode::Char('t') => self.toggle_maps(),
            KeyCode::Char('v') => self.toggle_view(),
            KeyCode::Char('r') => self.reload(),
            KeyCode::Char('m') => self.open_map_detail(),
            KeyCode::Enter => self.activate(),
            _ => {}
        }
    }

    fn on_key_overlay(&mut self, key: KeyEvent) {
        let content_len = self.overlay_content_len();
        let scroll = match &mut self.overlay {
            Overlay::Ticket { scroll, .. } | Overlay::Map { scroll } => scroll,
            Overlay::None => return,
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => self.overlay = Overlay::None,
            KeyCode::Down | KeyCode::Char('j') => {
                *scroll = scroll.saturating_add(1).min(content_len);
            }
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                *scroll = scroll.saturating_add(10).min(content_len);
            }
            KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
            KeyCode::Char('g') => *scroll = 0,
            KeyCode::Char('G') => *scroll = content_len,
            _ => {}
        }
    }

    fn toggle_focus(&mut self) {
        if !self.show_maps {
            self.focus = Focus::Tickets;
            return;
        }
        self.focus = match self.focus {
            Focus::Maps => Focus::Tickets,
            Focus::Tickets => Focus::Maps,
        };
    }

    /// Show/hide the map selector pane. Hiding forces focus to the tickets pane.
    fn toggle_maps(&mut self) {
        self.show_maps = !self.show_maps;
        if !self.show_maps {
            self.focus = Focus::Tickets;
        }
    }

    fn toggle_view(&mut self) {
        self.view = match self.view {
            ViewMode::Tree => ViewMode::Flat,
            ViewMode::Flat => ViewMode::Graph,
            ViewMode::Graph => ViewMode::Tree,
        };
        self.rebuild_rows();
    }

    /// True when the graph is showing and its pane holds focus, so arrow/hjkl keys should
    /// move the graph cursor rather than a list selection.
    fn in_graph_nav(&self) -> bool {
        self.view == ViewMode::Graph
            && self.focus == Focus::Tickets
            && self.current_map().is_some()
    }

    /// Move the graph cursor one node. `dy` steps between bands (a deeper/shallower blocking
    /// level); `dx` steps to the nearest sibling within the same band. Since band 0 is at
    /// the bottom, pressing down (`dy > 0`) moves to a shallower band.
    fn graph_move(&mut self, dx: i32, dy: i32) {
        let Some(map) = self.current_map() else { return };
        let lay = crate::graph::layout(map);
        if lay.nodes.is_empty() {
            return;
        }
        let cur = self.graph_sel.unwrap_or(0).min(lay.nodes.len() - 1);
        let node = lay.nodes[cur];

        let dist = |a: u16, b: u16| (a as i32 - b as i32).abs();
        let target = if dy != 0 {
            // Down on screen = a shallower band (lower depth).
            let want = node.band as i32 - dy;
            lay.nodes
                .iter()
                .filter(|n| n.band as i32 == want)
                .min_by_key(|n| dist(n.x, node.x))
        } else {
            lay.nodes
                .iter()
                .filter(|n| {
                    n.band == node.band
                        && if dx > 0 { n.x > node.x } else { n.x < node.x }
                })
                .min_by_key(|n| dist(n.x, node.x))
        };
        if let Some(n) = target {
            self.graph_sel = Some(n.ticket);
        }
    }

    fn move_sel(&mut self, delta: i32) {
        match self.focus {
            Focus::Maps => {
                let n = self.maps.len();
                if n == 0 {
                    return;
                }
                let cur = self.map_state.selected().unwrap_or(0) as i32;
                let next = (cur + delta).clamp(0, n as i32 - 1) as usize;
                if Some(next) != self.map_state.selected() {
                    self.map_state.select(Some(next));
                    self.ticket_state.select(Some(0));
                    self.graph_sel = Some(0);
                    self.rebuild_rows();
                }
            }
            Focus::Tickets => {
                let n = self.rows.len();
                if n == 0 {
                    return;
                }
                let cur = self.ticket_state.selected().unwrap_or(0) as i32;
                let next = (cur + delta).clamp(0, n as i32 - 1) as usize;
                self.ticket_state.select(Some(next));
            }
        }
    }

    fn jump(&mut self, top: bool) {
        match self.focus {
            Focus::Maps => {
                let n = self.maps.len();
                if n == 0 {
                    return;
                }
                let idx = if top { 0 } else { n - 1 };
                self.map_state.select(Some(idx));
                self.ticket_state.select(Some(0));
                self.graph_sel = Some(0);
                self.rebuild_rows();
            }
            Focus::Tickets => {
                let n = self.rows.len();
                if n == 0 {
                    return;
                }
                self.ticket_state.select(Some(if top { 0 } else { n - 1 }));
            }
        }
    }

    fn activate(&mut self) {
        match self.focus {
            Focus::Maps => self.open_map_detail(),
            Focus::Tickets => {
                if let Some(ticket) = self.current_ticket() {
                    self.overlay = Overlay::Ticket { ticket, scroll: 0 };
                }
            }
        }
    }

    fn open_map_detail(&mut self) {
        if self.current_map().is_some() {
            self.overlay = Overlay::Map { scroll: 0 };
        }
    }

    /// Number of lines in the active overlay's body, for scroll clamping.
    fn overlay_content_len(&self) -> u16 {
        let len = match &self.overlay {
            Overlay::Ticket { ticket, .. } => self
                .current_map()
                .and_then(|m| m.tickets.get(*ticket))
                .map(|t| t.body.lines().count())
                .unwrap_or(0),
            Overlay::Map { .. } => self.current_map().map(|m| m.body.lines().count()).unwrap_or(0),
            Overlay::None => 0,
        };
        len.min(u16::MAX as usize) as u16
    }
}
