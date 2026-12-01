//! Colors, icons and border glyphs.

use crate::render::{BoxChars, Color};

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    /// Background of menus / popups (panes always use the terminal's own).
    pub bg: Color,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent2: Color,
    pub accent3: Color,
    pub border_active: Color,
    pub border_inactive: Color,
    pub tab_active_fg: Color,
    pub tab_active_bg: Color,
    pub tab_inactive_fg: Color,
    pub tab_inactive_bg: Color,
    pub status_fg: Color,
    pub status_bg: Color,
    pub menu_fg: Color,
    pub menu_bg: Color,
    pub selected_fg: Color,
    pub selected_bg: Color,
    pub warning: Color,
    /// Colors handed out in turn: deluxe status segments, and (for colorful
    /// themes) each tab and pane icon.
    pub rainbow: Vec<Color>,
    /// Colorful themes give every tab and pane its own color.
    pub colorful: bool,
}

const fn hex(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const THEME_NAMES: &[&str] = &[
    "sakura",
    "lavender",
    "sky",
    "gray",
    "candy",
    "rainbow",
    "sunset",
    "aurora",
    "cafe",
    "tokyo-night",
    "tokyo-neon",
    "cyber-city",
];

/// (name, logo, pane icons, Nerd Font logo, Nerd Font pane icons)
pub type Symbol = (&'static str, &'static str, &'static [&'static str], &'static str, &'static [&'static str]);

/// Symbols for the logo and the pane icons, in plain Unicode and Nerd Font forms.
pub const SYMBOLS: &[Symbol] = &[
    (
        "flower",
        "✿",
        &["✿", "❀", "✾", "❁", "✽", "❃"],
        "\u{f024a}",
        &["\u{f024a}", "\u{f09f1}", "\u{f0d08}", "\u{f09f0}", "\u{f1885}", "\u{f0e66}"],
    ),
    (
        "heart",
        "♥",
        &["♥", "♡", "❥", "❦", "❧", "ღ"],
        "\u{f004}",
        &["\u{f004}", "\u{f08a}", "\u{f0971}", "\u{f21e}", "\u{f10f1}", "\u{f0a56}"],
    ),
    (
        "star",
        "★",
        &["★", "☆", "✦", "✧", "✶", "✷"],
        "\u{f005}",
        &["\u{f005}", "\u{f006}", "\u{f0a74}", "\u{f1741}", "\u{f0ae2}", "\u{f1567}"],
    ),
    (
        "sparkle",
        "✦",
        &["✦", "✧", "⋆", "✶", "✷", "✸"],
        "\u{f0674}",
        &["\u{f0674}", "\u{f0ae2}", "\u{f0ae3}", "\u{f1741}", "\u{f0a74}", "\u{f006}"],
    ),
    (
        "music",
        "♪",
        &["♪", "♫", "♩", "♬", "♭", "♯"],
        "\u{f001}",
        &["\u{f001}", "\u{f0387}", "\u{f0f74}", "\u{f0f71}", "\u{f02cb}", "\u{f036c}"],
    ),
    (
        "moon",
        "☾",
        &["☾", "☽", "✦", "✧", "⋆", "✶"],
        "\u{f186}",
        &["\u{f186}", "\u{f0f65}", "\u{f0594}", "\u{f0f31}", "\u{f0f62}", "\u{f0f61}"],
    ),
    (
        "diamond",
        "◆",
        &["◆", "◇", "❖", "◈", "⬥", "⬦"],
        "\u{f01c8}",
        &["\u{f01c8}", "\u{f219}", "\u{f08cf}", "\u{f08d0}", "\u{f08ce}", "\u{f08d1}"],
    ),
    (
        "shape",
        "●",
        &["●", "◆", "■", "▲", "◉", "◈"],
        "\u{f0831}",
        &["\u{f111}", "\u{f0c8}", "\u{f0536}", "\u{f02d8}", "\u{f03c3}", "\u{f1db}"],
    ),
];

/// (logo, pane icons) of a symbol, as Nerd Font glyphs or plain Unicode.
pub fn symbol(name: &str, nerd: bool) -> Option<(&'static str, &'static [&'static str])> {
    SYMBOLS.iter().find(|t| t.0 == name).map(|t| if nerd { (t.3, t.4) } else { (t.1, t.2) })
}

/// The colors a theme is made from; the rest is derived.
struct Palette {
    bg: u32,
    fg: u32,
    muted: u32,
    accent: u32,
    accent2: u32,
    accent3: u32,
    border: u32,
    tab_fg: u32,
    status_fg: u32,
    warning: u32,
    rainbow: &'static [u32],
    colorful: bool,
}

fn from_palette(name: &str, p: Palette) -> Theme {
    Theme {
        name: name.into(),
        bg: hex(p.bg),
        fg: hex(p.fg),
        muted: hex(p.muted),
        accent: hex(p.accent),
        accent2: hex(p.accent2),
        accent3: hex(p.accent3),
        border_active: hex(p.accent),
        border_inactive: hex(p.border),
        tab_active_fg: hex(p.bg),
        tab_active_bg: hex(p.accent),
        tab_inactive_fg: hex(p.tab_fg),
        tab_inactive_bg: Color::Default,
        status_fg: hex(p.status_fg),
        status_bg: Color::Default,
        menu_fg: hex(p.fg),
        menu_bg: hex(p.bg),
        selected_fg: hex(p.bg),
        selected_bg: hex(p.accent),
        warning: hex(p.warning),
        rainbow: p.rainbow.iter().map(|c| hex(*c)).collect(),
        colorful: p.colorful,
    }
}

/// "Tokyo Night", "tokyo_night" and "tokyo-night" are the same theme;
/// retired names map to their closest replacement.
pub fn normalize_name(s: &str) -> String {
    let n = s.trim().to_lowercase().replace([' ', '_'], "-");
    match n.as_str() {
        "mint" => "sky".into(),
        "mono" => "gray".into(),
        "peach" => "sunset".into(),
        _ => n,
    }
}

impl Theme {
    pub fn builtin(name: &str) -> Option<Theme> {
        let name = normalize_name(name);
        #[rustfmt::skip]
        let p = match name.as_str() {
            // ── one color, soft ──
            "sakura" => Palette { bg: 0x2a2230, fg: 0xf4ecf7, muted: 0x8f8499, accent: 0xf5a9c9, accent2: 0xf9cbdf, accent3: 0xe88fb5,
                border: 0x5c5266, tab_fg: 0xc9b3c2, status_fg: 0xe3d3dd, warning: 0xffb4a2,
                rainbow: &[0xf5a9c9, 0xf9cbdf, 0xe88fb5, 0xfbd9e8], colorful: false },
            "lavender" => Palette { bg: 0x25223a, fg: 0xeeeafc, muted: 0x8a85a6, accent: 0xc3b1f5, accent2: 0xd9cefa, accent3: 0xa995ee,
                border: 0x544e70, tab_fg: 0xb4acd3, status_fg: 0xd8d2f0, warning: 0xffb4a2,
                rainbow: &[0xc3b1f5, 0xd9cefa, 0xa995ee, 0xe6defc], colorful: false },
            "sky" => Palette { bg: 0x1e2733, fg: 0xeaf4fb, muted: 0x7f93a6, accent: 0xa8d8f0, accent2: 0xc8e7f7, accent3: 0x86c3e6,
                border: 0x4a5a6b, tab_fg: 0xa9c2d4, status_fg: 0xd0e3ef, warning: 0xffb4a2,
                rainbow: &[0xa8d8f0, 0xc8e7f7, 0x86c3e6, 0xdcf0fa], colorful: false },
            "gray" => Palette { bg: 0x232427, fg: 0xeeeeef, muted: 0x8a8c91, accent: 0xc8cad0, accent2: 0xdfe0e4, accent3: 0xa9acb3,
                border: 0x4d4f55, tab_fg: 0xb0b2b8, status_fg: 0xd6d7da, warning: 0xffb4a2,
                rainbow: &[0xc8cad0, 0xdfe0e4, 0xa9acb3, 0xeeeff1], colorful: false },
            // ── colorful ──
            "candy" => Palette { bg: 0x2b2133, fg: 0xfff5fb, muted: 0x9a8aa6, accent: 0xff8fc8, accent2: 0x8fe3cf, accent3: 0xffe08a,
                border: 0x5e4a6b, tab_fg: 0xc9b8d6, status_fg: 0xecdff3, warning: 0xff9e9e,
                rainbow: &[0xff8fc8, 0xffe08a, 0x8fe3cf, 0x9ec9ff, 0xc7a6ff], colorful: true },
            "rainbow" => Palette { bg: 0x24242e, fg: 0xf5f5fa, muted: 0x8b8ba3, accent: 0xff9aa2, accent2: 0xb5ead7, accent3: 0xffdac1,
                border: 0x50506a, tab_fg: 0xbdbdd3, status_fg: 0xe2e2ee, warning: 0xff8a8a,
                rainbow: &[0xff9aa2, 0xffb7a0, 0xffdac1, 0xe2f0cb, 0xb5ead7, 0xa8c8f0, 0xc7ceea], colorful: true },
            "sunset" => Palette { bg: 0x2a1f2d, fg: 0xfbeee6, muted: 0x9c8590, accent: 0xff9e7a, accent2: 0xf78fb3, accent3: 0xffd28a,
                border: 0x5e4655, tab_fg: 0xd1b6bf, status_fg: 0xf0dcd6, warning: 0xff7a7a,
                rainbow: &[0xffd28a, 0xff9e7a, 0xf78fb3, 0xc792ea, 0x8fa8ff], colorful: true },
            "aurora" => Palette { bg: 0x141b26, fg: 0xe6f1f5, muted: 0x6f8596, accent: 0x7ee8c3, accent2: 0x8fb8ff, accent3: 0xc49bff,
                border: 0x33455a, tab_fg: 0xa3b9c8, status_fg: 0xcfe0ea, warning: 0xff8fa3,
                rainbow: &[0x7ee8c3, 0x6fd3e8, 0x8fb8ff, 0xc49bff, 0xf59bd8], colorful: true },
            "cafe" => Palette { bg: 0x2a2420, fg: 0xf3e9dc, muted: 0x9b8b7c, accent: 0xd9a87e, accent2: 0xb8c4a0, accent3: 0xe3c08d,
                border: 0x5a4c41, tab_fg: 0xc9b8a6, status_fg: 0xe6d9ca, warning: 0xe88c7a,
                rainbow: &[0xd9a87e, 0xe3c08d, 0xb8c4a0, 0xc9a7a0, 0xa7b8c9], colorful: true },
            "tokyo-night" => Palette { bg: 0x1a1b26, fg: 0xc0caf5, muted: 0x565f89, accent: 0x7aa2f7, accent2: 0xbb9af7, accent3: 0x9ece6a,
                border: 0x3b4261, tab_fg: 0xa9b1d6, status_fg: 0xa9b1d6, warning: 0xf7768e,
                rainbow: &[0x7aa2f7, 0xbb9af7, 0x7dcfff, 0x9ece6a, 0xe0af68, 0xf7768e], colorful: true },
            "tokyo-neon" => Palette { bg: 0x0f0a1e, fg: 0xf2e9ff, muted: 0x7a6a9c, accent: 0xff2a6d, accent2: 0x05d9e8, accent3: 0x3df5a7,
                border: 0x3a2c5c, tab_fg: 0xb8a9d9, status_fg: 0xd9ccf5, warning: 0xffb86c,
                rainbow: &[0xff2a6d, 0x05d9e8, 0xd300c5, 0x3df5a7, 0xfcee0a], colorful: true },
            "cyber-city" => Palette { bg: 0x0a1622, fg: 0xe8fbff, muted: 0x5f7f92, accent: 0x7ff5ff, accent2: 0xff5fae, accent3: 0xfcee0a,
                border: 0x24414f, tab_fg: 0xa3d8e6, status_fg: 0xc8f2fa, warning: 0xff5c7a,
                rainbow: &[0x9ff9ff, 0x5ce8ff, 0x7fb8ff, 0xff5fae, 0x7ff5ff], colorful: true },
            _ => return None,
        };
        Some(from_palette(&name, p))
    }

    /// Position-based color along the rainbow, for colorful frames: a
    /// diagonal sweep over a `w`×`h` screen, so neighbouring frames flow
    /// into each other.
    pub fn gradient(&self, x: u16, y: u16, w: u16, h: u16) -> Color {
        let stops: Vec<(u8, u8, u8)> = self
            .rainbow
            .iter()
            .filter_map(|c| match c {
                Color::Rgb(r, g, b) => Some((*r, *g, *b)),
                _ => None,
            })
            .collect();
        if stops.len() < 2 {
            return self.border_active;
        }
        let span = (w as f32 + 2.0 * h as f32).max(1.0);
        let t = ((x as f32 + 2.0 * y as f32) / span).clamp(0.0, 1.0) * (stops.len() - 1) as f32;
        let i = (t.floor() as usize).min(stops.len() - 2);
        let k = t - i as f32;
        let (a, b) = (stops[i], stops[i + 1]);
        let mix = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * k).round() as u8;
        Color::Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
    }

    /// A color pulled towards the background (for inactive frames).
    pub fn dimmed(&self, c: Color) -> Color {
        match (c, self.bg) {
            (Color::Rgb(r, g, b), Color::Rgb(br, bg, bb)) => {
                let m = |p: u8, q: u8| ((p as u16 * 45 + q as u16 * 55) / 100) as u8;
                Color::Rgb(m(r, br), m(g, bg), m(b, bb))
            }
            _ => c,
        }
    }

    /// Apply a `key = "color"` override. Returns false for unknown keys.
    pub fn set(&mut self, key: &str, c: Color) -> bool {
        let slot = match key {
            "background" | "bg" => &mut self.bg,
            "foreground" | "fg" => &mut self.fg,
            "muted" => &mut self.muted,
            "accent" => &mut self.accent,
            "accent2" => &mut self.accent2,
            "accent3" => &mut self.accent3,
            "border_active" => &mut self.border_active,
            "border_inactive" => &mut self.border_inactive,
            "tab_active_fg" => &mut self.tab_active_fg,
            "tab_active_bg" => &mut self.tab_active_bg,
            "tab_inactive_fg" => &mut self.tab_inactive_fg,
            "tab_inactive_bg" => &mut self.tab_inactive_bg,
            "status_fg" => &mut self.status_fg,
            "status_bg" => &mut self.status_bg,
            "menu_fg" => &mut self.menu_fg,
            "menu_bg" => &mut self.menu_bg,
            "selected_fg" => &mut self.selected_fg,
            "selected_bg" => &mut self.selected_bg,
            "warning" => &mut self.warning,
            _ => return false,
        };
        *slot = c;
        true
    }
}

pub const THEME_KEYS: &[&str] = &[
    "background",
    "foreground",
    "muted",
    "accent",
    "accent2",
    "accent3",
    "border_active",
    "border_inactive",
    "tab_active_fg",
    "tab_active_bg",
    "tab_inactive_fg",
    "tab_inactive_bg",
    "status_fg",
    "status_bg",
    "menu_fg",
    "menu_bg",
    "selected_fg",
    "selected_bg",
    "warning",
];

/// Parse `#rrggbb`, `#rgb`, `default`, `0`..`255` or a basic color name.
pub fn parse_color(s: &str) -> Result<Color, String> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v = match h.len() {
            6 => u32::from_str_radix(h, 16).ok(),
            3 => u32::from_str_radix(h, 16).ok().map(|v| {
                let r = (v >> 8) & 0xf;
                let g = (v >> 4) & 0xf;
                let b = v & 0xf;
                (r * 17) << 16 | (g * 17) << 8 | (b * 17)
            }),
            _ => None,
        };
        return v.map(hex).ok_or_else(|| format!("'{s}' is not a valid hex color (use #rrggbb)"));
    }
    if let Ok(i) = s.parse::<u8>() {
        return Ok(Color::Idx(i));
    }
    let named = [
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "white",
        "bright-black",
        "bright-red",
        "bright-green",
        "bright-yellow",
        "bright-blue",
        "bright-magenta",
        "bright-cyan",
        "bright-white",
    ];
    if s == "default" || s == "none" {
        return Ok(Color::Default);
    }
    let norm = s.replace('_', "-").to_lowercase();
    if let Some(i) = named.iter().position(|n| *n == norm) {
        return Ok(Color::Idx(i as u8));
    }
    Err(format!("'{s}' is not a color (try \"#f5a9c9\", \"default\", \"magenta\" or 0-255)"))
}

// ───────────────────────────── icons ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconSet {
    Nerd,
    Unicode,
    Ascii,
}

impl IconSet {
    pub fn parse(s: &str) -> Option<IconSet> {
        match s {
            "nerd" | "nerdfont" | "nerd-fonts" => Some(IconSet::Nerd),
            "unicode" => Some(IconSet::Unicode),
            "ascii" => Some(IconSet::Ascii),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Icons {
    pub logo: &'static str,
    pub session: &'static str,
    pub pane: &'static str,
    pub host: &'static str,
    pub user: &'static str,
    pub clock: &'static str,
    pub ssh: &'static str,
    pub zoom: &'static str,
    pub folder: &'static str,
    pub git: &'static str,
    pub load: &'static str,
    pub mem: &'static str,
    pub people: &'static str,
    /// One icon per pane, in order (taken from the chosen symbol).
    pub pane_icons: &'static [&'static str],
    pub pointer: &'static str,
    pub dot_on: &'static str,
    pub dot_off: &'static str,
    pub new: &'static str,
    pub attach: &'static str,
    pub settings: &'static str,
    pub exit: &'static str,
}

impl Icons {
    pub fn get(set: IconSet) -> Icons {
        match set {
            IconSet::Nerd => Icons {
                logo: "\u{f011b}",
                pane_icons: &["✿", "❀", "✾", "❁", "✽", "❃"],
                session: "\u{f489}",
                pane: "\u{f0db}",
                host: "\u{f108}",
                user: "\u{f007}",
                clock: "\u{f017}",
                ssh: "\u{f0c1}",
                zoom: "\u{f065}",
                folder: "\u{f07b}",
                git: "\u{e0a0}",
                load: "\u{f0e4}",
                mem: "\u{f2db}",
                people: "\u{f0c0}",
                pointer: "\u{f054}",
                dot_on: "\u{f111}",
                dot_off: "\u{f10c}",
                new: "\u{f067}",
                attach: "\u{f0c1}",
                settings: "\u{f013}",
                exit: "\u{f08b}",
            },
            IconSet::Unicode => Icons {
                logo: "✿",
                pane_icons: &["✿", "❀", "✾", "❁", "✽", "❃"],
                session: "",
                pane: "▦",
                host: "⌂",
                user: "☺",
                clock: "◷",
                ssh: "⇄",
                zoom: "⤢",
                folder: "",
                git: "⎇",
                load: "",
                mem: "",
                people: "☺",
                pointer: "▸",
                dot_on: "●",
                dot_off: "○",
                new: "✚",
                attach: "➜",
                settings: "✎",
                exit: "✕",
            },
            IconSet::Ascii => Icons {
                logo: "*",
                pane_icons: &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
                session: "#",
                pane: "+",
                host: "@",
                user: "~",
                clock: "",
                ssh: "ssh",
                zoom: "[Z]",
                folder: "",
                git: "",
                load: "",
                mem: "",
                people: "",
                pointer: ">",
                dot_on: "*",
                dot_off: "o",
                new: "+",
                attach: ">",
                settings: "%",
                exit: "x",
            },
        }
    }
}

// ───────────────────────────── borders ─────────────────────────────

pub const BORDER_NAMES: &[&str] = &["rounded", "single", "bold", "double", "ascii"];

pub fn border(name: &str) -> Option<BoxChars> {
    let b = match name {
        "rounded" => {
            BoxChars {
                tl: '╭', tr: '╮', bl: '╰', br: '╯', h: '─', v: '│', jl: '├', jr: '┤', jt: '┬', jb: '┴', jx: '┼'
            }
        }
        "single" => {
            BoxChars {
                tl: '┌', tr: '┐', bl: '└', br: '┘', h: '─', v: '│', jl: '├', jr: '┤', jt: '┬', jb: '┴', jx: '┼'
            }
        }
        "bold" => {
            BoxChars {
                tl: '┏', tr: '┓', bl: '┗', br: '┛', h: '━', v: '┃', jl: '┣', jr: '┫', jt: '┳', jb: '┻', jx: '╋'
            }
        }
        "double" => {
            BoxChars {
                tl: '╔', tr: '╗', bl: '╚', br: '╝', h: '═', v: '║', jl: '╠', jr: '╣', jt: '╦', jb: '╩', jx: '╬'
            }
        }
        "ascii" => {
            BoxChars { tl: '+', tr: '+', bl: '+', br: '+', h: '-', v: '|', jl: '+', jr: '+', jt: '+', jb: '+', jx: '+' }
        }
        _ => return None,
    };
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_parse() {
        assert_eq!(parse_color("#ff0000").unwrap(), Color::Rgb(255, 0, 0));
        assert_eq!(parse_color("#f00").unwrap(), Color::Rgb(255, 0, 0));
        assert_eq!(parse_color("magenta").unwrap(), Color::Idx(5));
        assert_eq!(parse_color("bright_black").unwrap(), Color::Idx(8));
        assert_eq!(parse_color("200").unwrap(), Color::Idx(200));
        assert_eq!(parse_color("default").unwrap(), Color::Default);
        assert!(parse_color("pinkish").is_err());
        assert!(parse_color("#12").is_err());
    }

    #[test]
    fn all_builtin_themes_exist() {
        for n in THEME_NAMES {
            assert!(Theme::builtin(n).is_some(), "{n}");
        }
        for n in BORDER_NAMES {
            assert!(border(n).is_some(), "{n}");
        }
        for t in SYMBOLS {
            assert!(t.2.len() >= 6 && t.4.len() >= 6, "{}", t.0);
        }
        assert_eq!(Theme::builtin("mint").unwrap().name, "sky");
        assert_eq!(Theme::builtin("Tokyo Night").unwrap().name, "tokyo-night");
    }
}
