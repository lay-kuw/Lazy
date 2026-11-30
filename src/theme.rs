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
}

const fn hex(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const THEME_NAMES: &[&str] = &["sakura", "lavender", "mint", "peach", "mono"];

impl Theme {
    pub fn builtin(name: &str) -> Option<Theme> {
        let t = match name {
            // Pink first, lavender and mint as friends.
            "sakura" => Theme {
                name: "sakura".into(),
                bg: hex(0x2a2230),
                fg: hex(0xf4ecf7),
                muted: hex(0x8f8499),
                accent: hex(0xf5a9c9),
                accent2: hex(0xc9b6f2),
                accent3: hex(0xa8e6cf),
                border_active: hex(0xf5a9c9),
                border_inactive: hex(0x5c5266),
                tab_active_fg: hex(0x2a2230),
                tab_active_bg: hex(0xf5a9c9),
                tab_inactive_fg: hex(0xb7abc2),
                tab_inactive_bg: Color::Default,
                status_fg: hex(0xd9cfe0),
                status_bg: Color::Default,
                menu_fg: hex(0xf4ecf7),
                menu_bg: hex(0x2a2230),
                selected_fg: hex(0x2a2230),
                selected_bg: hex(0xf5a9c9),
                warning: hex(0xffb4a2),
            },
            "lavender" => Theme {
                name: "lavender".into(),
                bg: hex(0x25223a),
                fg: hex(0xeeeafc),
                muted: hex(0x8a85a6),
                accent: hex(0xc3b1f5),
                accent2: hex(0xf5b8d6),
                accent3: hex(0x9fe3d3),
                border_active: hex(0xc3b1f5),
                border_inactive: hex(0x544e70),
                tab_active_fg: hex(0x25223a),
                tab_active_bg: hex(0xc3b1f5),
                tab_inactive_fg: hex(0xaba5c8),
                tab_inactive_bg: Color::Default,
                status_fg: hex(0xd5d0ec),
                status_bg: Color::Default,
                menu_fg: hex(0xeeeafc),
                menu_bg: hex(0x25223a),
                selected_fg: hex(0x25223a),
                selected_bg: hex(0xc3b1f5),
                warning: hex(0xffb4a2),
            },
            "mint" => Theme {
                name: "mint".into(),
                bg: hex(0x1f2b2a),
                fg: hex(0xe9f7f2),
                muted: hex(0x7f9993),
                accent: hex(0x9ee6c9),
                accent2: hex(0xf2b8d0),
                accent3: hex(0xc4b5f0),
                border_active: hex(0x9ee6c9),
                border_inactive: hex(0x4a5f5a),
                tab_active_fg: hex(0x1f2b2a),
                tab_active_bg: hex(0x9ee6c9),
                tab_inactive_fg: hex(0xa6c2bb),
                tab_inactive_bg: Color::Default,
                status_fg: hex(0xcfe6df),
                status_bg: Color::Default,
                menu_fg: hex(0xe9f7f2),
                menu_bg: hex(0x1f2b2a),
                selected_fg: hex(0x1f2b2a),
                selected_bg: hex(0x9ee6c9),
                warning: hex(0xffb4a2),
            },
            "peach" => Theme {
                name: "peach".into(),
                bg: hex(0x2e2422),
                fg: hex(0xfbefe9),
                muted: hex(0x9b8780),
                accent: hex(0xffc3a8),
                accent2: hex(0xf5a9c9),
                accent3: hex(0xb8e2c8),
                border_active: hex(0xffc3a8),
                border_inactive: hex(0x63534e),
                tab_active_fg: hex(0x2e2422),
                tab_active_bg: hex(0xffc3a8),
                tab_inactive_fg: hex(0xc4b0a8),
                tab_inactive_bg: Color::Default,
                status_fg: hex(0xe8d8d0),
                status_bg: Color::Default,
                menu_fg: hex(0xfbefe9),
                menu_bg: hex(0x2e2422),
                selected_fg: hex(0x2e2422),
                selected_bg: hex(0xffc3a8),
                warning: hex(0xff9e9e),
            },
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
    /// Rounded "pill" caps around highlighted segments.
    pub pill_l: &'static str,
    pub pill_r: &'static str,
    pub pointer: &'static str,
    pub dot_on: &'static str,
    pub dot_off: &'static str,
    pub new: &'static str,
    pub attach: &'static str,
    pub manage: &'static str,
    pub settings: &'static str,
    pub exit: &'static str,
}

impl Icons {
    pub fn get(set: IconSet) -> Icons {
        match set {
            IconSet::Nerd => Icons {
                logo: "\u{f011b}",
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
                manage: "\u{f03a}",
                settings: "\u{f013}",
                exit: "\u{f08b}",
            },
            IconSet::Unicode => Icons {
                logo: "✿",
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
                manage: "☰",
                settings: "⚙",
                exit: "⏻",
            },
            IconSet::Ascii => Icons {
                logo: "*",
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
                manage: "=",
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
    }
}
