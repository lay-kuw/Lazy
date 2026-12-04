//! `~/.config/lazy/config.toml`. Missing file → defaults. Mistakes → a
//! friendly message pointing at the problem.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::keys::{self, Action, Combo, Keymap};
use crate::layout::LayoutDef;
use crate::paths;
use crate::theme::{self, IconSet, Icons, Theme};

pub const DEFAULT_CONFIG: &str = include_str!("../config/default.toml");

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub theme: ThemeCfg,
    pub ui: Ui,
    pub status_bar: StatusBar,
    pub keys: Keys,
    pub layouts: Vec<LayoutDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Shell for new panes. Empty: $SHELL.
    pub shell: String,
    pub default_layout: String,
    pub scrollback: usize,
    pub mouse: bool,
    pub copy_on_select: bool,
    /// Names offered for new sessions, in order. Empty: the built-in list.
    pub session_names: Vec<String>,
    /// Tabs on or off. Off: one screen of panes, no tab keys or tab bar.
    pub tabs: bool,
}

impl Default for General {
    fn default() -> Self {
        General {
            shell: String::new(),
            default_layout: "single".into(),
            scrollback: 10_000,
            mouse: true,
            copy_on_select: true,
            session_names: Vec::new(),
            tabs: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeCfg {
    pub name: String,
    pub colors: BTreeMap<String, String>,
}

impl Default for ThemeCfg {
    fn default() -> Self {
        ThemeCfg { name: "sakura".into(), colors: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    /// nerd | unicode | ascii
    pub icons: String,
    /// rounded | single | bold | double | ascii
    pub border: String,
    /// Draw a frame with a title around every pane, even a lone one.
    pub pane_frames: bool,
    /// No longer used (`pane_frames` covers it); still accepted so older
    /// config files load.
    pub single_pane_frame: bool,
    /// Fade the panes you're not in, so the focused one stands out.
    pub dim_inactive: bool,
    pub logo: bool,
    /// auto | always | never
    pub truecolor: String,
    /// Show the little key popup after pressing the prefix.
    pub hints_popup: bool,
    /// The little symbol used for the logo and the pane icons (see `theme::SYMBOLS`).
    pub symbol: String,
    /// Removed in 0.1 (tabs are always flat); still accepted so old configs load.
    #[serde(default, skip_serializing)]
    #[allow(dead_code)]
    pub tab_style: Option<toml::Value>,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            icons: "unicode".into(),
            border: "rounded".into(),
            pane_frames: true,
            single_pane_frame: false,
            dim_inactive: true,
            logo: true,
            truecolor: "auto".into(),
            hints_popup: true,
            symbol: "flower".into(),
            tab_style: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatusBar {
    pub show: bool,
    /// top | bottom
    pub position: String,
    pub left: Vec<String>,
    pub center: Vec<String>,
    pub right: Vec<String>,
    /// Text between modules. Empty: a thin bar.
    pub separator: String,
    pub time_format: String,
    /// Shown by the `text` module.
    pub text: String,
    /// simple | badges (a capsule per item) | deluxe (a filled, segmented bar)
    pub style: String,
}

/// Every status bar module, in the order the settings screen lists them.
pub const STATUS_MODULES: &[&str] = &[
    "logo", "session", "tabs", "mode", "hints", "cwd", "git", "process", "pane", "user", "host", "ssh", "clients",
    "load", "mem", "battery", "date", "time", "text",
];

/// How much a module matters when the bar is too narrow: lower ones are
/// dropped first. Mode and hints (messages) are kept longest.
pub fn module_priority(m: &str) -> u8 {
    match m {
        "mode" => 100,
        "hints" => 95,
        "tabs" => 90,
        "session" => 85,
        "logo" => 80,
        "time" => 70,
        "pane" => 60,
        "cwd" => 55,
        "git" => 50,
        "process" => 45,
        "date" => 40,
        "ssh" => 35,
        "host" => 30,
        "user" => 25,
        "clients" => 20,
        "load" => 15,
        "mem" => 12,
        "battery" => 10,
        _ => 5,
    }
}

/// Whether two modules sit in the same part (left / center / right) of the bar.
pub fn same_side(sb: &StatusBar, a: &str, b: &str) -> bool {
    [&sb.left, &sb.center, &sb.right].iter().any(|l| l.iter().any(|x| x == a) && l.iter().any(|x| x == b))
}

pub fn module_label(m: &str) -> &'static str {
    match m {
        "logo" => "logo (symbol)",
        "session" => "session name",
        "tabs" => "tabs",
        "mode" => "mode (resize / scroll)",
        "hints" => "key hint & messages",
        "cwd" => "current directory",
        "git" => "git branch",
        "process" => "running program",
        "pane" => "pane number",
        "user" => "user name",
        "host" => "host name",
        "ssh" => "ssh indicator",
        "clients" => "other people attached",
        "load" => "cpu load",
        "mem" => "memory use",
        "battery" => "battery",
        "date" => "date",
        "time" => "time",
        "text" => "custom text",
        _ => "",
    }
}

impl Default for StatusBar {
    fn default() -> Self {
        StatusBar {
            show: true,
            position: "bottom".into(),
            left: vec!["logo".into(), "session".into(), "tabs".into()],
            center: vec![],
            right: vec!["mode".into(), "hints".into(), "host".into(), "time".into()],
            separator: String::new(),
            time_format: "%H:%M".into(),
            style: "simple".into(),
            text: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keys {
    /// prefix | direct
    pub style: String,
    pub prefix: String,
    pub prefix_bindings: BTreeMap<String, String>,
    pub direct_bindings: BTreeMap<String, String>,
    /// Opens scrollback search without the prefix; "none" turns it off.
    pub search: String,
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            style: "prefix".into(),
            prefix: "Ctrl+a".into(),
            prefix_bindings: BTreeMap::new(),
            direct_bindings: BTreeMap::new(),
            search: "Ctrl+/".into(),
        }
    }
}

/// Everything derived from a [`Config`] that the UI needs, resolved once.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub theme: Theme,
    pub icons: Icons,
    pub border: crate::render::BoxChars,
    pub keymap: Keymap,
}

impl Config {
    /// Load from disk. A missing file is fine; a broken one is an error with
    /// a helpful message.
    pub fn load() -> Result<Config, String> {
        let path = paths::config_file();
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        Self::parse(&text).map_err(|e| format!("there's a problem in {} ✿\n\n{}", path.display(), indent(&e)))
    }

    /// Load, falling back to defaults (used by the server, which can't prompt).
    pub fn load_or_default() -> Config {
        Self::load().unwrap_or_default()
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        let cfg: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        cfg.resolve()?;
        Ok(cfg)
    }

    pub fn resolve(&self) -> Result<Resolved, String> {
        let mut errors = Vec::new();

        let mut theme = match Theme::builtin(&self.theme.name) {
            Some(t) => t,
            None => {
                errors.push(format!(
                    "[theme] name = '{}' is not a theme{} (available: {})",
                    self.theme.name,
                    suggest(&self.theme.name, theme::THEME_NAMES),
                    theme::THEME_NAMES.join(", ")
                ));
                Theme::builtin("sakura").unwrap()
            }
        };
        for (k, v) in &self.theme.colors {
            match theme::parse_color(v) {
                Ok(c) => {
                    if !theme.set(k, c) {
                        errors.push(format!(
                            "[theme.colors] unknown color '{k}'{} (available: {})",
                            suggest(k, theme::THEME_KEYS),
                            theme::THEME_KEYS.join(", ")
                        ));
                    }
                }
                Err(e) => errors.push(format!("[theme.colors] {k}: {e}")),
            }
        }

        let icon_set = IconSet::parse(&self.ui.icons).unwrap_or_else(|| {
            errors.push(format!("[ui] icons = '{}' must be nerd, unicode or ascii", self.ui.icons));
            IconSet::Unicode
        });
        let border = theme::border(&self.ui.border).unwrap_or_else(|| {
            errors.push(format!(
                "[ui] border = '{}' must be one of: {}",
                self.ui.border,
                theme::BORDER_NAMES.join(", ")
            ));
            theme::border("rounded").unwrap()
        });
        let nerd = self.ui.icons == "nerd" || self.ui.icons == "nerdfont" || self.ui.icons == "nerd-fonts";
        let (logo, pane_icons) = theme::symbol(&self.ui.symbol, nerd).unwrap_or_else(|| {
            let names: Vec<&str> = theme::SYMBOLS.iter().map(|t| t.0).collect();
            errors.push(format!(
                "[ui] symbol = '{}'{} must be one of: {}",
                self.ui.symbol,
                suggest(&self.ui.symbol, &names),
                names.join(", ")
            ));
            theme::symbol("flower", nerd).unwrap()
        });
        if !["auto", "always", "never"].contains(&self.ui.truecolor.as_str()) {
            errors.push(format!("[ui] truecolor = '{}' must be auto, always or never", self.ui.truecolor));
        }

        if !["simple", "badges", "deluxe"].contains(&self.status_bar.style.as_str()) {
            errors.push(format!("[status_bar] style = '{}' must be simple, badges or deluxe", self.status_bar.style));
        }
        if !["top", "bottom"].contains(&self.status_bar.position.as_str()) {
            errors.push(format!("[status_bar] position = '{}' must be top or bottom", self.status_bar.position));
        }
        for m in self.status_bar.left.iter().chain(&self.status_bar.center).chain(&self.status_bar.right) {
            if m.starts_with("text:") {
                continue;
            }
            if !STATUS_MODULES.contains(&m.as_str()) {
                errors.push(format!(
                    "[status_bar] unknown module '{m}'{} (available: {}, or \"text:anything\")",
                    suggest(m, STATUS_MODULES),
                    STATUS_MODULES.join(", ")
                ));
            }
        }

        let direct = match self.keys.style.as_str() {
            "prefix" => false,
            "direct" => true,
            other => {
                errors.push(format!("[keys] style = '{other}' must be prefix or direct"));
                false
            }
        };
        let prefix = Combo::parse(&self.keys.prefix).unwrap_or_else(|e| {
            errors.push(format!("[keys] prefix: {e}"));
            Combo::parse("Ctrl+a").unwrap()
        });
        let (defaults, overrides, table) = if direct {
            (keys::DEFAULT_DIRECT, &self.keys.direct_bindings, "keys.direct_bindings")
        } else {
            (keys::DEFAULT_PREFIX, &self.keys.prefix_bindings, "keys.prefix_bindings")
        };
        let mut bindings: Vec<(Combo, Action)> =
            defaults.iter().map(|(k, a)| (Combo::parse(k).unwrap(), Action::parse(a).unwrap())).collect();
        if !direct {
            bindings.push((prefix, Action::SendPrefix));
        }
        for (k, a) in overrides {
            let combo = match Combo::parse(k) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(format!("[{table}] {e}"));
                    continue;
                }
            };
            bindings.retain(|(c, _)| *c != combo);
            if a == "none" || a == "unbind" {
                continue;
            }
            match Action::parse(a) {
                Some(action) => bindings.push((combo, action)),
                None => errors.push(format!("[{table}] '{k}' = '{a}': unknown action{}", suggest(a, ACTION_NAMES))),
            }
        }

        let search = match self.keys.search.trim() {
            "" | "none" | "unbind" => None,
            k => match Combo::parse(k) {
                Ok(c) => Some(c),
                Err(e) => {
                    errors.push(format!("[keys] search: {e}"));
                    None
                }
            },
        };

        let mut names = std::collections::HashSet::new();
        for l in &self.layouts {
            if l.name.trim().is_empty() {
                errors.push("[[layouts]] every layout needs a name".into());
            } else if !names.insert(l.name.clone()) {
                errors.push(format!("[[layouts]] layout '{}' is defined twice", l.name));
            }
            if let Err(e) = l.validate() {
                errors.push(format!("[[layouts]] '{}': {e}", l.name));
            }
        }
        if self.find_layout(&self.general.default_layout).is_none() {
            errors.push(format!(
                "[general] default_layout = '{}' is not a layout (available: {})",
                self.general.default_layout,
                self.layout_names().join(", ")
            ));
        }

        if !errors.is_empty() {
            return Err(errors.join("\n"));
        }
        let mut icons = Icons::get(icon_set);
        if icon_set != IconSet::Ascii {
            icons.logo = logo;
            icons.pane_icons = pane_icons;
        }
        Ok(Resolved { theme, icons, border, keymap: Keymap { direct, prefix, bindings, search } })
    }

    /// Resolve, falling back to defaults piece by piece on error.
    pub fn resolved(&self) -> Resolved {
        self.resolve().unwrap_or_else(|_| Config::default().resolve().expect("defaults resolve"))
    }

    pub fn layout_names(&self) -> Vec<String> {
        let mut v: Vec<String> = crate::layout::BUILTIN.iter().map(|s| s.to_string()).collect();
        for l in &self.layouts {
            if !v.contains(&l.name) {
                v.push(l.name.clone());
            }
        }
        v
    }

    pub fn find_layout(&self, name: &str) -> Option<LayoutDef> {
        if let Some(l) = self.layouts.iter().find(|l| l.name == name) {
            return Some(l.clone());
        }
        crate::layout::builtin(name)
    }

    pub fn session_names(&self) -> Vec<String> {
        if self.general.session_names.is_empty() {
            crate::session::DEFAULT_NAMES.iter().map(|s| s.to_string()).collect()
        } else {
            self.general.session_names.clone()
        }
    }

    pub fn truecolor(&self) -> bool {
        match self.ui.truecolor.as_str() {
            "always" => true,
            "never" => false,
            _ => {
                let ct = std::env::var("COLORTERM").unwrap_or_default();
                if ct == "truecolor" || ct == "24bit" {
                    return true;
                }
                let tp = std::env::var("TERM_PROGRAM").unwrap_or_default();
                matches!(tp.as_str(), "iTerm.app" | "WezTerm" | "vscode" | "ghostty" | "Tabby")
                    || std::env::var("TERM")
                        .map(|t| {
                            t.contains("truecolor")
                                || t.contains("direct")
                                || t == "xterm-kitty"
                                || t == "xterm-ghostty"
                        })
                        .unwrap_or(false)
            }
        }
    }
}

const ACTION_NAMES: &[&str] = &[
    "new-pane",
    "split-right",
    "split-down",
    "close-pane",
    "focus-left",
    "focus-right",
    "focus-up",
    "focus-down",
    "focus-next",
    "move-pane",
    "move-tab",
    "resize-left",
    "resize-right",
    "resize-up",
    "resize-down",
    "resize-mode",
    "zoom",
    "new-tab",
    "close-tab",
    "next-tab",
    "prev-tab",
    "go-to-tab-1",
    "rename-tab",
    "rename-session",
    "scroll-mode",
    "sessions",
    "detach",
    "kill-session",
    "help",
    "send-prefix",
    "reload-config",
    "search",
    "none",
];

fn indent(s: &str) -> String {
    s.lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == *cb { 0 } else { 1 };
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// " (did you mean 'x'?)" when something is close enough.
fn suggest(input: &str, options: &[&str]) -> String {
    let best = options.iter().map(|o| (levenshtein(input, o), *o)).min_by_key(|(d, _)| *d);
    match best {
        Some((d, o)) if d > 0 && d <= 2.max(input.len() / 3) => format!(" (did you mean '{o}'?)"),
        _ => String::new(),
    }
}

/// `lazy config edit`: open the config in $VISUAL / $EDITOR, creating it
/// from the documented defaults first.
pub fn edit() -> Result<(), String> {
    let path = paths::config_file();
    if !path.exists() {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        fs::write(&path, DEFAULT_CONFIG).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!("✿ created {}", path.display());
    }
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".into());
    let mut parts = editor.split_whitespace();
    let prog = parts.next().unwrap_or("vi");
    let status = std::process::Command::new(prog)
        .args(parts)
        .arg(&path)
        .status()
        .map_err(|e| format!("cannot start editor '{editor}': {e}"))?;
    if !status.success() {
        return Err(format!("editor '{editor}' exited with {status}"));
    }
    match Config::load() {
        Ok(_) => {
            println!("✿ config looks good!");
            let (n, failed) = crate::session::reload_all();
            if n > 0 {
                println!("✿ reloaded {n} running session(s)");
            }
            if !failed.is_empty() {
                return Err(format!("these sessions couldn't reload the config: {}", failed.join(", ")));
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// Update individual values in the config file (used by the settings
/// screen). Keeps everything else; comments are not preserved, so the old
/// file is kept as `config.toml.bak`.
pub fn write_values(values: &[(&str, &str, toml::Value)]) -> Result<PathBuf, String> {
    let path = paths::config_file();
    let old = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut text = apply_values(&old, values).map_err(|e| format!("cannot update {}: {e}", path.display()))?;
    if old.trim().is_empty() {
        text = format!("# lazy config — edited by `lazy config`. Full reference: `lazy config default`\n\n{text}");
    }
    // Make sure what we write is valid before touching the file.
    Config::parse(&text)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    if path.exists() {
        let _ = fs::copy(&path, path.with_extension("toml.bak"));
    }
    crate::sys::write_atomic(&path, text.as_bytes()).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Set values in a TOML document, keeping everything else (comments,
/// order, spacing) as it was.
pub fn apply_values(old: &str, values: &[(&str, &str, toml::Value)]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = old.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    for (section, key, value) in values {
        if !doc.get(section).is_some_and(|i| i.is_table_like()) {
            doc[*section] = toml_edit::table();
        }
        let new = to_item(value);
        let slot = &mut doc[*section][*key];
        match (slot.as_value(), new) {
            // Keep the comment that may follow the old value on its line.
            (Some(oldv), toml_edit::Item::Value(mut v)) => {
                *v.decor_mut() = oldv.decor().clone();
                *slot = toml_edit::Item::Value(v);
            }
            (_, item) => *slot = item,
        }
    }
    Ok(doc.to_string())
}

fn to_item(v: &toml::Value) -> toml_edit::Item {
    use toml_edit::value;
    match v {
        toml::Value::String(s) => value(s.as_str()),
        toml::Value::Boolean(b) => value(*b),
        toml::Value::Integer(i) => value(*i),
        toml::Value::Float(f) => value(*f),
        toml::Value::Array(a) => {
            let mut arr = toml_edit::Array::new();
            for x in a {
                if let toml_edit::Item::Value(v) = to_item(x) {
                    arr.push(v);
                }
            }
            value(arr)
        }
        toml::Value::Table(t) => {
            let mut tb = toml_edit::Table::new();
            for (k, x) in t {
                tb[k.as_str()] = to_item(x);
            }
            toml_edit::Item::Table(tb)
        }
        other => value(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_keeps_comments() {
        let old = "# my settings\n[theme]\n# pink!\nname = \"sakura\" # fav\n\n[ui]\nborder = \"bold\"\n";
        let new = apply_values(
            old,
            &[
                ("theme", "name", toml::Value::String("candy".into())),
                ("status_bar", "left", toml::Value::Array(vec![toml::Value::String("logo".into())])),
            ],
        )
        .unwrap();
        assert!(new.contains("# my settings"));
        assert!(new.contains("# pink!"));
        assert!(new.contains("name = \"candy\" # fav"), "{new}");
        assert!(new.contains("border = \"bold\""));
        Config::parse(&new).unwrap();
    }

    #[test]
    fn empty_config_is_default() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.general.default_layout, "single");
        assert_eq!(c.theme.name, "sakura");
    }

    #[test]
    fn default_file_parses() {
        Config::parse(DEFAULT_CONFIG).unwrap();
    }

    #[test]
    fn friendly_errors() {
        let e = Config::parse("[theme]\nname = \"sakra\"\n").unwrap_err();
        assert!(e.contains("did you mean 'sakura'"), "{e}");
        let e = Config::parse("[keys.prefix_bindings]\n\"|\" = \"splt-right\"\n").unwrap_err();
        assert!(e.contains("did you mean 'split-right'"), "{e}");
        let e = Config::parse("[ui]\nbordr = \"x\"\n").unwrap_err();
        assert!(e.contains("bordr"), "{e}");
        let e = Config::parse("[theme.colors]\naccent = \"#zzz\"\n").unwrap_err();
        assert!(e.contains("accent"), "{e}");
    }

    #[test]
    fn removed_keys_still_load() {
        Config::parse("[ui]\ntab_style = \"round\"\n").unwrap();
    }

    #[test]
    fn binding_overrides() {
        let c = Config::parse("[keys.prefix_bindings]\n\"|\" = \"none\"\n\"v\" = \"split-right\"\n").unwrap();
        let km = c.resolve().unwrap().keymap;
        assert_eq!(km.lookup(&Combo::parse("|").unwrap()), None);
        assert_eq!(km.lookup(&Combo::parse("v").unwrap()), Some(Action::SplitRight));
        assert_eq!(km.lookup(&Combo::parse("Ctrl+a").unwrap()), Some(Action::SendPrefix));
    }

    #[test]
    fn direct_style() {
        let c = Config::parse("[keys]\nstyle = \"direct\"\n").unwrap();
        let km = c.resolve().unwrap().keymap;
        assert!(km.direct);
        assert_eq!(km.lookup(&Combo::parse("Alt+t").unwrap()), Some(Action::NewTab));
    }

    #[test]
    fn custom_layouts() {
        let c = Config::parse(
            "[general]\ndefault_layout = \"dev\"\n[[layouts]]\nname = \"dev\"\nsplit = \"vertical\"\npanes = [{}, { split = \"horizontal\", panes = [{}, {command = \"htop\"}] }]\n",
        )
        .unwrap();
        assert!(c.find_layout("dev").is_some());
        assert!(c.layout_names().contains(&"dev".to_string()));
    }
}
