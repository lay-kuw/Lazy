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
    pub deco: Deco,
}

/// The little touches that make each theme its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Deco {
    /// Logo with plain Unicode / with a Nerd Font.
    pub logo: &'static str,
    pub logo_nerd: &'static str,
    /// One icon per pane, in order.
    pub pane_icons: &'static [&'static str],
    /// Shape of the active tab (see [`TAB_STYLES`]); needs a Nerd Font.
    pub tab_style: &'static str,
}

const fn hex(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const THEME_NAMES: &[&str] = &["sakura", "lavender", "mint", "tokyo-night", "tokyo-neon", "cyber-city", "mono"];

/// Tab shapes: (name, left cap, right cap). The caps are Nerd Font
/// powerline glyphs; without a Nerd Font every style is a flat block.
pub const TAB_STYLES: &[(&str, &str, &str)] = &[
    ("round", "\u{e0b6}", "\u{e0b4}"),
    ("slant", "\u{e0ba}", "\u{e0bc}"),
    ("trapezoid", "\u{e0be}", "\u{e0b8}"),
    ("arrow", "\u{e0b2}", "\u{e0b0}"),
    ("flame", "\u{e0c2}", "\u{e0c0}"),
    ("pixel", "\u{e0c6}", "\u{e0c4}"),
    ("flat", "", ""),
];

pub fn tab_caps(style: &str) -> Option<(&'static str, &'static str)> {
    TAB_STYLES.iter().find(|(n, _, _)| *n == style).map(|(_, l, r)| (*l, *r))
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
}

fn from_palette(name: &str, p: Palette, deco: Deco) -> Theme {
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
        deco,
    }
}

/// "Tokyo Night", "tokyo_night" and "tokyo-night" are the same theme.
pub fn normalize_name(s: &str) -> String {
    s.trim().to_lowercase().replace([' ', '_'], "-")
}

impl Theme {
    pub fn builtin(name: &str) -> Option<Theme> {
        let name = normalize_name(name);
        let t = match name.as_str() {
            // Pink first, lavender and mint as friends.
            "sakura" => from_palette(
                "sakura",
                Palette {
                    bg: 0x2a2230,
                    fg: 0xf4ecf7,
                    muted: 0x8f8499,
                    accent: 0xf5a9c9,
                    accent2: 0xc9b6f2,
                    accent3: 0xa8e6cf,
                    border: 0x5c5266,
                    tab_fg: 0xb7abc2,
                    status_fg: 0xd9cfe0,
                    warning: 0xffb4a2,
                },
                Deco {
                    logo: "♥",
                    logo_nerd: "\u{f004}",
                    pane_icons: &["✿", "❀", "✾", "❁", "✽", "❃"],
                    tab_style: "round",
                },
            ),
            "lavender" => from_palette(
                "lavender",
                Palette {
                    bg: 0x25223a,
                    fg: 0xeeeafc,
                    muted: 0x8a85a6,
                    accent: 0xc3b1f5,
                    accent2: 0xf5b8d6,
                    accent3: 0x9fe3d3,
                    border: 0x544e70,
                    tab_fg: 0xaba5c8,
                    status_fg: 0xd5d0ec,
                    warning: 0xffb4a2,
                },
                Deco {
                    logo: "★",
                    logo_nerd: "\u{f005}",
                    pane_icons: &["★", "✦", "✧", "✶", "✷", "✸"],
                    tab_style: "slant",
                },
            ),
            "mint" => from_palette(
                "mint",
                Palette {
                    bg: 0x1f2b2a,
                    fg: 0xe9f7f2,
                    muted: 0x7f9993,
                    accent: 0x9ee6c9,
                    accent2: 0xf2b8d0,
                    accent3: 0xc4b5f0,
                    border: 0x4a5f5a,
                    tab_fg: 0xa6c2bb,
                    status_fg: 0xcfe6df,
                    warning: 0xffb4a2,
                },
                Deco {
                    logo: "♪",
                    logo_nerd: "\u{f001}",
                    pane_icons: &["♪", "♫", "♩", "♬", "✧", "✦"],
                    tab_style: "trapezoid",
                },
            ),
            "tokyo-night" => from_palette(
                "tokyo-night",
                Palette {
                    bg: 0x1a1b26,
                    fg: 0xc0caf5,
                    muted: 0x565f89,
                    accent: 0x7aa2f7,
                    accent2: 0xbb9af7,
                    accent3: 0x9ece6a,
                    border: 0x3b4261,
                    tab_fg: 0xa9b1d6,
                    status_fg: 0xa9b1d6,
                    warning: 0xf7768e,
                },
                Deco {
                    logo: "☾",
                    logo_nerd: "\u{f186}",
                    pane_icons: &["☾", "✦", "✧", "⋆", "✶", "✷"],
                    tab_style: "arrow",
                },
            ),
            "tokyo-neon" => from_palette(
                "tokyo-neon",
                Palette {
                    bg: 0x0f0a1e,
                    fg: 0xf2e9ff,
                    muted: 0x7a6a9c,
                    accent: 0xff2a6d,
                    accent2: 0x05d9e8,
                    accent3: 0x3df5a7,
                    border: 0x3a2c5c,
                    tab_fg: 0xb8a9d9,
                    status_fg: 0xd9ccf5,
                    warning: 0xffb86c,
                },
                Deco {
                    logo: "✦",
                    logo_nerd: "\u{f0e7}",
                    pane_icons: &["◆", "◇", "❖", "✦", "✧", "◈"],
                    tab_style: "flame",
                },
            ),
            "cyber-city" => from_palette(
                "cyber-city",
                Palette {
                    bg: 0x0b0f14,
                    fg: 0xe6edf3,
                    muted: 0x5c6f82,
                    accent: 0xfcee0a,
                    accent2: 0x00f0ff,
                    accent3: 0xff2e88,
                    border: 0x26333f,
                    tab_fg: 0x9fb3c8,
                    status_fg: 0xc5d4e3,
                    warning: 0xff5c5c,
                },
                Deco {
                    logo: "▲",
                    logo_nerd: "\u{f1ad}",
                    pane_icons: &["▲", "■", "●", "◆", "▼", "✚"],
                    tab_style: "pixel",
                },
            ),
            // Only the 16 base colors: safe on any terminal.
            "mono" => Theme {
                name: "mono".into(),
                bg: Color::Default,
                fg: Color::Default,
                muted: Color::Idx(8),
                accent: Color::Idx(13),
                accent2: Color::Idx(12),
                accent3: Color::Idx(10),
                border_active: Color::Idx(13),
                border_inactive: Color::Idx(8),
                tab_active_fg: Color::Idx(0),
                tab_active_bg: Color::Idx(13),
                tab_inactive_fg: Color::Default,
                tab_inactive_bg: Color::Default,
                status_fg: Color::Default,
                status_bg: Color::Default,
                menu_fg: Color::Default,
                menu_bg: Color::Default,
                selected_fg: Color::Idx(0),
                selected_bg: Color::Idx(13),
                warning: Color::Idx(9),
                deco: Deco {
                    logo: "◆",
                    logo_nerd: "\u{f120}",
                    pane_icons: &["●", "◆", "■", "▲", "◉", "◈"],
                    tab_style: "flat",
                },
            },
            _ => return None,
        };
        Some(t)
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
    /// One icon per pane, in order (taken from the theme).
    pub pane_icons: &'static [&'static str],
    /// Caps around the active tab (taken from the theme's tab style).
    pub pill_l: &'static str,
    pub pill_r: &'static str,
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
                pill_l: "\u{e0b6}",
                pill_r: "\u{e0b4}",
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
                session: "❀",
                pane: "▦",
                host: "⌂",
                user: "☺",
                clock: "◷",
                ssh: "⇄",
                zoom: "⤢",
                pill_l: "",
                pill_r: "",
                pointer: "▸",
                dot_on: "●",
                dot_off: "○",
                new: "✚",
                attach: "⇢",
                settings: "⚙",
                exit: "⏻",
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
                pill_l: "",
                pill_r: "",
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
        for n in THEME_NAMES {
            let t = Theme::builtin(n).unwrap();
            assert!(tab_caps(t.deco.tab_style).is_some(), "{n}");
            assert!(!t.deco.pane_icons.is_empty(), "{n}");
        }
        assert_eq!(Theme::builtin("Tokyo Night").unwrap().name, "tokyo-night");
    }
}
