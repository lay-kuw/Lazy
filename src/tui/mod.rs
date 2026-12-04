//! The startup menu, layout selector, session manager and settings screen.
//! Everything works with arrows, Enter and Esc; the bottom line always shows
//! the keys that work on the current screen.

mod widgets;

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

use std::cell::RefCell;

use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::client::TermGuard;
use crate::config::{Config, Resolved};
use crate::ipc::SessionInfo;
use crate::keys::{Action, Combo, DEFAULT_DIRECT};
use crate::render::{Frame, Rect, Style, Writer, str_width, truncate};
use crate::{session, shell, theme};

use widgets::TextInput;

pub enum MenuResult {
    Attach(String),
    Exit,
    /// Autostart only: leave lazy for a plain shell (instead of logging out).
    Shell,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Main,
    Manage,
    New,
    Settings,
    Status,
    Keys,
    Ssh,
}

/// Which part of the status bar a module sits in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Center,
    Right,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Center => "center",
            Side::Right => "right",
        }
    }
    fn next(self, back: bool) -> Side {
        match (self, back) {
            (Side::Left, false) | (Side::Right, true) => Side::Center,
            (Side::Center, false) => Side::Right,
            (Side::Center, true) => Side::Left,
            (Side::Right, false) => Side::Left,
            (Side::Left, true) => Side::Right,
        }
    }
}

/// The status bar being edited: position plus each module's place (None = off).
struct StatusEdit {
    /// 0 bottom, 1 top, 2 hidden
    position: usize,
    modules: Vec<(&'static str, Option<Side>)>,
    sel: usize,
    /// Shown by the "text" module.
    text: String,
    /// Index into STYLES.
    style: usize,
}

const POSITIONS: [&str; 3] = ["bottom", "top", "hidden"];
const STYLES: [&str; 3] = ["simple", "badges", "deluxe"];

/// Rows above the module list in the status bar screen (position, style).
const STATUS_HEAD: usize = 2;

enum Overlay {
    None,
    Confirm {
        message: String,
        action: ConfirmAction,
    },
    Rename {
        from: String,
        input: TextInput,
        error: Option<String>,
    },
    /// Editing the status bar's custom text.
    StatusText {
        input: TextInput,
    },
    /// Waiting for the new shortcut of `binds[idx]`.
    Capture {
        idx: usize,
    },
}

#[derive(Clone, Debug)]
enum ConfirmAction {
    Kill(String),
    InstallAuto(String, shell::Autostart),
    UninstallAuto(String),
    DiscardSettings,
}

struct NewForm {
    name: TextInput,
    dir: TextInput,
    layout: usize,
    field: usize,
    error: Option<String>,
}

/// One editable row of the settings screen.
struct Setting {
    label: &'static str,
    options: Vec<String>,
    index: usize,
}

/// Something clickable on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Main(usize),
    Session(usize),
    Field(usize),
    Layout(usize),
    Create,
    Setting(usize),
    Status(usize),
    Bind(usize),
    Auto(usize),
    Yes,
    No,
    Key(KeyCode),
}

struct App {
    /// Clickable regions of the last drawn frame (overlays last).
    hits: RefCell<Vec<(Rect, Hit)>>,
    cfg: Config,
    res: Resolved,
    autostart: bool,
    settings_only: bool,
    screen: Screen,
    overlay: Overlay,
    sessions: Vec<SessionInfo>,
    main_sel: usize,
    list_sel: usize,
    form: NewForm,
    settings: Vec<Setting>,
    settings_sel: usize,
    settings_dirty: bool,
    status: StatusEdit,
    /// Direct-style shortcuts being edited (empty until the screen is opened).
    binds: Vec<(Action, Vec<Combo>)>,
    binds_sel: usize,
    ssh_shell: String,
    /// Auto Start choices being edited, and the selected row.
    auto: shell::Autostart,
    auto_sel: usize,
    message: Option<(String, bool)>,
    layouts: Vec<String>,
}

const MAIN_ITEMS: usize = 4;

fn home_short(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if let Some(h) = crate::sys::home_dir() {
        let h = h.to_string_lossy().into_owned();
        if s == h {
            return "~".into();
        }
        if let Some(rest) = s.strip_prefix(&format!("{h}/")) {
            return format!("~/{rest}");
        }
    }
    s
}

fn expand(s: &str) -> PathBuf {
    if s == "~" {
        return crate::sys::home_dir().unwrap_or_default();
    }
    if let Some(rest) = s.strip_prefix("~/") {
        return crate::sys::home_dir().unwrap_or_default().join(rest);
    }
    PathBuf::from(s)
}

impl App {
    fn new(cfg: Config, autostart: bool, settings_only: bool) -> App {
        let res = cfg.resolved();
        let sessions = session::list();
        let layouts = cfg.layout_names();
        let layout = layouts.iter().position(|l| *l == cfg.general.default_layout).unwrap_or(0);
        let cwd = std::env::current_dir().map(|p| home_short(&p)).unwrap_or_else(|_| "~".into());
        let mut app = App {
            hits: RefCell::new(Vec::new()),
            res,
            autostart,
            settings_only,
            screen: if settings_only { Screen::Settings } else { Screen::Main },
            overlay: Overlay::None,
            main_sel: if !sessions.is_empty() { 1 } else { 0 },
            sessions,
            list_sel: 0,
            form: NewForm { name: TextInput::new(""), dir: TextInput::new(&cwd), layout, field: 0, error: None },
            settings: Vec::new(),
            settings_sel: 0,
            settings_dirty: false,
            status: StatusEdit { position: 0, modules: Vec::new(), sel: 0, text: String::new(), style: 0 },
            binds: Vec::new(),
            binds_sel: 0,
            ssh_shell: shell::detect(),
            auto: shell::Autostart::default(),
            auto_sel: 0,
            message: None,
            layouts,
            cfg,
        };
        app.load_settings();
        app
    }

    fn refresh(&mut self) {
        self.sessions = session::list();
        if self.list_sel >= self.sessions.len() {
            self.list_sel = self.sessions.len().saturating_sub(1);
        }
    }

    fn flash(&mut self, msg: impl Into<String>, error: bool) {
        self.message = Some((msg.into(), error));
    }

    // ───────────────────────────── settings model ─────────────────────────────

    fn load_settings(&mut self) {
        let c = &self.cfg;
        let opt = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let pick = |opts: &[String], cur: &str| opts.iter().position(|o| o == cur).unwrap_or(0);
        let mk = |label, options: Vec<String>, cur: &str| {
            let index = pick(&options, cur);
            Setting { label, options, index }
        };
        let mut prefixes = opt(&["Ctrl+a", "Ctrl+b", "Ctrl+Space", "Ctrl+s", "Ctrl+g"]);
        if !prefixes.contains(&c.keys.prefix) {
            prefixes.insert(0, c.keys.prefix.clone());
        }
        let symbols: Vec<String> = theme::SYMBOLS.iter().map(|t| t.0.to_string()).collect();
        let onoff = |b: bool| if b { "on" } else { "off" };
        self.settings = vec![
            mk("Theme", opt(theme::THEME_NAMES), &theme::normalize_name(&c.theme.name)),
            mk("Symbol", symbols, &c.ui.symbol),
            mk("Icons", opt(&["unicode", "nerd", "ascii"]), &c.ui.icons),
            mk("Borders", opt(theme::BORDER_NAMES), &c.ui.border),
            mk("Pane frames", opt(&["on", "off"]), onoff(c.ui.pane_frames)),
            mk("Tabs", opt(&["on", "off"]), onoff(c.general.tabs)),
            mk("Key style", opt(&["prefix", "direct"]), &c.keys.style),
            mk("Prefix key", prefixes, &c.keys.prefix),
            mk("Mouse", opt(&["on", "off"]), onoff(c.general.mouse)),
        ];
        let sb = &c.status_bar;
        let place = |m: &str| {
            let has = |l: &[String]| l.iter().any(|x| x == m);
            if has(&sb.left) {
                Some(Side::Left)
            } else if has(&sb.center) {
                Some(Side::Center)
            } else if has(&sb.right) {
                Some(Side::Right)
            } else {
                None
            }
        };
        self.binds.clear();
        self.status = StatusEdit {
            position: if !sb.show {
                2
            } else if sb.position == "top" {
                1
            } else {
                0
            },
            modules: crate::config::STATUS_MODULES.iter().map(|m| (*m, place(m))).collect(),
            sel: 0,
            text: sb.text.clone(),
            style: STYLES.iter().position(|x| *x == sb.style).unwrap_or(0),
        };
    }

    fn setting(&self, label: &str) -> &str {
        let s = self.settings.iter().find(|s| s.label == label).unwrap();
        &s.options[s.index]
    }

    /// Config with the (unsaved) settings applied — used for the live preview.
    fn edited_config(&self) -> Config {
        let mut c = self.cfg.clone();
        c.theme.name = self.setting("Theme").into();
        c.ui.symbol = self.setting("Symbol").into();
        c.ui.icons = self.setting("Icons").into();
        c.ui.border = self.setting("Borders").into();
        c.ui.pane_frames = self.setting("Pane frames") == "on";
        c.general.tabs = self.setting("Tabs") == "on";
        c.keys.style = self.setting("Key style").into();
        c.keys.prefix = self.setting("Prefix key").into();
        c.general.mouse = self.setting("Mouse") == "on";
        let st = &self.status;
        c.status_bar.show = st.position != 2;
        c.status_bar.text = st.text.clone();
        c.status_bar.style = STYLES[st.style].into();
        if !self.binds.is_empty() {
            c.keys.direct_bindings = self.bind_overrides();
        }
        if st.position != 2 {
            c.status_bar.position = POSITIONS[st.position].into();
        }
        // Modules go in list order; free text entries from the config stay at the end.
        let old = self.cfg.status_bar.clone();
        let list = |side: Side, before: &[String]| -> Vec<String> {
            let mut v: Vec<String> =
                st.modules.iter().filter(|(_, s)| *s == Some(side)).map(|(m, _)| m.to_string()).collect();
            v.extend(before.iter().filter(|m| m.starts_with("text:")).cloned());
            v
        };
        c.status_bar.left = list(Side::Left, &old.left);
        c.status_bar.center = list(Side::Center, &old.center);
        c.status_bar.right = list(Side::Right, &old.right);
        c
    }

    /// Load the direct shortcuts (as currently configured) for editing.
    fn load_binds(&mut self) {
        let mut c = self.edited_config();
        c.keys.style = "direct".into();
        let km = c.resolve().map(|r| r.keymap).unwrap_or_else(|_| {
            let mut d = Config::default();
            d.keys.style = "direct".into();
            d.resolved().keymap
        });
        let mut order: Vec<Action> = Vec::new();
        for (_, a) in DEFAULT_DIRECT {
            let a = Action::parse(a).unwrap();
            if !order.contains(&a) {
                order.push(a);
            }
        }
        for a in
            [Action::FocusNext, Action::ResizeMode, Action::RenameSession, Action::KillSession, Action::ReloadConfig]
        {
            if !order.contains(&a) {
                order.push(a);
            }
        }
        self.binds = order
            .into_iter()
            .map(|a| (a, km.bindings.iter().filter(|(_, b)| *b == a).map(|(k, _)| *k).collect()))
            .collect();
    }

    /// `[keys.direct_bindings]` entries that turn the defaults into `binds`.
    fn bind_overrides(&self) -> std::collections::BTreeMap<String, String> {
        let defaults: Vec<(Combo, Action)> =
            DEFAULT_DIRECT.iter().map(|(k, a)| (Combo::parse(k).unwrap(), Action::parse(a).unwrap())).collect();
        let now: Vec<(Combo, Action)> =
            self.binds.iter().flat_map(|(a, ks)| ks.iter().map(move |k| (*k, *a))).collect();
        let mut out = std::collections::BTreeMap::new();
        for (k, a) in &defaults {
            match now.iter().find(|(c, _)| c == k) {
                Some((_, b)) if b == a => {}
                Some((_, b)) => {
                    out.insert(k.config_name(), b.name());
                }
                None => {
                    out.insert(k.config_name(), "none".to_string());
                }
            }
        }
        for (k, a) in &now {
            if !defaults.iter().any(|(c, _)| c == k) {
                out.insert(k.config_name(), a.name());
            }
        }
        out
    }

    fn save_settings(&mut self) {
        let c = self.edited_config();
        let s = |v: &str| toml::Value::String(v.to_string());
        let b = toml::Value::Boolean;
        let arr = |v: &[String]| toml::Value::Array(v.iter().map(|x| toml::Value::String(x.clone())).collect());
        let values = vec![
            ("theme", "name", s(&c.theme.name)),
            ("ui", "icons", s(&c.ui.icons)),
            ("ui", "border", s(&c.ui.border)),
            ("ui", "symbol", s(&c.ui.symbol)),
            ("ui", "pane_frames", b(c.ui.pane_frames)),
            ("general", "tabs", b(c.general.tabs)),
            ("status_bar", "show", b(c.status_bar.show)),
            ("status_bar", "left", arr(&c.status_bar.left)),
            ("status_bar", "center", arr(&c.status_bar.center)),
            ("status_bar", "right", arr(&c.status_bar.right)),
            ("status_bar", "text", s(&c.status_bar.text)),
            ("status_bar", "style", s(&c.status_bar.style)),
            (
                "keys",
                "direct_bindings",
                toml::Value::Table(
                    c.keys.direct_bindings.iter().map(|(k, v)| (k.clone(), toml::Value::String(v.clone()))).collect(),
                ),
            ),
            ("status_bar", "position", s(&c.status_bar.position)),
            ("keys", "style", s(&c.keys.style)),
            ("keys", "prefix", s(&c.keys.prefix)),
            ("general", "mouse", b(c.general.mouse)),
        ];
        match crate::config::write_values(&values) {
            Ok(path) => {
                self.cfg = c;
                self.res = self.cfg.resolved();
                self.settings_dirty = false;
                let (n, failed) = session::reload_all();
                let mut msg = format!("saved to {} ✿", home_short(&path));
                if n > 0 {
                    msg.push_str(&format!(" · {n} session(s) updated"));
                }
                if !failed.is_empty() {
                    msg.push_str(&format!(" · not updated: {}", failed.join(", ")));
                }
                self.flash(msg, !failed.is_empty());
            }
            Err(e) => self.flash(e, true),
        }
    }

    // ───────────────────────────── drawing ─────────────────────────────

    fn hit(&self, r: Rect, h: Hit) {
        self.hits.borrow_mut().push((r, h));
    }

    fn draw(&mut self, f: &mut Frame) {
        // Settings preview the edited theme live.
        let res = if matches!(self.screen, Screen::Settings | Screen::Status | Screen::Keys) {
            self.edited_config().resolved()
        } else {
            self.res.clone()
        };
        let th = &res.theme;
        self.hits.borrow_mut().clear();
        f.fill(f.area(), Style::new(th.menu_fg, th.menu_bg));
        let hints: Vec<(&str, &str)> = match self.screen {
            Screen::Main => self.draw_main(f, &res),
            Screen::Manage => self.draw_list(f, &res, "Sessions", true),
            Screen::New => self.draw_new(f, &res),
            Screen::Settings => self.draw_settings(f, &res),
            Screen::Status => self.draw_status(f, &res),
            Screen::Keys => self.draw_keys(f, &res),
            Screen::Ssh => self.draw_ssh(f, &res),
        };
        if !matches!(self.overlay, Overlay::None) {
            // Overlays float above a dimmed menu.
            let to = crate::render::mix(res.theme.bg, crate::render::Color::Rgb(0, 0, 0), 0.35);
            f.fade(f.area(), to, 0.55);
        }
        let hints = match &self.overlay {
            Overlay::None => hints,
            Overlay::Confirm { message, .. } => {
                let (yes, no) = widgets::confirm(f, &res, message);
                self.hit(yes, Hit::Yes);
                self.hit(no, Hit::No);
                vec![("y", "yes"), ("n", "no")]
            }
            Overlay::Rename { from, input, error } => {
                widgets::prompt(f, &res, &format!("Rename '{from}'"), input, error.as_deref());
                vec![("⏎", "rename"), ("esc", "cancel")]
            }
            Overlay::StatusText { input } => {
                widgets::prompt(f, &res, "Status bar text", input, None);
                vec![("⏎", "ok"), ("esc", "cancel")]
            }
            Overlay::Capture { idx } => {
                let what = self.binds.get(*idx).map(|(a, _)| a.describe()).unwrap_or_default();
                widgets::message_box(
                    f,
                    &res,
                    "New shortcut",
                    &[&format!("Press the keys for \u{201c}{what}\u{201d}"), "", "Alt / Ctrl / F-keys work best."],
                );
                vec![("esc", "cancel"), ("backspace", "remove")]
            }
        };
        let bar = widgets::hint_bar(f, &res, &hints, self.message.as_ref().map(|(m, e)| (m.as_str(), *e)));
        for (r, label) in bar {
            let code = match label.as_str() {
                "esc" => Some(KeyCode::Esc),
                "⏎" => Some(KeyCode::Enter),
                "space" => Some(KeyCode::Char(' ')),
                l if l.chars().count() == 1 => l.chars().next().map(KeyCode::Char),
                _ => None,
            };
            if let Some(c) = code {
                self.hit(r, Hit::Key(c));
            }
        }
    }

    fn header(&self, f: &mut Frame, res: &Resolved, area: Rect) -> u16 {
        let th = &res.theme;
        let logo = if self.cfg.ui.logo {
            format!("{}  l a z y  {}", res.icons.logo, res.icons.logo)
        } else {
            "l a z y".into()
        };
        let x = area.x + area.w.saturating_sub(str_width(&logo)) / 2;
        f.text(x, area.y, &logo, Style::new(th.accent, th.menu_bg).bold(), area.right());
        area.y + 2
    }

    fn card(&self, f: &Frame, w: u16, h: u16) -> Rect {
        let area = Rect::new(0, 0, f.w, f.h.saturating_sub(1));
        area.centered(w.min(area.w.saturating_sub(2)), h.min(area.h))
    }

    fn draw_main(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let ic = &res.icons;
        let shown = self.sessions.len().min(5) as u16;
        let more = if self.sessions.len() > 5 { 1 } else { 0 };
        let h = 2 + MAIN_ITEMS as u16 + 1 + if shown > 0 { 1 + shown + more } else { 1 };
        let card = self.card(f, 58, h + 2);
        widgets::card_box(f, res, card);
        let inner = Rect::new(card.x + 3, card.y + 1, card.w.saturating_sub(6), card.h.saturating_sub(2));
        let mut y = self.header(f, res, inner);

        let n = self.sessions.len();
        let attach_label = if n == 0 {
            "Attach  (no sessions yet)".to_string()
        } else {
            format!("Attach  ({n} session{})", if n == 1 { "" } else { "s" })
        };
        let exit_label = match leave_word(self.autostart) {
            Some(w) => format!("Exit  ({w})"),
            None => "Exit".into(),
        };
        let items: [(&str, String, &str); MAIN_ITEMS] = [
            (ic.new, "Create".into(), "n"),
            (ic.attach, attach_label, "a"),
            (ic.settings, "Settings".into(), "s"),
            (ic.exit, exit_label, "q"),
        ];
        for (i, (icon, label, key)) in items.iter().enumerate() {
            let sel = i == self.main_sel;
            let r = Rect::new(inner.x, y, inner.w, 1);
            widgets::menu_item(f, res, r, icon, label, key, sel, i == 1 && n == 0);
            self.hit(r, Hit::Main(i));
            y += 1;
        }
        y += 1;
        if shown > 0 {
            f.text(inner.x, y, "Sessions", Style::new(th.accent2, th.menu_bg).bold(), inner.right());
            let line = "─".repeat(inner.w.saturating_sub(10) as usize);
            f.text(inner.x + 9, y, &line, Style::new(th.border_inactive, th.menu_bg), inner.right());
            y += 1;
            for (i, s) in self.sessions.iter().take(5).enumerate() {
                let r = Rect::new(inner.x, y, inner.w, 1);
                widgets::session_row(f, res, r, s, false);
                self.hit(r, Hit::Session(i));
                y += 1;
            }
            if self.sessions.len() > 5 {
                f.text(
                    inner.x + 2,
                    y,
                    &format!("… and {} more", self.sessions.len() - 5),
                    Style::new(th.muted, th.menu_bg),
                    inner.right(),
                );
            }
        } else {
            f.text(
                inner.x,
                y,
                "No sessions yet — create your first one ✿",
                Style::new(th.muted, th.menu_bg),
                inner.right(),
            );
        }
        if self.autostart {
            let w = leave_word(true).unwrap_or("quit");
            vec![("↑↓", "move"), ("⏎", "select"), ("n", "new"), ("a", "sessions"), ("!", "shell"), ("q", w)]
        } else {
            vec![("↑↓", "move"), ("⏎", "select"), ("n", "new"), ("a", "sessions"), ("s", "settings"), ("q", "quit")]
        }
    }

    fn draw_list(&self, f: &mut Frame, res: &Resolved, title: &str, manage: bool) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let rows = (self.sessions.len() as u16).clamp(1, 12);
        let card = self.card(f, 62, rows + 8);
        widgets::card_box(f, res, card);
        f.text(card.x + 2, card.y, &format!(" {title} "), Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(4));
        if self.sessions.is_empty() {
            f.text(inner.x, inner.y, "No sessions yet.", Style::new(th.menu_fg, th.menu_bg), inner.right());
            f.text(inner.x, inner.y + 2, "Press n to create one ✿", Style::new(th.muted, th.menu_bg), inner.right());
            return vec![("n", "new session"), ("esc", "back")];
        }
        let head = format!("    {:<20} {:<9} {}", "NAME", "STATUS", "LAST ATTACHED");
        f.text(inner.x, inner.y, &head, Style::new(th.muted, th.menu_bg), inner.right());
        let visible = inner.h.saturating_sub(2) as usize;
        let start = self.list_sel.saturating_sub(visible.saturating_sub(1));
        for (row, i) in (start..self.sessions.len()).take(visible).enumerate() {
            let r = Rect::new(inner.x, inner.y + 1 + row as u16, inner.w, 1);
            widgets::session_row(f, res, r, &self.sessions[i], i == self.list_sel);
            self.hit(r, Hit::Session(i));
        }
        if manage {
            vec![("↑↓", "move"), ("⏎", "attach"), ("r", "rename"), ("x", "end"), ("n", "new"), ("esc", "back")]
        } else {
            vec![("↑↓", "move"), ("⏎", "attach"), ("n", "new"), ("esc", "back")]
        }
    }

    fn draw_new(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let card = self.card(f, 72, 20);
        widgets::card_box(f, res, card);
        f.text(card.x + 2, card.y, " Create a new session ", Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(3));
        let fm = &self.form;
        let placeholder = session::suggest_name(
            &self.sessions.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
            &self.cfg.session_names(),
        );
        let mut cursor = None;
        let label_w = 11;
        let field = |f: &mut Frame, y: u16, label: &str, input: &TextInput, focused: bool, ph: &str| {
            let ls =
                if focused { Style::new(th.accent, th.menu_bg).bold() } else { Style::new(th.menu_fg, th.menu_bg) };
            f.text(inner.x, y, label, ls, inner.right());
            let r = Rect::new(inner.x + label_w, y, inner.w.saturating_sub(label_w), 1);
            widgets::input_field(f, res, r, input, focused, ph)
        };
        if let Some(c) = field(f, inner.y, "Name", &fm.name, fm.field == 0, &placeholder) {
            cursor = Some(c);
        }
        if let Some(c) = field(f, inner.y + 2, "Directory", &fm.dir, fm.field == 1, "~") {
            cursor = Some(c);
        }
        self.hit(Rect::new(inner.x, inner.y, inner.w, 1), Hit::Field(0));
        self.hit(Rect::new(inner.x, inner.y + 2, inner.w, 1), Hit::Field(1));
        let ly = inner.y + 4;
        let ls =
            if fm.field == 2 { Style::new(th.accent, th.menu_bg).bold() } else { Style::new(th.menu_fg, th.menu_bg) };
        f.text(inner.x, ly, "Layout", ls, inner.right());
        let cards = widgets::layout_picker(
            f,
            res,
            &self.cfg,
            Rect::new(inner.x, ly + 1, inner.w, 8),
            &self.layouts,
            fm.layout,
            fm.field == 2,
        );
        for (r, i) in cards {
            self.hit(r, Hit::Layout(i));
        }

        let by = inner.y + 14;
        let create_sel = fm.field == 3;
        let btn = format!(" {} Create & attach ", res.icons.new);
        let bs = if create_sel {
            Style::new(th.selected_fg, th.selected_bg).bold()
        } else {
            Style::new(th.accent, th.menu_bg).bold()
        };
        let bx = inner.x + inner.w.saturating_sub(str_width(&btn)) / 2;
        f.text(bx, by, &btn, bs, inner.right());
        self.hit(Rect::new(bx, by, str_width(&btn), 1), Hit::Create);
        if let Some(e) = &fm.error {
            let e = truncate(e, inner.w);
            let x = inner.x + inner.w.saturating_sub(str_width(&e)) / 2;
            f.text(x, by + 1, &e, Style::new(th.warning, th.menu_bg), inner.right());
        }
        f.cursor = cursor;
        if fm.field == 2 {
            vec![("←→", "layout"), ("↑↓/tab", "field"), ("⏎", "create"), ("esc", "back")]
        } else {
            vec![("↑↓/tab", "field"), ("⏎", "create"), ("esc", "back")]
        }
    }

    fn draw_settings(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let n = self.settings.len();
        let card = self.card(f, 74, n as u16 + 16);
        widgets::card_box(f, res, card);
        let title = if self.settings_dirty { " Settings  • unsaved " } else { " Settings " };
        f.text(card.x + 2, card.y, title, Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(3));
        let direct = self.setting("Key style") == "direct";
        let mut y = inner.y;
        for (i, st) in self.settings.iter().enumerate() {
            let shortcuts = st.label == "Prefix key" && direct;
            let cur = &st.options[st.index];
            let value = if shortcuts {
                "customize ›".to_string()
            } else if st.label == "Symbol" {
                let glyph = theme::symbol(cur, self.setting("Icons") == "nerd").map(|(l, _)| l).unwrap_or("");
                format!("‹ {glyph} {cur} ›")
            } else {
                format!("‹ {cur} ›")
            };
            let r = Rect::new(inner.x, y, inner.w, 1);
            let label = if shortcuts { "Shortcuts" } else { st.label };
            widgets::setting_row(f, res, r, label, &value, i == self.settings_sel, false);
            self.hit(r, Hit::Setting(i));
            y += 1;
        }
        let specials = [
            ("Status bar", "open ›".to_string()),
            ("Auto Start", "open ›".to_string()),
            ("Save", "write config.toml ✓".to_string()),
        ];
        for (k, (label, value)) in specials.iter().enumerate() {
            let r = Rect::new(inner.x, y, inner.w, 1);
            widgets::setting_row(f, res, r, label, value, self.settings_sel == n + k, false);
            self.hit(r, Hit::Setting(n + k));
            y += 1;
        }
        // Tips for the choices that depend on the terminal you type in.
        let tip = if direct && (cfg!(target_os = "macos") || std::env::var_os("SSH_TTY").is_some()) {
            "Mac: turn on \"Option as Meta/Alt\" in your terminal for Alt keys"
        } else if self.setting("Icons") == "nerd" {
            "Nerd icons need a Nerd Font in the terminal you type in (not on the server)"
        } else {
            ""
        };
        f.text(
            inner.x + 3,
            y,
            &truncate(tip, inner.w.saturating_sub(3)),
            Style::new(th.muted, th.menu_bg),
            inner.right(),
        );
        y += 1;
        f.text(inner.x, y, "Preview", Style::new(th.accent2, th.menu_bg).bold(), inner.right());
        widgets::preview(f, res, &self.edited_config(), Rect::new(inner.x, y + 1, inner.w, 8));

        if self.settings_sel < n {
            vec![("↑↓", "move"), ("←→", "change"), ("⏎", "save"), ("esc", "back")]
        } else {
            vec![("↑↓", "move"), ("⏎", "open"), ("esc", "back")]
        }
    }

    fn draw_keys(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let card = self.card(f, 60, self.binds.len() as u16 + 6);
        widgets::card_box(f, res, card);
        f.text(card.x + 2, card.y, " Shortcuts ", Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(4));
        let visible = (inner.h as usize).max(1);
        let start = self.binds_sel.saturating_sub(visible - 1);
        for (row, i) in (start..self.binds.len()).take(visible).enumerate() {
            let (a, keys) = &self.binds[i];
            let r = Rect::new(inner.x, inner.y + row as u16, inner.w, 1);
            let v = if keys.is_empty() {
                "—".to_string()
            } else {
                keys.iter().map(|k| k.to_string()).collect::<Vec<_>>().join("  ")
            };
            widgets::setting_row_at(f, res, r, &a.describe(), &v, i == self.binds_sel, keys.is_empty(), 22);
            self.hit(r, Hit::Bind(i));
        }
        vec![("↑↓", "move"), ("⏎", "change"), ("r", "default"), ("esc", "back")]
    }

    fn draw_status(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let st = &self.status;
        let rows = st.modules.len() + STATUS_HEAD;
        let card = self.card(f, 64, rows as u16 + 8);
        widgets::card_box(f, res, card);
        f.text(card.x + 2, card.y, " Status bar ", Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(4));
        // Rows that fit, scrolled to keep the selection visible; 3 lines for the preview.
        let visible = (inner.h.saturating_sub(3) as usize).max(1);
        let start = st.sel.saturating_sub(visible - 1);
        for (row, i) in (start..rows).take(visible).enumerate() {
            let r = Rect::new(inner.x, inner.y + row as u16, inner.w, 1);
            let sel = i == st.sel;
            if i == 0 {
                let v = format!("‹ {} ›", POSITIONS[st.position]);
                widgets::setting_row_at(f, res, r, "Position", &v, sel, false, 34);
            } else if i == 1 {
                let v = format!("‹ {} ›", STYLES[st.style]);
                widgets::setting_row_at(f, res, r, "Style", &v, sel, false, 34);
            } else {
                let (m, side) = st.modules[i - STATUS_HEAD];
                let check = if side.is_some() { "[✓]" } else { "[ ]" };
                let label = format!("{check} {}", crate::config::module_label(m));
                let mut v = side.map(|s| format!("‹ {} ›", s.name())).unwrap_or_default();
                if m == "text" {
                    let t = if st.text.is_empty() {
                        "⏎ to write".to_string()
                    } else {
                        format!("\u{201c}{}\u{201d}", truncate(&st.text, 14))
                    };
                    v = if v.is_empty() { t } else { format!("{v} {t}") };
                }
                widgets::setting_row_at(f, res, r, &label, &v, sel, side.is_none(), 34);
            }
            self.hit(r, Hit::Status(i));
        }
        let py = inner.y + visible as u16 + 1;
        f.text(inner.x, py, "Preview", Style::new(th.accent2, th.menu_bg).bold(), inner.right());
        let cfg = self.edited_config();
        if cfg.status_bar.show {
            widgets::status_preview(f, res, &cfg, Rect::new(inner.x, py + 1, inner.w, 1));
        } else {
            f.text(inner.x, py + 1, "(hidden)", Style::new(th.muted, th.menu_bg), inner.right());
        }
        if st.sel == 0 {
            vec![("↑↓", "move"), ("←→", "position"), ("esc", "back")]
        } else if st.sel == 1 {
            vec![("↑↓", "move"), ("←→", "simple/badges/deluxe"), ("esc", "back")]
        } else if st.modules[st.sel - STATUS_HEAD].0 == "text" {
            vec![("↑↓", "move"), ("space", "on/off"), ("⏎", "write text"), ("←→", "left/center/right"), ("esc", "back")]
        } else {
            vec![("↑↓", "move"), ("space", "on/off"), ("←→", "left/center/right"), ("esc", "back")]
        }
    }

    fn draw_ssh(&self, f: &mut Frame, res: &Resolved) -> Vec<(&'static str, &'static str)> {
        let th = &res.theme;
        let card = self.card(f, 76, 26);
        widgets::card_box(f, res, card);
        f.text(card.x + 2, card.y, " Auto Start ", Style::new(th.accent, th.menu_bg).bold(), card.right());
        let inner = Rect::new(card.x + 3, card.y + 2, card.w.saturating_sub(6), card.h.saturating_sub(3));
        let normal = Style::new(th.menu_fg, th.menu_bg);
        let muted = Style::new(th.muted, th.menu_bg);
        let mut y = inner.y;
        for line in [
            "Show this menu by itself when a terminal opens.",
            "Only interactive shells: scp, sftp, rsync and `ssh host cmd` are never touched. \
             Editor terminals (VS Code, JetBrains) and tmux are skipped.",
        ] {
            for l in crate::render::wrap(line, inner.w) {
                f.text(inner.x, y, &l, normal, inner.right());
                y += 1;
            }
        }
        y += 1;
        let a = self.auto;
        let onoff = |b: bool| if b { "‹ on ›" } else { "‹ off ›" };
        let rc = shell::rc_file(&self.ssh_shell).map(|p| home_short(&p)).unwrap_or_default();
        let rows = [
            ("SSH login", onoff(a.ssh).to_string(), false),
            ("Local terminal", onoff(a.local).to_string(), false),
            (
                "  when you leave",
                if a.local_close { "‹ close the window ›" } else { "‹ back to the shell ›" }.to_string(),
                !a.local,
            ),
            ("Shell", format!("‹ {} ›  {}", self.ssh_shell, rc), false),
        ];
        for (i, (label, value, disabled)) in rows.iter().enumerate() {
            let r = Rect::new(inner.x, y, inner.w, 1);
            widgets::setting_row_at(f, res, r, label, value, self.auto_sel == i, *disabled, 22);
            self.hit(r, Hit::Auto(i));
            y += 1;
        }
        y += 1;
        let installed = shell::installed(&self.ssh_shell);
        let (st, sc) = match installed {
            _ if installed.is_some_and(|i| i == a) && shell::is_current(&self.ssh_shell, a) => {
                ("enabled ✿", th.accent3)
            }
            None if !a.any() => ("not enabled", th.muted),
            Some(i) if i == a => ("enabled (older snippet — press ⏎ to update)", th.warning),
            _ => ("not applied yet — press ⏎ to save", th.warning),
        };
        f.text(inner.x + 3, y, "Status", normal, inner.right());
        f.text(inner.x + 22, y, st, Style::new(sc, th.menu_bg).bold(), inner.right());
        y += 2;
        // What saving does, in one place.
        if a.any() {
            f.text(inner.x, y, &format!("⏎ saves to {rc}. From then on:"), normal.bold(), inner.right());
            y += 1;
            for (what, then) in shell::summary(a) {
                f.text(inner.x + 1, y, what, normal, inner.right());
                f.text(inner.x + 17, y, then, Style::new(th.accent2, th.menu_bg), inner.right());
                y += 1;
            }
            if let Some(p) = shell::login_file_to_fix(&self.ssh_shell, a) {
                let warn = Style::new(th.warning, th.menu_bg);
                let p = home_short(&p);
                f.text(inner.x, y, &format!("! Login shells skip {rc}. Add this to {p}:"), warn, inner.right());
                f.text(inner.x + 2, y + 1, shell::BASH_LOGIN_LINE, warn, inner.right());
                y += 2;
            }
            y += 1;
        }
        if a.any() && y + 1 < inner.bottom() {
            f.text(inner.x, y, "The snippet (you can also add it by hand):", muted, inner.right());
            y += 1;
            let snip = shell::snippet(&self.ssh_shell, a).unwrap_or_default();
            for l in snip.lines() {
                if y >= inner.bottom() {
                    break;
                }
                f.text(
                    inner.x + 1,
                    y,
                    &truncate(l, inner.w.saturating_sub(1)),
                    Style::new(th.accent2, th.menu_bg),
                    inner.right(),
                );
                y += 1;
            }
        }
        vec![("↑↓", "move"), ("←→", "change"), ("⏎", "save"), ("esc", "back")]
    }

    // ───────────────────────────── input ─────────────────────────────

    fn key(&mut self, k: KeyEvent) -> Option<MenuResult> {
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            return Some(MenuResult::Exit);
        }
        self.message = None;
        // Backspace goes back like Esc, except where it edits text.
        let typing =
            matches!(self.overlay, Overlay::Rename { .. } | Overlay::StatusText { .. } | Overlay::Capture { .. })
                || (matches!(self.overlay, Overlay::None) && self.screen == Screen::New && self.form.field < 2);
        let top = matches!(self.overlay, Overlay::None) && self.screen == Screen::Main;
        let k = if k.code == KeyCode::Backspace && !typing && !top {
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        } else {
            k
        };
        match std::mem::replace(&mut self.overlay, Overlay::None) {
            Overlay::None => {}
            Overlay::Confirm { message, action } => {
                match k.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => return self.confirmed(action),
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {}
                    _ => self.overlay = Overlay::Confirm { message, action },
                }
                return None;
            }
            Overlay::Capture { idx } => {
                self.capture(idx, k);
                return None;
            }
            Overlay::StatusText { mut input } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        self.status.text = input.text.trim().to_string();
                        if let Some(row) = self.status.modules.iter_mut().find(|(m, _)| *m == "text") {
                            if row.1.is_none() && !self.status.text.is_empty() {
                                row.1 = Some(Side::Right);
                            }
                        }
                        self.settings_dirty = true;
                    }
                    _ => {
                        input.key(&k);
                        self.overlay = Overlay::StatusText { input };
                    }
                }
                return None;
            }
            Overlay::Rename { from, mut input, .. } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        let new = input.text.trim().to_string();
                        match session::rename(&from, &new) {
                            Ok(()) => {
                                self.flash(format!("renamed '{from}' → '{new}' ✿"), false);
                                self.refresh();
                            }
                            Err(e) => self.overlay = Overlay::Rename { from, input, error: Some(e) },
                        }
                    }
                    _ => {
                        input.key(&k);
                        self.overlay = Overlay::Rename { from, input, error: None };
                    }
                }
                return None;
            }
        }
        match self.screen {
            Screen::Main => self.key_main(k),
            Screen::Manage => self.key_list(k),
            Screen::New => self.key_new(k),
            Screen::Settings => self.key_settings(k),
            Screen::Ssh => self.key_ssh(k),
            Screen::Status => self.key_status(k),
            Screen::Keys => self.key_keys(k),
        }
    }

    fn confirmed(&mut self, action: ConfirmAction) -> Option<MenuResult> {
        match action {
            ConfirmAction::Kill(name) => match session::kill(&name) {
                Ok(()) => {
                    self.flash(format!("ended '{name}'"), false);
                    std::thread::sleep(Duration::from_millis(80));
                    self.refresh();
                }
                Err(e) => self.flash(e, true),
            },
            ConfirmAction::InstallAuto(sh, opts) => match shell::install(&sh, opts) {
                Ok(p) => self.flash(format!("saved to {} ✿ — open a new terminal to see it", home_short(&p)), false),
                Err(e) => self.flash(e, true),
            },
            ConfirmAction::UninstallAuto(sh) => match shell::uninstall(&sh) {
                Ok(p) => self.flash(format!("removed from {}", home_short(&p)), false),
                Err(e) => self.flash(e, true),
            },
            ConfirmAction::DiscardSettings => {
                self.settings_dirty = false;
                self.load_settings();
                return self.leave_settings();
            }
        }
        None
    }

    fn open_new(&mut self) {
        self.form.error = None;
        self.form.field = 0;
        self.form.name = TextInput::new("");
        self.screen = Screen::New;
    }

    fn key_main(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let choose = |app: &mut App, i: usize| -> Option<MenuResult> {
            match i {
                0 => app.open_new(),
                1 => {
                    app.refresh();
                    if app.sessions.is_empty() {
                        app.flash("no sessions yet — create one first ✿", false);
                    } else {
                        app.list_sel = 0;
                        app.screen = Screen::Manage;
                    }
                }
                2 => {
                    app.load_settings();
                    app.settings_sel = 0;
                    app.screen = Screen::Settings;
                }
                _ => return Some(MenuResult::Exit),
            }
            None
        };
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.main_sel = (self.main_sel + MAIN_ITEMS - 1) % MAIN_ITEMS,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.main_sel = (self.main_sel + 1) % MAIN_ITEMS,
            KeyCode::Enter | KeyCode::Right => return choose(self, self.main_sel),
            KeyCode::Char('n') => return choose(self, 0),
            KeyCode::Char('a') | KeyCode::Char('m') => return choose(self, 1),
            KeyCode::Char('s') => return choose(self, 2),
            KeyCode::Char('q') | KeyCode::Esc => return Some(MenuResult::Exit),
            KeyCode::Char('!') if self.autostart => return Some(MenuResult::Shell),
            _ => {}
        }
        None
    }

    fn key_list(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let n = self.sessions.len();
        let manage = self.screen == Screen::Manage;
        match k.code {
            KeyCode::Esc | KeyCode::Left | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') if n > 0 => self.list_sel = (self.list_sel + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') if n > 0 => self.list_sel = (self.list_sel + 1) % n,
            KeyCode::Enter if n > 0 => return Some(MenuResult::Attach(self.sessions[self.list_sel].name.clone())),
            KeyCode::Char('n') => self.open_new(),
            KeyCode::Char('r') if manage && n > 0 => {
                let from = self.sessions[self.list_sel].name.clone();
                self.overlay = Overlay::Rename { input: TextInput::new(&from), from, error: None };
            }
            KeyCode::Char('x') | KeyCode::Char('d') | KeyCode::Delete if manage && n > 0 => {
                let s = &self.sessions[self.list_sel];
                let extra = if s.clients > 0 { " Someone is attached to it right now." } else { "" };
                self.overlay = Overlay::Confirm {
                    message: format!("End session '{}'? Its {} pane(s) will be stopped.{extra}", s.name, s.panes),
                    action: ConfirmAction::Kill(s.name.clone()),
                };
            }
            _ => {}
        }
        None
    }

    fn create_from_form(&mut self) -> Option<MenuResult> {
        let taken: Vec<String> = self.sessions.iter().map(|s| s.name.clone()).collect();
        let name = match self.form.name.text.trim() {
            "" => session::suggest_name(&taken, &self.cfg.session_names()),
            n => n.to_string(),
        };
        if let Err(e) = session::validate_name(&name) {
            self.form.error = Some(e);
            self.form.field = 0;
            return None;
        }
        if session::exists(&name) {
            self.form.error = Some(format!("'{name}' already exists — pick another name"));
            self.form.field = 0;
            return None;
        }
        let dir = expand(self.form.dir.text.trim());
        if !dir.is_dir() {
            self.form.error = Some(format!("{} is not a directory", self.form.dir.text.trim()));
            self.form.field = 1;
            return None;
        }
        let layout = self.layouts[self.form.layout].clone();
        match session::create(&name, &layout, Some(&dir)) {
            Ok(()) => Some(MenuResult::Attach(name)),
            Err(e) => {
                self.form.error = Some(e);
                None
            }
        }
    }

    fn key_new(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let nl = self.layouts.len();
        match k.code {
            KeyCode::Esc => {
                self.screen = Screen::Main;
                return None;
            }
            KeyCode::Tab | KeyCode::Down => {
                self.form.field = (self.form.field + 1) % 4;
                return None;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.form.field = (self.form.field + 3) % 4;
                return None;
            }
            KeyCode::Enter => return self.create_from_form(),
            _ => {}
        }
        self.form.error = None;
        match self.form.field {
            0 => self.form.name.key(&k),
            1 => self.form.dir.key(&k),
            2 => match k.code {
                KeyCode::Left | KeyCode::Char('h') => self.form.layout = (self.form.layout + nl - 1) % nl,
                KeyCode::Right | KeyCode::Char('l') => self.form.layout = (self.form.layout + 1) % nl,
                KeyCode::Char(c @ '1'..='9') => {
                    let i = c as usize - '1' as usize;
                    if i < nl {
                        self.form.layout = i;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        None
    }

    fn leave_settings(&mut self) -> Option<MenuResult> {
        if self.settings_only {
            return Some(MenuResult::Exit);
        }
        self.screen = Screen::Main;
        None
    }

    fn key_settings(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let n = self.settings.len();
        let total = n + 3;
        let direct = self.setting("Key style") == "direct";
        let on_shortcuts = direct && self.settings.get(self.settings_sel).is_some_and(|s| s.label == "Prefix key");
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if self.settings_dirty {
                    self.overlay = Overlay::Confirm {
                        message: "Leave without saving your changes?".into(),
                        action: ConfirmAction::DiscardSettings,
                    };
                    return None;
                }
                return self.leave_settings();
            }
            KeyCode::Up | KeyCode::Char('k') => self.settings_sel = (self.settings_sel + total - 1) % total,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.settings_sel = (self.settings_sel + 1) % total,
            // Direct style: the prefix row opens the shortcut editor.
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') | KeyCode::Char('l') if on_shortcuts => {
                if self.binds.is_empty() {
                    self.load_binds();
                }
                self.binds_sel = 0;
                self.screen = Screen::Keys;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') | KeyCode::Char(' ')
                if self.settings_sel < n =>
            {
                let s = &mut self.settings[self.settings_sel];
                let len = s.options.len();
                s.index = if matches!(k.code, KeyCode::Left | KeyCode::Char('h')) {
                    (s.index + len - 1) % len
                } else {
                    (s.index + 1) % len
                };
                self.settings_dirty = true;
            }
            KeyCode::Enter | KeyCode::Right if self.settings_sel == n => {
                self.status.sel = 0;
                self.screen = Screen::Status;
            }
            KeyCode::Enter | KeyCode::Right if self.settings_sel == n + 1 => self.open_auto(),
            KeyCode::Enter => self.save_settings(),
            _ => {}
        }
        None
    }

    fn key_keys(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let n = self.binds.len().max(1);
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.screen = Screen::Settings,
            KeyCode::Up | KeyCode::Char('k') => self.binds_sel = (self.binds_sel + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.binds_sel = (self.binds_sel + 1) % n,
            KeyCode::Enter | KeyCode::Char(' ') => self.overlay = Overlay::Capture { idx: self.binds_sel },
            KeyCode::Char('r') => {
                if let Some((a, keys)) = self.binds.get(self.binds_sel).cloned() {
                    let defaults: Vec<Combo> = DEFAULT_DIRECT
                        .iter()
                        .filter(|(_, b)| Action::parse(b) == Some(a))
                        .map(|(k, _)| Combo::parse(k).unwrap())
                        .collect();
                    // Take the default keys back from whoever has them now.
                    for (_, ks) in &mut self.binds {
                        ks.retain(|k| !defaults.contains(k));
                    }
                    self.binds[self.binds_sel].1 = defaults;
                    if keys != self.binds[self.binds_sel].1 {
                        self.settings_dirty = true;
                    }
                    self.flash(format!("{} is back to default", a.describe()), false);
                }
            }
            _ => {}
        }
        None
    }

    /// The key pressed while waiting for a new shortcut.
    fn capture(&mut self, idx: usize, k: KeyEvent) {
        match k.code {
            KeyCode::Esc => return,
            KeyCode::Backspace if k.modifiers.is_empty() => {
                if let Some(b) = self.binds.get_mut(idx) {
                    b.1.clear();
                    let what = b.0.describe();
                    self.settings_dirty = true;
                    self.flash(format!("{what} has no shortcut now"), false);
                }
                return;
            }
            _ => {}
        }
        let combo = Combo::from_event(&k);
        let mods = combo.mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let plain = match combo.code {
            KeyCode::Char(c) => c.is_ascii(),
            KeyCode::Enter | KeyCode::Tab | KeyCode::Backspace | KeyCode::Esc => true,
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => true,
            _ => false,
        };
        if plain && !mods {
            self.flash(format!("{combo} is for typing — try Alt or Ctrl with it"), true);
            self.overlay = Overlay::Capture { idx };
            return;
        }
        if combo == Combo::parse("Ctrl+c").unwrap() {
            self.flash("Ctrl+c stops programs — pick another key", true);
            self.overlay = Overlay::Capture { idx };
            return;
        }
        let mut moved = None;
        for (i, (a, ks)) in self.binds.iter_mut().enumerate() {
            if i != idx && ks.contains(&combo) {
                ks.retain(|c| *c != combo);
                moved = Some(a.describe());
            }
        }
        if let Some(b) = self.binds.get_mut(idx) {
            b.1 = vec![combo];
            self.settings_dirty = true;
            let what = b.0.describe();
            match moved {
                Some(from) => self.flash(format!("{combo} → {what} (taken from {from})"), false),
                None => self.flash(format!("{combo} → {what}"), false),
            }
        }
    }

    fn key_status(&mut self, k: KeyEvent) -> Option<MenuResult> {
        let rows = self.status.modules.len() + STATUS_HEAD;
        let st = &mut self.status;
        let module = st.sel.checked_sub(STATUS_HEAD);
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.screen = Screen::Settings,
            KeyCode::Up | KeyCode::Char('k') => st.sel = (st.sel + rows - 1) % rows,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => st.sel = (st.sel + 1) % rows,
            KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                let back = matches!(k.code, KeyCode::Left | KeyCode::Char('h'));
                match module {
                    None if st.sel == 0 => {
                        st.position = if back { (st.position + 2) % 3 } else { (st.position + 1) % 3 }
                    }
                    None => st.style = if back { (st.style + 2) % 3 } else { (st.style + 1) % 3 },
                    Some(m) => {
                        if let Some(side) = st.modules[m].1 {
                            st.modules[m].1 = Some(side.next(back));
                        }
                    }
                }
                self.settings_dirty = true;
            }
            KeyCode::Enter if module.is_some_and(|m| st.modules[m].0 == "text") => {
                let input = TextInput::new(&st.text);
                self.overlay = Overlay::StatusText { input };
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                match module {
                    None if st.sel == 0 => st.position = (st.position + 1) % 3,
                    None => st.style = (st.style + 1) % 3,
                    Some(m) => {
                        let (name, side) = st.modules[m];
                        st.modules[m].1 = match side {
                            Some(_) => None,
                            None if matches!(name, "logo" | "session" | "tabs") => Some(Side::Left),
                            None => Some(Side::Right),
                        };
                    }
                }
                self.settings_dirty = true;
            }
            _ => {}
        }
        None
    }

    fn open_auto(&mut self) {
        self.auto = shell::installed(&self.ssh_shell).unwrap_or(shell::Autostart { ssh: false, ..Default::default() });
        self.auto_sel = 0;
        self.screen = Screen::Ssh;
    }

    fn key_ssh(&mut self, k: KeyEvent) -> Option<MenuResult> {
        const SHELLS: [&str; 3] = ["zsh", "bash", "fish"];
        const ROWS: usize = 4;
        let change = |app: &mut App, forward: bool| match app.auto_sel {
            0 => app.auto.ssh = !app.auto.ssh,
            1 => app.auto.local = !app.auto.local,
            2 if app.auto.local => app.auto.local_close = !app.auto.local_close,
            3 => {
                let cur = SHELLS.iter().position(|s| *s == app.ssh_shell).unwrap_or(0);
                app.ssh_shell = SHELLS[if forward { (cur + 1) % 3 } else { (cur + 2) % 3 }].into();
                // Show what that shell's rc file has.
                app.auto =
                    shell::installed(&app.ssh_shell).unwrap_or(shell::Autostart { ssh: false, ..Default::default() });
            }
            _ => {}
        };
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => self.screen = Screen::Settings,
            KeyCode::Up | KeyCode::Char('k') => self.auto_sel = (self.auto_sel + ROWS - 1) % ROWS,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.auto_sel = (self.auto_sel + 1) % ROWS,
            KeyCode::Left | KeyCode::Char('h') => change(self, false),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') => change(self, true),
            KeyCode::Enter => {
                let rc = shell::rc_file(&self.ssh_shell).map(|p| home_short(&p)).unwrap_or_default();
                let installed = shell::installed(&self.ssh_shell);
                if self.auto.any() {
                    if installed == Some(self.auto) && shell::is_current(&self.ssh_shell, self.auto) {
                        self.flash("already saved ✿", false);
                    } else {
                        self.overlay = Overlay::Confirm {
                            message: format!(
                                "Save the Auto Start snippet to {rc}? Nothing else in the file is changed.\n{}",
                                shell::summary(self.auto).map(|(what, then)| format!("· {what}: {then}")).join("\n")
                            ),
                            action: ConfirmAction::InstallAuto(self.ssh_shell.clone(), self.auto),
                        };
                    }
                } else if installed.is_some() {
                    self.overlay = Overlay::Confirm {
                        message: format!("Turn Auto Start off and remove the snippet from {rc}?"),
                        action: ConfirmAction::UninstallAuto(self.ssh_shell.clone()),
                    };
                }
            }
            _ => {}
        }
        None
    }
}

impl App {
    fn mouse(&mut self, m: MouseEvent) -> Option<MenuResult> {
        let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
        let hit = self.hits.borrow().iter().rev().find(|(r, _)| r.contains(m.column, m.row)).map(|(_, h)| *h);
        let overlay = !matches!(self.overlay, Overlay::None);
        match m.kind {
            MouseEventKind::ScrollUp => return self.key(key(KeyCode::Up)),
            MouseEventKind::ScrollDown => return self.key(key(KeyCode::Down)),
            // Hovering moves the highlight.
            MouseEventKind::Moved if !overlay => match (hit, self.screen) {
                (Some(Hit::Main(i)), Screen::Main) => self.main_sel = i,
                (Some(Hit::Session(i)), Screen::Manage) => self.list_sel = i,
                (Some(Hit::Setting(i)), Screen::Settings) => self.settings_sel = i,
                (Some(Hit::Status(i)), Screen::Status) => self.status.sel = i,
                (Some(Hit::Bind(i)), Screen::Keys) => self.binds_sel = i,
                (Some(Hit::Auto(i)), Screen::Ssh) => self.auto_sel = i,
                _ => {}
            },
            MouseEventKind::Down(MouseButton::Left) => match hit {
                Some(Hit::Key(c)) => return self.key(key(c)),
                Some(Hit::Yes) => return self.key(key(KeyCode::Char('y'))),
                Some(Hit::No) => return self.key(key(KeyCode::Char('n'))),
                _ if overlay => {}
                Some(Hit::Main(i)) => {
                    self.main_sel = i;
                    return self.key(key(KeyCode::Enter));
                }
                Some(Hit::Session(i)) => {
                    if self.screen == Screen::Main || self.list_sel == i {
                        return self.sessions.get(i).map(|s| MenuResult::Attach(s.name.clone()));
                    }
                    self.list_sel = i;
                }
                Some(Hit::Field(i)) => self.form.field = i,
                Some(Hit::Layout(i)) => {
                    self.form.field = 2;
                    self.form.layout = i;
                }
                Some(Hit::Create) => {
                    self.form.field = 3;
                    return self.key(key(KeyCode::Enter));
                }
                Some(Hit::Bind(i)) => {
                    if self.binds_sel == i {
                        self.overlay = Overlay::Capture { idx: i };
                    }
                    self.binds_sel = i;
                }
                Some(Hit::Status(i)) => {
                    self.status.sel = i;
                    return self.key(key(KeyCode::Char(' ')));
                }
                Some(Hit::Auto(i)) => {
                    self.auto_sel = i;
                    return self.key(key(KeyCode::Right));
                }
                Some(Hit::Setting(i)) => {
                    if self.settings_sel != i {
                        self.settings_sel = i;
                    } else if i < self.settings.len() {
                        return self.key(key(KeyCode::Right));
                    } else {
                        return self.key(key(KeyCode::Enter));
                    }
                }
                None => {}
            },
            _ => {}
        }
        None
    }
}

fn run(app: &mut App) -> Result<MenuResult, String> {
    let guard = TermGuard::enter(app.cfg.general.mouse)?;
    let writer = Writer { truecolor: app.cfg.truecolor() };
    let mut prev: Option<Frame> = None;
    let mut out = io::stdout();
    let mut last_view = (app.screen, false);
    let result = loop {
        // Repaint everything when the view changes, so nothing from the
        // previous screen can linger.
        let view = (app.screen, !matches!(app.overlay, Overlay::None));
        if view != last_view {
            prev = None;
            last_view = view;
        }
        let (w, h) = crate::sys::term_size();
        let mut f = Frame::new(w, h);
        app.draw(&mut f);
        let mut buf = Vec::new();
        writer.diff(prev.as_ref(), &f, &mut buf);
        let _ = out.write_all(&buf);
        let _ = out.flush();
        prev = Some(f);

        // Refresh the session list every few seconds while idle.
        match event::poll(Duration::from_secs(3)) {
            Ok(true) => {}
            Ok(false) => {
                if matches!(app.screen, Screen::Main | Screen::Manage) {
                    app.refresh();
                }
                continue;
            }
            Err(e) => break Err(e.to_string()),
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind != KeyEventKind::Release => {
                if let Some(r) = app.key(k) {
                    break Ok(r);
                }
            }
            Ok(Event::Resize(_, _)) => prev = None,
            Ok(Event::Mouse(m)) => {
                if let Some(r) = app.mouse(m) {
                    break Ok(r);
                }
            }
            Ok(Event::Paste(text)) => {
                let input = match (&mut app.overlay, app.screen, app.form.field) {
                    (Overlay::Rename { input, .. } | Overlay::StatusText { input }, _, _) => Some(input),
                    (Overlay::None, Screen::New, 0) => Some(&mut app.form.name),
                    (Overlay::None, Screen::New, 1) => Some(&mut app.form.dir),
                    _ => None,
                };
                if let Some(i) = input {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        i.insert(c);
                    }
                }
            }
            Ok(_) => {}
            Err(e) => break Err(e.to_string()),
        }
    };
    drop(guard);
    result
}

/// `exit_selected`: start with the cursor on Exit (after leaving a session
/// with `exit`).
/// What leaving the menu does to the shell that started it.
fn leave_word(ends_shell: bool) -> Option<&'static str> {
    if !ends_shell {
        None
    } else if std::env::var_os("SSH_TTY").is_some() {
        Some("log out")
    } else {
        Some("close")
    }
}

pub fn run_menu(cfg: Config, autostart: bool, note: Option<String>, exit_selected: bool) -> Result<MenuResult, String> {
    let mut app = App::new(cfg, autostart, false);
    if let Some(n) = note {
        app.flash(n, false);
    }
    if exit_selected {
        app.main_sel = MAIN_ITEMS - 1;
    }
    run(&mut app)
}

pub fn run_settings(cfg: Config) -> Result<(), String> {
    let mut app = App::new(cfg, false, true);
    run(&mut app).map(|_| ())
}
