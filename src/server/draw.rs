//! Composing the screen: panes, frames, status bar and popups.

use std::sync::Arc;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, CursorShape as AnsiCursor, NamedColor};

use super::{Mode, Server, pane::Pane};
use crate::keys::Action;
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

fn draw_pane(f: &mut Frame, p: &Pane, area: Rect, show_cursor: bool) -> Option<Cursor> {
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
        let style = Style { fg, bg, attrs };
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
        let i = &self.res.icons;
        let body = Style::new(fg, bg).bold();
        if i.pill_l.is_empty() {
            vec![span(format!(" {text} "), body)]
        } else {
            let cap = Style::new(bg, self.res.theme.status_bg);
            vec![span(i.pill_l, cap), span(text, body), span(i.pill_r, cap)]
        }
    }

    pub fn compose(&mut self) -> Frame {
        let mut f = Frame::new(self.cols, self.rows);
        let th = self.res.theme.clone();
        let area = self.main_area();
        let tab = self.tab();
        let rects = self.visible_rects(tab);
        let framed = self.framed(tab);
        let active = tab.active;
        let popup_open = matches!(self.mode, Mode::Prompt(_) | Mode::Confirm(_) | Mode::Picker(_) | Mode::Help { .. });

        let mut cursor = None;
        for (id, r) in &rects {
            let Some(p) = self.panes.get(id) else { continue };
            let inner = if framed { r.inner(1) } else { *r };
            let c = draw_pane(&mut f, p, inner, *id == active && !popup_open);
            if *id == active {
                cursor = c;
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
                let st = if is_active { active_style } else { inactive_style };
                f.draw_box(*r, &b, st);
                if let Some(p) = self.panes.get(id) {
                    let mut title = p.process.clone();
                    if !p.title.is_empty() && p.title != p.process {
                        title = format!("{} · {}", title, p.title);
                    }
                    let label = if resizing && is_active {
                        " ←↓↑→ resize ".to_string()
                    } else {
                        format!(" {} {} ", n + 1, truncate(&title, r.w.saturating_sub(10)))
                    };
                    let ts = if is_active {
                        Style::new(th.tab_active_fg, th.border_active).bold()
                    } else {
                        Style::fg(th.muted)
                    };
                    f.text(r.x + 2, r.y, &label, ts, r.right().saturating_sub(2));
                    self.scroll_badge(&mut f, p, Rect::new(r.x, r.y, r.w.saturating_sub(2), 1), is_active);
                }
            }
        } else {
            if rects.len() > 1 {
                let act = rects.iter().find(|(id, _)| *id == active).map(|(_, r)| *r);
                draw_separators(&mut f, area, &rects, act, &b, active_style, inactive_style);
            }
            for (id, r) in &rects {
                if let Some(p) = self.panes.get(id) {
                    self.scroll_badge(&mut f, p, Rect::new(r.x, r.y, r.w, 1), *id == active);
                }
            }
        }

        if let Some(row) = self.status_row() {
            self.draw_status(&mut f, row);
        }

        f.cursor = cursor;
        match self.mode.clone() {
            Mode::Prefix { sel } if self.cfg.ui.hints_popup => self.draw_prefix_popup(&mut f, sel),
            Mode::Help { scroll } => self.draw_help(&mut f, scroll),
            Mode::Prompt(p) => self.draw_prompt(&mut f, &p),
            Mode::Confirm(c) => self.draw_confirm(&mut f, &c.message),
            Mode::Picker(p) => self.draw_picker(&mut f, &p),
            _ => {}
        }
        f
    }

    /// "↑ 12/340" in the top right corner when a pane is scrolled back.
    fn scroll_badge(&self, f: &mut Frame, p: &Pane, top: Rect, active: bool) {
        let off = p.term.grid().display_offset();
        let in_scroll = active && matches!(self.mode, Mode::Scroll);
        if off == 0 && !in_scroll {
            return;
        }
        let hist = p.term.grid().history_size();
        let label = if in_scroll { format!(" scroll {off}/{hist} ") } else { format!(" ↑ {off}/{hist} ") };
        let w = str_width(&label);
        if top.w > w + 4 {
            let th = &self.res.theme;
            f.text(top.right() - w - 1, top.y, &label, Style::new(th.selected_fg, th.accent3).bold(), top.right());
        }
    }

    // ───────────────────────────── status bar ─────────────────────────────

    fn module(&self, name: &str) -> Vec<Span> {
        let th = &self.res.theme;
        let ic = &self.res.icons;
        let plain = Style::new(th.status_fg, th.status_bg);
        let muted = Style::new(th.muted, th.status_bg);
        match name {
            "logo" if self.cfg.ui.logo => vec![span(ic.logo, Style::new(th.accent, th.status_bg).bold())],
            "session" => vec![span(
                iconic(if ic.session == ic.logo { "" } else { ic.session }, &self.name),
                Style::new(th.accent2, th.status_bg).bold(),
            )],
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
                    let mut spans = if i == self.active_tab {
                        self.pill(&label, th.tab_active_fg, th.tab_active_bg)
                    } else {
                        vec![span(format!(" {label} "), Style::new(th.tab_inactive_fg, th.tab_inactive_bg))]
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
                    Mode::Prefix { .. } => "prefix",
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
                    Mode::Prefix { .. } => "↑↓ choose · ⏎ run · esc cancel".to_string(),
                    Mode::Resize => "←↓↑→ resize · = equalize · esc done".to_string(),
                    Mode::Scroll => "↑↓ move · v select · y copy · q quit".to_string(),
                    Mode::Normal => {
                        let scrolled = self.active_pane().is_some_and(|p| p.term.grid().display_offset() > 0);
                        if scrolled {
                            "scrolled · type to return".to_string()
                        } else if km.direct {
                            km.hint(Action::Help).map(|h| format!("{h} help")).unwrap_or_default()
                        } else {
                            format!("{} menu", km.prefix)
                        }
                    }
                    _ => String::new(),
                };
                if text.is_empty() { vec![] } else { vec![span(text, muted)] }
            }
            "host" => vec![span(iconic(ic.host, &self.host), plain)],
            "user" => vec![span(iconic(ic.user, &self.user), plain)],
            "time" => {
                let t = crate::sys::strftime(crate::sys::now(), &self.cfg.status_bar.time_format);
                vec![span(iconic(ic.clock, &t), plain)]
            }
            "date" => vec![span(crate::sys::strftime(crate::sys::now(), "%m/%d"), plain)],
            "ssh" if self.ssh => vec![span(
                if ic.ssh == "ssh" { "ssh".to_string() } else { iconic(ic.ssh, "ssh") },
                Style::new(th.accent3, th.status_bg),
            )],
            "pane" => {
                let panes = self.tab().root.panes();
                let i = panes.iter().position(|p| *p == self.tab().active).unwrap_or(0);
                vec![span(iconic(ic.pane, &format!("{}/{}", i + 1, panes.len())), plain)]
            }
            "text" if !self.cfg.status_bar.text.is_empty() => vec![span(self.cfg.status_bar.text.clone(), plain)],
            other => match other.strip_prefix("text:") {
                Some(t) => vec![span(t, plain)],
                None => vec![],
            },
        }
    }

    fn modules(&self, names: &[String]) -> Vec<Vec<Span>> {
        names.iter().map(|n| self.module(n)).filter(|m| !m.is_empty()).collect()
    }

    fn join(&self, mods: Vec<Vec<Span>>) -> Vec<Span> {
        let th = &self.res.theme;
        let sep = &self.cfg.status_bar.separator;
        let mut out = Vec::new();
        for (i, m) in mods.into_iter().enumerate() {
            if i > 0 {
                if sep.is_empty() {
                    out.push(span("  ", Style::new(th.status_fg, th.status_bg)));
                } else {
                    out.push(span(format!(" {sep} "), Style::new(th.muted, th.status_bg)));
                }
            }
            out.extend(m);
        }
        out
    }

    fn draw_status(&mut self, f: &mut Frame, row: u16) {
        let th = self.res.theme.clone();
        f.fill(Rect::new(0, row, self.cols, 1), Style::new(th.status_fg, th.status_bg));
        let sb = self.cfg.status_bar.clone();
        let left = self.join(self.modules(&sb.left));
        let center = self.join(self.modules(&sb.center));

        let width = |v: &[Span]| v.iter().map(|s| str_width(&s.text)).sum::<u16>();
        let lw = width(&left) + 1;
        // Drop right modules from the front until everything fits.
        let mut right_list = self.modules(&sb.right);
        let mut right = self.join(right_list.clone());
        while !right_list.is_empty() && lw + width(&right) + 2 > self.cols {
            right_list.remove(0);
            right = self.join(right_list.clone());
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
                    x = f.text(x, row, &s.text, s.style, rx);
                }
            }
        }
        let mut x = rx;
        for s in &right {
            x = f.text(x, row, &s.text, s.style, self.cols);
        }
    }

    // ───────────────────────────── popups ─────────────────────────────

    /// Box with a title; returns the inner area (1 cell padding left/right).
    fn popup(&self, f: &mut Frame, r: Rect, title: &str) -> Rect {
        let th = &self.res.theme;
        let bg = Style::new(th.menu_fg, th.menu_bg);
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
    pub(super) fn prefix_entries(&self) -> Vec<(String, String, Option<Action>)> {
        let km = &self.res.keymap;
        let mut v = Vec::new();
        let key = |a: Action| km.key_for(a).map(|k| k.to_string());
        let mut push = |k: Option<String>, d: &str, a: Option<Action>| {
            if let Some(k) = k {
                v.push((k, d.to_string(), a));
            }
        };
        let one = |a: Action| (key(a), Some(a));
        let (k, a) = one(Action::SplitRight);
        push(k, "split →", a);
        let (k, a) = one(Action::SplitDown);
        push(k, "split ↓", a);
        let (k, a) = one(Action::ClosePane);
        push(k, "close pane", a);
        let dirs = [Action::FocusLeft, Action::FocusDown, Action::FocusUp, Action::FocusRight];
        if dirs.iter().all(|a| key(*a).is_some()) {
            let ks: String = dirs.iter().map(|a| key(*a).unwrap()).collect();
            push(Some(ks), "move focus", Some(Action::FocusNext));
        }
        let (k, a) = one(Action::Zoom);
        push(k, "zoom", a);
        let (k, a) = one(Action::ResizeMode);
        push(k, "resize", a);
        let (k, a) = one(Action::NewTab);
        push(k, "new tab", a);
        match (key(Action::NextTab), key(Action::PrevTab)) {
            (Some(n), Some(p)) => push(Some(format!("{n}/{p}")), "next/prev tab", Some(Action::NextTab)),
            (n, _) => push(n, "next tab", Some(Action::NextTab)),
        }
        if key(Action::GoToTab(1)).is_some() {
            push(Some("1-9".into()), "go to tab", None);
        }
        for (a, d) in [
            (Action::RenameTab, "rename tab"),
            (Action::ScrollMode, "scroll / copy"),
            (Action::Sessions, "sessions"),
            (Action::Detach, "detach"),
            (Action::CloseTab, "close tab"),
            (Action::KillSession, "end session"),
            (Action::Help, "all keys"),
        ] {
            push(key(a), d, Some(a));
        }
        v
    }

    /// Columns and rows of the prefix popup grid (entries go down, then across).
    pub(super) fn prefix_grid(&self, n: usize) -> (u16, u16, u16) {
        let entries = self.prefix_entries();
        let kw = entries.iter().map(|(k, _, _)| str_width(k)).max().unwrap_or(1);
        let dw = entries.iter().map(|(_, d, _)| str_width(d)).max().unwrap_or(1);
        let colw = kw + 1 + dw + 3;
        let area = self.main_area();
        let max_cols = ((area.w.saturating_sub(6)) / colw).clamp(1, 3);
        let ncols = max_cols.min(n.max(1) as u16);
        let nrows = (n as u16).div_ceil(ncols);
        (ncols, nrows, colw)
    }

    fn draw_prefix_popup(&self, f: &mut Frame, sel: usize) {
        let th = &self.res.theme;
        let entries = self.prefix_entries();
        if entries.is_empty() {
            return;
        }
        let kw = entries.iter().map(|(k, _, _)| str_width(k)).max().unwrap_or(1);
        let (ncols, nrows, colw) = self.prefix_grid(entries.len());
        let area = self.main_area();
        let w = ncols * colw + 3;
        let h = nrows + 3;
        if w > area.w || h > area.h {
            return;
        }
        let r = Rect::new(area.right() - w - 1, area.bottom() - h, w, h);
        let title = format!("{} {}", self.res.icons.logo, self.res.keymap.prefix);
        let inner = self.popup(f, r, &title);
        for (i, (k, d, _)) in entries.iter().enumerate() {
            let col = i as u16 / nrows;
            let row = i as u16 % nrows;
            let x = inner.x + col * colw;
            let y = inner.y + row;
            let selected = i == sel;
            if selected {
                f.fill(Rect::new(x.saturating_sub(1), y, colw - 1, 1), Style::new(th.selected_fg, th.selected_bg));
            }
            let (ks, ds) = if selected {
                (Style::new(th.selected_fg, th.selected_bg).bold(), Style::new(th.selected_fg, th.selected_bg).bold())
            } else {
                (Style::new(th.accent, th.menu_bg).bold(), Style::new(th.menu_fg, th.menu_bg))
            };
            f.text(x, y, k, ks, inner.right());
            f.text(x + kw + 1, y, d, ds, inner.right());
        }
        self.footer(f, r, "↑↓←→ choose · ⏎ run · esc cancel");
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
        lines.push((String::new(), "Scroll mode".into()));
        for (k, d) in [
            ("↑↓ / j k", "move"),
            ("PgUp PgDn", "page"),
            ("g / G", "top / bottom"),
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
            ("wheel", "scroll back"),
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
        let x = f.text(inner.x, y, " y ", Style::new(th.selected_fg, th.warning).bold(), inner.right());
        let x = f.text(x + 1, y, "yes", Style::new(th.menu_fg, th.menu_bg), inner.right());
        let x = f.text(x + 3, y, " n ", Style::new(th.selected_fg, th.accent3).bold(), inner.right());
        f.text(x + 1, y, "no", Style::new(th.menu_fg, th.menu_bg), inner.right());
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
