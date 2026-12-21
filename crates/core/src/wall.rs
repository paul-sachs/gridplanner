//! Label tabs and finger scoops placed on a bin's walls: any straight stretch of outer wall, or
//! either face of a divider for tabs, facing into a compartment, with a position along the wall and
//! a width. Like dividers they are in mm from the bin's front-left grid corner, so they move with
//! the bin.

use serde::{Deserialize, Serialize};

use crate::{Axis, DIVIDER_T, Divider, Footprint, Inside};

/// How far a label tab reaches out from the face of its wall.
pub const TAB_DEPTH: f64 = 14.0;
/// The finger scoop's radius, at most; shorter bins get a smaller one.
pub const SCOOP_R: f64 = 12.0;
/// An end of a tab or scoop sits on a corner of its compartment (where its wall meets another
/// wall) or at least this far from one, so no sliver is left that can't be cleaned or printed.
pub const ITEM_MARGIN: f64 = 5.0;
/// The narrowest tab or scoop, mm.
pub const ITEM_MIN: f64 = 10.0;
/// From a wall's line (an outer wall's grid edge, a divider's centre line) to about where its
/// face is: room checks measure from the line.
const FACE: f64 = 1.5;
const EPS: f64 = 1e-6;

/// Which way a tab or scoop reaches out from its wall: into the compartment on that side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    /// Toward the front: on a back wall, or the back face of a divider running left to right.
    Front,
    /// Toward the back: on a front wall.
    Back,
    /// Toward the left: on a right wall.
    Left,
    /// Toward the right: on a left wall.
    Right,
}

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::Front, Facing::Back, Facing::Left, Facing::Right];

    /// The axis its wall runs along.
    pub fn axis(self) -> Axis {
        match self {
            Facing::Front | Facing::Back => Axis::X,
            Facing::Left | Facing::Right => Axis::Y,
        }
    }

    /// +1 when it reaches toward the back or the right, else -1.
    pub fn sign(self) -> f64 {
        match self {
            Facing::Back | Facing::Right => 1.0,
            Facing::Front | Facing::Left => -1.0,
        }
    }

    /// The wall it stands on, said as an outer wall: a tab facing the front is on the back wall.
    pub fn wall_name(self) -> &'static str {
        match self {
            Facing::Front => "back wall",
            Facing::Back => "front wall",
            Facing::Left => "right wall",
            Facing::Right => "left wall",
        }
    }

    /// Turned a quarter clockwise, seen from above.
    pub fn turned_cw(self) -> Facing {
        match self {
            Facing::Back => Facing::Right,
            Facing::Right => Facing::Front,
            Facing::Front => Facing::Left,
            Facing::Left => Facing::Back,
        }
    }
}

/// A label tab or a finger scoop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Tab,
    Scoop,
}

impl ItemKind {
    pub const ALL: [ItemKind; 2] = [ItemKind::Tab, ItemKind::Scoop];

    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Tab => "label tab",
            ItemKind::Scoop => "scoop",
        }
    }

    /// How far it reaches out from its wall's face, at most.
    pub fn reach(self) -> f64 {
        match self {
            ItemKind::Tab => TAB_DEPTH,
            ItemKind::Scoop => SCOOP_R,
        }
    }
}

/// A tab or scoop on a straight stretch of wall.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WallItem {
    /// Which way it reaches out from its wall.
    pub facing: Facing,
    /// Its wall's line across the wall's run, mm: an outer wall's grid edge or a divider's line.
    pub at: f64,
    /// Its run along the wall, mm (`from` < `to`).
    pub from: f64,
    pub to: f64,
}

impl WallItem {
    pub fn width(&self) -> f64 {
        self.to - self.from
    }

    /// Its footprint as [x0, y0, x1, y1] mm: its run, and from its wall's line out `reach` mm past
    /// the wall's face.
    pub fn rect(&self, reach: f64) -> [f64; 4] {
        let r = self.facing.sign() * (reach + FACE);
        let (a, b) = (self.at.min(self.at + r), self.at.max(self.at + r));
        match self.facing.axis() {
            Axis::X => [self.from, a, self.to, b],
            Axis::Y => [a, self.from, b, self.to],
        }
    }

    /// Where a point is in a wall's terms: along the wall, and out from its line toward the side
    /// `facing` points to.
    pub fn local(facing: Facing, at: f64, p: [f64; 2]) -> (f64, f64) {
        match facing.axis() {
            Axis::X => (p[0], (p[1] - at) * facing.sign()),
            Axis::Y => (p[1], (p[0] - at) * facing.sign()),
        }
    }

    /// The point `u` along its wall and `v` out from the wall's line.
    pub fn point(&self, u: f64, v: f64) -> [f64; 2] {
        let a = self.at + v * self.facing.sign();
        match self.facing.axis() {
            Axis::X => [u, a],
            Axis::Y => [a, u],
        }
    }
}

/// What is at an end of a stretch of wall, or where another wall meets it along the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopKind {
    /// The wall turns in or meets an outer wall: a corner of the compartment.
    Corner,
    /// An outer wall turns outward (an inside corner of a shaped bin): the space carries on past
    /// its end.
    Open,
    /// A divider meets the wall here.
    Divider,
    /// A divider's free end, standing in the open.
    Free,
}

/// A point along a stretch of wall where something stops a tab or scoop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub at: f64,
    pub kind: StopKind,
}

/// A straight stretch of wall that a tab (or, on an outer wall, a scoop) can stand on.
#[derive(Clone, Debug, PartialEq)]
pub struct WallRun {
    pub facing: Facing,
    /// Its line across, mm.
    pub at: f64,
    pub from: f64,
    pub to: f64,
    /// An outer wall rather than a divider.
    pub outer: bool,
    /// Its ends and where dividers meet it, sorted.
    pub stops: Vec<Stop>,
}

impl WallRun {
    /// The stretch between the stops either side of `u`: one compartment's wall.
    pub fn span_at(&self, u: f64) -> [f64; 2] {
        let u = u.clamp(self.from, self.to);
        let a = self.stops.iter().rev().find(|s| s.at <= u + EPS && s.at < self.to - EPS).map_or(self.from, |s| s.at);
        let b = self.stops.iter().find(|s| s.at > a + EPS).map_or(self.to, |s| s.at);
        [a, b]
    }

    /// What stops an item's end at `u`, if anything.
    pub fn stop_at(&self, u: f64) -> Option<StopKind> {
        self.stops.iter().find(|s| (s.at - u).abs() < 1e-6).map(|s| s.kind)
    }

    fn holds(&self, it: &WallItem) -> bool {
        self.facing == it.facing
            && (self.at - it.at).abs() < 1e-6
            && it.from >= self.from - 1e-6
            && it.to <= self.to + 1e-6
    }

    /// How much of `[from, to]` it covers.
    fn cover(&self, from: f64, to: f64) -> f64 {
        self.to.min(to) - self.from.max(from)
    }

    /// `u` moved onto a corner or divider within the margin of it, and kept on the wall.
    fn snap_end(&self, u: f64) -> f64 {
        self.stops
            .iter()
            .filter(|s| s.kind != StopKind::Free)
            .map(|s| s.at)
            .filter(|s| (s - u).abs() < ITEM_MARGIN)
            .min_by(|a, b| (a - u).abs().total_cmp(&(b - u).abs()))
            .unwrap_or(u)
            .clamp(self.from, self.to)
    }
}

/// Why a tab or scoop can't go where it was put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemError {
    /// Not on a straight stretch of wall.
    NotOnWall,
    /// Scoops go on outer walls only.
    OuterOnly,
    TooNarrow,
    /// An end is a little way from a corner, leaving a sliver.
    NearCorner,
    /// Not enough room in front of the wall.
    NoRoom,
    /// A divider stands where it would reach.
    Divider,
    /// It would overlap another tab or scoop.
    Overlap,
}

impl ItemError {
    pub fn message(self) -> &'static str {
        match self {
            ItemError::NotOnWall => "Put it on a straight stretch of wall.",
            ItemError::OuterOnly => "Scoops go on the bin's outer walls.",
            ItemError::TooNarrow => "That's too narrow: tabs and scoops need at least 10 mm.",
            ItemError::NearCorner => "Run it right into the corner, or leave at least 5 mm.",
            ItemError::NoRoom => "There isn't room in front of that wall.",
            ItemError::Divider => "A divider stands in the way there.",
            ItemError::Overlap => "That overlaps another tab or scoop.",
        }
    }
}

fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0].max(b[0]) < a[2].min(b[2]) - EPS && a[1].max(b[1]) < a[3].min(b[3]) - EPS
}

/// Whether a rectangle lies in the footprint, over cells that are all on.
fn on_cells(fp: &Footprint, r: [f64; 4]) -> bool {
    if r[0] < -EPS || r[1] < -EPS || r[2] > fp.span[0] + EPS || r[3] > fp.span[1] + EPS {
        return false;
    }
    (0..fp.rows()).all(|j| {
        (0..fp.cols()).all(|i| {
            let under = fp.xs[i] < r[2] - EPS
                && fp.xs[i + 1] > r[0] + EPS
                && fp.ys[j] < r[3] - EPS
                && fp.ys[j + 1] > r[1] + EPS;
            !under || fp.cell(i as i64, j as i64)
        })
    })
}

/// Whether divider `o` meets the line `at` from the side `sign` points to.
fn reaches(o: &Divider, at: f64, sign: f64) -> bool {
    if sign > 0.0 { o.from <= at + 1e-6 && o.to > at + 1e-6 } else { o.to >= at - 1e-6 && o.from < at - 1e-6 }
}

impl Inside {
    /// Its tabs or its scoops.
    pub fn items(&self, kind: ItemKind) -> &Vec<WallItem> {
        match kind {
            ItemKind::Tab => &self.tabs,
            ItemKind::Scoop => &self.scoops,
        }
    }

    pub fn items_mut(&mut self, kind: ItemKind) -> &mut Vec<WallItem> {
        match kind {
            ItemKind::Tab => &mut self.tabs,
            ItemKind::Scoop => &mut self.scoops,
        }
    }

    /// Every straight stretch of wall in the bin: the outer walls (following a shaped bin's
    /// outline) and both faces of each divider, with the stops along them.
    pub fn walls(&self, fp: &Footprint) -> Vec<WallRun> {
        let mut out = Vec::new();
        let poly = fp.outline();
        let n = poly.len();
        let turn = |k: usize| {
            let (p, v, q) = (poly[(k + n - 1) % n], poly[k], poly[(k + 1) % n]);
            let cross = (v[0] - p[0]) * (q[1] - v[1]) - (v[1] - p[1]) * (q[0] - v[0]);
            if cross > 0.0 { StopKind::Corner } else { StopKind::Open }
        };
        for k in 0..n {
            let (p, q) = (poly[k], poly[(k + 1) % n]);
            // The outline runs counter-clockwise, so the bin is on the left of each edge.
            let (facing, at, a, b) = if (p[1] - q[1]).abs() < EPS {
                (if q[0] > p[0] { Facing::Back } else { Facing::Front }, p[1], p[0], q[0])
            } else {
                (if q[1] > p[1] { Facing::Left } else { Facing::Right }, p[0], p[1], q[1])
            };
            let (ka, kb) = (turn(k), turn((k + 1) % n));
            let ends = if a < b { [(a, ka), (b, kb)] } else { [(b, kb), (a, ka)] };
            out.push(self.run(facing, at, ends, true));
        }
        for d in &self.dividers {
            let open = |u: f64| {
                let p = match d.axis {
                    Axis::X => [u, d.at],
                    Axis::Y => [d.at, u],
                };
                p[0] > 0.0 && p[1] > 0.0 && p[0] < fp.span[0] && p[1] < fp.span[1] && fp.contains(p)
            };
            let end = |u: f64, out: f64| {
                if !open(u + out) {
                    StopKind::Corner
                } else if self.dividers.iter().any(|o| {
                    o.axis != d.axis && (o.at - u).abs() < 1e-6 && o.from <= d.at + 1e-6 && o.to >= d.at - 1e-6
                }) {
                    StopKind::Divider
                } else {
                    StopKind::Free
                }
            };
            let ends = [(d.from, end(d.from, -0.5)), (d.to, end(d.to, 0.5))];
            let faces = match d.axis {
                Axis::X => [Facing::Front, Facing::Back],
                Axis::Y => [Facing::Left, Facing::Right],
            };
            for f in faces {
                out.push(self.run(f, d.at, ends, false));
            }
        }
        out
    }

    /// A stretch of wall, with the dividers that meet it from the side it faces.
    fn run(&self, facing: Facing, at: f64, ends: [(f64, StopKind); 2], outer: bool) -> WallRun {
        let [(from, ka), (to, kb)] = ends;
        let mut stops = vec![Stop { at: from, kind: ka }, Stop { at: to, kind: kb }];
        for o in self.dividers.iter().filter(|o| o.axis != facing.axis()) {
            if o.at > from + 1e-6 && o.at < to - 1e-6 && reaches(o, at, facing.sign()) {
                stops.push(Stop { at: o.at, kind: StopKind::Divider });
            }
        }
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        WallRun { facing, at, from, to, outer, stops }
    }

    /// The stretch of wall an item stands on.
    pub fn run_of(&self, fp: &Footprint, it: &WallItem) -> Option<WallRun> {
        self.walls(fp).into_iter().find(|r| r.holds(it))
    }

    /// The stretches of wall a tab (any) or a scoop (outer walls only) can go on.
    pub fn walls_for(&self, fp: &Footprint, kind: ItemKind) -> Vec<WallRun> {
        self.walls(fp).into_iter().filter(|r| kind == ItemKind::Tab || r.outer).collect()
    }

    /// The wall a tab or scoop would go on for a point in the bin (on the plane of the divider
    /// tops): the nearest stretch the point stands in front of, within its reach.
    pub fn wall_at(&self, fp: &Footprint, kind: ItemKind, p: [f64; 2]) -> Option<WallRun> {
        self.walls_for(fp, kind)
            .into_iter()
            .filter_map(|r| {
                let (u, v) = WallItem::local(r.facing, r.at, p);
                let ok = u >= r.from - 1e-6 && u <= r.to + 1e-6 && v >= -2.0 && v <= kind.reach() + FACE;
                ok.then_some((v.abs(), r))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, r)| r)
    }

    /// The tab or scoop a click at `p` adds: across the compartment's wall in front of it.
    pub fn item_at(&self, fp: &Footprint, kind: ItemKind, p: [f64; 2]) -> Option<WallItem> {
        let r = self.wall_at(fp, kind, p)?;
        let (u, _) = WallItem::local(r.facing, r.at, p);
        let [from, to] = r.span_at(u);
        Some(WallItem { facing: r.facing, at: r.at, from, to })
    }

    /// The tab or scoop whose footprint holds `p` (within 1 mm), the one nearest its wall first.
    pub fn item_near(&self, p: [f64; 2]) -> Option<(ItemKind, usize)> {
        ItemKind::ALL
            .into_iter()
            .flat_map(|k| self.items(k).iter().enumerate().map(move |(i, it)| (k, i, it)))
            .filter_map(|(k, i, it)| {
                let r = it.rect(k.reach());
                let hit = p[0] >= r[0] - 1.0 && p[0] <= r[2] + 1.0 && p[1] >= r[1] - 1.0 && p[1] <= r[3] + 1.0;
                hit.then(|| (WallItem::local(it.facing, it.at, p).1.abs(), k, i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, k, i)| (k, i))
    }

    /// Checks a tab or scoop against the bin's walls, its dividers and the other tabs and scoops
    /// (`except` left out).
    pub fn check_item(
        &self,
        fp: &Footprint,
        kind: ItemKind,
        it: &WallItem,
        except: Option<(ItemKind, usize)>,
    ) -> Result<(), ItemError> {
        let run = self.run_of(fp, it).ok_or(ItemError::NotOnWall)?;
        if kind == ItemKind::Scoop && !run.outer {
            return Err(ItemError::OuterOnly);
        }
        if it.width() < ITEM_MIN - 1e-6 {
            return Err(ItemError::TooNarrow);
        }
        let near = |u: f64| {
            run.stops.iter().any(|s| {
                let d = (s.at - u).abs();
                matches!(s.kind, StopKind::Corner | StopKind::Divider) && d > 1e-6 && d < ITEM_MARGIN - 1e-6
            })
        };
        if near(it.from) || near(it.to) {
            return Err(ItemError::NearCorner);
        }
        let rect = it.rect(kind.reach());
        if !on_cells(fp, rect) {
            return Err(ItemError::NoRoom);
        }
        let s = it.facing.sign();
        let t = DIVIDER_T / 2.0;
        for o in &self.dividers {
            if o.axis == it.facing.axis() {
                // A parallel divider within its reach.
                let d = (o.at - it.at) * s;
                if d > 1e-6 && d < kind.reach() + FACE + t && o.from < it.to - 1e-6 && o.to > it.from + 1e-6 {
                    return Err(ItemError::Divider);
                }
            } else if o.at > it.from - t && o.at < it.to + t && !reaches(o, it.at, s) {
                // One across it that stops short of its wall.
                let (a, b) = match it.facing.axis() {
                    Axis::X => (rect[1], rect[3]),
                    Axis::Y => (rect[0], rect[2]),
                };
                if o.from < b - 1e-6 && o.to > a + 1e-6 {
                    return Err(ItemError::Divider);
                }
            }
        }
        for k in ItemKind::ALL {
            for (i, o) in self.items(k).iter().enumerate() {
                if Some((k, i)) != except && overlap(rect, o.rect(k.reach())) {
                    return Err(ItemError::Overlap);
                }
            }
        }
        Ok(())
    }

    /// An item with ends within the margin of a corner or divider moved onto it.
    pub fn snap_item(&self, fp: &Footprint, it: WallItem) -> WallItem {
        match self
            .walls(fp)
            .into_iter()
            .find(|r| r.facing == it.facing && (r.at - it.at).abs() < 1e-6 && r.cover(it.from, it.to) > 0.0)
        {
            Some(run) => WallItem { from: run.snap_end(it.from), to: run.snap_end(it.to), ..it },
            None => it,
        }
    }

    /// Adds a tab or scoop, its ends snapped to corners within the margin; returns its index.
    pub fn add_item(&mut self, fp: &Footprint, kind: ItemKind, it: WallItem) -> Result<usize, ItemError> {
        let it = self.snap_item(fp, it);
        self.check_item(fp, kind, &it, None)?;
        let v = self.items_mut(kind);
        v.push(it);
        Ok(v.len() - 1)
    }

    /// Replaces tab or scoop `i`, after a slide or a resize.
    pub fn set_item(&mut self, fp: &Footprint, kind: ItemKind, i: usize, it: WallItem) -> Result<(), ItemError> {
        if i >= self.items(kind).len() {
            return Ok(());
        }
        let it = self.snap_item(fp, it);
        self.check_item(fp, kind, &it, Some((kind, i)))?;
        self.items_mut(kind)[i] = it;
        Ok(())
    }

    pub fn remove_item(&mut self, kind: ItemKind, i: usize) {
        let v = self.items_mut(kind);
        if i < v.len() {
            v.remove(i);
        }
    }

    /// Adds a tab or scoop where it fits best without a click to say where: the classic spot
    /// (back wall for a tab, front wall for a scoop), else the first free compartment along an
    /// outer wall.
    pub fn add_anywhere(&mut self, fp: &Footprint, kind: ItemKind) -> Result<usize, ItemError> {
        let mut tries: Vec<WallItem> = Inside::classic(fp, kind).into_iter().collect();
        let mut runs = self.walls_for(fp, kind);
        runs.sort_by_key(|r| {
            (!r.outer, [Facing::Front, Facing::Back, Facing::Right, Facing::Left].iter().position(|f| *f == r.facing))
        });
        let classic = tries.first().map(|c| c.facing);
        for r in runs.iter().filter(|r| Some(r.facing) == classic).chain(runs.iter()) {
            for w in r.stops.windows(2) {
                tries.push(WallItem { facing: r.facing, at: r.at, from: w[0].at, to: w[1].at });
            }
        }
        let mut err = ItemError::NotOnWall;
        for it in tries {
            match self.add_item(fp, kind, it) {
                Ok(i) => return Ok(i),
                Err(e) => err = e,
            }
        }
        Err(err)
    }

    /// Item `i` slid `by` mm along its wall at the same width, kept on its wall, and pulled onto a
    /// corner that an end comes within the margin of.
    pub fn slid(&self, fp: &Footprint, kind: ItemKind, i: usize, by: f64) -> Option<WallItem> {
        let it = *self.items(kind).get(i)?;
        let Some(run) = self.run_of(fp, &it) else { return Some(it) };
        let w = it.width();
        let from = (it.from + by).clamp(run.from, (run.to - w).max(run.from));
        let (a, b) = (run.snap_end(from), run.snap_end(from + w));
        let shift = if (a - from).abs() > 1e-9 { a - from } else { b - (from + w) };
        Some(WallItem { from: from + shift, to: from + w + shift, ..it })
    }

    /// Item `i` with one end (its `to` end when `far`) moved to `u` along its wall, snapped to a
    /// corner within the margin, at least the narrowest width.
    pub fn stretched(&self, fp: &Footprint, kind: ItemKind, i: usize, far: bool, u: f64) -> Option<WallItem> {
        let it = *self.items(kind).get(i)?;
        let Some(run) = self.run_of(fp, &it) else { return Some(it) };
        let u = run.snap_end(u.clamp(run.from, run.to));
        Some(if far {
            WallItem { to: u.max((it.from + ITEM_MIN).min(run.to)), ..it }
        } else {
            WallItem { from: u.min((it.to - ITEM_MIN).max(run.from)), ..it }
        })
    }

    /// The tab (on the back wall) or scoop (on the front wall) a bin had before they could go
    /// anywhere: along its longest straight back (front) wall, the one farthest back (front).
    pub fn classic(fp: &Footprint, kind: ItemKind) -> Option<WallItem> {
        let back = kind == ItemKind::Tab;
        let ([x0, x1, y], _) = fp.wall(back)?;
        Some(WallItem { facing: if back { Facing::Front } else { Facing::Back }, at: y, from: x0, to: x1 })
    }

    /// Adds the classic tab and scoop (see `classic`), as bins had them in older plans.
    pub fn with_classic(mut self, fp: &Footprint, tab: bool, scoop: bool) -> Inside {
        for (on, kind) in [(tab, ItemKind::Tab), (scoop, ItemKind::Scoop)] {
            if on
                && let Some(it) = Inside::classic(fp, kind)
                && !self.items(kind).contains(&it)
            {
                self.items_mut(kind).push(it);
            }
        }
        self
    }

    /// Turns an older plan's label and scoop switches into a tab on the back wall and a scoop on
    /// the front wall, where those switches put them.
    pub(crate) fn migrate(&mut self, fp: &Footprint) {
        let (tab, scoop) = (std::mem::take(&mut self.old_label), std::mem::take(&mut self.old_scoop));
        if tab || scoop {
            *self = std::mem::take(self).with_classic(fp, tab, scoop);
        }
    }

    /// Moves tabs and scoops `by` mm as the footprint's corner moves (see `shift`). Those on the
    /// far outer walls (at the old `span`) follow them, and ends that met the far walls stay on
    /// them, for `fit` to settle.
    pub fn shift_items(&mut self, by: [f64; 2], span: [f64; 2]) {
        for it in self.tabs.iter_mut().chain(self.scoops.iter_mut()) {
            let (along, across) = if it.facing.axis() == Axis::X { (0, 1) } else { (1, 0) };
            if it.at >= span[across] - 1e-9 {
                it.at = f64::INFINITY;
            } else if it.at > 1e-9 {
                it.at += by[across];
            }
            if it.from > 1e-9 {
                it.from = (it.from + by[along]).max(0.0);
            }
            it.to = if it.to >= span[along] - 1e-9 { f64::INFINITY } else { it.to + by[along] };
        }
    }

    /// Fits tabs and scoops to the bin after it or its dividers changed: each stays on its wall
    /// (one `shift_items` moved off the far side goes on the farthest wall facing its way),
    /// trimmed to it with its ends snapped to corners. Those whose wall is gone, that end up too
    /// narrow, or that now overlap one kept before them, go.
    pub(crate) fn fit_items(&mut self, fp: &Footprint) {
        let walls = self.walls(fp);
        for kind in ItemKind::ALL {
            let mut kept: Vec<WallItem> = Vec::new();
            for it in std::mem::take(self.items_mut(kind)) {
                let fits = |r: &&WallRun| r.facing == it.facing && (kind == ItemKind::Tab || r.outer);
                let far = walls.iter().filter(fits).map(|r| r.at * it.facing.sign()).fold(f64::INFINITY, f64::min);
                let run = walls
                    .iter()
                    .filter(fits)
                    .filter(|r| {
                        if it.at.is_finite() {
                            (r.at - it.at).abs() < 1e-6
                        } else {
                            (r.at * it.facing.sign() - far).abs() < 1e-6
                        }
                    })
                    .filter(|r| r.cover(it.from, it.to) > 0.0)
                    .max_by(|a, b| a.cover(it.from, it.to).total_cmp(&b.cover(it.from, it.to)));
                let Some(run) = run else { continue };
                let from = run.snap_end(it.from.max(run.from));
                let to = run.snap_end(it.to.min(run.to));
                let it = WallItem { at: run.at, from, to, ..it };
                let clash = kept.iter().any(|o| overlap(o.rect(kind.reach()), it.rect(kind.reach())));
                if it.width() >= ITEM_MIN - 1e-6 && !clash {
                    kept.push(it);
                }
            }
            *self.items_mut(kind) = kept;
        }
    }

    /// Whether each tab, then each scoop, passes `check_item`.
    pub(crate) fn items_ok(&self, fp: &Footprint) -> Vec<bool> {
        ItemKind::ALL
            .into_iter()
            .flat_map(|k| (0..self.items(k).len()).map(move |i| (k, i)))
            .map(|(k, i)| self.check_item(fp, k, &self.items(k)[i], Some((k, i))).is_ok())
            .collect()
    }
}
