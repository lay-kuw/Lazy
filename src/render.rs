//! A tiny cell buffer plus a diffing ANSI writer.
//!
//! Both the session server (compositing panes, bars and popups) and the
//! startup menu draw into a [`Frame`]; [`diff`] turns the difference between
//! two frames into the minimum-ish escape sequences for the real terminal.

use std::io::Write;
use std::sync::Arc;

use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    Idx(u8),
    Rgb(u8, u8, u8),
}

pub mod attr {
    pub const BOLD: u16 = 1;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINE: u16 = 1 << 3;
    pub const REVERSE: u16 = 1 << 4;
    pub const HIDDEN: u16 = 1 << 5;
    pub const STRIKE: u16 = 1 << 6;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub attrs: u16,
}

impl Style {
    pub const fn new(fg: Color, bg: Color) -> Self {
        Style { fg, bg, attrs: 0 }
    }
    pub const fn fg(fg: Color) -> Self {
        Style { fg, bg: Color::Default, attrs: 0 }
    }
    pub const fn bold(mut self) -> Self {
        self.attrs |= attr::BOLD;
        self
    }
    pub const fn with(mut self, a: u16) -> Self {
        self.attrs |= a;
        self
    }
    pub const fn on(mut self, bg: Color) -> Self {
        self.bg = bg;
        self
    }
}

/// Marker for the right half of a double width character.
pub const SPACER: char = '\0';

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub ch: char,
    /// Combining / zero width characters that follow `ch`.
    pub extra: Option<Arc<str>>,
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', extra: None, style: Style::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl Rect {
    pub const fn new(x: u16, y: u16, w: u16, h: u16) -> Self {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> u16 {
        self.x + self.w
    }
    pub fn bottom(&self) -> u16 {
        self.y + self.h
    }
    pub fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inner(&self, n: u16) -> Rect {
        Rect { x: self.x + n, y: self.y + n, w: self.w.saturating_sub(2 * n), h: self.h.saturating_sub(2 * n) }
    }
    pub fn centered(&self, w: u16, h: u16) -> Rect {
        let w = w.min(self.w);
        let h = h.min(self.h);
        Rect { x: self.x + (self.w - w) / 2, y: self.y + (self.h - h) / 2, w, h }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub shape: CursorShape,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub w: u16,
    pub h: u16,
    pub cells: Vec<Cell>,
    pub cursor: Option<Cursor>,
}

/// Columns `c` takes when drawn. Matches what [`Frame::text`] draws: a tab
/// is one space, other control characters are dropped.
pub fn char_width(c: char) -> u16 {
    match c {
        '\t' => 1,
        c if c.is_control() => 0,
        c => UnicodeWidthChar::width(c).unwrap_or(0) as u16,
    }
}

pub fn str_width(s: &str) -> u16 {
    s.chars().map(char_width).sum()
}

/// Cut a string to at most `max` columns, adding an ellipsis when cut.
pub fn truncate(s: &str, max: u16) -> String {
    if str_width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw > max - 1 {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

/// Blend two colors: `t` = 0 gives `a`, 1 gives `b` (only for RGB colors;
/// otherwise `a` is returned unchanged).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * t).round() as u8;
            Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
        }
        _ => a,
    }
}

impl Frame {
    /// Fade everything in `r` towards `toward` (`t` = 0 unchanged, 1 gone).
    /// Colors without RGB values are dimmed with the DIM attribute instead.
    pub fn fade(&mut self, r: Rect, toward: Color, t: f32) {
        for y in r.y..r.bottom().min(self.h) {
            for x in r.x..r.right().min(self.w) {
                if let Some(c) = self.get_mut(x, y) {
                    match c.style.fg {
                        Color::Rgb(..) if matches!(toward, Color::Rgb(..)) => c.style.fg = mix(c.style.fg, toward, t),
                        _ => c.style.attrs |= attr::DIM,
                    }
                    if matches!(c.style.bg, Color::Rgb(..)) {
                        c.style.bg = mix(c.style.bg, toward, t);
                    }
                }
            }
        }
    }

    /// A soft drop shadow one cell to the right of and below `r`.
    /// A drop shadow right of and below `r`, kept inside `clip` (so it
    /// never lands on a status or hint bar).
    pub fn shadow(&mut self, r: Rect, color: Color, clip: Rect) {
        let (right, bottom) = (r.right(), r.bottom());
        let mut cells: Vec<(u16, u16)> = (r.y + 1..=bottom).map(|y| (right, y)).collect();
        cells.extend((r.x + 1..right).map(|x| (x, bottom)));
        let inside = |x: u16, y: u16| x >= clip.x && x < clip.right() && y >= clip.y && y < clip.bottom();
        for (x, y) in cells.into_iter().filter(|&(x, y)| inside(x, y)) {
            if let Some(c) = self.get_mut(x, y) {
                c.style.bg = color;
                c.style.attrs |= attr::DIM;
            }
        }
    }
}

/// Word wrap to a column width.
pub fn wrap(text: &str, width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if str_width(&candidate) > width && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

impl Frame {
    pub fn new(w: u16, h: u16) -> Self {
        Frame { w, h, cells: vec![Cell::default(); w as usize * h as usize], cursor: None }
    }

    pub fn area(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    #[inline]
    fn idx(&self, x: u16, y: u16) -> usize {
        y as usize * self.w as usize + x as usize
    }

    pub fn get(&self, x: u16, y: u16) -> &Cell {
        &self.cells[self.idx(x, y)]
    }

    pub fn get_mut(&mut self, x: u16, y: u16) -> Option<&mut Cell> {
        if x < self.w && y < self.h {
            let i = self.idx(x, y);
            Some(&mut self.cells[i])
        } else {
            None
        }
    }

    /// Put one character; handles double width characters. Returns its width.
    pub fn put(&mut self, x: u16, y: u16, ch: char, style: Style) -> u16 {
        self.put_cell(x, y, ch, None, style)
    }

    pub fn put_cell(&mut self, x: u16, y: u16, ch: char, extra: Option<Arc<str>>, style: Style) -> u16 {
        if x >= self.w || y >= self.h {
            return 0;
        }
        // Never store control characters: they would reach the terminal.
        let ch = if ch == '\t' { ' ' } else { ch };
        let cw = char_width(ch);
        if cw == 0 || ch.is_control() {
            return 0;
        }
        // Overwriting half of a wide char: blank the other half.
        self.break_wide(x, y);
        if cw == 2 {
            if x + 1 >= self.w {
                let c = self.get_mut(x, y).unwrap();
                *c = Cell { ch: ' ', extra: None, style };
                return 1;
            }
            self.break_wide(x + 1, y);
            let i = self.idx(x, y);
            self.cells[i] = Cell { ch, extra, style };
            self.cells[i + 1] = Cell { ch: SPACER, extra: None, style };
            2
        } else {
            let i = self.idx(x, y);
            self.cells[i] = Cell { ch, extra, style };
            1
        }
    }

    fn break_wide(&mut self, x: u16, y: u16) {
        let i = self.idx(x, y);
        if self.cells[i].ch == SPACER && x > 0 {
            self.cells[i - 1].ch = ' ';
            self.cells[i - 1].extra = None;
        } else if char_width(self.cells[i].ch) == 2 && x + 1 < self.w {
            self.cells[i + 1].ch = ' ';
        }
    }

    /// Write a string starting at (x, y), clipped at `max_x`. Returns the next x.
    pub fn text(&mut self, x: u16, y: u16, s: &str, style: Style, max_x: u16) -> u16 {
        let max_x = max_x.min(self.w);
        let mut cx = x;
        let mut last: Option<u16> = None;
        for ch in s.chars() {
            // Control characters (newlines, escapes) would move the real
            // cursor; a tab becomes a space, the rest are dropped.
            let ch = match ch {
                '\t' => ' ',
                c if c.is_control() => continue,
                c => c,
            };
            let cw = char_width(ch);
            if cw == 0 {
                // Combining marks, variation selectors, ZWJ: keep them with
                // the character they belong to (e.g. か + ゙ from macOS NFD).
                if let Some(lx) = last {
                    if let Some(cell) = self.get_mut(lx, y) {
                        let mut e = cell.extra.as_deref().unwrap_or("").to_string();
                        e.push(ch);
                        cell.extra = Some(Arc::from(e));
                    }
                }
                continue;
            }
            if cx + cw > max_x {
                break;
            }
            let w = self.put(cx, y, ch, style);
            if w > 0 {
                last = Some(cx);
            }
            cx += w;
        }
        cx
    }

    pub fn fill(&mut self, r: Rect, style: Style) {
        for y in r.y..r.bottom().min(self.h) {
            for x in r.x..r.right().min(self.w) {
                self.put(x, y, ' ', style);
            }
        }
    }

    pub fn draw_box(&mut self, r: Rect, b: &BoxChars, style: Style) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let (x0, y0, x1, y1) = (r.x, r.y, r.right() - 1, r.bottom() - 1);
        self.put(x0, y0, b.tl, style);
        self.put(x1, y0, b.tr, style);
        self.put(x0, y1, b.bl, style);
        self.put(x1, y1, b.br, style);
        for x in x0 + 1..x1 {
            self.put(x, y0, b.h, style);
            self.put(x, y1, b.h, style);
        }
        for y in y0 + 1..y1 {
            self.put(x0, y, b.v, style);
            self.put(x1, y, b.v, style);
        }
    }

    /// Recolor the border cells of `r` (as drawn by [`Frame::draw_box`]).
    pub fn paint_box(&mut self, r: Rect, color: impl Fn(u16, u16) -> Color) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let (x0, y0, x1, y1) = (r.x, r.y, r.right() - 1, r.bottom() - 1);
        let mut paint = |x: u16, y: u16| {
            let c = color(x, y);
            if let Some(cell) = self.get_mut(x, y) {
                cell.style.fg = c;
            }
        };
        for x in x0..=x1 {
            paint(x, y0);
            paint(x, y1);
        }
        for y in y0 + 1..y1 {
            paint(x0, y);
            paint(x1, y);
        }
    }

    /// Copy `src` into this frame at the top-left, clipping what doesn't fit.
    pub fn blit(&mut self, src: &Frame) {
        for y in 0..src.h.min(self.h) {
            for x in 0..src.w.min(self.w) {
                let c = src.get(x, y).clone();
                let i = self.idx(x, y);
                self.cells[i] = c;
            }
        }
        if let Some(c) = src.cursor {
            if c.x < self.w && c.y < self.h {
                self.cursor = Some(c);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxChars {
    pub tl: char,
    pub tr: char,
    pub bl: char,
    pub br: char,
    pub h: char,
    pub v: char,
    /// Junctions: ├ ┤ ┬ ┴ ┼
    pub jl: char,
    pub jr: char,
    pub jt: char,
    pub jb: char,
    pub jx: char,
}

/// Pick the box drawing character for a border cell from which of its four
/// neighbours are borders too.
pub fn junction(b: &BoxChars, up: bool, down: bool, left: bool, right: bool) -> char {
    match (up, down, left, right) {
        (true, true, true, true) => b.jx,
        (true, true, false, true) => b.jl,
        (true, true, true, false) => b.jr,
        (false, true, true, true) => b.jt,
        (true, false, true, true) => b.jb,
        (false, true, false, true) => b.tl,
        (false, true, true, false) => b.tr,
        (true, false, false, true) => b.bl,
        (true, false, true, false) => b.br,
        (true, _, false, false) | (_, true, false, false) => b.v,
        _ => b.h,
    }
}

// ───────────────────────────── ANSI output ─────────────────────────────

pub struct Writer {
    pub truecolor: bool,
}

/// xterm 256 color cube approximation for terminals without truecolor.
pub fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    fn cube(v: u8) -> u8 {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else {
            (v - 35) / 40
        }
    }
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let (cr, cg, cb) = (cube(r), cube(g), cube(b));
    let cube_idx = 16 + 36 * cr + 6 * cg + cb;
    let cube_rgb = (LEVELS[cr as usize], LEVELS[cg as usize], LEVELS[cb as usize]);

    let avg = (r as u16 + g as u16 + b as u16) / 3;
    let gray_idx = if avg > 238 { 23 } else { (avg.saturating_sub(3)) / 10 } as u8;
    let gray_v = 8 + 10 * gray_idx;
    let gray = 232 + gray_idx;

    let d = |(a, b2, c): (u8, u8, u8)| {
        let dr = r as i32 - a as i32;
        let dg = g as i32 - b2 as i32;
        let db = b as i32 - c as i32;
        dr * dr + dg * dg + db * db
    };
    if d((gray_v, gray_v, gray_v)) < d(cube_rgb) { gray } else { cube_idx }
}

/// Japanese, Chinese and Korean text every terminal draws two columns wide
/// (unlike emoji and symbols).
fn surely_wide(c: char) -> bool {
    matches!(c,
        '\u{3000}'..='\u{3003}' | '\u{3008}'..='\u{3011}' // 、。「」
        | '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fe}' // kana
        | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' // kanji
        | '\u{ac00}'..='\u{d7a3}' // hangul
        | '\u{ff01}'..='\u{ff5e}') // full width ASCII
}

impl Writer {
    fn color(&self, out: &mut Vec<u8>, c: Color, fg: bool) {
        match c {
            Color::Default => out.extend_from_slice(if fg { b";39" } else { b";49" }),
            Color::Idx(i) if i < 8 => {
                let _ = write!(out, ";{}", if fg { 30 } else { 40 } + i as u16);
            }
            Color::Idx(i) if i < 16 => {
                let _ = write!(out, ";{}", if fg { 90 } else { 100 } + (i - 8) as u16);
            }
            Color::Idx(i) => {
                let _ = write!(out, ";{};5;{}", if fg { 38 } else { 48 }, i);
            }
            Color::Rgb(r, g, b) => {
                if self.truecolor {
                    let _ = write!(out, ";{};2;{};{};{}", if fg { 38 } else { 48 }, r, g, b);
                } else {
                    let _ = write!(out, ";{};5;{}", if fg { 38 } else { 48 }, rgb_to_256(r, g, b));
                }
            }
        }
    }

    pub fn sgr(&self, out: &mut Vec<u8>, s: Style) {
        out.extend_from_slice(b"\x1b[0");
        let a = s.attrs;
        if a & attr::BOLD != 0 {
            out.extend_from_slice(b";1");
        }
        if a & attr::DIM != 0 {
            out.extend_from_slice(b";2");
        }
        if a & attr::ITALIC != 0 {
            out.extend_from_slice(b";3");
        }
        if a & attr::UNDERLINE != 0 {
            out.extend_from_slice(b";4");
        }
        if a & attr::REVERSE != 0 {
            out.extend_from_slice(b";7");
        }
        if a & attr::HIDDEN != 0 {
            out.extend_from_slice(b";8");
        }
        if a & attr::STRIKE != 0 {
            out.extend_from_slice(b";9");
        }
        if s.fg != Color::Default {
            self.color(out, s.fg, true);
        }
        if s.bg != Color::Default {
            self.color(out, s.bg, false);
        }
        out.push(b'm');
    }

    /// Emit what's needed to turn `prev` into `next`. `prev == None` (or a
    /// size change) redraws everything.
    pub fn diff(&self, prev: Option<&Frame>, next: &Frame, out: &mut Vec<u8>) {
        // Cells of a frame with another size are at other positions.
        let prev = prev.filter(|p| p.w == next.w && p.h == next.h);
        let full = prev.is_none();
        // Synchronized update + hide cursor while drawing.
        out.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
        if full {
            out.extend_from_slice(b"\x1b[0m\x1b[H\x1b[2J");
        }
        let mut pen: Option<Style> = None;
        let mut pos: Option<(u16, u16)> = None;

        for y in 0..next.h {
            let mut x = 0;
            while x < next.w {
                let i = y as usize * next.w as usize + x as usize;
                let cell = &next.cells[i];
                let changed = full || prev.map(|p| &p.cells[i] != cell).unwrap_or(true);
                // A wide char whose spacer changed must be redrawn as a whole.
                let wide = char_width(cell.ch) == 2;
                let spacer_changed =
                    wide && x + 1 < next.w && prev.map(|p| p.cells[i + 1] != next.cells[i + 1]).unwrap_or(true);
                if cell.ch == SPACER || !(changed || spacer_changed) {
                    x += 1;
                    continue;
                }
                if full && cell.ch == ' ' && cell.extra.is_none() && cell.style == Style::default() {
                    // Cleared screen already has blanks.
                    x += 1;
                    continue;
                }
                if pos != Some((x, y)) {
                    let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1);
                }
                if pen != Some(cell.style) {
                    self.sgr(out, cell.style);
                    pen = Some(cell.style);
                }
                let mut b = [0u8; 4];
                out.extend_from_slice(cell.ch.encode_utf8(&mut b).as_bytes());
                if let Some(e) = &cell.extra {
                    out.extend_from_slice(e.as_bytes());
                }
                let cw = if wide { 2 } else { 1 };
                x += cw;
                // Terminals don't always agree with us on the width of symbols
                // (☰, ⚙, emoji, ...). After anything non-ASCII, position the
                // next cell explicitly so a disagreement can't shift the line.
                let sure = cell.ch.is_ascii() || surely_wide(cell.ch);
                pos = if sure && cell.extra.is_none() { Some((x, y)) } else { None };
            }
        }
        out.extend_from_slice(b"\x1b[0m");
        if let Some(c) = next.cursor {
            let shape = match c.shape {
                CursorShape::Block => 2,
                CursorShape::Underline => 4,
                CursorShape::Bar => 6,
            };
            let _ = write!(out, "\x1b[{};{}H\x1b[{} q\x1b[?25h", c.y + 1, c.x + 1, shape);
        }
        out.extend_from_slice(b"\x1b[?2026l");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_chars_take_two_cells() {
        let mut f = Frame::new(10, 1);
        let end = f.text(0, 0, "あい", Style::default(), 10);
        assert_eq!(end, 4);
        assert_eq!(f.get(0, 0).ch, 'あ');
        assert_eq!(f.get(1, 0).ch, SPACER);
        // Overwrite the spacer: the wide char must be blanked.
        f.put(1, 0, 'x', Style::default());
        assert_eq!(f.get(0, 0).ch, ' ');
    }

    #[test]
    fn wide_char_clipped_at_edge() {
        let mut f = Frame::new(3, 1);
        let end = f.text(0, 0, "aあい", Style::default(), 3);
        assert_eq!(end, 3);
        assert_eq!(f.get(2, 0).ch, SPACER);
    }

    #[test]
    fn tabs_measure_as_they_draw() {
        let s = "a\tb\nc";
        let mut f = Frame::new(10, 1);
        assert_eq!(f.text(0, 0, s, Style::default(), 10), str_width(s));
        assert_eq!(str_width(&truncate("a\tbcdef", 4)), 4);
    }

    #[test]
    fn control_chars_never_reach_the_terminal() {
        let mut f = Frame::new(10, 1);
        f.text(0, 0, "a\nb\x1b[2Jc\td", Style::default(), 10);
        let row: String = (0..7).map(|x| f.get(x, 0).ch).collect();
        assert_eq!(row, "ab[2Jc ");
        assert!((0..10).all(|x| f.get(x, 0).extra.is_none()));
    }

    #[test]
    fn combining_marks_stay() {
        let mut f = Frame::new(10, 1);
        let end = f.text(0, 0, "か\u{3099}a", Style::default(), 10);
        assert_eq!(end, 3);
        assert_eq!(f.get(0, 0).ch, 'か');
        assert_eq!(f.get(0, 0).extra.as_deref(), Some("\u{3099}"));
        assert_eq!(f.get(2, 0).ch, 'a');
    }

    #[test]
    fn truncate_adds_ellipsis() {
        assert_eq!(truncate("hello world", 6), "hello…");
        assert_eq!(truncate("hi", 6), "hi");
        assert_eq!(str_width(&truncate("日本語テキスト", 5)), 5);
    }

    #[test]
    fn diff_only_changed() {
        let w = Writer { truecolor: true };
        let mut a = Frame::new(5, 2);
        a.text(0, 0, "hello", Style::default(), 5);
        let mut b = a.clone();
        b.put(4, 1, 'z', Style::default());
        let mut out = Vec::new();
        w.diff(Some(&a), &b, &mut out);
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains("\x1b[2;5H"));
        assert!(s.contains('z'));
        assert!(!s.contains("hello"));
    }

    #[test]
    fn only_uncertain_widths_are_repositioned() {
        let drawn = |s: &str| {
            let mut f = Frame::new(20, 1);
            f.text(0, 0, s, Style::default(), 20);
            let mut out = Vec::new();
            Writer { truecolor: true }.diff(None, &f, &mut out);
            String::from_utf8(out).unwrap()
        };
        assert!(drawn("日本語、テキスト").contains("日本語、テキスト"));
        assert!(drawn("a✿b").contains("✿\x1b[1;3Hb"));
        assert!(drawn("か\u{3099}a").contains("\u{3099}\x1b[1;3Ha"));
    }

    #[test]
    fn growing_redraws_wide_chars() {
        let w = Writer { truecolor: true };
        let small = Frame::new(2, 1);
        let mut big = Frame::new(10, 4);
        big.text(6, 3, "界", Style::default(), 10);
        let mut out = Vec::new();
        w.diff(Some(&small), &big, &mut out);
        assert!(String::from_utf8(out).unwrap().contains('界'));
    }

    #[test]
    fn rgb_downgrade() {
        assert_eq!(rgb_to_256(0, 0, 0), 16);
        assert_eq!(rgb_to_256(255, 255, 255), 231);
        assert_eq!(rgb_to_256(128, 128, 128), 244);
    }
}
