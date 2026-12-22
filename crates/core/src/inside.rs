//! What's inside a bin: divider walls on a grid finer than a cell, label tabs and finger scoops
//! (see `wall`), and tool pockets (see `pocket`).
//! Divider positions are in mm from the bin's front-left grid corner (its footprint's corner on
//! the 42 mm grid), so they move with the bin.

use serde::{Deserialize, Serialize};

use crate::{Footprint, PITCH, Pocket, PocketError, WallItem};

/// Divider walls are this thick, like the bin's own walls.
pub const DIVIDER_T: f64 = 1.2;
/// A divider's line stays at least this far from the bin's grid edge: clear of the outer walls
/// and their rounded corners.
pub const DIVIDER_MARGIN: f64 = 5.0;
/// Parallel dividers that overlap must be at least this far apart.
pub const DIVIDER_MIN_GAP: f64 = 4.0;
/// Dividers and the label tab end this far below the bin's top, where the stacking lip begins
/// and a bin stacked on it rests, so bins still stack.
pub const INSIDE_DROP: f64 = 1.0;
/// Dividers, tab and scoop need a bin at least this many units tall; shorter bins keep them in
/// the plan but leave them out of the part.
pub const INSIDE_MIN_UNITS: u32 = 2;

/// The grid dividers snap to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DividerGrid {
    /// 21 mm.
    #[default]
    Half,
    /// 10.5 mm.
    Quarter,
    /// 1 mm.
    Mm,
}

impl DividerGrid {
    pub const ALL: [DividerGrid; 3] = [DividerGrid::Half, DividerGrid::Quarter, DividerGrid::Mm];

    pub fn step(self) -> f64 {
        match self {
            DividerGrid::Half => PITCH / 2.0,
            DividerGrid::Quarter => PITCH / 4.0,
            DividerGrid::Mm => 1.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DividerGrid::Half => "½ cell",
            DividerGrid::Quarter => "¼ cell",
            DividerGrid::Mm => "1 mm",
        }
    }
}

/// Which way a divider runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Left to right, parallel to the front wall: `at` is its distance from the front.
    X,
    /// Front to back: `at` is its distance from the left.
    Y,
}

/// One straight divider wall, centred on its line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Divider {
    pub axis: Axis,
    /// Where its line crosses the other axis, mm.
    pub at: f64,
    /// Its run along its axis, mm (`from` < `to`); 0 or the bin's span means it meets that wall.
    pub from: f64,
    pub to: f64,
}

impl Divider {
    /// Its end points, [x, y] mm.
    pub fn ends(&self) -> [[f64; 2]; 2] {
        match self.axis {
            Axis::X => [[self.from, self.at], [self.to, self.at]],
            Axis::Y => [[self.at, self.from], [self.at, self.to]],
        }
    }

    /// Distance from a point to the divider's centre line.
    pub fn distance(&self, p: [f64; 2]) -> f64 {
        let (u, v) = match self.axis {
            Axis::X => (p[0], p[1]),
            Axis::Y => (p[1], p[0]),
        };
        let along = if u < self.from {
            self.from - u
        } else if u > self.to {
            u - self.to
        } else {
            0.0
        };
        along.hypot(v - self.at)
    }

    fn overlaps(&self, o: &Divider) -> bool {
        self.axis == o.axis && self.from < o.to && o.from < self.to
    }
}

/// Why a divider wasn't drawn or moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerError {
    TooShort,
    AtWall,
    TooClose,
    /// It would stand in front of a tab or scoop, or leave one a sliver from a corner.
    Blocked,
}

impl DividerError {
    pub fn message(self) -> &'static str {
        match self {
            DividerError::TooShort => "Drag further to draw a divider.",
            DividerError::AtWall => "A divider needs at least 5 mm from the bin's outer wall.",
            DividerError::TooClose => "That's within 4 mm of another divider; compartments need room.",
            DividerError::Blocked => "That wall would run into a label tab or scoop; move or delete it first.",
        }
    }
}

/// A bin's insides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inside {
    pub dividers: Vec<Divider>,
    /// The grid dividers snap to while drawing.
    pub grid: DividerGrid,
    /// Label tabs, each along a stretch of outer wall or a divider (plan format 8).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<WallItem>,
    /// Finger scoops, each along a stretch of outer wall (plan format 8).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scoops: Vec<WallItem>,
    /// Tool pockets: with any, the bin is filled solid up to just under its lip and they are cut
    /// into the fill (plan format 9).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pockets: Vec<Pocket>,
    /// Format 2-5's switch for one tab along the back wall: set only while an older plan loads,
    /// which turns it into a tab (see `Inside::migrate`).
    #[serde(rename = "label", skip_serializing)]
    pub old_label: bool,
    /// Format 2-5's switch for one scoop along the front wall.
    #[serde(rename = "scoop", skip_serializing)]
    pub old_scoop: bool,
}

/// `fp` is the bin's footprint in mm: its box (whole cells and extensions) and, for a shaped
/// bin, which cells are on. Dividers are clipped to the cells that are on.
impl Inside {
    pub fn is_plain(&self) -> bool {
        self.dividers.is_empty() && self.tabs.is_empty() && self.scoops.is_empty() && self.pockets.is_empty()
    }

    /// The nearest grid point to `p`, inside the bin.
    pub fn snap(&self, fp: &Footprint, p: [f64; 2]) -> [f64; 2] {
        let span = fp.span;
        let s = self.grid.step();
        [0, 1].map(|k| ((p[k] / s).round() * s).clamp(0.0, span[k]))
    }

    /// A divider from `a` to `b` (snapped), along whichever axis the stroke mostly follows,
    /// with its line through `a`. Ends within the margin of a wall reach the wall.
    pub fn stroke(&self, fp: &Footprint, a: [f64; 2], b: [f64; 2]) -> Divider {
        let span = fp.span;
        let (a, b) = (self.snap(fp, a), self.snap(fp, b));
        let (axis, at, u0, u1, len) = if (b[0] - a[0]).abs() >= (b[1] - a[1]).abs() {
            (Axis::X, a[1], a[0], b[0], span[0])
        } else {
            (Axis::Y, a[0], a[1], b[1], span[1])
        };
        let (mut from, mut to) = (u0.min(u1), u0.max(u1));
        if from < DIVIDER_MARGIN {
            from = 0.0;
        }
        if to > len - DIVIDER_MARGIN {
            to = len;
        }
        Divider { axis, at, from, to }
    }

    fn len(span: [f64; 2], axis: Axis) -> [f64; 2] {
        match axis {
            Axis::X => [span[0], span[1]],
            Axis::Y => [span[1], span[0]],
        }
    }

    /// Checks a divider against the bin and the other dividers (`except` excluded).
    fn check(&self, span: [f64; 2], d: &Divider, except: Option<usize>) -> Result<(), DividerError> {
        let [run, across] = Self::len(span, d.axis);
        if d.to - d.from < 1.0 || d.from < 0.0 || d.to > run + 1e-9 {
            return Err(DividerError::TooShort);
        }
        if d.at < DIVIDER_MARGIN - 1e-9 || d.at > across - DIVIDER_MARGIN + 1e-9 {
            return Err(DividerError::AtWall);
        }
        let close = self.dividers.iter().enumerate().any(|(i, o)| {
            Some(i) != except && d.overlaps(o) && (o.at - d.at).abs() > 1e-9 && (o.at - d.at).abs() < DIVIDER_MIN_GAP
        });
        if close { Err(DividerError::TooClose) } else { Ok(()) }
    }

    /// The parts of a divider that stand on the footprint: where the cells within the margin of
    /// its line are all on. An end within the margin of a wall the footprint turns into reaches
    /// that wall.
    pub fn clip(fp: &Footprint, d: &Divider) -> Vec<Divider> {
        if fp.is_rect() {
            return vec![*d];
        }
        let run = Self::len(fp.span, d.axis)[0];
        fp.runs(d.axis == Axis::X, d.at, DIVIDER_MARGIN)
            .into_iter()
            .filter_map(|[a, b]| {
                let (mut from, mut to) = (d.from.max(a), d.to.min(b));
                if a > 1e-9 && from - a < DIVIDER_MARGIN {
                    from = a;
                }
                if b < run - 1e-9 && b - to < DIVIDER_MARGIN {
                    to = b;
                }
                (to - from >= 1.0).then_some(Divider { from, to, ..*d })
            })
            .collect()
    }

    /// Adds a divider, merging it into any on the same line that it touches or overlaps. On a
    /// shaped bin it is cut to the cells that are on, and may become several.
    pub fn add(&mut self, fp: &Footprint, d: Divider) -> Result<(), DividerError> {
        self.check(fp.span, &d, None)?;
        let parts = Self::clip(fp, &d);
        if parts.is_empty() {
            return Err(DividerError::AtWall);
        }
        for p in &parts {
            self.check(fp.span, p, None)?;
        }
        let before = self.clone();
        self.dividers.extend(parts);
        self.merge();
        self.keep_items(fp, before)
    }

    /// After a divider change: keeps tabs and scoops on their walls, or undoes the change (to
    /// `before`) if it spoils one that was fine.
    fn keep_items(&mut self, fp: &Footprint, before: Inside) -> Result<(), DividerError> {
        let was = before.items_ok(fp);
        let n = (self.tabs.len(), self.scoops.len());
        self.fit_items(fp);
        let now = self.items_ok(fp);
        let spoiled = (self.tabs.len(), self.scoops.len()) != n || was.iter().zip(&now).any(|(a, b)| *a && !*b);
        if spoiled {
            *self = before;
            return Err(DividerError::Blocked);
        }
        Ok(())
    }

    /// Moves divider `i` to a new line.
    pub fn move_to(&mut self, fp: &Footprint, i: usize, at: f64) -> Result<(), DividerError> {
        let Some(&d) = self.dividers.get(i) else { return Ok(()) };
        let d = Divider { at, ..d };
        self.check(fp.span, &d, Some(i))?;
        let parts = Self::clip(fp, &d);
        if parts.is_empty() {
            return Err(DividerError::AtWall);
        }
        for p in &parts {
            self.check(fp.span, p, Some(i))?;
        }
        let before = self.clone();
        let old = self.dividers[i];
        // Tabs on the divider move with it.
        for t in &mut self.tabs {
            if t.facing.axis() == old.axis
                && (t.at - old.at).abs() < 1e-6
                && t.from >= old.from - 1e-6
                && t.to <= old.to + 1e-6
            {
                t.at = at;
            }
        }
        self.dividers.splice(i..=i, parts);
        self.merge();
        self.keep_items(fp, before)
    }

    /// Removes divider `i` and the tabs on it.
    pub fn remove(&mut self, i: usize) {
        if i < self.dividers.len() {
            let d = self.dividers.remove(i);
            self.tabs.retain(|t| {
                !(t.facing.axis() == d.axis
                    && (t.at - d.at).abs() < 1e-6
                    && t.from >= d.from - 1e-6
                    && t.to <= d.to + 1e-6)
            });
        }
    }

    /// The divider nearest `p`, if within `tol` mm of it.
    pub fn near(&self, p: [f64; 2], tol: f64) -> Option<usize> {
        self.dividers
            .iter()
            .enumerate()
            .map(|(i, d)| (d.distance(p), i))
            .filter(|(dist, _)| *dist <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i)
    }

    /// Joins collinear dividers that touch or overlap, and sorts them.
    fn merge(&mut self) {
        let mut v = std::mem::take(&mut self.dividers);
        v.sort_by(|a, b| {
            (a.axis == Axis::Y).cmp(&(b.axis == Axis::Y)).then(a.at.total_cmp(&b.at)).then(a.from.total_cmp(&b.from))
        });
        for d in v {
            match self.dividers.last_mut() {
                Some(l) if l.axis == d.axis && (l.at - d.at).abs() < 1e-9 && d.from <= l.to + 1e-9 => {
                    l.to = l.to.max(d.to)
                }
                _ => self.dividers.push(d),
            }
        }
    }

    /// Why `pocket`, as pocket `index` (or a new one), can't go where it is: it runs into the
    /// walls, or overlaps another pocket.
    pub fn pocket_problem(&self, fp: &Footprint, index: Option<usize>, pocket: &Pocket) -> Option<PocketError> {
        if !pocket.fits(fp) {
            return Some(PocketError::Walls);
        }
        let others = self.pockets.iter().enumerate().filter(|(i, _)| Some(*i) != index);
        others.into_iter().any(|(_, o)| o.overlaps(pocket)).then_some(PocketError::Overlap)
    }

    /// Moves every divider, tab and scoop by `by` mm ([x, y]), as when the footprint's corner moves out from
    /// under them. Ends that met the outer walls of a bin `span` mm across stay on the walls:
    /// a 0 end stays 0, and a far end is left past the wall for `fit` to bring back onto it.
    pub fn shift(&mut self, by: [f64; 2], span: [f64; 2]) {
        self.shift_items(by, span);
        for p in &mut self.pockets {
            p.pos = [p.pos[0] + by[0], p.pos[1] + by[1]];
        }
        for d in &mut self.dividers {
            let (along, across) = if d.axis == Axis::X { (0, 1) } else { (1, 0) };
            if d.from > 1e-9 {
                d.from = (d.from + by[along]).max(0.0);
            }
            d.to = if d.to >= span[along] - 1e-9 { f64::INFINITY } else { d.to + by[along] };
            d.at += by[across];
        }
    }

    /// After the bin is resized: drops dividers whose line no longer fits and trims the rest, then
    /// fits the tabs and scoops (see `fit_items`).
    pub fn fit(&mut self, fp: &Footprint) {
        let span = fp.span;
        self.dividers.retain_mut(|d| {
            let [run, across] = Self::len(span, d.axis);
            if d.to > run - DIVIDER_MARGIN {
                d.to = run;
            }
            d.at >= DIVIDER_MARGIN - 1e-9 && d.at <= across - DIVIDER_MARGIN + 1e-9 && d.to - d.from >= 1.0
        });
        let all = std::mem::take(&mut self.dividers);
        for d in all.iter().flat_map(|d| Self::clip(fp, d)) {
            if self.check(span, &d, None).is_ok() {
                self.dividers.push(d);
            }
        }
        self.merge();
        self.fit_items(fp);
        for p in &mut self.pockets {
            p.keep_in(span);
        }
    }
}
