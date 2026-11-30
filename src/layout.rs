//! Pane layout: a binary split tree, plus layout presets from the config.

use serde::{Deserialize, Serialize};

use crate::render::{BoxChars, Frame, Rect, Style, junction};

pub type PaneId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Panes side by side, divided by a vertical line (│).
    LeftRight,
    /// Panes stacked, divided by a horizontal line (─).
    TopBottom,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(PaneId),
    Split { axis: Axis, ratio: f32, a: Box<Node>, b: Box<Node> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// A divider between the two halves of a split, for mouse dragging.
#[derive(Clone, Debug)]
pub struct Divider {
    pub path: Vec<bool>,
    pub axis: Axis,
    /// The area of the split node itself.
    pub area: Rect,
    /// Column (LeftRight) or row (TopBottom) of the divider.
    pub pos: u16,
}

fn split_sizes(total: u16, ratio: f32, gap: u16) -> (u16, u16) {
    let avail = total.saturating_sub(gap);
    let mut a = ((avail as f32) * ratio).round() as u16;
    if avail >= 2 {
        a = a.clamp(1, avail - 1);
    } else {
        a = a.min(avail);
    }
    (a, avail - a)
}

impl Node {
    pub fn panes(&self) -> Vec<PaneId> {
        let mut v = Vec::new();
        self.collect(&mut v);
        v
    }

    fn collect(&self, v: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => v.push(*id),
            Node::Split { a, b, .. } => {
                a.collect(v);
                b.collect(v);
            }
        }
    }

    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            Node::Leaf(p) => *p == id,
            Node::Split { a, b, .. } => a.contains(id) || b.contains(id),
        }
    }

    /// Rectangles of every pane. `gap` is the space between split halves
    /// (1 for separator lines, 0 for framed panes).
    pub fn rects(&self, area: Rect, gap: u16) -> Vec<(PaneId, Rect)> {
        let mut v = Vec::new();
        self.rects_into(area, gap, &mut v);
        v
    }

    fn rects_into(&self, area: Rect, gap: u16, v: &mut Vec<(PaneId, Rect)>) {
        match self {
            Node::Leaf(id) => v.push((*id, area)),
            Node::Split { axis, ratio, a, b } => {
                let (ra, rb) = split_rect(area, *axis, *ratio, gap);
                a.rects_into(ra, gap, v);
                b.rects_into(rb, gap, v);
            }
        }
    }

    pub fn dividers(&self, area: Rect, gap: u16) -> Vec<Divider> {
        let mut v = Vec::new();
        self.dividers_into(area, gap, &mut Vec::new(), &mut v);
        v
    }

    fn dividers_into(&self, area: Rect, gap: u16, path: &mut Vec<bool>, v: &mut Vec<Divider>) {
        if let Node::Split { axis, ratio, a, b } = self {
            let (ra, rb) = split_rect(area, *axis, *ratio, gap);
            // With gaps the divider is the gap line; with frames it is the
            // first column/row of the second half (the hit test allows ±1).
            let pos = match axis {
                Axis::LeftRight => ra.right(),
                Axis::TopBottom => ra.bottom(),
            };
            v.push(Divider { path: path.clone(), axis: *axis, area, pos });
            path.push(false);
            a.dividers_into(ra, gap, path, v);
            path.pop();
            path.push(true);
            b.dividers_into(rb, gap, path, v);
            path.pop();
        }
    }

    pub fn node_at_mut(&mut self, path: &[bool]) -> Option<&mut Node> {
        let mut n = self;
        for &right in path {
            match n {
                Node::Split { a, b, .. } => n = if right { b } else { a },
                Node::Leaf(_) => return None,
            }
        }
        Some(n)
    }

    /// Replace the leaf `target` by a split of `target` and `new`.
    pub fn split(&mut self, target: PaneId, axis: Axis, new: PaneId) -> bool {
        match self {
            Node::Leaf(id) if *id == target => {
                *self = Node::Split { axis, ratio: 0.5, a: Box::new(Node::Leaf(target)), b: Box::new(Node::Leaf(new)) };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { a, b, .. } => a.split(target, axis, new) || b.split(target, axis, new),
        }
    }

    /// Remove a pane; its sibling takes the space. Returns `None` when the
    /// tree becomes empty.
    pub fn remove(self, target: PaneId) -> Option<Node> {
        match self {
            Node::Leaf(id) if id == target => None,
            leaf @ Node::Leaf(_) => Some(leaf),
            Node::Split { axis, ratio, a, b } => {
                if !a.contains(target) && !b.contains(target) {
                    return Some(Node::Split { axis, ratio, a, b });
                }
                match (a.remove(target), b.remove(target)) {
                    (Some(a), Some(b)) => Some(Node::Split { axis, ratio, a: Box::new(a), b: Box::new(b) }),
                    (Some(n), None) | (None, Some(n)) => Some(n),
                    (None, None) => None,
                }
            }
        }
    }

    /// Move the nearest divider of the matching axis that is around `target`.
    /// `delta` is a fraction of the split size; positive moves right/down.
    pub fn resize(&mut self, target: PaneId, axis: Axis, delta: f32) -> bool {
        match self {
            Node::Leaf(_) => false,
            Node::Split { axis: ax, ratio, a, b } => {
                let inside = a.contains(target) || b.contains(target);
                if !inside {
                    return false;
                }
                // Prefer the deepest matching split.
                if a.resize(target, axis, delta) || b.resize(target, axis, delta) {
                    return true;
                }
                if *ax == axis {
                    *ratio = (*ratio + delta).clamp(0.1, 0.9);
                    return true;
                }
                false
            }
        }
    }

    pub fn equalize(&mut self) {
        if let Node::Split { ratio, a, b, .. } = self {
            *ratio = 0.5;
            a.equalize();
            b.equalize();
        }
    }
}

pub fn split_rect(area: Rect, axis: Axis, ratio: f32, gap: u16) -> (Rect, Rect) {
    match axis {
        Axis::LeftRight => {
            let (wa, wb) = split_sizes(area.w, ratio, gap);
            (Rect::new(area.x, area.y, wa, area.h), Rect::new(area.x + wa + gap, area.y, wb, area.h))
        }
        Axis::TopBottom => {
            let (ha, hb) = split_sizes(area.h, ratio, gap);
            (Rect::new(area.x, area.y, area.w, ha), Rect::new(area.x, area.y + ha + gap, area.w, hb))
        }
    }
}

/// The pane to focus when moving from `from` in direction `dir`.
pub fn neighbour(rects: &[(PaneId, Rect)], from: PaneId, dir: Dir, recent: &[PaneId]) -> Option<PaneId> {
    let cur = rects.iter().find(|(id, _)| *id == from)?.1;
    let overlap = |a0: u16, a1: u16, b0: u16, b1: u16| a1.min(b1) as i32 - a0.max(b0) as i32;
    let mut best: Option<(i32, usize, PaneId)> = None;
    for (id, r) in rects {
        if *id == from {
            continue;
        }
        let (dist, ov) = match dir {
            Dir::Right if r.x >= cur.right() => {
                (r.x as i32 - cur.right() as i32, overlap(cur.y, cur.bottom(), r.y, r.bottom()))
            }
            Dir::Left if r.right() <= cur.x => {
                (cur.x as i32 - r.right() as i32, overlap(cur.y, cur.bottom(), r.y, r.bottom()))
            }
            Dir::Down if r.y >= cur.bottom() => {
                (r.y as i32 - cur.bottom() as i32, overlap(cur.x, cur.right(), r.x, r.right()))
            }
            Dir::Up if r.bottom() <= cur.y => {
                (cur.y as i32 - r.bottom() as i32, overlap(cur.x, cur.right(), r.x, r.right()))
            }
            _ => continue,
        };
        if ov <= 0 {
            continue;
        }
        // Lower is better: distance, then most recently used.
        let rank = recent.iter().position(|p| p == id).unwrap_or(usize::MAX);
        if best.is_none_or(|(bd, br, _)| (dist, rank) < (bd, br)) {
            best = Some((dist, rank, *id));
        }
    }
    best.map(|b| b.2)
}

/// Draw separator lines between panes (when frames are off). Cells next to
/// the active pane use `active`.
pub fn draw_separators(
    f: &mut Frame,
    area: Rect,
    rects: &[(PaneId, Rect)],
    active: Option<Rect>,
    b: &BoxChars,
    active_style: Style,
    inactive_style: Style,
) {
    let w = area.w as usize;
    let h = area.h as usize;
    if w == 0 || h == 0 {
        return;
    }
    // Every cell of the area not covered by a pane is a border.
    let mut border = vec![true; w * h];
    for (_, r) in rects {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let (lx, ly) = ((x - area.x) as usize, (y - area.y) as usize);
                if lx < w && ly < h {
                    border[ly * w + lx] = false;
                }
            }
        }
    }
    let is = |x: isize, y: isize| -> bool {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && border[y as usize * w + x as usize]
    };
    for ly in 0..h {
        for lx in 0..w {
            if !border[ly * w + lx] {
                continue;
            }
            let (x, y) = (lx as isize, ly as isize);
            let ch = junction(b, is(x, y - 1), is(x, y + 1), is(x - 1, y), is(x + 1, y));
            let ax = area.x + lx as u16;
            let ay = area.y + ly as u16;
            let near_active = active.is_some_and(|r| {
                let grown = Rect::new(r.x.saturating_sub(1), r.y.saturating_sub(1), r.w + 2, r.h + 2);
                grown.contains(ax, ay)
            });
            f.put(ax, ay, ch, if near_active { active_style } else { inactive_style });
        }
    }
}

// ───────────────────────────── presets ─────────────────────────────

pub const BUILTIN: &[&str] = &["single", "vertical", "horizontal", "main-stack"];

/// A layout as written in the config file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutDef {
    /// Only used on the top level.
    pub name: String,
    /// "vertical" (side by side) or "horizontal" (stacked).
    pub split: Option<String>,
    /// Share of the first pane, 0.1 – 0.9.
    pub ratio: Option<f32>,
    pub panes: Vec<LayoutDef>,
    /// Command typed into the pane's shell after it starts.
    pub command: Option<String>,
    /// Starting directory for the pane (relative to the session directory).
    pub cwd: Option<String>,
}

pub fn builtin(name: &str) -> Option<LayoutDef> {
    let leaf = LayoutDef::default;
    let split = |dir: &str, ratio: f32, panes: Vec<LayoutDef>| LayoutDef {
        split: Some(dir.into()),
        ratio: Some(ratio),
        panes,
        ..Default::default()
    };
    let mut l = match name {
        "single" => leaf(),
        "vertical" => split("vertical", 0.5, vec![leaf(), leaf()]),
        "horizontal" => split("horizontal", 0.5, vec![leaf(), leaf()]),
        "main-stack" => split("vertical", 0.6, vec![leaf(), split("horizontal", 0.5, vec![leaf(), leaf()])]),
        _ => return None,
    };
    l.name = name.into();
    Some(l)
}

pub fn describe_builtin(name: &str) -> &'static str {
    match name {
        "single" => "one pane",
        "vertical" => "two panes, side by side",
        "horizontal" => "two panes, stacked",
        "main-stack" => "a big pane + a stack",
        _ => "custom layout",
    }
}

fn parse_axis(s: &str) -> Option<Axis> {
    match s {
        "vertical" | "left-right" | "side-by-side" | "columns" => Some(Axis::LeftRight),
        "horizontal" | "top-bottom" | "stacked" | "rows" => Some(Axis::TopBottom),
        _ => None,
    }
}

/// A pane to create for a layout leaf.
#[derive(Clone, Debug, Default)]
pub struct LeafSpec {
    pub command: Option<String>,
    pub cwd: Option<String>,
}

impl LayoutDef {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(r) = self.ratio {
            if !(0.1..=0.9).contains(&r) {
                return Err(format!("ratio {r} must be between 0.1 and 0.9"));
            }
        }
        match (&self.split, self.panes.len()) {
            (None, 0) => Ok(()),
            (None, _) => Err("panes need a split = \"vertical\" or \"horizontal\"".into()),
            (Some(s), n) => {
                if parse_axis(s).is_none() {
                    return Err(format!("split = '{s}' must be \"vertical\" or \"horizontal\""));
                }
                if n < 2 {
                    return Err("a split needs at least 2 panes".into());
                }
                if self.command.is_some() {
                    return Err("a split can't have a command; put it on one of its panes".into());
                }
                self.panes.iter().try_for_each(|p| p.validate())
            }
        }
    }

    #[cfg(test)]
    pub fn pane_count(&self) -> usize {
        if self.panes.is_empty() { 1 } else { self.panes.iter().map(|p| p.pane_count()).sum() }
    }

    /// Build a tree, allocating pane ids with `alloc` in reading order.
    pub fn build(&self, alloc: &mut dyn FnMut(LeafSpec) -> PaneId) -> Node {
        if self.panes.is_empty() {
            return Node::Leaf(alloc(LeafSpec { command: self.command.clone(), cwd: self.cwd.clone() }));
        }
        let axis = self.split.as_deref().and_then(parse_axis).unwrap_or(Axis::LeftRight);
        self.build_list(&self.panes, axis, self.ratio, alloc)
    }

    fn build_list(
        &self,
        panes: &[LayoutDef],
        axis: Axis,
        ratio: Option<f32>,
        alloc: &mut dyn FnMut(LeafSpec) -> PaneId,
    ) -> Node {
        if panes.len() == 1 {
            return panes[0].build(alloc);
        }
        // N panes: first gets 1/N (or the ratio), the rest share the remainder.
        let ratio = ratio.unwrap_or(1.0 / panes.len() as f32);
        let a = panes[0].build(alloc);
        let b = self.build_list(&panes[1..], axis, None, alloc);
        Node::Split { axis, ratio, a: Box::new(a), b: Box::new(b) }
    }

    /// Draw a small preview of this layout into `area`.
    pub fn preview(&self, f: &mut Frame, area: Rect, b: &BoxChars, style: Style) {
        let mut n = 0;
        let tree = self.build(&mut |_| {
            n += 1;
            n
        });
        if area.w < 3 || area.h < 3 {
            return;
        }
        let inner = area.inner(1);
        f.draw_box(area, b, style);
        let rects = tree.rects(inner, 1);
        // Draw separators then fix the joins with the outer box.
        draw_separators(f, inner, &rects, None, b, style, style);
        for x in inner.x..inner.right() {
            if is_line(f.get(x, inner.y).ch, b, true) {
                f.put(x, area.y, b.jt, style);
            }
            if is_line(f.get(x, inner.bottom() - 1).ch, b, true) {
                f.put(x, area.bottom() - 1, b.jb, style);
            }
        }
        for y in inner.y..inner.bottom() {
            if is_line(f.get(inner.x, y).ch, b, false) {
                f.put(area.x, y, b.jl, style);
            }
            if is_line(f.get(inner.right() - 1, y).ch, b, false) {
                f.put(area.right() - 1, y, b.jr, style);
            }
        }
    }
}

fn is_line(c: char, b: &BoxChars, vertical: bool) -> bool {
    if vertical {
        c == b.v || c == b.jt || c == b.jb || c == b.jx || c == b.jl || c == b.jr
    } else {
        c == b.h || c == b.jl || c == b.jr || c == b.jx || c == b.jt || c == b.jb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Node {
        let mut n = Node::Leaf(1);
        n.split(1, Axis::LeftRight, 2);
        n.split(2, Axis::TopBottom, 3);
        n
    }

    #[test]
    fn rects_cover_area_with_gaps() {
        let rects = tree().rects(Rect::new(0, 0, 81, 25), 1);
        assert_eq!(rects[0], (1, Rect::new(0, 0, 40, 25)));
        assert_eq!(rects[1], (2, Rect::new(41, 0, 40, 12)));
        assert_eq!(rects[2], (3, Rect::new(41, 13, 40, 12)));
    }

    #[test]
    fn remove_collapses() {
        let t = tree().remove(2).unwrap();
        assert_eq!(t.panes(), vec![1, 3]);
        let t = t.remove(1).unwrap();
        assert_eq!(t, Node::Leaf(3));
        assert!(t.remove(3).is_none());
    }

    #[test]
    fn focus_moves() {
        let rects = tree().rects(Rect::new(0, 0, 81, 25), 1);
        assert_eq!(neighbour(&rects, 1, Dir::Right, &[]), Some(2));
        assert_eq!(neighbour(&rects, 1, Dir::Right, &[3]), Some(3));
        assert_eq!(neighbour(&rects, 2, Dir::Down, &[]), Some(3));
        assert_eq!(neighbour(&rects, 3, Dir::Left, &[]), Some(1));
        assert_eq!(neighbour(&rects, 1, Dir::Left, &[]), None);
    }

    #[test]
    fn resize_adjusts_matching_axis() {
        let mut t = tree();
        assert!(t.resize(3, Axis::LeftRight, 0.1));
        match &t {
            Node::Split { ratio, .. } => assert!((ratio - 0.6).abs() < 1e-6),
            _ => panic!(),
        }
        assert!(t.resize(3, Axis::TopBottom, -0.1));
        let mut t1 = Node::Leaf(1);
        assert!(!t1.resize(1, Axis::LeftRight, 0.1));
    }

    #[test]
    fn builtins_build() {
        for name in BUILTIN {
            let l = builtin(name).unwrap();
            l.validate().unwrap();
            let mut n = 0;
            let t = l.build(&mut |_| {
                n += 1;
                n
            });
            assert_eq!(t.panes().len(), l.pane_count());
        }
    }

    #[test]
    fn three_way_split() {
        let l = LayoutDef {
            split: Some("vertical".into()),
            panes: vec![Default::default(), Default::default(), Default::default()],
            ..Default::default()
        };
        let mut n = 0;
        let t = l.build(&mut |_| {
            n += 1;
            n
        });
        let rects = t.rects(Rect::new(0, 0, 92, 10), 1);
        let widths: Vec<u16> = rects.iter().map(|(_, r)| r.w).collect();
        assert_eq!(widths, vec![30, 30, 30]);
    }

    #[test]
    fn separators_have_junctions() {
        let b = crate::theme::border("single").unwrap();
        let mut f = Frame::new(11, 5);
        let rects = tree().rects(f.area(), 1);
        draw_separators(&mut f, Rect::new(0, 0, 11, 5), &rects, None, &b, Style::default(), Style::default());
        assert_eq!(f.get(5, 0).ch, '│');
        assert_eq!(f.get(5, 2).ch, '├');
        assert_eq!(f.get(8, 2).ch, '─');
    }
}
