//! Turning client input events into actions or bytes for the active pane.

use std::time::{Duration, Instant};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vi_mode::ViMotion;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::{Click, ClientId, Drag, Mode, Prompt, PromptKind, Server};
use crate::keys::{self, Combo};
use crate::layout::{Axis, PaneId};
use crate::render::Rect;

pub fn handle(srv: &mut Server, client: ClientId, ev: Event) {
    // `LAZY_DEBUG=1 lazy new x` logs every input event to ~/.local/state/lazy/x.log.
    if std::env::var_os("LAZY_DEBUG").is_some() {
        eprintln!("[input] client {client}: {ev:?}");
    }
    // Anything but more resizing needs the panes at their current size.
    if srv.resize_pending && !is_resizing(srv, client, &ev) {
        srv.relayout();
    }
    // The session takes the size of whoever is actively using it.
    let active = match &ev {
        Event::Key(_) | Event::Paste(_) => true,
        Event::Mouse(m) => !matches!(m.kind, MouseEventKind::Moved),
        _ => false,
    };
    if active && srv.owner != Some(client) {
        srv.owner = Some(client);
        if let Some(c) = srv.clients.iter().find(|c| c.id == client) {
            let (w, h) = (c.cols, c.rows);
            srv.resize(w, h);
        }
    }
    match ev {
        Event::Key(k) => {
            if k.kind == KeyEventKind::Release {
                return;
            }
            on_key(srv, client, k);
        }
        Event::Mouse(m) => {
            if srv.cfg.general.mouse {
                on_mouse(srv, client, m);
            }
        }
        Event::Paste(text) => on_paste(srv, client, &text),
        Event::Resize(cols, rows) => {
            if let Some(c) = srv.clients.iter_mut().find(|c| c.id == client) {
                c.cols = cols.max(10);
                c.rows = rows.max(4);
                c.out.redraw();
            }
            // Only the terminal in use decides the size.
            if srv.owner == Some(client) || srv.clients.len() == 1 {
                srv.resize_soon(cols, rows);
            } else {
                srv.dirty = true;
            }
        }
        Event::FocusGained | Event::FocusLost => {
            let gained = matches!(ev, Event::FocusGained);
            if let Some(p) = srv.active_pane() {
                if p.term.mode().contains(TermMode::FOCUS_IN_OUT) {
                    p.write(if gained { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
                }
            }
        }
    }
}

/// Part of a stream of size changes: only the last one matters.
fn is_resizing(srv: &Server, client: ClientId, ev: &Event) -> bool {
    match ev {
        Event::Resize(..) => true,
        Event::Mouse(m) if matches!(m.kind, MouseEventKind::Drag(_)) => {
            srv.owner == Some(client)
                && srv.clients.iter().any(|c| c.id == client && matches!(c.drag, Some(Drag::Divider(_))))
        }
        _ => false,
    }
}

fn on_paste(srv: &mut Server, client: ClientId, text: &str) {
    if foreign(srv, client) {
        return;
    }
    match &mut srv.mode {
        Mode::Prompt(p) => {
            for c in text.chars().filter(|c| !c.is_control()) {
                insert_char(p, c);
            }
            srv.dirty = true;
        }
        Mode::Normal => {
            if let Some(p) = srv.active_pane_mut() {
                p.term.scroll_display(Scroll::Bottom);
                p.term.selection = None;
                let bracketed = p.term.mode().contains(TermMode::BRACKETED_PASTE);
                let mut data = Vec::new();
                if bracketed {
                    data.extend_from_slice(b"\x1b[200~");
                    // Never let pasted text end the bracket early.
                    data.extend_from_slice(text.replace("\x1b[201~", "").as_bytes());
                    data.extend_from_slice(b"\x1b[201~");
                } else {
                    data.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
                }
                p.write(data);
            }
        }
        _ => {}
    }
}

fn send_key_to_pane(srv: &mut Server, k: &KeyEvent) {
    let mut dirty = false;
    if let Some(p) = srv.active_pane_mut() {
        if p.term.grid().display_offset() != 0 {
            p.term.scroll_display(Scroll::Bottom);
            dirty = true;
        }
        if p.term.selection.is_some() {
            p.term.selection = None;
            dirty = true;
        }
        let bytes = keys::encode_key(k, *p.term.mode());
        if !bytes.is_empty() {
            p.write(bytes);
        }
    }
    // Back to the shell: an old search result has nothing to point at.
    srv.search_hit = None;
    srv.dirty |= dirty;
}

/// Another client has a popup or mode open; this client's input should
/// neither answer it nor close it.
fn foreign(srv: &Server, client: ClientId) -> bool {
    !matches!(srv.mode, Mode::Normal) && srv.mode_client.is_some_and(|c| c != client)
}

fn on_key(srv: &mut Server, client: ClientId, k: KeyEvent) {
    if foreign(srv, client) {
        // Keep typing into the pane as usual.
        send_key_to_pane(srv, &k);
        return;
    }
    // In lazy's own popups Backspace goes back like Esc.
    let k = if k.code == KeyCode::Backspace && !matches!(srv.mode, Mode::Normal | Mode::Prompt(_)) {
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
    } else {
        k
    };
    let combo = Combo::from_event(&k);
    let mode = std::mem::replace(&mut srv.mode, Mode::Normal);
    let was_dirty = std::mem::replace(&mut srv.dirty, true);
    match mode {
        Mode::Normal => {
            // Looking back with the wheel: / and ? search instead of typing.
            let scrolled = srv.active_pane().is_some_and(|p| p.term.grid().display_offset() > 0);
            if scrolled && combo.mods.is_empty() && matches!(combo.code, KeyCode::Char('/' | '?')) {
                srv.open_search(client, combo.code == KeyCode::Char('/'), true);
                return;
            }
            let km = &srv.res.keymap;
            if km.direct {
                if let Some(a) = km.lookup(&combo) {
                    srv.act(client, a);
                    return;
                }
            } else if combo == km.prefix {
                srv.mode = Mode::Prefix { sel: 0 };
                srv.mode_client = Some(client);
                return;
            }
            if km.search == Some(combo) {
                srv.open_search(client, true, true);
                return;
            }
            // Typing changes nothing by itself, but keep what still waits to be drawn.
            srv.dirty = was_dirty;
            send_key_to_pane(srv, &k);
        }
        Mode::Prefix { sel } => {
            if k.code == KeyCode::Esc {
                return;
            }
            // With the popup open, arrows pick an entry and Enter runs it.
            if srv.cfg.ui.hints_popup && k.modifiers.is_empty() {
                let entries = srv.prefix_entries();
                let n = entries.len().max(1);
                let rows = srv.prefix_layout().map(|(_, _, r)| r).unwrap_or(n).max(1);
                let moved = match k.code {
                    KeyCode::Up => Some((sel + n - 1) % n),
                    KeyCode::Down => Some((sel + 1) % n),
                    KeyCode::Left => Some(if sel >= rows { sel - rows } else { (sel + n - 1) % n }),
                    KeyCode::Right => Some(if sel + rows < n { sel + rows } else { (sel + 1) % n }),
                    _ => None,
                };
                if let Some(sel) = moved {
                    srv.mode = Mode::Prefix { sel };
                    return;
                }
                if k.code == KeyCode::Enter {
                    if let Some(e) = entries.get(sel) {
                        srv.act(client, e.2);
                    }
                    return;
                }
            }
            match srv.res.keymap.lookup(&combo) {
                Some(a) => srv.act(client, a),
                None => srv.toast(format!("{combo} isn't bound — press {} ? for all keys", srv.res.keymap.prefix)),
            }
        }
        Mode::PickPane { sel } => {
            use crate::layout::{Dir, neighbour};
            let tab = srv.tab();
            let rects = srv.visible_rects(tab);
            let order: Vec<PaneId> = rects.iter().map(|(id, _)| *id).collect();
            let dir = match k.code {
                KeyCode::Left | KeyCode::Char('h') => Some(Dir::Left),
                KeyCode::Right | KeyCode::Char('l') => Some(Dir::Right),
                KeyCode::Up | KeyCode::Char('k') => Some(Dir::Up),
                KeyCode::Down | KeyCode::Char('j') => Some(Dir::Down),
                _ => None,
            };
            if let Some(d) = dir {
                let next = neighbour(&rects, sel, d, &tab.recent).unwrap_or(sel);
                srv.mode = Mode::PickPane { sel: next };
                return;
            }
            match k.code {
                KeyCode::Tab => {
                    let i = order.iter().position(|p| *p == sel).unwrap_or(0);
                    srv.mode = Mode::PickPane { sel: order[(i + 1) % order.len()] };
                }
                KeyCode::BackTab => {
                    let i = order.iter().position(|p| *p == sel).unwrap_or(0);
                    srv.mode = Mode::PickPane { sel: order[(i + order.len() - 1) % order.len()] };
                }
                KeyCode::Enter | KeyCode::Char(' ') => srv.focus_pane(sel),
                KeyCode::Char(c @ '1'..='9') => {
                    if let Some(id) = order.get(c as usize - '1' as usize) {
                        srv.focus_pane(*id);
                    } else {
                        srv.mode = Mode::PickPane { sel };
                    }
                }
                KeyCode::Esc | KeyCode::Char('q') => {}
                _ => srv.mode = Mode::PickPane { sel },
            }
        }
        Mode::PickTab { sel } => {
            let n = srv.tabs.len().max(1);
            match k.code {
                KeyCode::Up | KeyCode::Left | KeyCode::Char('k') | KeyCode::Char('h') | KeyCode::BackTab => {
                    srv.mode = Mode::PickTab { sel: (sel + n - 1) % n }
                }
                KeyCode::Down | KeyCode::Right | KeyCode::Char('j') | KeyCode::Char('l') | KeyCode::Tab => {
                    srv.mode = Mode::PickTab { sel: (sel + 1) % n }
                }
                KeyCode::Enter | KeyCode::Char(' ') => srv.switch_tab(sel),
                KeyCode::Char(c @ '1'..='9') => {
                    let i = c as usize - '1' as usize;
                    if i < srv.tabs.len() {
                        srv.switch_tab(i);
                    } else {
                        srv.mode = Mode::PickTab { sel };
                    }
                }
                KeyCode::Esc | KeyCode::Char('q') => {}
                _ => srv.mode = Mode::PickTab { sel },
            }
        }
        Mode::Resize => {
            use crate::layout::Dir;
            let dir = match k.code {
                KeyCode::Left | KeyCode::Char('h') => Some(Dir::Left),
                KeyCode::Right | KeyCode::Char('l') => Some(Dir::Right),
                KeyCode::Up | KeyCode::Char('k') => Some(Dir::Up),
                KeyCode::Down | KeyCode::Char('j') => Some(Dir::Down),
                _ => None,
            };
            srv.mode = Mode::Resize;
            match (dir, k.code) {
                (Some(d), _) => srv.resize_active(d),
                (None, KeyCode::Char('=')) => {
                    srv.tab_mut().root.equalize();
                    srv.relayout();
                }
                (None, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) => srv.mode = Mode::Normal,
                _ => {}
            }
        }
        Mode::Scroll => {
            srv.mode = Mode::Scroll;
            scroll_key(srv, client, &k);
        }
        Mode::Prompt(mut p) => match k.code {
            // Leaving a search box goes back to scrolling.
            KeyCode::Esc if matches!(p.kind, PromptKind::Search { direct: true, .. }) => srv.cancel_search(),
            KeyCode::Esc if matches!(p.kind, PromptKind::Search { .. }) => srv.mode = Mode::Scroll,
            KeyCode::Esc => {}
            KeyCode::Enter => {
                if let Err(e) = srv.submit_prompt(client, &p) {
                    p.error = Some(e);
                    srv.mode = Mode::Prompt(p);
                }
            }
            _ => {
                edit_prompt(&mut p, &k);
                p.error = None;
                srv.mode = Mode::Prompt(p);
            }
        },
        Mode::Confirm(c) => match k.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => srv.confirm(c.kind),
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {}
            _ => srv.mode = Mode::Confirm(c),
        },
        Mode::Picker(mut p) => {
            let n = p.sessions.len() + 1;
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    p.selected = (p.selected + n - 1) % n;
                    srv.mode = Mode::Picker(p);
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                    p.selected = (p.selected + 1) % n;
                    srv.mode = Mode::Picker(p);
                }
                KeyCode::Char('n') => open_new_session_prompt(srv),
                KeyCode::Enter => {
                    if p.selected == 0 {
                        open_new_session_prompt(srv);
                    } else {
                        let name = p.sessions[p.selected - 1].name.clone();
                        srv.switch_client(client, name);
                    }
                }
                _ => srv.mode = Mode::Picker(p),
            }
        }
        Mode::Help { scroll } => match k.code {
            KeyCode::Up | KeyCode::Char('k') => srv.mode = Mode::Help { scroll: scroll.saturating_sub(1) },
            KeyCode::Down | KeyCode::Char('j') => srv.mode = Mode::Help { scroll: scroll + 1 },
            KeyCode::PageUp => srv.mode = Mode::Help { scroll: scroll.saturating_sub(10) },
            KeyCode::PageDown | KeyCode::Char(' ') => srv.mode = Mode::Help { scroll: scroll + 10 },
            _ => {}
        },
    }
}

fn open_new_session_prompt(srv: &mut Server) {
    let mut taken: Vec<String> = crate::session::list_except(Some(&srv.name)).into_iter().map(|s| s.name).collect();
    taken.push(srv.name.clone());
    let name = crate::session::suggest_name(&taken, &srv.cfg.session_names());
    srv.mode = Mode::Prompt(Prompt {
        kind: PromptKind::NewSession,
        title: "New session name".into(),
        cursor: name.chars().count(),
        input: name,
        error: None,
    });
}

fn insert_char(p: &mut Prompt, c: char) {
    if p.input.chars().count() >= 64 {
        return;
    }
    let byte = p.input.char_indices().nth(p.cursor).map(|(i, _)| i).unwrap_or(p.input.len());
    p.input.insert(byte, c);
    p.cursor += 1;
}

fn edit_prompt(p: &mut Prompt, k: &KeyEvent) {
    let len = p.input.chars().count();
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Char('u') if ctrl => {
            p.input.clear();
            p.cursor = 0;
        }
        KeyCode::Char('a') if ctrl => p.cursor = 0,
        KeyCode::Char('e') if ctrl => p.cursor = len,
        KeyCode::Char(c) if !ctrl => insert_char(p, c),
        KeyCode::Backspace => {
            if p.cursor > 0 {
                let byte = p.input.char_indices().nth(p.cursor - 1).map(|(i, _)| i).unwrap();
                p.input.remove(byte);
                p.cursor -= 1;
            }
        }
        KeyCode::Delete => {
            if p.cursor < len {
                let byte = p.input.char_indices().nth(p.cursor).map(|(i, _)| i).unwrap();
                p.input.remove(byte);
            }
        }
        KeyCode::Left => p.cursor = p.cursor.saturating_sub(1),
        KeyCode::Right => p.cursor = (p.cursor + 1).min(len),
        KeyCode::Home => p.cursor = 0,
        KeyCode::End => p.cursor = len,
        _ => {}
    }
}

fn scroll_key(srv: &mut Server, client: ClientId, k: &KeyEvent) {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Char(c @ ('/' | '?')) => {
            srv.open_search(client, c == '/', false);
            return;
        }
        _ if srv.res.keymap.search == Some(Combo::from_event(k)) => {
            srv.open_search(client, true, false);
            return;
        }
        KeyCode::Char(c @ ('n' | 'N')) => {
            if srv.search.is_none() {
                srv.toast("search first with /");
            } else if !srv.search_step(c == 'N') {
                srv.toast("no more matches");
            }
            return;
        }
        _ => {}
    }
    let Some(p) = srv.active_pane_mut() else { return };
    let rows = p.term.screen_lines() as i32;
    let t = &mut p.term;
    let motion = |t: &mut alacritty_terminal::Term<super::pane::Listener>, m: ViMotion| {
        t.vi_motion(m);
        let point = t.vi_mode_cursor.point;
        t.scroll_to_point(point);
    };
    let mut copy = None;
    let mut exit = false;
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => exit = true,
        KeyCode::Char('c') if ctrl => exit = true,
        KeyCode::Up | KeyCode::Char('k') => motion(t, ViMotion::Up),
        KeyCode::Down | KeyCode::Char('j') => motion(t, ViMotion::Down),
        KeyCode::Left | KeyCode::Char('h') => motion(t, ViMotion::Left),
        KeyCode::Right | KeyCode::Char('l') => motion(t, ViMotion::Right),
        KeyCode::Char('b') if ctrl => t.scroll_display(Scroll::PageUp),
        KeyCode::Char('f') if ctrl => t.scroll_display(Scroll::PageDown),
        KeyCode::Char('u') if ctrl => t.scroll_display(Scroll::Delta(rows / 2)),
        KeyCode::Char('d') if ctrl => t.scroll_display(Scroll::Delta(-rows / 2)),
        KeyCode::PageUp => t.scroll_display(Scroll::PageUp),
        KeyCode::PageDown => t.scroll_display(Scroll::PageDown),
        KeyCode::Char('g') | KeyCode::Home => {
            t.scroll_display(Scroll::Top);
            let top = t.topmost_line();
            t.vi_goto_point(Point::new(top, Column(0)));
        }
        KeyCode::Char('G') | KeyCode::End => {
            t.scroll_display(Scroll::Bottom);
            let bottom = t.bottommost_line();
            t.vi_goto_point(Point::new(bottom, Column(0)));
        }
        KeyCode::Char('0') => motion(t, ViMotion::First),
        KeyCode::Char('^') => motion(t, ViMotion::FirstOccupied),
        KeyCode::Char('$') => motion(t, ViMotion::Last),
        KeyCode::Char('w') => motion(t, ViMotion::SemanticRight),
        KeyCode::Char('b') => motion(t, ViMotion::SemanticLeft),
        KeyCode::Char('e') => motion(t, ViMotion::SemanticRightEnd),
        KeyCode::Char('H') => motion(t, ViMotion::High),
        KeyCode::Char('M') => motion(t, ViMotion::Middle),
        KeyCode::Char('L') => motion(t, ViMotion::Low),
        KeyCode::Char('v') if ctrl => toggle_sel(t, SelectionType::Block),
        KeyCode::Char('v') | KeyCode::Char(' ') => toggle_sel(t, SelectionType::Simple),
        KeyCode::Char('V') => toggle_sel(t, SelectionType::Lines),
        KeyCode::Char('y') | KeyCode::Enter => {
            copy = t.selection_to_string();
            exit = copy.is_some() || k.code == KeyCode::Enter;
        }
        _ => {}
    }
    if let Some(text) = copy.filter(|s| !s.is_empty()) {
        let n = text.chars().count();
        srv.copy_to_clipboard(&text, Some(client));
        srv.toast(format!("copied {n} characters ✿"));
    }
    if exit {
        srv.exit_scroll();
    }
    srv.dirty = true;
}

fn toggle_sel(t: &mut alacritty_terminal::Term<super::pane::Listener>, ty: SelectionType) {
    match &t.selection {
        Some(s) if s.ty == ty => t.selection = None,
        _ => {
            let p = t.vi_mode_cursor.point;
            t.selection = Some(Selection::new(ty, p, Side::Left));
            if let Some(s) = t.selection.as_mut() {
                s.update(p, Side::Right);
            }
        }
    }
}

// ───────────────────────────── mouse ─────────────────────────────

fn pane_at(srv: &Server, x: u16, y: u16) -> Option<(PaneId, Rect)> {
    let tab = srv.tab();
    srv.visible_rects(tab).into_iter().map(|(id, r)| (id, srv.inner(r))).find(|(_, r)| r.contains(x, y))
}

fn grid_point(srv: &Server, id: PaneId, inner: Rect, x: u16, y: u16) -> Point {
    let p = &srv.panes[&id];
    let off = p.term.grid().display_offset() as i32;
    // max() keeps the bounds ordered even for a pane squeezed to nothing.
    let cx = x.clamp(inner.x, inner.right().saturating_sub(1).max(inner.x)) - inner.x;
    let cy = y.clamp(inner.y, inner.bottom().saturating_sub(1).max(inner.y)) - inner.y;
    Point::new(Line(cy as i32 - off), Column(cx as usize))
}

fn on_mouse(srv: &mut Server, client: ClientId, m: MouseEvent) {
    let (x, y) = (m.column, m.row);
    if foreign(srv, client) {
        return;
    }

    // Popups own the screen while open.
    match srv.mode.clone() {
        Mode::Normal | Mode::Scroll | Mode::Resize => {}
        Mode::Help { scroll } => {
            srv.mode = match m.kind {
                MouseEventKind::ScrollDown => Mode::Help { scroll: scroll + 3 },
                MouseEventKind::ScrollUp => Mode::Help { scroll: scroll.saturating_sub(3) },
                MouseEventKind::Down(_) => Mode::Normal,
                _ => return,
            };
            srv.dirty = true;
            return;
        }
        Mode::Prefix { sel } => {
            let Some((popup, items, _)) = srv.prefix_layout() else { return };
            let hit = items.iter().position(|r| r.contains(x, y));
            match (m.kind, hit) {
                (MouseEventKind::Moved | MouseEventKind::Drag(_), Some(i)) if i != sel => {
                    srv.mode = Mode::Prefix { sel: i };
                }
                (MouseEventKind::Down(MouseButton::Left), Some(i)) => {
                    let a = srv.prefix_entries()[i].2;
                    srv.mode = Mode::Normal;
                    srv.act(client, a);
                }
                (MouseEventKind::Down(_), None) if !popup.contains(x, y) => srv.mode = Mode::Normal,
                _ => return,
            }
            srv.dirty = true;
            return;
        }
        Mode::PickTab { sel } => {
            let Some((popup, rows)) = srv.tab_picker_layout() else { return };
            let start = sel.saturating_sub(rows.len().saturating_sub(1));
            let hit = rows.iter().position(|r| r.contains(x, y)).map(|i| start + i).filter(|i| *i < srv.tabs.len());
            match (m.kind, hit) {
                (MouseEventKind::Moved | MouseEventKind::Drag(_), Some(i)) if i != sel => {
                    srv.mode = Mode::PickTab { sel: i }
                }
                (MouseEventKind::Down(MouseButton::Left), Some(i)) => {
                    srv.mode = Mode::Normal;
                    srv.switch_tab(i);
                }
                (MouseEventKind::Down(_), None) if !popup.contains(x, y) => srv.mode = Mode::Normal,
                _ => return,
            }
            srv.dirty = true;
            return;
        }
        Mode::Confirm(_) | Mode::Picker(_) => {
            use super::PopupHit;
            let hit = srv.popup_hits.borrow().iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h);
            let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
            match (m.kind, hit) {
                (MouseEventKind::Down(MouseButton::Left), Some(PopupHit::Yes)) => {
                    on_key(srv, client, key(KeyCode::Char('y')))
                }
                (MouseEventKind::Down(MouseButton::Left), Some(PopupHit::No)) => {
                    on_key(srv, client, key(KeyCode::Char('n')))
                }
                (MouseEventKind::Moved | MouseEventKind::Down(MouseButton::Left), Some(PopupHit::Item(i))) => {
                    if let Mode::Picker(p) = &mut srv.mode {
                        p.selected = i;
                    }
                    srv.dirty = true;
                    if matches!(m.kind, MouseEventKind::Down(_)) {
                        on_key(srv, client, key(KeyCode::Enter));
                    }
                }
                _ => {}
            }
            return;
        }
        Mode::PickPane { sel } => {
            let hit = pane_at(srv, x, y).map(|(id, _)| id);
            match (m.kind, hit) {
                (MouseEventKind::Moved | MouseEventKind::Drag(_), Some(id)) if id != sel => {
                    srv.mode = Mode::PickPane { sel: id }
                }
                (MouseEventKind::Down(MouseButton::Left), Some(id)) => {
                    srv.mode = Mode::Normal;
                    srv.focus_pane(id);
                }
                (MouseEventKind::Down(_), None) => srv.mode = Mode::Normal,
                _ => return,
            }
            srv.dirty = true;
            return;
        }
        _ => return,
    }

    // Status bar: click a tab.
    if Some(y) == srv.status_row() {
        if let MouseEventKind::Down(MouseButton::Left) = m.kind {
            if let Some(&(_, _, i)) = srv.tab_hits.iter().find(|(x0, x1, _)| x >= *x0 && x < *x1) {
                if i == super::MENU_HIT {
                    // The logo and the hint open the menu.
                    srv.mode = Mode::Prefix { sel: 0 };
                    srv.mode_client = Some(client);
                    srv.dirty = true;
                } else {
                    srv.switch_tab(i);
                }
            }
        }
        return;
    }

    // A new press means the last drag is over, even if its release got lost.
    if let (MouseEventKind::Down(_), Some(c)) = (m.kind, srv.client_mut(client)) {
        c.drag = None;
    }

    // Is this terminal dragging something?
    if let Some(drag) = srv.client_mut(client).and_then(|c| c.drag.clone()) {
        match m.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                match drag {
                    Drag::Divider(d) => drag_divider(srv, &d, x, y),
                    Drag::Select(id) => {
                        let tab = srv.tab();
                        if let Some((_, r)) = srv.visible_rects(tab).into_iter().find(|(p, _)| *p == id) {
                            let inner = srv.inner(r);
                            let pt = grid_point(srv, id, inner, x, y);
                            if let Some(p) = srv.panes.get_mut(&id) {
                                if y < inner.y {
                                    p.term.scroll_display(Scroll::Delta(1));
                                } else if y >= inner.bottom() {
                                    p.term.scroll_display(Scroll::Delta(-1));
                                }
                                if let Some(sel) = p.term.selection.as_mut() {
                                    sel.update(pt, Side::Right);
                                }
                            }
                        }
                    }
                }
                srv.dirty = true;
                return;
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(c) = srv.client_mut(client) {
                    c.drag = None;
                }
                if let Drag::Select(id) = drag {
                    let text = srv.panes.get(&id).and_then(|p| p.term.selection_to_string()).unwrap_or_default();
                    if !text.is_empty() && srv.cfg.general.copy_on_select {
                        let n = text.chars().count();
                        srv.copy_to_clipboard(&text, Some(client));
                        srv.toast(format!("copied {n} characters ✿"));
                    }
                }
                srv.dirty = true;
                return;
            }
            _ => {}
        }
    }

    // Press on a divider starts a resize drag.
    if let MouseEventKind::Down(MouseButton::Left) = m.kind {
        if let Some(d) = divider_at(srv, x, y) {
            if let Some(c) = srv.client_mut(client) {
                c.drag = Some(Drag::Divider(d));
            }
            return;
        }
    }

    let Some((id, inner)) = pane_at(srv, x, y) else { return };
    let (px, py) = (x - inner.x, y - inner.y);
    let force_select = m.modifiers.contains(KeyModifiers::SHIFT);

    if let MouseEventKind::Down(_) = m.kind {
        if srv.tab().active != id {
            srv.focus_pane(id);
        }
    }

    let mode = *srv.panes[&id].term.mode();
    let wants_mouse = mode.intersects(TermMode::MOUSE_MODE) && !force_select;

    match m.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            let up = matches!(m.kind, MouseEventKind::ScrollUp);
            let p = srv.panes.get_mut(&id).unwrap();
            if wants_mouse {
                if let Some(b) = keys::encode_mouse(&m, px, py, mode) {
                    p.write(b);
                }
            } else if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
                let key = KeyEvent::new(if up { KeyCode::Up } else { KeyCode::Down }, KeyModifiers::NONE);
                let mut bytes = Vec::new();
                for _ in 0..3 {
                    bytes.extend(keys::encode_key(&key, mode));
                }
                p.write(bytes);
            } else {
                p.term.scroll_display(Scroll::Delta(if up { 3 } else { -3 }));
                srv.dirty = true;
            }
        }
        _ if wants_mouse => {
            if let Some(b) = keys::encode_mouse(&m, px, py, mode) {
                srv.panes[&id].write(b);
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            // Count clicks for word / line selection.
            let now = Instant::now();
            let mut clicks = 1;
            for c in &mut srv.clients {
                if c.id == client {
                    if let Some(l) = c.last_click {
                        if now - l.at < Duration::from_millis(400) && l.pane == id && l.pos == (x, y) {
                            clicks = l.count % 3 + 1;
                        }
                    }
                    c.last_click = Some(Click { at: now, pane: id, pos: (x, y), count: clicks });
                    c.drag = Some(Drag::Select(id));
                } else if matches!(&c.drag, Some(Drag::Select(p)) if *p == id) {
                    // A pane has one selection; this one replaces theirs.
                    c.drag = None;
                }
            }
            let pt = grid_point(srv, id, inner, x, y);
            let p = srv.panes.get_mut(&id).unwrap();
            let ty = match clicks {
                2 => SelectionType::Semantic,
                3 => SelectionType::Lines,
                _ => SelectionType::Simple,
            };
            let mut sel = Selection::new(ty, pt, Side::Left);
            if clicks > 1 {
                sel.update(pt, Side::Right);
            }
            p.term.selection = Some(sel);
            srv.dirty = true;
        }
        MouseEventKind::Down(MouseButton::Middle) => {
            let _ = client;
        }
        _ => {}
    }
}

fn divider_at(srv: &Server, x: u16, y: u16) -> Option<crate::layout::Divider> {
    let tab = srv.tab();
    if tab.zoomed {
        return None;
    }
    let framed = srv.framed();
    let gap = if framed { 0 } else { 1 };
    tab.root.dividers(srv.main_area(), gap).into_iter().find(|d| {
        let near = |v: u16| if framed { v + 1 == d.pos || v == d.pos } else { v == d.pos };
        match d.axis {
            Axis::LeftRight => near(x) && y >= d.area.y && y < d.area.bottom(),
            Axis::TopBottom => near(y) && x >= d.area.x && x < d.area.right(),
        }
    })
}

fn drag_divider(srv: &mut Server, d: &crate::layout::Divider, x: u16, y: u16) {
    let framed = srv.framed();
    let gap = if framed { 0.0 } else { 1.0 };
    let ratio = match d.axis {
        Axis::LeftRight => (x.saturating_sub(d.area.x) as f32) / (d.area.w as f32 - gap).max(1.0),
        Axis::TopBottom => (y.saturating_sub(d.area.y) as f32) / (d.area.h as f32 - gap).max(1.0),
    };
    if let Some(crate::layout::Node::Split { ratio: r, .. }) = srv.tab_mut().root.node_at_mut(&d.path) {
        *r = ratio.clamp(0.1, 0.9);
    }
    srv.relayout_soon();
}
