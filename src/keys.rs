//! Key combos, actions, default bindings and encoding keys for the PTY.

use std::fmt;

use alacritty_terminal::term::TermMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

const MODS: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT).union(KeyModifiers::SHIFT);

impl Combo {
    pub fn from_event(ev: &KeyEvent) -> Combo {
        let mut mods = ev.modifiers & MODS;
        let mut code = ev.code;
        if let KeyCode::Char(c) = code {
            // The character already carries shift ('A', '|', '?').
            mods.remove(KeyModifiers::SHIFT);
            // Ctrl combos come in lower case.
            if mods.contains(KeyModifiers::CONTROL) {
                code = KeyCode::Char(c.to_ascii_lowercase());
            }
        }
        if code == KeyCode::BackTab {
            code = KeyCode::Tab;
            mods |= KeyModifiers::SHIFT;
        }
        Combo { code, mods }.normalized()
    }

    /// Terminals send Ctrl+/, Ctrl+_ and Ctrl+7 as the same byte, which
    /// arrives as Ctrl+7; treat them all as Ctrl+/.
    fn normalized(mut self) -> Combo {
        if self.mods == KeyModifiers::CONTROL && matches!(self.code, KeyCode::Char('7' | '_')) {
            self.code = KeyCode::Char('/');
        }
        self
    }

    pub fn parse(s: &str) -> Result<Combo, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("empty key".into());
        }
        let mut mods = KeyModifiers::NONE;
        let mut rest = s;
        loop {
            // A lone "+" or "-" is a key, not a separator.
            if rest.len() > 1 {
                if let Some((head, tail)) = rest.split_once('+') {
                    if !head.is_empty() && !tail.is_empty() {
                        match head.to_ascii_lowercase().as_str() {
                            "ctrl" | "control" | "c" => mods |= KeyModifiers::CONTROL,
                            "alt" | "meta" | "option" | "opt" | "m" => mods |= KeyModifiers::ALT,
                            "shift" | "s" => mods |= KeyModifiers::SHIFT,
                            _ => return Err(format!("unknown modifier '{head}' in '{s}'")),
                        }
                        rest = tail;
                        continue;
                    }
                }
            }
            break;
        }
        let lower = rest.to_ascii_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" | "cr" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "backspace" | "bs" => KeyCode::Backspace,
            "space" | "spc" => KeyCode::Char(' '),
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" | "pgup" => KeyCode::PageUp,
            "pagedown" | "pgdn" | "pgdown" => KeyCode::PageDown,
            "insert" | "ins" => KeyCode::Insert,
            "delete" | "del" => KeyCode::Delete,
            "plus" => KeyCode::Char('+'),
            "minus" => KeyCode::Char('-'),
            f if f.starts_with('f') && f.len() > 1 && f[1..].chars().all(|c| c.is_ascii_digit()) => {
                let n: u8 = f[1..].parse().map_err(|_| format!("bad key '{s}'"))?;
                if !(1..=24).contains(&n) {
                    return Err(format!("bad function key '{s}'"));
                }
                KeyCode::F(n)
            }
            _ => {
                let mut chars = rest.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => {
                        if mods.contains(KeyModifiers::SHIFT) && c.is_ascii_alphabetic() {
                            mods.remove(KeyModifiers::SHIFT);
                            KeyCode::Char(c.to_ascii_uppercase())
                        } else if mods.contains(KeyModifiers::CONTROL) {
                            KeyCode::Char(c.to_ascii_lowercase())
                        } else {
                            KeyCode::Char(c)
                        }
                    }
                    _ => return Err(format!("unknown key '{rest}' in '{s}'")),
                }
            }
        };
        if let KeyCode::Char(_) = code {
            mods.remove(KeyModifiers::SHIFT);
        }
        Ok(Combo { code, mods }.normalized())
    }
}

impl Combo {
    /// The form used in config files ("Alt+Left", "Ctrl+Space", "Alt+|").
    pub fn config_name(&self) -> String {
        let mut s = String::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            s.push_str("Ctrl+");
        }
        if self.mods.contains(KeyModifiers::ALT) {
            s.push_str("Alt+");
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            s.push_str("Shift+");
        }
        let key = match self.code {
            KeyCode::Char(' ') => "Space".to_string(),
            KeyCode::Char('+') => "plus".to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "Enter".into(),
            KeyCode::Esc => "Esc".into(),
            KeyCode::Tab => "Tab".into(),
            KeyCode::Backspace => "Backspace".into(),
            KeyCode::Left => "Left".into(),
            KeyCode::Right => "Right".into(),
            KeyCode::Up => "Up".into(),
            KeyCode::Down => "Down".into(),
            KeyCode::Home => "Home".into(),
            KeyCode::End => "End".into(),
            KeyCode::PageUp => "PageUp".into(),
            KeyCode::PageDown => "PageDown".into(),
            KeyCode::Insert => "Insert".into(),
            KeyCode::Delete => "Delete".into(),
            KeyCode::F(n) => format!("F{n}"),
            other => format!("{other:?}"),
        };
        s.push_str(&key);
        s
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.contains(KeyModifiers::CONTROL) {
            f.write_str("Ctrl+")?;
        }
        if self.mods.contains(KeyModifiers::ALT) {
            f.write_str("Alt+")?;
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            f.write_str("Shift+")?;
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("Space"),
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::Enter => f.write_str("Enter"),
            KeyCode::Esc => f.write_str("Esc"),
            KeyCode::Tab => f.write_str("Tab"),
            KeyCode::Backspace => f.write_str("Backspace"),
            KeyCode::Left => f.write_str("←"),
            KeyCode::Right => f.write_str("→"),
            KeyCode::Up => f.write_str("↑"),
            KeyCode::Down => f.write_str("↓"),
            KeyCode::Home => f.write_str("Home"),
            KeyCode::End => f.write_str("End"),
            KeyCode::PageUp => f.write_str("PgUp"),
            KeyCode::PageDown => f.write_str("PgDn"),
            KeyCode::Insert => f.write_str("Ins"),
            KeyCode::Delete => f.write_str("Del"),
            KeyCode::F(n) => write!(f, "F{n}"),
            other => write!(f, "{other:?}"),
        }
    }
}

// ───────────────────────────── actions ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewPane,
    SplitRight,
    SplitDown,
    ClosePane,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    FocusNext,
    /// Choose a pane with the arrow keys, Enter to focus it.
    PickPane,
    /// Choose a tab with the arrow keys, Enter to switch to it.
    PickTab,
    ResizeLeft,
    ResizeRight,
    ResizeUp,
    ResizeDown,
    ResizeMode,
    Zoom,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    GoToTab(u8),
    RenameTab,
    RenameSession,
    ScrollMode,
    Sessions,
    Detach,
    KillSession,
    Help,
    SendPrefix,
    ReloadConfig,
    /// Open the scrollback search box.
    Search,
}

impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        use Action::*;
        let a = match s {
            "new-pane" => NewPane,
            "split-right" | "split-vertical" => SplitRight,
            "split-down" | "split-horizontal" => SplitDown,
            "close-pane" => ClosePane,
            "focus-left" => FocusLeft,
            "focus-right" => FocusRight,
            "focus-up" => FocusUp,
            "focus-down" => FocusDown,
            "focus-next" => FocusNext,
            "move-pane" | "pick-pane" => PickPane,
            "move-tab" | "pick-tab" => PickTab,
            "resize-left" => ResizeLeft,
            "resize-right" => ResizeRight,
            "resize-up" => ResizeUp,
            "resize-down" => ResizeDown,
            "resize-mode" => ResizeMode,
            "zoom" | "toggle-zoom" => Zoom,
            "new-tab" => NewTab,
            "close-tab" => CloseTab,
            "next-tab" => NextTab,
            "prev-tab" | "previous-tab" => PrevTab,
            "rename-tab" => RenameTab,
            "rename-session" => RenameSession,
            "scroll-mode" | "copy-mode" => ScrollMode,
            "sessions" | "session-picker" => Sessions,
            "detach" => Detach,
            "kill-session" => KillSession,
            "help" => Help,
            "send-prefix" => SendPrefix,
            "reload-config" => ReloadConfig,
            "search" => Search,
            "none" | "unbind" => return None,
            other => {
                let n = other.strip_prefix("go-to-tab-").or_else(|| other.strip_prefix("tab-"))?;
                let n: u8 = n.parse().ok()?;
                if !(1..=9).contains(&n) {
                    return None;
                }
                GoToTab(n)
            }
        };
        Some(a)
    }

    /// The name used in config files (inverse of [`Action::parse`]).
    pub fn name(&self) -> String {
        use Action::*;
        match self {
            NewPane => "new-pane",
            SplitRight => "split-right",
            SplitDown => "split-down",
            ClosePane => "close-pane",
            FocusLeft => "focus-left",
            FocusRight => "focus-right",
            FocusUp => "focus-up",
            FocusDown => "focus-down",
            FocusNext => "focus-next",
            PickPane => "move-pane",
            PickTab => "move-tab",
            ResizeLeft => "resize-left",
            ResizeRight => "resize-right",
            ResizeUp => "resize-up",
            ResizeDown => "resize-down",
            ResizeMode => "resize-mode",
            Zoom => "zoom",
            NewTab => "new-tab",
            CloseTab => "close-tab",
            NextTab => "next-tab",
            PrevTab => "prev-tab",
            GoToTab(n) => return format!("go-to-tab-{n}"),
            RenameTab => "rename-tab",
            RenameSession => "rename-session",
            ScrollMode => "scroll-mode",
            Sessions => "sessions",
            Detach => "detach",
            KillSession => "kill-session",
            Help => "help",
            SendPrefix => "send-prefix",
            ReloadConfig => "reload-config",
            Search => "search",
        }
        .to_string()
    }

    pub fn describe(&self) -> String {
        use Action::*;
        match self {
            NewPane => "new pane".into(),
            SplitRight => "split →".into(),
            SplitDown => "split ↓".into(),
            ClosePane => "close pane".into(),
            FocusLeft => "focus ←".into(),
            FocusRight => "focus →".into(),
            FocusUp => "focus ↑".into(),
            FocusDown => "focus ↓".into(),
            FocusNext => "next pane".into(),
            PickPane => "move pane".into(),
            PickTab => "move tab".into(),
            ResizeLeft => "resize ←".into(),
            ResizeRight => "resize →".into(),
            ResizeUp => "resize ↑".into(),
            ResizeDown => "resize ↓".into(),
            ResizeMode => "resize mode".into(),
            Zoom => "zoom".into(),
            NewTab => "new tab".into(),
            CloseTab => "close tab".into(),
            NextTab => "next tab".into(),
            PrevTab => "prev tab".into(),
            GoToTab(n) => format!("tab {n}"),
            RenameTab => "rename tab".into(),
            RenameSession => "rename session".into(),
            ScrollMode => "scroll / copy".into(),
            Sessions => "sessions".into(),
            Detach => "detach".into(),
            KillSession => "end session".into(),
            Help => "all keys".into(),
            SendPrefix => "send prefix".into(),
            ReloadConfig => "reload config".into(),
            Search => "search".into(),
        }
    }
}

/// Default bindings after the prefix key, in the order shown in the popup.
pub const DEFAULT_PREFIX: &[(&str, &str)] = &[
    ("|", "split-right"),
    ("-", "split-down"),
    ("x", "close-pane"),
    ("h", "focus-left"),
    ("l", "focus-right"),
    ("k", "focus-up"),
    ("j", "focus-down"),
    ("o", "move-pane"),
    ("Tab", "move-tab"),
    ("z", "zoom"),
    ("r", "resize-mode"),
    ("t", "new-tab"),
    ("w", "close-tab"),
    ("n", "next-tab"),
    ("p", "prev-tab"),
    ("1", "go-to-tab-1"),
    ("2", "go-to-tab-2"),
    ("3", "go-to-tab-3"),
    ("4", "go-to-tab-4"),
    ("5", "go-to-tab-5"),
    ("6", "go-to-tab-6"),
    ("7", "go-to-tab-7"),
    ("8", "go-to-tab-8"),
    ("9", "go-to-tab-9"),
    (",", "rename-tab"),
    ("$", "rename-session"),
    ("[", "scroll-mode"),
    ("s", "sessions"),
    ("d", "detach"),
    ("q", "kill-session"),
    ("R", "reload-config"),
    ("?", "help"),
];

/// Default direct shortcuts (no prefix, no modes).
pub const DEFAULT_DIRECT: &[(&str, &str)] = &[
    ("Alt+n", "new-pane"),
    ("Alt+|", "split-right"),
    ("Alt+-", "split-down"),
    ("Alt+x", "close-pane"),
    ("Alt+Left", "focus-left"),
    ("Alt+Right", "focus-right"),
    ("Alt+Up", "focus-up"),
    ("Alt+Down", "focus-down"),
    ("Alt+o", "move-pane"),
    ("Alt+g", "move-tab"),
    ("Alt+Shift+Left", "resize-left"),
    ("Alt+Shift+Right", "resize-right"),
    ("Alt+Shift+Up", "resize-up"),
    ("Alt+Shift+Down", "resize-down"),
    ("Alt+z", "zoom"),
    ("Alt+t", "new-tab"),
    ("Alt+w", "close-tab"),
    ("Alt+.", "next-tab"),
    ("Alt+,", "prev-tab"),
    ("Alt+1", "go-to-tab-1"),
    ("Alt+2", "go-to-tab-2"),
    ("Alt+3", "go-to-tab-3"),
    ("Alt+4", "go-to-tab-4"),
    ("Alt+5", "go-to-tab-5"),
    ("Alt+6", "go-to-tab-6"),
    ("Alt+7", "go-to-tab-7"),
    ("Alt+8", "go-to-tab-8"),
    ("Alt+9", "go-to-tab-9"),
    ("Alt+r", "rename-tab"),
    ("Alt+u", "scroll-mode"),
    ("Alt+s", "sessions"),
    ("Alt+d", "detach"),
    ("Alt+?", "help"),
];

#[derive(Clone, Debug)]
pub struct Keymap {
    pub direct: bool,
    pub prefix: Combo,
    /// Bindings in display order.
    pub bindings: Vec<(Combo, Action)>,
    /// Opens the search box without the prefix (`keys.search`); prefix and
    /// shortcut bindings on the same key win.
    pub search: Option<Combo>,
}

impl Keymap {
    pub fn lookup(&self, c: &Combo) -> Option<Action> {
        self.bindings.iter().find(|(k, _)| k == c).map(|(_, a)| *a)
    }

    /// First key bound to an action (for hints).
    pub fn key_for(&self, a: Action) -> Option<Combo> {
        self.bindings.iter().find(|(_, b)| *b == a).map(|(k, _)| *k)
    }

    /// Human readable hint for an action, including the prefix when needed.
    pub fn hint(&self, a: Action) -> Option<String> {
        let k = self.key_for(a)?;
        Some(if self.direct { k.to_string() } else { format!("{} {}", self.prefix, k) })
    }
}

// ───────────────────────────── encoding ─────────────────────────────

fn modifier_param(m: KeyModifiers) -> u8 {
    let mut p = 1;
    if m.contains(KeyModifiers::SHIFT) {
        p += 1;
    }
    if m.contains(KeyModifiers::ALT) {
        p += 2;
    }
    if m.contains(KeyModifiers::CONTROL) {
        p += 4;
    }
    p
}

/// Encode a key press the way a classic xterm would.
pub fn encode_key(ev: &KeyEvent, mode: TermMode) -> Vec<u8> {
    let m = ev.modifiers & MODS;
    let alt = m.contains(KeyModifiers::ALT);
    let ctrl = m.contains(KeyModifiers::CONTROL);
    let has_mods = m != KeyModifiers::NONE && m != KeyModifiers::SHIFT
        || (m.contains(KeyModifiers::SHIFT) && !matches!(ev.code, KeyCode::Char(_)));
    let mut out = Vec::new();

    let csi_letter = |out: &mut Vec<u8>, ch: u8, app_ok: bool| {
        if has_mods {
            out.extend_from_slice(format!("\x1b[1;{}", modifier_param(m)).as_bytes());
            out.push(ch);
        } else if app_ok && mode.contains(TermMode::APP_CURSOR) {
            out.extend_from_slice(b"\x1bO");
            out.push(ch);
        } else {
            out.extend_from_slice(b"\x1b[");
            out.push(ch);
        }
    };
    let tilde = |out: &mut Vec<u8>, n: u8| {
        if has_mods {
            out.extend_from_slice(format!("\x1b[{};{}~", n, modifier_param(m)).as_bytes());
        } else {
            out.extend_from_slice(format!("\x1b[{n}~").as_bytes());
        }
    };

    match ev.code {
        KeyCode::Char(c) => {
            if alt {
                out.push(0x1b);
            }
            if ctrl {
                let b = match c {
                    'a'..='z' => Some(c as u8 - b'a' + 1),
                    'A'..='Z' => Some(c as u8 - b'A' + 1),
                    '@' | ' ' | '2' => Some(0),
                    '[' | '3' => Some(0x1b),
                    '\\' | '4' => Some(0x1c),
                    ']' | '5' => Some(0x1d),
                    '^' | '6' => Some(0x1e),
                    '_' | '7' | '-' | '/' => Some(0x1f),
                    '?' | '8' => Some(0x7f),
                    _ => None,
                };
                match b {
                    Some(b) => out.push(b),
                    None => {
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                    }
                }
            } else {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
        KeyCode::Enter => {
            if alt {
                out.push(0x1b);
            }
            out.push(b'\r');
        }
        KeyCode::Tab => {
            if m.contains(KeyModifiers::SHIFT) {
                out.extend_from_slice(b"\x1b[Z");
            } else {
                if alt {
                    out.push(0x1b);
                }
                out.push(b'\t');
            }
        }
        KeyCode::BackTab => out.extend_from_slice(b"\x1b[Z"),
        KeyCode::Backspace => {
            if alt {
                out.push(0x1b);
            }
            out.push(if ctrl { 0x08 } else { 0x7f });
        }
        KeyCode::Esc => {
            if alt {
                out.push(0x1b);
            }
            out.push(0x1b);
        }
        KeyCode::Up => csi_letter(&mut out, b'A', true),
        KeyCode::Down => csi_letter(&mut out, b'B', true),
        KeyCode::Right => csi_letter(&mut out, b'C', true),
        KeyCode::Left => csi_letter(&mut out, b'D', true),
        KeyCode::Home => csi_letter(&mut out, b'H', true),
        KeyCode::End => csi_letter(&mut out, b'F', true),
        KeyCode::Insert => tilde(&mut out, 2),
        KeyCode::Delete => tilde(&mut out, 3),
        KeyCode::PageUp => tilde(&mut out, 5),
        KeyCode::PageDown => tilde(&mut out, 6),
        KeyCode::F(n @ 1..=4) => {
            let ch = b'P' + (n - 1);
            if has_mods {
                out.extend_from_slice(format!("\x1b[1;{}", modifier_param(m)).as_bytes());
                out.push(ch);
            } else {
                out.extend_from_slice(b"\x1bO");
                out.push(ch);
            }
        }
        KeyCode::F(n) => {
            let code = match n {
                5 => 15,
                6 => 17,
                7 => 18,
                8 => 19,
                9 => 20,
                10 => 21,
                11 => 23,
                12 => 24,
                13 => 25,
                14 => 26,
                15 => 28,
                16 => 29,
                17 => 31,
                18 => 32,
                19 => 33,
                20 => 34,
                _ => return out,
            };
            tilde(&mut out, code);
        }
        _ => {}
    }
    out
}

/// Encode a mouse event for a pane. `x`/`y` are pane relative, 0 based.
pub fn encode_mouse(ev: &MouseEvent, x: u16, y: u16, mode: TermMode) -> Option<Vec<u8>> {
    let motion_ok = mode.contains(TermMode::MOUSE_MOTION);
    let drag_ok = motion_ok || mode.contains(TermMode::MOUSE_DRAG);

    let btn_code = |b: MouseButton| match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (mut code, release) = match ev.kind {
        MouseEventKind::Down(b) => (btn_code(b), false),
        MouseEventKind::Up(b) => (btn_code(b), true),
        MouseEventKind::Drag(b) if drag_ok => (btn_code(b) + 32, false),
        MouseEventKind::Moved if motion_ok => (3 + 32, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
        _ => return None,
    };
    if ev.modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if ev.modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if ev.modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }

    if mode.contains(TermMode::SGR_MOUSE) {
        let s = format!("\x1b[<{};{};{}{}", code, x + 1, y + 1, if release { 'm' } else { 'M' });
        return Some(s.into_bytes());
    }

    // Legacy X10 / UTF-8 encoding.
    if release {
        code = (code & !3) | 3;
    }
    let mut out = b"\x1b[M".to_vec();
    out.push(32 + code as u8);
    let mut coord = |v: u16| {
        let v = v as u32 + 1 + 32;
        if mode.contains(TermMode::UTF8_MOUSE) {
            if let Some(c) = char::from_u32(v) {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
        } else {
            out.push(v.min(255) as u8);
        }
    };
    coord(x);
    coord(y);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn ctrl_slash_is_one_key() {
        let ev = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        for c in ['7', '_', '/'] {
            assert_eq!(Combo::from_event(&ev(c)), Combo::parse("Ctrl+/").unwrap());
        }
        assert_eq!(Combo::parse("Ctrl+_").unwrap().to_string(), "Ctrl+/");
    }

    #[test]
    fn parse_combos() {
        assert_eq!(Combo::parse("Ctrl+a").unwrap(), Combo { code: KeyCode::Char('a'), mods: KeyModifiers::CONTROL });
        assert_eq!(
            Combo::parse("Alt+Shift+Left").unwrap(),
            Combo { code: KeyCode::Left, mods: KeyModifiers::ALT | KeyModifiers::SHIFT }
        );
        assert_eq!(Combo::parse("|").unwrap(), Combo { code: KeyCode::Char('|'), mods: KeyModifiers::NONE });
        assert_eq!(Combo::parse("-").unwrap(), Combo { code: KeyCode::Char('-'), mods: KeyModifiers::NONE });
        assert_eq!(Combo::parse("Alt+-").unwrap(), Combo { code: KeyCode::Char('-'), mods: KeyModifiers::ALT });
        assert_eq!(Combo::parse("Alt++").unwrap(), Combo { code: KeyCode::Char('+'), mods: KeyModifiers::ALT });
        assert_eq!(Combo::parse("Shift+r").unwrap(), Combo { code: KeyCode::Char('R'), mods: KeyModifiers::NONE });
        assert_eq!(
            Combo::parse("ctrl+space").unwrap(),
            Combo { code: KeyCode::Char(' '), mods: KeyModifiers::CONTROL }
        );
        assert!(Combo::parse("Hyper+x").is_err());
        assert!(Combo::parse("wat").is_err());
    }

    #[test]
    fn event_normalisation_matches_parse() {
        let ev = key(KeyCode::Char('|'), KeyModifiers::SHIFT);
        assert_eq!(Combo::from_event(&ev), Combo::parse("|").unwrap());
        let ev = key(KeyCode::Char('?'), KeyModifiers::ALT | KeyModifiers::SHIFT);
        assert_eq!(Combo::from_event(&ev), Combo::parse("Alt+?").unwrap());
        let ev = key(KeyCode::Char('A'), KeyModifiers::CONTROL | KeyModifiers::SHIFT);
        assert_eq!(Combo::from_event(&ev), Combo::parse("Ctrl+a").unwrap());
    }

    #[test]
    fn encodes_keys() {
        let n = TermMode::empty();
        assert_eq!(encode_key(&key(KeyCode::Char('a'), KeyModifiers::CONTROL), n), vec![1]);
        assert_eq!(encode_key(&key(KeyCode::Char('x'), KeyModifiers::ALT), n), b"\x1bx");
        assert_eq!(encode_key(&key(KeyCode::Up, KeyModifiers::NONE), n), b"\x1b[A");
        assert_eq!(encode_key(&key(KeyCode::Up, KeyModifiers::NONE), TermMode::APP_CURSOR), b"\x1bOA");
        assert_eq!(encode_key(&key(KeyCode::Left, KeyModifiers::CONTROL), n), b"\x1b[1;5D");
        assert_eq!(encode_key(&key(KeyCode::PageUp, KeyModifiers::NONE), n), b"\x1b[5~");
        assert_eq!(encode_key(&key(KeyCode::F(1), KeyModifiers::NONE), n), b"\x1bOP");
        assert_eq!(encode_key(&key(KeyCode::F(5), KeyModifiers::NONE), n), b"\x1b[15~");
        assert_eq!(encode_key(&key(KeyCode::Char('A'), KeyModifiers::SHIFT), n), b"A");
        assert_eq!(encode_key(&key(KeyCode::Char('あ'), KeyModifiers::NONE), n), "あ".as_bytes());
        assert_eq!(encode_key(&key(KeyCode::BackTab, KeyModifiers::SHIFT), n), b"\x1b[Z");
        assert_eq!(encode_key(&key(KeyCode::Backspace, KeyModifiers::NONE), n), vec![0x7f]);
    }

    #[test]
    fn encodes_mouse() {
        let ev = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        let sgr = TermMode::SGR_MOUSE | TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(encode_mouse(&ev, 4, 2, sgr).unwrap(), b"\x1b[<0;5;3M");
        assert_eq!(encode_mouse(&ev, 4, 2, TermMode::MOUSE_REPORT_CLICK).unwrap(), b"\x1b[M\x20\x25\x23");
    }

    #[test]
    fn config_forms_roundtrip() {
        for (k, a) in DEFAULT_PREFIX.iter().chain(DEFAULT_DIRECT) {
            let c = Combo::parse(k).unwrap();
            assert_eq!(Combo::parse(&c.config_name()).unwrap(), c, "{k}");
            let act = Action::parse(a).unwrap();
            assert_eq!(Action::parse(&act.name()), Some(act), "{a}");
        }
        let odd = Combo { code: KeyCode::Char('†'), mods: KeyModifiers::NONE };
        assert_eq!(Combo::parse(&odd.config_name()).unwrap(), odd);
    }

    #[test]
    fn actions_parse() {
        assert_eq!(Action::parse("split-right"), Some(Action::SplitRight));
        assert_eq!(Action::parse("go-to-tab-3"), Some(Action::GoToTab(3)));
        assert_eq!(Action::parse("tab-0"), None);
        for (k, a) in DEFAULT_PREFIX.iter().chain(DEFAULT_DIRECT) {
            assert!(Combo::parse(k).is_ok(), "{k}");
            assert!(Action::parse(a).is_some(), "{a}");
        }
    }
}
