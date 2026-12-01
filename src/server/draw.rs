//! Composing the screen: panes, frames, status bar and popups.

use std::sync::Arc;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, CursorShape as AnsiCursor, NamedColor};

use super::{Mode, Server, pane::Pane};
use crate::keys::Action;
use crate::layout::PaneId;
use crate::layout::draw_separators;
use crate::render::{Color, Cursor, CursorShape, Frame, Rect, Style, attr, str_width, truncate};

fn map_color(c: AnsiColor) -> (Color, bool) {
    match c {
        AnsiColor::Spec(rgb) => (Color::Rgb(rgb.r, rgb.g, rgb.b), false),
        AnsiColor::Indexed(i) => (Color::Idx(i), false),
        AnsiColor::Named(n) => {
            let v = n as usize;
            if v < 16 {
                return (Color::Idx(v as u8), false);
            }
            use NamedColor::*;
            let dim = match n {
                DimBlack => 0,
                DimRed => 1,
                DimGreen => 2,
                DimYellow => 3,
                DimBlue => 4,
                DimMagenta => 5,
                DimCyan => 6,
                DimWhite => 7,
                DimForeground => return (Color::Default, true),
                _ => return (Color::Default, false),
            };
            (Color::Idx(dim), true)
        }
    }
}

/// `hit`: a search match to paint in its own colors.
fn draw_pane(
    f: &mut Frame,
    p: &Pane,
    area: Rect,
    show_cursor: bool,
    hit: Option<(alacritty_terminal::index::Point, alacritty_terminal::index::Point, Style)>,
) -> Option<Cursor> {
    let content = p.term.renderable_content();
    let off = content.display_offset as i32;
    let sel = content.selection;
    for ind in content.display_iter {
        let pt = ind.point;
        let vy = pt.line.0 + off;
        if vy < 0 || vy as u16 >= area.h {
            continue;
        }
        let vx = pt.column.0 as u16;
        if vx >= area.w {
            continue;
        }
        let cell = ind.cell;
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let (fg, dim_fg) = map_color(cell.fg);
        let (bg, _) = map_color(cell.bg);
        let fl = cell.flags;
        let mut attrs = 0;
        if fl.contains(Flags::BOLD) {
            attrs |= attr::BOLD;
        }
        if fl.contains(Flags::DIM) || dim_fg {
            attrs |= attr::DIM;
        }
        if fl.contains(Flags::ITALIC) {
            attrs |= attr::ITALIC;
        }
        if fl.intersects(Flags::ALL_UNDERLINES) {
            attrs |= attr::UNDERLINE;
        }
        if fl.contains(Flags::INVERSE) {
            attrs |= attr::REVERSE;
        }
        if fl.contains(Flags::HIDDEN) {
            attrs |= attr::HIDDEN;
        }
        if fl.contains(Flags::STRIKEOUT) {
            attrs |= attr::STRIKE;
        }
        if sel.as_ref().is_some_and(|s| s.contains(pt)) {
            attrs ^= attr::REVERSE;
        }
        let mut ch = cell.c;
        if ch.is_control() || fl.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            ch = ' ';
        }
        // A wide char in the last column would spill over the border.
        if crate::render::char_width(ch) == 2 && vx + 1 >= area.w {
            ch = ' ';
        }
        let extra = cell.zerowidth().map(|z| Arc::<str>::from(z.iter().collect::<String>()));
        let mut style = Style { fg, bg, attrs };
        if let Some((a, b, hs)) = hit
            && pt >= a
            && pt <= b
        {
            style = Style { attrs: attrs & !attr::REVERSE | attr::BOLD, ..hs };
        }
        if f.put_cell(area.x + vx, area.y + vy as u16, ch, extra, style) == 0 {
            f.put(area.x + vx, area.y + vy as u16, ' ', style);
        }
    }

    if !show_cursor {
        return None;
    }
    let c = content.cursor;
    let shape = match c.shape {
        AnsiCursor::Hidden => return None,
        AnsiCursor::Underline => CursorShape::Underline,
        AnsiCursor::Beam => CursorShape::Bar,
        _ => CursorShape::Block,
    };
    let vy = c.point.line.0 + off;
    let vx = c.point.column.0 as u16;
    if vy < 0 || vy as u16 >= area.h || vx >= area.w {
        return None;
    }
    Some(Cursor { x: area.x + vx, y: area.y + vy as u16, shape })
}

#[derive(Clone)]
struct Span {
    text: String,
    style: Style,
    tab: Option<usize>,
}

fn span(text: impl Into<String>, style: Style) -> Span {
    Span { text: text.into(), style, tab: None }
}

fn iconic(icon: &str, text: &str) -> String {
    if icon.is_empty() { text.to_string() } else { format!("{icon} {text}") }
}

impl Server {
    fn pill(&self, text: &str, fg: Color, bg: Color) -> Vec<Span> {
        vec![span(format!(" {text} "), Style::new(fg, bg).bold())]
    }

    /// The "badges" status style: every item in its own capsule.
    fn badges(&self) -> bool {
        self.cfg.status_bar.style == "badges"
    }

    /// Position-based color along the theme's rainbow, so neighbouring
    /// frames flow into each other.
    fn gradient(&self, x: u16, y: u16) -> Color {
        let stops: Vec<(u8, u8, u8)> = self
            .res
            .theme
            .rainbow
            .iter()
            .filter_map(|c| match c {
                Color::Rgb(r, g, b) => Some((*r, *g, *b)),
                _ => None,
            })
            .collect();
        if stops.len() < 2 {
            return self.res.theme.border_active;
        }
        let span = (self.cols as f32 + 2.0 * self.rows as f32).max(1.0);
        let t = ((x as f32 + 2.0 * y as f32) / span).clamp(0.0, 1.0) * (stops.len() - 1) as f32;
        let i = (t.floor() as usize).min(stops.len() - 2);
        let k = t - i as f32;
        let (a, b) = (stops[i], stops[i + 1]);
        let mix = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * k).round() as u8;
        Color::Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
    }

    /// A color pulled towards the theme background (for inactive frames).
    fn dimmed(&self, c: Color) -> Color {
        match (c, self.res.theme.bg) {
            (Color::Rgb(r, g, b), Color::Rgb(br, bg, bb)) => {
                let m = |p: u8, q: u8| ((p as u16 * 45 + q as u16 * 55) / 100) as u8;
                Color::Rgb(m(r, br), m(g, bg), m(b, bb))
            }
            _ => c,
        }
    }

    /// Recolor border cells with the gradient (colorful themes).
    fn paint_cells(&self, f: &mut Frame, cells: &[(u16, u16)], bright: bool) {
        for &(x, y) in cells {
            let c = self.gradient(x, y);
            let c = if bright { c } else { self.dimmed(c) };
            if let Some(cell) = f.get_mut(x, y) {
                cell.style.fg = c;
            }
        }
    }

    /// The theme's n-th rainbow color.
    pub(super) fn rainbow(&self, n: usize) -> Color {
        let r = &self.res.theme.rainbow;
        if r.is_empty() { self.res.theme.accent } else { r[n % r.len()] }
    }

    /// A deluxe status segment: a colored capsule (rounded with a Nerd Font).
    fn segment(&self, text: &str, fg: Color, bg: Color) -> Vec<Span> {
        let body = Style::new(fg, bg).bold();
        if self.cfg.ui.icons == "nerd" {
            let cap = Style::new(bg, self.res.theme.status_bg);
            vec![span("\u{e0b6}", cap), span(text, body), span("\u{e0b4}", cap)]
        } else {
            vec![span(format!(" {text} "), body)]
        }
    }

    pub fn compose(&mut self) -> Frame {
        self.popup_hits.borrow_mut().clear();
        let mut f = Frame::new(self.cols, self.rows);
        let th = self.res.theme.clone();
        let area = self.main_area();
        let tab = self.tab();
        let rects = self.visible_rects(tab);
        let framed = self.framed(tab);
        let active = tab.active;
        let popup_open = matches!(
            self.mode,
            Mode::Prompt(_)
                | Mode::Confirm(_)
                | Mode::Picker(_)
                | Mode::Help { .. }
                | Mode::PickTab { .. }
                | Mode::PickPane { .. }
        );

        let mut cursor = None;
        for (id, r) in &rects {
            let Some(p) = self.panes.get(id) else { continue };
            let inner = if framed { r.inner(1) } else { *r };
            let hit = self
                .search_hit
                .filter(|(pid, ..)| pid == id)
                .map(|(_, a, b)| (a, b, Style::new(self.res.theme.selected_fg, self.res.theme.accent3)));
            let c = draw_pane(&mut f, p, inner, *id == active && !popup_open, hit);
            if *id == active {
                cursor = c;
            } else if self.cfg.ui.dim_inactive && rects.len() > 1 {
                f.fade(inner, self.fade_target(), 0.45);
            }
        }

        // Borders.
        let b = self.res.border;
        let active_style = Style::fg(th.border_active);
        let inactive_style = Style::fg(th.border_inactive);
        let resizing = matches!(self.mode, Mode::Resize);
        if framed {
            for (n, (id, r)) in rects.iter().enumerate() {
                let is_active = *id == active;
                let picked = matches!(self.mode, Mode::PickPane { sel } if sel == *id);
                let st = if picked {
                    Style::fg(th.accent3).bold()
                } else if is_active {
                    active_style
                } else {
                    inactive_style
                };
                f.draw_box(*r, &b, st);
                if th.colorful && !picked {
                    let mut cells = Vec::new();
                    for x in r.x..r.right() {
                        cells.push((x, r.y));
                        cells.push((x, r.bottom().saturating_sub(1)));
                    }
                    for y in r.y + 1..r.bottom().saturating_sub(1) {
                        cells.push((r.x, y));
                        cells.push((r.right().saturating_sub(1), y));
                    }
                    self.paint_cells(&mut f, &cells, is_active);
                }
                if let Some(p) = self.panes.get(id) {
                    let icon = self.pane_icon(n);
                    let label = if resizing && is_active {
                        " ←↓↑→ resize ".to_string()
                    } else if p.title.is_empty() {
                        format!(" {icon} ")
                    } else {
                        format!(" {icon} {} ", truncate(&p.title, r.w.saturating_sub(10)))
                    };
                    let ts = if is_active {
                        let bg = if th.colorful { self.gradient(r.x + 2, r.y) } else { th.border_active };
                        Style::new(th.tab_active_fg, bg).bold()
                    } else if th.colorful {
                        Style::fg(self.rainbow(n))
                    } else {
                        Style::fg(th.muted)
                    };
                    f.text(r.x + 2, r.y, &label, ts, r.right().saturating_sub(2));
                    self.scrollbar(&mut f, p, *r, true, is_active);
                }
            }
        } else {
            if rects.len() > 1 {
                let act = rects.iter().find(|(id, _)| *id == active).map(|(_, r)| *r);
                draw_separators(&mut f, area, &rects, act, &b, active_style, inactive_style);
                if th.colorful {
                    let mut cells = Vec::new();
                    for y in area.y..area.bottom() {
                        for x in area.x..area.right() {
                            if !rects.iter().any(|(_, r)| r.contains(x, y)) {
                                cells.push((x, y));
                            }
                        }
                    }
                    self.paint_cells(&mut f, &cells, true);
                }
            }
            for (id, r) in &rects {
                if let Some(p) = self.panes.get(id) {
                    self.scrollbar(&mut f, p, *r, false, *id == active);
                }
            }
        }

        if let Some(row) = self.status_row() {
            self.draw_status(&mut f, row);
        }

        f.cursor = cursor;
        // Popups float above a dimmed screen.
        let floating = match &self.mode {
            Mode::Prefix { .. } => self.cfg.ui.hints_popup,
            Mode::Help { .. } | Mode::Prompt(_) | Mode::Confirm(_) | Mode::Picker(_) | Mode::PickTab { .. } => true,
            _ => false,
        };
        if floating {
            f.fade(f.area(), self.fade_target(), 0.55);
        }
        match self.mode.clone() {
            Mode::Prefix { sel } if self.cfg.ui.hints_popup => self.draw_prefix_popup(&mut f, sel),
            Mode::PickTab { sel } => self.draw_tab_picker(&mut f, sel),
            Mode::PickPane { sel } => {
                f.cursor = None;
                self.draw_pane_badges(&mut f, sel);
            }
            Mode::Help { scroll } => self.draw_help(&mut f, scroll),
            Mode::Prompt(p) => self.draw_prompt(&mut f, &p),
            Mode::Confirm(c) => self.draw_confirm(&mut f, &c.message),
            Mode::Picker(p) => self.draw_picker(&mut f, &p),
            _ => {}
        }
        f
    }

    /// "↑ 12/340" in the top right corner when a pane is scrolled back.
    /// While a pane looks back in history: a dotted rail down its right edge
    /// (on the frame when there is one) with the theme's symbol as the knob.
    fn scrollbar(&self, f: &mut Frame, p: &Pane, outer: Rect, framed: bool, active: bool) {
        let off = p.term.grid().display_offset();
        let in_scroll = active && matches!(self.mode, Mode::Scroll);
        if off == 0 && !in_scroll {
            return;
        }
        let th = &self.res.theme;
        let hist = p.term.grid().history_size().max(1);
        let (y0, y1) = if framed { (outer.y + 1, outer.bottom().saturating_sub(1)) } else { (outer.y, outer.bottom()) };
        let x = outer.right().saturating_sub(1);
        let rows = y1.saturating_sub(y0) as usize;
        if rows < 3 {
            return;
        }
        let ascii = self.cfg.ui.icons == "ascii";
        let total = hist + rows;
        let thumb = (rows * rows / total).clamp(1, rows);
        let top = (hist - off.min(hist)) * (rows - thumb) / hist;
        for i in 0..rows {
            let y = y0 + i as u16;
            let color = if th.colorful { self.gradient(x, y) } else { th.accent };
            if i >= top && i < top + thumb {
                f.put(x, y, if ascii { '|' } else { '┃' }, Style::fg(color));
            } else {
                f.put(x, y, if ascii { ':' } else { '┊' }, Style::fg(th.muted));
            }
        }
    }

    // ───────────────────────────── status bar ─────────────────────────────

    fn module(&self, name: &str) -> Vec<Span> {
        let th = &self.res.theme;
        let ic = &self.res.icons;
        let plain = Style::new(th.status_fg, th.status_bg);
        let muted = Style::new(th.muted, th.status_bg);
        match name {
            "logo" if self.cfg.ui.logo => {
                vec![Span {
                    text: ic.logo.into(),
                    style: Style::new(th.accent, th.status_bg).bold(),
                    tab: Some(super::MENU_HIT),
                }]
            }
            "session" => vec![span(
                iconic(if ic.session == ic.logo { "" } else { ic.session }, &self.name),
                Style::new(th.accent2, th.status_bg).bold(),
            )],
            "tabs" if !self.cfg.general.tabs && self.tabs.len() <= 1 => vec![],
            "tabs" => {
                let mut v = Vec::new();
                for (i, t) in self.tabs.iter().enumerate() {
                    let mut label = format!("{} {}", i + 1, truncate(&t.name, 14));
                    if t.zoomed {
                        label = format!("{label} {}", ic.zoom);
                    }
                    if t.activity && i != self.active_tab {
                        label.push_str(" •");
                    }
                    // Colorful themes give each tab its own color.
                    let color = if th.colorful { self.rainbow(i) } else { th.tab_active_bg };
                    let mut spans = if i == self.active_tab {
                        if self.badges() {
                            self.segment(&label, th.tab_active_fg, color)
                        } else {
                            self.pill(&label, th.tab_active_fg, color)
                        }
                    } else if self.badges() {
                        self.segment(&label, if th.colorful { color } else { th.tab_inactive_fg }, th.border_inactive)
                    } else {
                        let fg = if th.colorful { color } else { th.tab_inactive_fg };
                        vec![span(format!(" {label} "), Style::new(fg, th.tab_inactive_bg))]
                    };
                    for s in &mut spans {
                        s.tab = Some(i);
                    }
                    v.extend(spans);
                }
                v
            }
            "mode" => {
                let label = match self.mode {
                    Mode::Resize => "resize",
                    Mode::Scroll => "scroll",
                    _ => return vec![],
                };
                self.pill(label, th.selected_fg, th.accent3)
            }
            "hints" => {
                if let Some((t, _)) = &self.toast {
                    return vec![span(t.clone(), Style::new(th.accent3, th.status_bg).bold())];
                }
                let km = &self.res.keymap;
                let text = match self.mode {
                    Mode::Prefix { .. } if self.cfg.ui.hints_popup => String::new(),
                    Mode::Prefix { .. } => "esc cancel · ? all keys".to_string(),
                    Mode::PickPane { .. } => "←↓↑→ choose pane · ⏎ focus · esc cancel".to_string(),
                    Mode::PickTab { .. } => "↑↓ choose tab · ⏎ switch · esc cancel".to_string(),
                    Mode::Resize => "←↓↑→ resize · = equalize · esc done".to_string(),
                    Mode::Scroll => "↑↓ move · / search · v select · y copy · q quit".to_string(),
                    Mode::Normal => {
                        let scrolled = self.active_pane().is_some_and(|p| p.term.grid().display_offset() > 0);
                        if scrolled {
                            "scrolled · / search · type to return".to_string()
                        } else if km.direct {
                            km.hint(Action::Help).map(|h| format!("{h} help")).unwrap_or_default()
                        } else {
                            format!("{} menu", km.prefix)
                        }
                    }
                    _ => String::new(),
                };
                if text.is_empty() {
                    vec![]
                } else {
                    // Clicking the hint opens the menu.
                    let tab = matches!(self.mode, Mode::Normal).then_some(super::MENU_HIT);
                    vec![Span { text, style: muted, tab }]
                }
            }
            "host" => vec![span(iconic(ic.host, &self.host), plain)],
            "user" => vec![span(iconic(ic.user, &self.user), plain)],
            "time" => {
                // With the date on too, both sit together after the clock: ◷ 11/30 12:34
                let now = crate::sys::now();
                let mut t = crate::sys::strftime(now, &self.cfg.status_bar.time_format);
                if crate::config::same_side(&self.cfg.status_bar, "date", "time") {
                    t = format!("{} {t}", crate::sys::strftime(now, "%m/%d"));
                }
                vec![span(iconic(ic.clock, &t), plain)]
            }
            "date" if crate::config::same_side(&self.cfg.status_bar, "date", "time") => vec![],
            "date" => vec![span(crate::sys::strftime(crate::sys::now(), "%m/%d"), plain)],
            "ssh" if self.owner_ssh() => vec![span(
                if ic.ssh == "ssh" { "ssh".to_string() } else { iconic(ic.ssh, "ssh") },
                Style::new(th.accent3, th.status_bg),
            )],
            "pane" => {
                let panes = self.tab().root.panes();
                let i = panes.iter().position(|p| *p == self.tab().active).unwrap_or(0);
                vec![span(iconic(ic.pane, &format!("{}/{}", i + 1, panes.len())), plain)]
            }
            "cwd" => match &self.stats.cwd {
                Some(p) => {
                    let mut t = crate::sys::tilde(p);
                    if crate::render::str_width(&t) > 28 {
                        // Keep the last two parts of long paths.
                        let parts: Vec<&str> = t.rsplitn(3, '/').collect();
                        if parts.len() == 3 {
                            t = format!("…/{}/{}", parts[1], parts[0]);
                        }
                    }
                    vec![span(iconic(ic.folder, &t), plain)]
                }
                None => vec![],
            },
            "git" => match &self.stats.git {
                Some(b) => {
                    let label = if ic.git.is_empty() { format!("git:{b}") } else { iconic(ic.git, b) };
                    vec![span(label, Style::new(th.accent2, th.status_bg))]
                }
                None => vec![],
            },
            "process" => match self.active_pane() {
                Some(p) => vec![span(p.process.clone(), plain)],
                None => vec![],
            },
            "clients" if self.clients.len() > 1 => {
                let n = self.clients.len();
                let label =
                    if ic.people.is_empty() { format!("{n} attached") } else { iconic(ic.people, &n.to_string()) };
                vec![span(label, Style::new(th.accent3, th.status_bg))]
            }
            "load" => match self.stats.load {
                Some(l) => {
                    let v = format!("{l:.2}");
                    vec![span(if ic.load.is_empty() { format!("load {v}") } else { iconic(ic.load, &v) }, plain)]
                }
                None => vec![],
            },
            "mem" => match self.stats.mem {
                Some(m) => {
                    let v = format!("{m}%");
                    let st = if m >= 90 { Style::new(th.warning, th.status_bg) } else { plain };
                    vec![span(if ic.mem.is_empty() { format!("mem {v}") } else { iconic(ic.mem, &v) }, st)]
                }
                None => vec![],
            },
            "battery" => match self.stats.battery {
                Some((pct, charging)) => {
                    let plug = if charging { "+" } else { "" };
                    let label = if ic.load.is_empty() {
                        format!("bat {pct}%{plug}")
                    } else {
                        let glyph = match pct {
                            0..=19 => "\u{f244}",
                            20..=39 => "\u{f243}",
                            40..=59 => "\u{f242}",
                            60..=79 => "\u{f241}",
                            _ => "\u{f240}",
                        };
                        format!("{glyph} {pct}%{plug}")
                    };
                    let st = if pct < 20 && !charging { Style::new(th.warning, th.status_bg) } else { plain };
                    vec![span(label, st)]
                }
                None => vec![],
            },
            "text" if !self.cfg.status_bar.text.is_empty() => vec![span(self.cfg.status_bar.text.clone(), plain)],
            other => match other.strip_prefix("text:") {
                Some(t) => vec![span(t, plain)],
                None => vec![],
            },
        }
    }

    fn modules(&self, names: &[String]) -> Vec<Vec<Span>> {
        names
            .iter()
            .map(|n| {
                let m = self.module(n);
                if !self.badges() || m.is_empty() || matches!(n.as_str(), "tabs" | "hints" | "mode") {
                    return m;
                }
                // Deluxe: every module becomes a capsule in its own color.
                let mut text: String = m.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
                if n == "logo" {
                    text = format!("{text} lazy");
                }
                let idx = crate::config::STATUS_MODULES.iter().position(|x| x == n).unwrap_or(0);
                let tab = m[0].tab;
                let mut seg = self.segment(&text, self.res.theme.tab_active_fg, self.rainbow(idx));
                for s in &mut seg {
                    s.tab = tab;
                }
                seg
            })
            .filter(|m| !m.is_empty())
            .collect()
    }

    fn join(&self, mods: Vec<Vec<Span>>) -> Vec<Span> {
        let th = &self.res.theme;
        let sep = &self.cfg.status_bar.separator;
        let mut out = Vec::new();
        for (i, m) in mods.into_iter().enumerate() {
            if i > 0 {
                if sep.is_empty() {
                    let gap = if self.badges() { " " } else { "  " };
                    out.push(span(gap, Style::new(th.status_fg, th.status_bg)));
                } else {
                    out.push(span(format!(" {sep} "), Style::new(th.muted, th.status_bg)));
                }
            }
            out.extend(m);
        }
        out
    }

    /// Deluxe: the whole row filled, items as joined colored segments.
    fn draw_status_deluxe(&mut self, f: &mut Frame, row: u16) {
        use crate::bar::Seg;
        let th = self.res.theme.clone();
        // The whole row tinted with the theme; square segments on top.
        let bar = crate::render::mix(th.bg, th.accent, 0.22);
        let mut k = 0usize;
        let mut segs = |names: &[String]| -> Vec<Seg> {
            let mut out = Vec::new();
            for name in names {
                match name.as_str() {
                    "tabs" if !self.cfg.general.tabs && self.tabs.len() <= 1 => {}
                    "tabs" => {
                        for (i, t) in self.tabs.iter().enumerate() {
                            let mut label = format!("{} {}", i + 1, truncate(&t.name, 14));
                            if t.zoomed {
                                label = format!("{label} {}", self.res.icons.zoom);
                            }
                            if t.activity && i != self.active_tab {
                                label.push_str(" •");
                            }
                            let color = if th.colorful { self.rainbow(i) } else { th.accent };
                            let seg = if i == self.active_tab {
                                Seg::new(label, th.tab_active_fg, color)
                            } else {
                                let fg = if th.colorful { color } else { th.tab_inactive_fg };
                                Seg::plain(label, fg, th.border_inactive)
                            };
                            out.push(seg.tag(Some(i)).priority(crate::config::module_priority("tabs")));
                        }
                    }
                    other => {
                        let m = self.module(other);
                        if m.is_empty() {
                            continue;
                        }
                        let mut text: String = m.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
                        let tag = m[0].tab;
                        if other == "hints" {
                            out.push(
                                Seg::plain(text, th.status_fg, bar)
                                    .tag(tag)
                                    .priority(crate::config::module_priority("hints")),
                            );
                            continue;
                        }
                        if other == "logo" {
                            text = format!("{text} lazy");
                        }
                        out.push(
                            Seg::new(text, th.tab_active_fg, self.rainbow(k))
                                .tag(tag)
                                .priority(crate::config::module_priority(other)),
                        );
                        k += 1;
                    }
                }
            }
            out
        };
        let sb = self.cfg.status_bar.clone();
        let left = segs(&sb.left);
        let center = segs(&sb.center);
        let right = segs(&sb.right);
        self.tab_hits = crate::bar::draw(
            f,
            Rect::new(0, row, self.cols, 1),
            bar,
            self.cfg.ui.icons == "nerd",
            &left,
            &center,
            &right,
        );
    }

    fn draw_status(&mut self, f: &mut Frame, row: u16) {
        if self.cfg.status_bar.style == "deluxe" {
            return self.draw_status_deluxe(f, row);
        }
        let th = self.res.theme.clone();
        f.fill(Rect::new(0, row, self.cols, 1), Style::new(th.status_fg, th.status_bg));
        let sb = self.cfg.status_bar.clone();
        let left = self.join(self.modules(&sb.left));
        let center = self.join(self.modules(&sb.center));

        let width = |v: &[Span]| v.iter().map(|s| str_width(&s.text)).sum::<u16>();
        let lw = width(&left) + 1;
        // Too wide? Drop the least important right modules first.
        let mut names: Vec<String> = sb.right.clone();
        let mut right = self.join(self.modules(&names));
        while !names.is_empty() && lw + width(&right) + 2 > self.cols {
            let (i, _) =
                names.iter().enumerate().min_by_key(|(_, n)| crate::config::module_priority(n)).expect("not empty");
            names.remove(i);
            right = self.join(self.modules(&names));
        }
        if lw + width(&right) + 2 > self.cols {
            right.clear();
        }

        self.tab_hits.clear();
        let mut x = 1;
        for s in &left {
            let nx = f.text(x, row, &s.text, s.style, self.cols);
            if let Some(t) = s.tab {
                self.tab_hits.push((x, nx, t));
            }
            x = nx;
        }
        let rw = width(&right);
        let rx = self.cols.saturating_sub(rw + 1);
        let cw = width(&center);
        if cw > 0 {
            let cx = (self.cols.saturating_sub(cw)) / 2;
            if cx > x + 1 && cx + cw + 1 < rx {
                let mut x = cx;
                for s in &center {
                    let nx = f.text(x, row, &s.text, s.style, rx);
                    if let Some(t) = s.tab {
                        self.tab_hits.push((x, nx, t));
                    }
                    x = nx;
                }
            }
        }
        let mut x = rx;
        for s in &right {
            let nx = f.text(x, row, &s.text, s.style, self.cols);
            if let Some(t) = s.tab {
                self.tab_hits.push((x, nx, t));
            }
            x = nx;
        }
    }

    // ───────────────────────────── popups ─────────────────────────────

    /// Box with a title; returns the inner area (1 cell padding left/right).
    /// What dimmed content fades towards: the theme's background, darkened.
    fn fade_target(&self) -> Color {
        crate::render::mix(self.res.theme.bg, Color::Rgb(0, 0, 0), 0.35)
    }

    fn popup(&self, f: &mut Frame, r: Rect, title: &str) -> Rect {
        let th = &self.res.theme;
        let bg = Style::new(th.menu_fg, th.menu_bg);
        f.shadow(r, crate::render::mix(th.bg, Color::Rgb(0, 0, 0), 0.6));
        f.fill(r, bg);
        f.draw_box(r, &self.res.border, Style::new(th.accent, th.menu_bg));
        if !title.is_empty() {
            let t = format!(" {title} ");
            f.text(r.x + 2, r.y, &t, Style::new(th.accent, th.menu_bg).bold(), r.right().saturating_sub(2));
        }
        Rect::new(r.x + 2, r.y + 1, r.w.saturating_sub(4), r.h.saturating_sub(2))
    }

    fn footer(&self, f: &mut Frame, r: Rect, text: &str) {
        let th = &self.res.theme;
        let t = format!(" {text} ");
        let w = str_width(&t);
        if r.w > w + 4 {
            f.text(r.right() - w - 2, r.bottom() - 1, &t, Style::new(th.muted, th.menu_bg), r.right() - 1);
        }
    }

    /// Entries of the prefix popup: (keys, description, action run by Enter).
    pub(super) fn prefix_entries(&self) -> Vec<(String, String, Action)> {
        let km = &self.res.keymap;
        let mut v = Vec::new();
        for (a, d) in [
            (Action::Detach, "detach"),
            (Action::SplitRight, "split →"),
            (Action::SplitDown, "split ↓"),
            (Action::ClosePane, "close pane"),
            (Action::PickPane, "move pane"),
            (Action::NewTab, "new tab"),
            (Action::PickTab, "move tab"),
            (Action::RenameTab, "rename tab"),
            (Action::CloseTab, "close tab"),
            (Action::Sessions, "sessions"),
            (Action::KillSession, "end session"),
            (Action::Help, "all keys"),
        ] {
            let tab_action = matches!(a, Action::NewTab | Action::PickTab | Action::RenameTab | Action::CloseTab);
            if tab_action && !self.cfg.general.tabs && self.tabs.len() <= 1 {
                continue;
            }
            // Entries without a key still work from the menu.
            let k = km.key_for(a).map(|k| k.to_string()).unwrap_or_default();
            v.push((k, d.to_string(), a));
        }
        v
    }

    /// Where the prefix popup and each of its entries go. Entries run down
    /// the columns: (popup, entry rects, rows per column).
    pub(super) fn prefix_layout(&self) -> Option<(Rect, Vec<Rect>, usize)> {
        let entries = self.prefix_entries();
        let kw = entries.iter().map(|(k, _, _)| str_width(k)).max().unwrap_or(1);
        let dw = entries.iter().map(|(_, d, _)| str_width(d)).max().unwrap_or(1);
        let colw = kw + 1 + dw + 3;
        let area = self.main_area();
        let ncols = ((area.w.saturating_sub(6)) / colw).clamp(1, 3).min(entries.len().max(1) as u16);
        let nrows = (entries.len() as u16).div_ceil(ncols);
        let w = ncols * colw + 3;
        let h = nrows + 3;
        if w + 1 > area.w || h > area.h {
            return None;
        }
        let r = Rect::new(area.right() - w - 1, area.bottom() - h, w, h);
        let inner = Rect::new(r.x + 2, r.y + 1, r.w.saturating_sub(4), r.h.saturating_sub(2));
        let items = (0..entries.len() as u16)
            .map(|i| Rect::new(inner.x + (i / nrows) * colw, inner.y + i % nrows, colw - 1, 1))
            .collect();
        Some((r, items, nrows as usize))
    }

    fn draw_prefix_popup(&self, f: &mut Frame, sel: usize) {
        let th = &self.res.theme;
        let entries = self.prefix_entries();
        let Some((r, items, _)) = self.prefix_layout() else { return };
        let kw = entries.iter().map(|(k, _, _)| str_width(k)).max().unwrap_or(1);
        let title = format!("{} {}", self.res.icons.logo, self.res.keymap.prefix);
        self.popup(f, r, &title);
        for (i, ((k, d, _), it)) in entries.iter().zip(&items).enumerate() {
            let selected = i == sel;
            let (bg, ks, ds) = if selected {
                let st = Style::new(th.selected_fg, th.selected_bg).bold();
                (th.selected_bg, st, st)
            } else {
                (th.menu_bg, Style::new(th.accent, th.menu_bg).bold(), Style::new(th.menu_fg, th.menu_bg))
            };
            f.fill(Rect::new(it.x.saturating_sub(1), it.y, it.w, 1), Style::new(th.menu_fg, bg));
            f.text(it.x, it.y, k, ks, it.right());
            f.text(it.x + kw + 1, it.y, d, ds, it.right());
        }
        self.footer(f, r, "↑↓←→ choose · ⏎ run · esc cancel");
    }

    /// Where the tab picker and each of its rows go.
    pub(super) fn tab_picker_layout(&self) -> Option<(Rect, Vec<Rect>)> {
        let area = self.main_area();
        let lines: Vec<String> = self.tab_lines();
        let w = (lines.iter().map(|l| str_width(l)).max().unwrap_or(10) + 8).max(30).min(area.w.saturating_sub(2));
        let h = (lines.len() as u16 + 3).min(area.h);
        if w < 10 || h < 4 {
            return None;
        }
        let r = Rect::new(area.right().saturating_sub(w + 1), area.bottom().saturating_sub(h), w, h);
        let rows = (0..(h - 3)).map(|i| Rect::new(r.x + 1, r.y + 1 + i, r.w - 2, 1)).collect();
        Some((r, rows))
    }

    fn tab_lines(&self) -> Vec<String> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let n = t.root.panes().len();
                let panes = if n == 1 { String::new() } else { format!("  · {n} panes") };
                let here = if i == self.active_tab { "  (here)" } else { "" };
                format!("{} {}{panes}{here}", i + 1, truncate(&t.name, 20))
            })
            .collect()
    }

    fn draw_tab_picker(&self, f: &mut Frame, sel: usize) {
        let th = &self.res.theme;
        let Some((r, rows)) = self.tab_picker_layout() else { return };
        self.popup(f, r, "Move to tab");
        let lines = self.tab_lines();
        let start = sel.saturating_sub(rows.len().saturating_sub(1));
        for (row, i) in rows.iter().zip(start..lines.len()) {
            let selected = i == sel;
            let st = if selected {
                Style::new(th.selected_fg, th.selected_bg).bold()
            } else {
                Style::new(th.menu_fg, th.menu_bg)
            };
            f.fill(*row, st);
            let ptr = if selected { self.res.icons.pointer } else { " " };
            f.text(row.x + 1, row.y, &format!("{ptr} {}", lines[i]), st, row.right());
        }
        self.footer(f, r, "⏎ switch · esc cancel");
    }

    /// The theme's icon for the n-th pane of a tab (with a number once the
    /// icons run out).
    pub(super) fn pane_icon(&self, n: usize) -> String {
        let icons = self.res.icons.pane_icons;
        if icons.is_empty() {
            return (n + 1).to_string();
        }
        let icon = icons[n % icons.len()];
        if n < icons.len() { icon.to_string() } else { format!("{icon}{}", n + 1) }
    }

    /// Icon badges in every pane while choosing one.
    fn draw_pane_badges(&self, f: &mut Frame, sel: PaneId) {
        let th = &self.res.theme;
        let tab = self.tab();
        for (n, (id, r)) in self.visible_rects(tab).iter().enumerate() {
            let inner = self.inner(tab, *r);
            let picked = *id == sel;
            let icon = self.pane_icon(n);
            let label = if picked { format!(" {} {icon} ⏎ ", self.res.icons.pointer) } else { format!(" {icon} ") };
            let w = str_width(&label);
            if inner.w < w + 2 || inner.h < 1 {
                continue;
            }
            let bx = inner.x + (inner.w - w) / 2;
            let by = inner.y + inner.h / 2;
            let st = if picked {
                Style::new(th.selected_fg, th.accent3).bold()
            } else {
                Style::new(th.menu_fg, th.border_inactive)
            };
            f.text(bx, by, &label, st, inner.right());
        }
    }

    fn draw_help(&mut self, f: &mut Frame, scroll: u16) {
        let th = self.res.theme.clone();
        let km = &self.res.keymap;
        let mut lines: Vec<(String, String)> = Vec::new();
        lines.push((String::new(), if km.direct { "Shortcuts".into() } else { format!("After {}", km.prefix) }));
        let mut seen: Vec<Action> = Vec::new();
        for (k, a) in &km.bindings {
            if let Some(i) = seen.iter().position(|s| s == a) {
                // Merge duplicate keys for the same action (← and h ...).
                let idx = lines.iter().rposition(|(_, d)| *d == a.describe()).unwrap_or(0);
                let _ = i;
                lines[idx].0 = format!("{} {}", lines[idx].0, k);
                continue;
            }
            seen.push(*a);
            lines.push((k.to_string(), a.describe()));
        }
        lines.push((String::new(), String::new()));
        lines.push((String::new(), "Anytime".into()));
        lines.push(("Ctrl+/".into(), "search the scrollback".into()));
        lines.push((String::new(), String::new()));
        lines.push((String::new(), "Scroll mode".into()));
        for (k, d) in [
            ("↑↓ / j k", "move"),
            ("PgUp PgDn", "page"),
            ("g / G", "top / bottom"),
            ("/ ? Ctrl+/", "search up / down"),
            ("n / N", "next / previous match"),
            ("v / V", "select / select lines"),
            ("y / Enter", "copy & leave"),
            ("q / Esc", "leave"),
        ] {
            lines.push((k.into(), d.into()));
        }
        lines.push((String::new(), String::new()));
        lines.push((String::new(), "Mouse".into()));
        for (k, d) in [
            ("click", "focus pane / tab"),
            ("drag border", "resize panes"),
            ("drag", "select & copy"),
            ("double click", "select word"),
            ("wheel", "scroll back (then / to search)"),
            ("shift+drag", "select inside mouse apps"),
        ] {
            lines.push((k.into(), d.into()));
        }

        let area = self.main_area();
        let w = 58.min(area.w.saturating_sub(2));
        let h = (lines.len() as u16 + 3).min(area.h.saturating_sub(1));
        if w < 20 || h < 5 {
            return;
        }
        let r = area.centered(w, h);
        let inner = self.popup(f, r, &format!("{} lazy keys", self.res.icons.logo));
        let visible = inner.h.saturating_sub(1) as usize;
        let max_scroll = lines.len().saturating_sub(visible) as u16;
        let scroll = scroll.min(max_scroll);
        if let Mode::Help { scroll: s } = &mut self.mode {
            *s = scroll;
        }
        let kw = 16;
        for (i, (k, d)) in lines.iter().skip(scroll as usize).take(visible).enumerate() {
            let y = inner.y + i as u16;
            if k.is_empty() {
                f.text(inner.x, y, d, Style::new(th.accent2, th.menu_bg).bold(), inner.right());
            } else {
                f.text(inner.x + 1, y, &truncate(k, kw - 1), Style::new(th.accent, th.menu_bg).bold(), inner.right());
                f.text(inner.x + 1 + kw, y, d, Style::new(th.menu_fg, th.menu_bg), inner.right());
            }
        }
        let more = if max_scroll > 0 { "↑↓ scroll · esc close" } else { "esc close" };
        self.footer(f, r, more);
    }

    fn draw_prompt(&self, f: &mut Frame, p: &super::Prompt) {
        let th = &self.res.theme;
        let area = self.main_area();
        let w = 48.min(area.w.saturating_sub(2));
        let h = if p.error.is_some() { 6 } else { 5 };
        if w < 16 || h > area.h {
            return;
        }
        let r = area.centered(w, h);
        let inner = self.popup(f, r, &p.title);
        let field = Rect::new(inner.x, inner.y + 1, inner.w, 1);
        f.fill(field, Style::new(th.menu_fg, th.bg).on(th.border_inactive));
        // Keep the cursor visible in long input.
        let before: String = p.input.chars().take(p.cursor).collect();
        let bw = str_width(&before);
        let skip_w = bw.saturating_sub(field.w.saturating_sub(2));
        let mut acc = 0;
        let shown: String = p
            .input
            .chars()
            .skip_while(|c| {
                let take = acc < skip_w;
                acc += crate::render::char_width(*c);
                take
            })
            .collect();
        f.text(field.x + 1, field.y, &shown, Style::new(th.fg, th.border_inactive), field.right());
        let cx = field.x + 1 + bw - skip_w.min(bw);
        f.cursor = Some(Cursor { x: cx.min(field.right() - 1), y: field.y, shape: CursorShape::Bar });
        if let Some(e) = &p.error {
            f.text(inner.x, inner.y + 2, &truncate(e, inner.w), Style::new(th.warning, th.menu_bg), inner.right());
        }
        self.footer(f, r, "enter ok · esc cancel");
    }

    fn draw_confirm(&self, f: &mut Frame, msg: &str) {
        let th = &self.res.theme;
        let area = self.main_area();
        let w = 50.min(area.w.saturating_sub(2));
        if w < 16 {
            return;
        }
        let lines = crate::render::wrap(msg, w - 4);
        let h = lines.len() as u16 + 5;
        if h > area.h {
            return;
        }
        let r = area.centered(w, h);
        let inner = self.popup(f, r, "Are you sure?");
        for (i, l) in lines.iter().enumerate() {
            f.text(inner.x, inner.y + 1 + i as u16, l, Style::new(th.menu_fg, th.menu_bg), inner.right());
        }
        let y = inner.y + lines.len() as u16 + 2;
        let x0 = inner.x;
        let x = f.text(x0, y, " y ", Style::new(th.selected_fg, th.warning).bold(), inner.right());
        let x = f.text(x + 1, y, "yes", Style::new(th.menu_fg, th.menu_bg), inner.right());
        let x1 = x + 3;
        let x = f.text(x1, y, " n ", Style::new(th.selected_fg, th.accent3).bold(), inner.right());
        let x = f.text(x + 1, y, "no", Style::new(th.menu_fg, th.menu_bg), inner.right());
        let mut hits = self.popup_hits.borrow_mut();
        hits.push((Rect::new(x0, y, x1 - 3 - x0, 1), super::PopupHit::Yes));
        hits.push((Rect::new(x1, y, x - x1, 1), super::PopupHit::No));
    }

    fn draw_picker(&self, f: &mut Frame, p: &super::Picker) {
        let th = &self.res.theme;
        let ic = &self.res.icons;
        let area = self.main_area();
        let w = 56.min(area.w.saturating_sub(2));
        let h = (p.sessions.len() as u16 + 6).min(area.h.saturating_sub(1));
        if w < 24 || h < 6 {
            return;
        }
        let r = area.centered(w, h);
        let inner = self.popup(f, r, "Sessions");
        f.text(
            inner.x,
            inner.y,
            &format!("you are in '{}'", self.name),
            Style::new(th.muted, th.menu_bg),
            inner.right(),
        );
        let rows = inner.h.saturating_sub(2) as usize;
        let start = p.selected.saturating_sub(rows.saturating_sub(1));
        for (y, i) in (inner.y + 1..).zip(start..(p.sessions.len() + 1).min(start + rows)) {
            let sel = i == p.selected;
            let base =
                if sel { Style::new(th.selected_fg, th.selected_bg) } else { Style::new(th.menu_fg, th.menu_bg) };
            f.fill(Rect::new(inner.x, y, inner.w, 1), base);
            self.popup_hits.borrow_mut().push((Rect::new(inner.x, y, inner.w, 1), super::PopupHit::Item(i)));
            let ptr = if sel { ic.pointer } else { " " };
            if i == 0 {
                f.text(inner.x, y, &format!("{ptr} {} new session", ic.new), base.bold(), inner.right());
            } else {
                let s = &p.sessions[i - 1];
                let dot = if s.clients > 0 { ic.dot_on } else { ic.dot_off };
                let status = if s.clients > 0 { "attached" } else { "detached" };
                let when = if s.last_attached == 0 { "new".to_string() } else { crate::session::ago(s.last_attached) };
                let name = truncate(&s.name, 18);
                let line = format!("{ptr} {dot} {name:<18} {status:<9} {when}");
                f.text(inner.x, y, &line, base, inner.right());
            }
        }
        self.footer(f, r, "enter switch · n new · esc close");
    }
}
