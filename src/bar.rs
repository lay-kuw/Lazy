//! The deluxe status bar: a filled bar of colored segments joined by
//! pointed powerline arrows (Nerd Font) or as flush blocks (otherwise).
//! Shared by the session server and the settings preview.

use crate::render::{Color, Frame, Rect, Style, str_width};

/// One piece of the bar.
#[derive(Clone, Debug)]
pub struct Seg {
    pub text: String,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    /// Click target (tab index or a special marker), if any.
    pub tag: Option<usize>,
    /// When space runs out, lower priorities go first.
    pub priority: u8,
}

impl Seg {
    pub fn new(text: impl Into<String>, fg: Color, bg: Color) -> Seg {
        Seg { text: text.into(), fg, bg, bold: true, tag: None, priority: 50 }
    }
    pub fn plain(text: impl Into<String>, fg: Color, bg: Color) -> Seg {
        Seg { text: text.into(), fg, bg, bold: false, tag: None, priority: 50 }
    }
    pub fn tag(mut self, t: Option<usize>) -> Seg {
        self.tag = t;
        self
    }
    pub fn priority(mut self, p: u8) -> Seg {
        self.priority = p;
        self
    }
    fn width(&self) -> u16 {
        str_width(&self.text) + 2
    }
}

/// Powerline arrows: ▶ after left segments, ◀ before right ones.
const RIGHT_CAP: &str = "\u{e0b0}";
const LEFT_CAP: &str = "\u{e0b2}";

fn style(s: &Seg) -> Style {
    let st = Style::new(s.fg, s.bg);
    if s.bold { st.bold() } else { st }
}

/// Width of a run of segments, caps included (`trailing`: a closing cap at
/// the end, back into the bar).
fn side_width(segs: &[Seg], bar: Color, nerd: bool, trailing: bool) -> u16 {
    let mut w = 0;
    let mut prev = bar;
    for s in segs {
        w += s.width();
        if nerd && s.bg != prev {
            w += 1;
        }
        prev = s.bg;
    }
    if trailing && nerd && prev != bar {
        w += 1;
    }
    w
}

/// Draw the bar into row `r`; returns the click regions (x0, x1, tag).
pub fn draw(
    f: &mut Frame,
    r: Rect,
    bar: Color,
    nerd: bool,
    left: &[Seg],
    center: &[Seg],
    right: &[Seg],
) -> Vec<(u16, u16, usize)> {
    let mut hits = Vec::new();
    f.fill(r, Style::new(Color::Default, bar));
    let y = r.y;

    // Left: segments flow rightwards, each ending in a cap into the next.
    let mut x = r.x;
    for (i, s) in left.iter().enumerate() {
        let x0 = x;
        x = f.text(x, y, &format!(" {} ", s.text), style(s), r.right());
        if let Some(t) = s.tag {
            hits.push((x0, x, t));
        }
        let next = left.get(i + 1).map(|n| n.bg).unwrap_or(bar);
        if nerd && next != s.bg {
            x = f.text(x, y, RIGHT_CAP, Style::new(s.bg, next), r.right());
        }
    }
    let left_end = x;

    // Right: mirror image, starting with a cap out of the bar.
    let mut segs = right.to_vec();
    while !segs.is_empty() && left_end + side_width(&segs, bar, nerd, false) + 1 > r.right() {
        let (i, _) = segs.iter().enumerate().min_by_key(|(_, s)| s.priority).expect("not empty");
        segs.remove(i);
    }
    let rw = side_width(&segs, bar, nerd, false);
    let rx = r.right().saturating_sub(rw);
    let mut x = rx;
    let mut prev = bar;
    for s in &segs {
        if nerd && s.bg != prev {
            x = f.text(x, y, LEFT_CAP, Style::new(s.bg, prev), r.right());
        }
        let x0 = x;
        x = f.text(x, y, &format!(" {} ", s.text), style(s), r.right());
        if let Some(t) = s.tag {
            hits.push((x0, x, t));
        }
        prev = s.bg;
    }

    // Center: a floating group with caps on both ends.
    let cw = side_width(center, bar, nerd, true);
    if cw > 0 {
        let cx = r.x + r.w.saturating_sub(cw) / 2;
        if cx > left_end + 1 && cx + cw + 1 < rx {
            let mut x = cx;
            let mut prev = bar;
            for (i, s) in center.iter().enumerate() {
                if nerd && s.bg != prev {
                    x = f.text(x, y, LEFT_CAP, Style::new(s.bg, prev), rx);
                }
                let x0 = x;
                x = f.text(x, y, &format!(" {} ", s.text), style(s), rx);
                if let Some(t) = s.tag {
                    hits.push((x0, x, t));
                }
                prev = s.bg;
                let next = center.get(i + 1).map(|n| n.bg).unwrap_or(bar);
                if nerd && next == bar && s.bg != bar {
                    x = f.text(x, y, RIGHT_CAP, Style::new(s.bg, bar), rx);
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_match_drawing() {
        let bar = Color::Rgb(1, 1, 1);
        let segs = vec![
            Seg::new("a", Color::Default, Color::Rgb(9, 9, 9)),
            Seg::new("bb", Color::Default, Color::Rgb(8, 8, 8)),
        ];
        // " a " + cap + " bb " + cap
        assert_eq!(side_width(&segs, bar, true, true), 1 + 3 + 1 + 4 + 1);
        assert_eq!(side_width(&segs, bar, true, false), 1 + 3 + 1 + 4);
        assert_eq!(side_width(&segs, bar, false, true), 7);
        let mut f = Frame::new(40, 1);
        let hits = draw(&mut f, Rect::new(0, 0, 40, 1), bar, true, &[segs[0].clone().tag(Some(3))], &[], &segs);
        assert_eq!(hits, vec![(0, 3, 3)]);
        assert_eq!(f.get(3, 0).ch, '\u{e0b0}');
    }
}
