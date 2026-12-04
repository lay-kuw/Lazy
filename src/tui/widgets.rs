//! Small drawing helpers for the menus.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::{Config, Resolved};
use crate::ipc::SessionInfo;
use crate::layout::draw_separators;
use crate::render::{Cursor, CursorShape, Frame, Rect, Style, char_width, str_width, truncate};

pub struct TextInput {
    pub text: String,
    /// Cursor position in chars.
    pub cursor: usize,
}

impl TextInput {
    pub fn new(s: &str) -> TextInput {
        TextInput { text: s.to_string(), cursor: s.chars().count() }
    }

    fn byte(&self, char_idx: usize) -> usize {
        self.text.char_indices().nth(char_idx).map(|(i, _)| i).unwrap_or(self.text.len())
    }

    pub fn insert(&mut self, c: char) {
        if self.text.chars().count() >= 256 {
            return;
        }
        let b = self.byte(self.cursor);
        self.text.insert(b, c);
        self.cursor += 1;
    }

    pub fn key(&mut self, k: &KeyEvent) {
        let len = self.text.chars().count();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = len,
            KeyCode::Char('w') if ctrl => {
                // Delete the word before the cursor.
                let chars: Vec<char> = self.text.chars().collect();
                let mut i = self.cursor;
                while i > 0 && chars[i - 1] == ' ' {
                    i -= 1;
                }
                while i > 0 && chars[i - 1] != ' ' && chars[i - 1] != '/' {
                    i -= 1;
                }
                let (a, b) = (self.byte(i), self.byte(self.cursor));
                self.text.replace_range(a..b, "");
                self.cursor = i;
            }
            KeyCode::Char(c) if !ctrl => self.insert(c),
            KeyCode::Backspace if self.cursor > 0 => {
                let b = self.byte(self.cursor - 1);
                self.text.remove(b);
                self.cursor -= 1;
            }
            KeyCode::Delete if self.cursor < len => {
                let b = self.byte(self.cursor);
                self.text.remove(b);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => {}
        }
    }
}

/// The key hint line at the very bottom of the screen.
/// Draws the hint line; returns where each hint is, for mouse clicks.
pub fn hint_bar(
    f: &mut Frame,
    res: &Resolved,
    hints: &[(&str, &str)],
    message: Option<(&str, bool)>,
) -> Vec<(Rect, String)> {
    let th = &res.theme;
    let y = f.h.saturating_sub(1);
    f.fill(Rect::new(0, y, f.w, 1), Style::new(th.status_fg, th.status_bg));
    // A message that doesn't fit next to the hints gets the line to itself
    // (the next key brings them back).
    let room: u16 = hints.iter().map(|(k, d)| str_width(k) + str_width(d) + 5).sum();
    let hints = if message.is_some_and(|(m, _)| room + str_width(m) + 3 > f.w) { &[] } else { hints };
    let mut x = 1;
    let mut hits = Vec::new();
    for (k, d) in hints {
        let x0 = x;
        let kx = f.text(x, y, &format!(" {k} "), Style::new(th.selected_fg, th.accent).bold(), f.w);
        x = f.text(kx + 1, y, d, Style::new(th.muted, th.status_bg), f.w) + 2;
        hits.push((Rect::new(x0, y, x.saturating_sub(x0 + 1), 1), k.to_string()));
    }
    if let Some((m, err)) = message {
        let color = if err { th.warning } else { th.accent3 };
        let m = truncate(m, f.w.saturating_sub(x + 2));
        let w = str_width(&m);
        if x + w + 2 <= f.w {
            f.text(f.w - w - 1, y, &m, Style::new(color, th.status_bg).bold(), f.w);
        }
    }
    hits
}

#[allow(clippy::too_many_arguments)]
pub fn menu_item(f: &mut Frame, res: &Resolved, r: Rect, icon: &str, label: &str, key: &str, sel: bool, dim: bool) {
    let th = &res.theme;
    let base = if sel {
        Style::new(th.selected_fg, th.selected_bg)
    } else if dim {
        Style::new(th.muted, th.menu_bg)
    } else {
        Style::new(th.menu_fg, th.menu_bg)
    };
    f.fill(r, base);
    let ptr = if sel { res.icons.pointer } else { " " };
    let x = f.text(r.x + 1, r.y, ptr, base.bold(), r.right());
    let icon_style = if sel { base } else { Style::new(th.accent, th.menu_bg) };
    let x = f.text(x + 1, r.y, icon, icon_style, r.right());
    f.text(x + 2, r.y, label, if sel { base.bold() } else { base }, r.right());
    let ks = if sel { base } else { Style::new(th.muted, th.menu_bg) };
    f.text(r.right().saturating_sub(2), r.y, key, ks, r.right());
}

pub fn session_row(f: &mut Frame, res: &Resolved, r: Rect, s: &SessionInfo, sel: bool) {
    let th = &res.theme;
    let base = if sel { Style::new(th.selected_fg, th.selected_bg) } else { Style::new(th.menu_fg, th.menu_bg) };
    f.fill(r, base);
    let (dot, status, dot_color) = if s.clients > 0 {
        (res.icons.dot_on, "attached", th.accent3)
    } else {
        (res.icons.dot_off, "detached", th.muted)
    };
    let ptr = if sel { res.icons.pointer } else { " " };
    let x = f.text(r.x + 1, r.y, ptr, base.bold(), r.right());
    let ds = if sel { base } else { Style::new(dot_color, th.menu_bg) };
    let x = f.text(x + 1, r.y, dot, ds, r.right());
    let name = truncate(&s.name, 19);
    f.text(x + 1, r.y, &name, base.bold(), r.right());
    let sx = r.x + 4 + 21;
    let ss = if sel { base } else { Style::new(dot_color, th.menu_bg) };
    f.text(sx, r.y, status, ss, r.right());
    let when = if s.last_attached == 0 {
        "never".to_string()
    } else {
        crate::sys::strftime(s.last_attached, "%Y-%m-%d %H:%M")
    };
    let ms = if sel { base } else { Style::new(th.muted, th.menu_bg) };
    f.text(sx + 10, r.y, &when, ms, r.right());
}

pub fn input_field(
    f: &mut Frame,
    res: &Resolved,
    r: Rect,
    input: &TextInput,
    focused: bool,
    placeholder: &str,
) -> Option<Cursor> {
    let th = &res.theme;
    let bg = if focused { th.border_inactive } else { th.menu_bg };
    f.fill(r, Style::new(th.menu_fg, bg));
    if !focused {
        // Subtle underline so empty fields are still visible.
        f.fill(r, Style::new(th.border_inactive, bg).with(crate::render::attr::UNDERLINE));
    }
    let avail = r.w.saturating_sub(2);
    let under = if focused { 0 } else { crate::render::attr::UNDERLINE };
    if input.text.is_empty() {
        f.text(r.x + 1, r.y, placeholder, Style::new(th.muted, bg).with(under), r.right());
    }
    let before: String = input.text.chars().take(input.cursor).collect();
    let bw = str_width(&before);
    let skip = bw.saturating_sub(avail.saturating_sub(1));
    let mut acc = 0;
    let shown: String = input
        .text
        .chars()
        .skip_while(|c| {
            let s = acc < skip;
            acc += char_width(*c);
            s
        })
        .collect();
    if !input.text.is_empty() {
        f.text(r.x + 1, r.y, &shown, Style::new(th.fg, bg).with(under), r.right());
    }
    focused.then(|| Cursor { x: (r.x + 1 + bw - skip.min(bw)).min(r.right() - 1), y: r.y, shape: CursorShape::Bar })
}

pub fn setting_row(f: &mut Frame, res: &Resolved, r: Rect, label: &str, value: &str, sel: bool, disabled: bool) {
    setting_row_at(f, res, r, label, value, sel, disabled, 22)
}

/// A settings row whose value starts `col` cells from the left.
#[allow(clippy::too_many_arguments)]
pub fn setting_row_at(
    f: &mut Frame,
    res: &Resolved,
    r: Rect,
    label: &str,
    value: &str,
    sel: bool,
    disabled: bool,
    col: u16,
) {
    let th = &res.theme;
    let base = if sel {
        Style::new(th.selected_fg, th.selected_bg)
    } else if disabled {
        Style::new(th.muted, th.menu_bg)
    } else {
        Style::new(th.menu_fg, th.menu_bg)
    };
    f.fill(r, base);
    let ptr = if sel { res.icons.pointer } else { " " };
    f.text(r.x + 1, r.y, ptr, base.bold(), r.right());
    f.text(r.x + 3, r.y, label, base, r.right());
    let vs = if sel || disabled { base.bold() } else { Style::new(th.accent, th.menu_bg).bold() };
    f.text(r.x + col, r.y, value, vs, r.right());
}

/// Layout cards with a little preview each; scrolls to keep `sel` visible.
pub fn layout_picker(
    f: &mut Frame,
    res: &Resolved,
    cfg: &Config,
    r: Rect,
    names: &[String],
    sel: usize,
    focused: bool,
) -> Vec<(Rect, usize)> {
    let th = &res.theme;
    let mut hits = Vec::new();
    let card_w: u16 = 14;
    let gap: u16 = 2;
    let per = ((r.w + gap) / (card_w + gap)).max(1) as usize;
    let start = if sel >= per { sel + 1 - per } else { 0 };
    // Center the visible cards in the row.
    let shown = per.min(names.len()) as u16;
    let total = shown * card_w + shown.saturating_sub(1) * gap;
    let x0 = r.x + r.w.saturating_sub(total) / 2;
    for (slot, i) in (start..names.len()).take(per).enumerate() {
        let x = x0 + slot as u16 * (card_w + gap);
        hits.push((Rect::new(x, r.y, card_w, 7), i));
        let is_sel = i == sel;
        let color = if is_sel { if focused { th.accent } else { th.accent2 } } else { th.border_inactive };
        if let Some(l) = cfg.find_layout(&names[i]) {
            l.preview(f, Rect::new(x, r.y, card_w, 6), &res.border, Style::new(color, th.menu_bg));
        }
        let label = truncate(&names[i], card_w);
        let lx = x + (card_w.saturating_sub(str_width(&label))) / 2;
        let ls = if is_sel { Style::new(th.selected_fg, color).bold() } else { Style::new(th.muted, th.menu_bg) };
        f.text(lx, r.y + 6, &label, ls, x + card_w);
        if is_sel {
            let d = crate::layout::describe_builtin(&names[i]);
            let dx = r.x + r.w.saturating_sub(str_width(d)) / 2;
            f.text(dx, r.y + 7, d, Style::new(th.muted, th.menu_bg), r.right());
        }
    }
    if start > 0 {
        f.text(x0.saturating_sub(2), r.y + 2, "‹", Style::new(th.accent, th.menu_bg), r.right());
    }
    if start + per < names.len() {
        f.text(x0 + total + 1, r.y + 2, "›", Style::new(th.accent, th.menu_bg), r.right() + 1);
    }
    hits
}

/// A card's frame: the accent color, or the gradient for colorful themes.
pub fn card_box(f: &mut Frame, res: &Resolved, r: Rect) {
    let th = &res.theme;
    f.draw_box(r, &res.border, Style::new(th.accent, th.menu_bg));
    if th.colorful {
        let (w, h) = (f.w, f.h);
        f.paint_box(r, |x, y| th.gradient(x, y, w, h));
    }
}

/// A miniature lazy screen showing the theme, borders, icons and bar.
pub fn preview(f: &mut Frame, res: &Resolved, cfg: &Config, r: Rect) {
    let th = &res.theme;
    let ic = &res.icons;
    if r.w < 30 || r.h < 5 {
        return;
    }
    // Pretend terminal background.
    f.fill(r, Style::new(crate::render::Color::Default, crate::render::Color::Default));
    let bar_top = cfg.status_bar.position == "top";
    let show_bar = cfg.status_bar.show;
    let main = if !show_bar {
        r
    } else if bar_top {
        Rect::new(r.x, r.y + 1, r.w, r.h - 1)
    } else {
        Rect::new(r.x, r.y, r.w, r.h - 1)
    };
    let left_w = main.w / 2;
    let b = res.border;
    let text = Style::fg(crate::render::Color::Default);
    if cfg.ui.pane_frames {
        let a = Rect::new(main.x, main.y, left_w, main.h);
        let c = Rect::new(main.x + left_w, main.y, main.w - left_w, main.h);
        f.draw_box(a, &b, Style::fg(th.border_active));
        f.draw_box(c, &b, Style::fg(th.border_inactive));
        // Colorful themes: the same gradient frames as in a session, swept
        // over this little screen.
        let g = |x: u16, y: u16| th.gradient(x - r.x, y - r.y, r.w, r.h);
        if th.colorful {
            f.paint_box(a, g);
            f.paint_box(c, |x, y| th.dimmed(g(x, y)));
        }
        let badge = if th.colorful { g(a.x + 2, a.y) } else { th.border_active };
        let icon = |i: usize| ic.pane_icons.get(i).copied().unwrap_or("·");
        f.text(a.x + 2, a.y, &format!(" {} ", icon(0)), Style::new(th.tab_active_fg, badge).bold(), a.right() - 1);
        f.text(c.x + 2, c.y, &format!(" {} ", icon(1)), Style::fg(th.muted), c.right() - 1);
        f.text(a.x + 2, a.y + 1, "~ ❯ echo hi", text, a.right() - 1);
        f.text(a.x + 2, a.y + 2, "hi", text, a.right() - 1);
        f.text(c.x + 2, c.y + 1, "fn main() {", Style::fg(th.accent2), c.right() - 1);
    } else {
        let rects = vec![
            (1, Rect::new(main.x, main.y, left_w, main.h)),
            (2, Rect::new(main.x + left_w + 1, main.y, main.w - left_w - 1, main.h)),
        ];
        draw_separators(
            f,
            main,
            &rects,
            Some(rects[0].1),
            &b,
            Style::fg(th.border_active),
            Style::fg(th.border_inactive),
        );
        f.text(main.x + 1, main.y, "~ ❯ echo hi", text, main.x + left_w);
        f.text(main.x + 1, main.y + 1, "hi", text, main.x + left_w);
        f.text(main.x + left_w + 2, main.y, "fn main() {", Style::fg(th.accent2), main.right());
    }
    if show_bar {
        let y = if bar_top { r.y } else { r.bottom() - 1 };
        status_preview(f, res, cfg, Rect::new(r.x, y, r.w, 1));
    }
}

/// One status bar drawn with sample values, following `cfg.status_bar`.
pub fn status_preview(f: &mut Frame, res: &Resolved, cfg: &Config, r: Rect) {
    let th = &res.theme;
    let ic = &res.icons;
    f.fill(r, Style::new(th.status_fg, th.status_bg));
    let plain = Style::new(th.status_fg, th.status_bg);
    let iconic = |i: &str, t: &str| if i.is_empty() { t.to_string() } else { format!("{i} {t}") };
    let badges = cfg.status_bar.style == "badges";
    let nerd = cfg.ui.icons == "nerd";
    let rainbow = |n: usize| if th.rainbow.is_empty() { th.accent } else { th.rainbow[n % th.rainbow.len()] };
    let seg = |text: &str, fg: crate::render::Color, bg: crate::render::Color| -> Vec<(String, Style)> {
        if nerd {
            let cap = Style::new(bg, th.status_bg);
            vec![("\u{e0b6}".into(), cap), (text.to_string(), Style::new(fg, bg).bold()), ("\u{e0b4}".into(), cap)]
        } else {
            vec![(format!(" {text} "), Style::new(fg, bg).bold())]
        }
    };
    let sb = &cfg.status_bar;
    let sample = |m: &str| -> Vec<(String, Style)> {
        match m {
            "logo" if cfg.ui.logo => vec![(ic.logo.into(), Style::new(th.accent, th.status_bg).bold())],
            "session" => vec![(iconic(ic.session, "Alice"), Style::new(th.accent2, th.status_bg).bold())],
            "tabs" if cfg.general.tabs => {
                let c0 = if th.colorful { rainbow(0) } else { th.tab_active_bg };
                let c1 = if th.colorful { rainbow(1) } else { th.tab_inactive_fg };
                if badges {
                    let mut v = seg("1 zsh", th.tab_active_fg, c0);
                    v.push((" ".into(), plain));
                    v.extend(seg("2 vim", c1, th.border_inactive));
                    v
                } else {
                    vec![
                        (" 1 zsh ".into(), Style::new(th.tab_active_fg, c0).bold()),
                        (" 2 vim ".into(), Style::new(c1, th.tab_inactive_bg)),
                    ]
                }
            }
            "hints" => {
                let h = if cfg.keys.style == "direct" {
                    "Alt+? help".to_string()
                } else {
                    format!("{} menu", cfg.keys.prefix)
                };
                vec![(h, Style::new(th.muted, th.status_bg))]
            }
            "cwd" => vec![(iconic(ic.folder, "~/src/app"), plain)],
            "git" => vec![(
                if ic.git.is_empty() { "git:main".into() } else { iconic(ic.git, "main") },
                Style::new(th.accent2, th.status_bg),
            )],
            "process" => vec![("vim".into(), plain)],
            "pane" => vec![(iconic(ic.pane, "1/2"), plain)],
            "user" => vec![(iconic(ic.user, "kuw"), plain)],
            "host" => vec![(iconic(ic.host, "dev"), plain)],
            "ssh" => vec![(
                if ic.ssh == "ssh" { "ssh".into() } else { iconic(ic.ssh, "ssh") },
                Style::new(th.accent3, th.status_bg),
            )],
            "clients" => vec![(
                if ic.people.is_empty() { "2 attached".into() } else { iconic(ic.people, "2") },
                Style::new(th.accent3, th.status_bg),
            )],
            "load" => vec![(if ic.load.is_empty() { "load 0.42".into() } else { iconic(ic.load, "0.42") }, plain)],
            "mem" => vec![(if ic.mem.is_empty() { "mem 38%".into() } else { iconic(ic.mem, "38%") }, plain)],
            "battery" => vec![(if ic.load.is_empty() { "bat 80%".into() } else { "\u{f240} 80%".into() }, plain)],
            "date" if crate::config::same_side(sb, "date", "time") => vec![],
            "date" => vec![("11/30".into(), plain)],
            "time" if crate::config::same_side(sb, "date", "time") => vec![(iconic(ic.clock, "11/30 12:34"), plain)],
            "time" => vec![(iconic(ic.clock, "12:34"), plain)],
            "text" => vec![(
                if cfg.status_bar.text.is_empty() { "hello ✿".into() } else { cfg.status_bar.text.clone() },
                plain,
            )],
            other => match other.strip_prefix("text:") {
                Some(t) => vec![(t.to_string(), plain)],
                None => vec![],
            },
        }
    };
    let side = |list: &[String]| -> Vec<(String, Style)> {
        let mut out = Vec::new();
        for name in list {
            let mut m = sample(name);
            if m.is_empty() {
                continue;
            }
            if badges && !matches!(name.as_str(), "tabs" | "hints" | "mode") {
                let mut text: String = m.iter().map(|(t, _)| t.as_str()).collect::<String>().trim().to_string();
                if name == "logo" {
                    text = format!("{text} lazy");
                }
                let idx = crate::config::STATUS_MODULES.iter().position(|x| x == name).unwrap_or(0);
                m = seg(&text, th.tab_active_fg, rainbow(idx));
            }
            if !out.is_empty() {
                out.push((if badges { " " } else { "  " }.to_string(), plain));
            }
            out.extend(m);
        }
        out
    };
    if sb.style == "deluxe" {
        use crate::bar::Seg;
        let bar = crate::render::mix(th.bg, th.accent, 0.22);
        let mut k = 0usize;
        let mut segs = |list: &[String]| -> Vec<Seg> {
            let mut out = Vec::new();
            for name in list {
                match name.as_str() {
                    "tabs" if cfg.general.tabs => {
                        let c0 = if th.colorful { rainbow(0) } else { th.accent };
                        let c1 = if th.colorful { rainbow(1) } else { th.tab_inactive_fg };
                        out.push(Seg::new("1 zsh", th.tab_active_fg, c0));
                        out.push(Seg::plain("2 vim", c1, th.border_inactive));
                    }
                    "hints" => {
                        let t: String = sample(name).into_iter().map(|(t, _)| t).collect();
                        out.push(Seg::plain(t, th.status_fg, bar));
                    }
                    other => {
                        let v = sample(other);
                        if v.is_empty() {
                            continue;
                        }
                        let mut t: String = v.into_iter().map(|(t, _)| t).collect::<String>().trim().to_string();
                        if other == "logo" {
                            t = format!("{t} lazy");
                        }
                        out.push(Seg::new(t, th.tab_active_fg, rainbow(k)));
                        k += 1;
                    }
                }
            }
            out
        };
        let (l, c, rr) = (segs(&sb.left), segs(&sb.center), segs(&sb.right));
        crate::bar::draw(f, r, bar, nerd, &l, &c, &rr);
        return;
    }
    let width = |v: &[(String, Style)]| v.iter().map(|(t, _)| str_width(t)).sum::<u16>();
    let (left, center, right) = (side(&sb.left), side(&sb.center), side(&sb.right));
    let mut x = r.x + 1;
    for (t, st) in &left {
        x = f.text(x, r.y, t, *st, r.right());
    }
    let rw = width(&right);
    let rx = r.right().saturating_sub(rw + 1).max(x + 1);
    let cw = width(&center);
    let cx = r.x + r.w.saturating_sub(cw) / 2;
    if cw > 0 && cx > x && cx + cw < rx {
        let mut x = cx;
        for (t, st) in &center {
            x = f.text(x, r.y, t, *st, rx);
        }
    }
    let mut x = rx;
    for (t, st) in &right {
        x = f.text(x, r.y, t, *st, r.right());
    }
}

/// Returns the yes / no buttons for mouse clicks.
pub fn confirm(f: &mut Frame, res: &Resolved, message: &str) -> (Rect, Rect) {
    let th = &res.theme;
    let w = 54.min(f.w.saturating_sub(4));
    let lines: Vec<String> = message.lines().flat_map(|l| crate::render::wrap(l, w.saturating_sub(4))).collect();
    let h = lines.len() as u16 + 5;
    let r = Rect::new(0, 0, f.w, f.h.saturating_sub(1)).centered(w, h);
    let clip = Rect::new(0, 0, f.w, f.h.saturating_sub(1));
    f.shadow(r, crate::render::mix(th.bg, crate::render::Color::Rgb(0, 0, 0), 0.6), clip);
    f.fill(r, Style::new(th.menu_fg, th.menu_bg));
    f.draw_box(r, &res.border, Style::new(th.warning, th.menu_bg));
    f.text(r.x + 2, r.y, " Are you sure? ", Style::new(th.warning, th.menu_bg).bold(), r.right());
    for (i, l) in lines.iter().enumerate() {
        f.text(r.x + 2, r.y + 2 + i as u16, l, Style::new(th.menu_fg, th.menu_bg), r.right() - 1);
    }
    let y = r.bottom() - 2;
    let x0 = r.x + 2;
    let x = f.text(x0, y, " y ", Style::new(th.selected_fg, th.warning).bold(), r.right());
    let x = f.text(x + 1, y, "yes", Style::new(th.menu_fg, th.menu_bg), r.right());
    let yes = Rect::new(x0, y, x - x0, 1);
    let x1 = x + 3;
    let x = f.text(x1, y, " n ", Style::new(th.selected_fg, th.accent3).bold(), r.right());
    let x = f.text(x + 1, y, "no", Style::new(th.menu_fg, th.menu_bg), r.right());
    (yes, Rect::new(x1, y, x - x1, 1))
}

/// A small centered box with a few lines of text.
pub fn message_box(f: &mut Frame, res: &Resolved, title: &str, lines: &[&str]) {
    let th = &res.theme;
    let w = (lines.iter().map(|l| str_width(l)).max().unwrap_or(10) + 6).max(30).min(f.w.saturating_sub(4));
    let h = lines.len() as u16 + 4;
    let r = Rect::new(0, 0, f.w, f.h.saturating_sub(1)).centered(w, h);
    let clip = Rect::new(0, 0, f.w, f.h.saturating_sub(1));
    f.shadow(r, crate::render::mix(th.bg, crate::render::Color::Rgb(0, 0, 0), 0.6), clip);
    f.fill(r, Style::new(th.menu_fg, th.menu_bg));
    card_box(f, res, r);
    f.text(r.x + 2, r.y, &format!(" {title} "), Style::new(th.accent, th.menu_bg).bold(), r.right());
    for (i, l) in lines.iter().enumerate() {
        let st = if i == 0 { Style::new(th.menu_fg, th.menu_bg).bold() } else { Style::new(th.muted, th.menu_bg) };
        f.text(r.x + 3, r.y + 2 + i as u16, l, st, r.right() - 1);
    }
}

pub fn prompt(f: &mut Frame, res: &Resolved, title: &str, input: &TextInput, error: Option<&str>) {
    let th = &res.theme;
    let w = 50.min(f.w.saturating_sub(4));
    let h = if error.is_some() { 6 } else { 5 };
    let r = Rect::new(0, 0, f.w, f.h.saturating_sub(1)).centered(w, h);
    let clip = Rect::new(0, 0, f.w, f.h.saturating_sub(1));
    f.shadow(r, crate::render::mix(th.bg, crate::render::Color::Rgb(0, 0, 0), 0.6), clip);
    f.fill(r, Style::new(th.menu_fg, th.menu_bg));
    card_box(f, res, r);
    f.text(r.x + 2, r.y, &format!(" {title} "), Style::new(th.accent, th.menu_bg).bold(), r.right());
    let field = Rect::new(r.x + 2, r.y + 2, r.w.saturating_sub(4), 1);
    f.cursor = input_field(f, res, field, input, true, "");
    if let Some(e) = error {
        f.text(
            r.x + 2,
            r.y + 3,
            &truncate(e, r.w.saturating_sub(4)),
            Style::new(th.warning, th.menu_bg),
            r.right() - 1,
        );
    }
}
