//! Label tabs and finger scoops placed on a bin's walls: any straight stretch of outer wall or
//! either face of a divider, facing into a compartment, with a position along the wall and a width. Like dividers they are in mm from the bin's front-left grid corner, so they move with
//! the bin.

use serde::{Deserialize, Serialize};

use crate::{Axis, DIVIDER_T, Divider, Footprint, Inside, LabelText, Turn};

/// How far a label tab reaches out from the face of its wall.
pub const TAB_DEPTH: f64 = 14.0;
/// The finger scoop's radius, at most; shorter bins get a smaller one.
pub const SCOOP_R: f64 = 12.0;
/// An end of a tab or scoop sits on a corner of its compartment (where its wall meets another
/// wall) or at least this far from one, so no sliver is left that can't be cleaned or printed.
pub const ITEM_MARGIN: f64 = 5.0;
/// The narrowest tab or scoop, mm.
pub const ITEM_MIN: f64 = 10.0;
/// An end comes onto another tab's or scoop's end on the same wall within this, mm, so a tab
/// lines up over a scoop.
pub const ITEM_SNAP: f64 = 2.0;
/// From a wall's line (an outer wall's grid edge, a divider's centre line) to about where its
/// face is: room checks measure from the line.
const FACE: f64 = 1.5;
const EPS: f64 = 1e-6;

/// Which way a tab or scoop reaches out from its wall: into the compartment on that side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    /// Toward the front: on a back wall, or the front face of a divider running left to right.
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
    /// What a label tab says; empty for a plain one, and for a scoop (plan format 10).
    #[serde(default, skip_serializing_if = "no_text")]
    pub text: LabelText,
    /// How that text is turned (plan format 11).
    #[serde(default, skip_serializing_if = "not_turned")]
    pub turn: Turn,
}

fn no_text(t: &LabelText) -> bool {
    t.is_empty()
}

fn not_turned(t: &Turn) -> bool {
    *t == Turn::default()
}

impl WallItem {
    /// One with no text.
    pub fn new(facing: Facing, at: f64, from: f64, to: f64) -> WallItem {
        WallItem { facing, at, from, to, text: LabelText::default(), turn: Turn::default() }
    }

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

    /// Whether it stands on divider `d`, on either face.
    pub fn is_on(&self, d: &Divider) -> bool {
        self.facing.axis() == d.axis
            && (self.at - d.at).abs() < 1e-6
            && self.from >= d.from - 1e-6
            && self.to <= d.to + 1e-6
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

/// A straight stretch of wall that a tab or scoop can stand on.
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

/// How a candidate wall ranks for a click (see `Inside::place_near`): lower is better.
type Rank = (bool, bool, f64, bool, f64);

/// What a click with the Label or Scoop tool would add, and whether it can go there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub item: WallItem,
    pub result: Result<(), ItemError>,
}

/// Why a tab or scoop can't go where it was put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemError {
    /// Not on a straight stretch of wall.
    NotOnWall,
    TooNarrow,
    /// An end is a little way from a corner, leaving a sliver.
    NearCorner,
    /// Not enough room in front of the wall.
    NoRoom,
    /// A divider stands where it would reach.
    Divider,
    /// It would overlap another label tab. (Scoops overlap each other and tabs freely.)
    Overlap,
    /// Others of its kind already take the wall there, so a click has none to add.
    Taken,
}

impl ItemError {
    pub fn message(self) -> &'static str {
        match self {
            ItemError::NotOnWall => "Put it on a straight stretch of wall.",
            ItemError::TooNarrow => "That's too narrow: tabs and scoops need at least 10 mm.",
            ItemError::NearCorner => "Run it right into the corner, or leave at least 5 mm.",
            ItemError::NoRoom => "There isn't room in front of that wall.",
            ItemError::Divider => "A divider stands in the way there.",
            ItemError::Overlap => "That overlaps another label tab.",
            ItemError::Taken => "That wall already has one there.",
        }
    }
}

fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0].max(b[0]) < a[2].min(b[2]) - EPS && a[1].max(b[1]) < a[3].min(b[3]) - EPS
}

/// Whether two label tabs overlap, which they may not. Scoops overlap anything: they are solid
/// down to the floor, so a union with them adds no overhang.
fn clash(a: &WallItem, b: &WallItem) -> Option<ItemError> {
    overlap(a.rect(TAB_DEPTH), b.rect(TAB_DEPTH)).then_some(ItemError::Overlap)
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

    /// The wall a tab or scoop would go on for a point in the bin (on the plane of the divider
    /// tops): the nearest stretch the point stands in front of, within its reach.
    pub fn wall_at(&self, fp: &Footprint, kind: ItemKind, p: [f64; 2]) -> Option<WallRun> {
        self.walls(fp)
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
        Some(WallItem::new(r.facing, r.at, from, to))
    }

    /// What a click at `p` with the Label or Scoop tool adds, forgivingly: the stretch of wall the
    /// point stands in front of (as [`Inside::item_at`]) or, failing that, the nearest one within
    /// `slop` mm of it (over the rim, past a wall's end, in the middle of a compartment). The item
    /// runs across the compartment's wall, leaving out what others of its kind already cover there
    /// (`ItemError::Taken` when they leave no room), with its ends snapped. A placeable item wins over one that can't go, and one the point stands
    /// in front of over one it is only near; an item that can't go comes with the reason.
    pub fn place_near(&self, fp: &Footprint, kind: ItemKind, p: [f64; 2], slop: f64) -> Option<Placement> {
        let mut best: Option<(Rank, Placement)> = None;
        for r in self.walls(fp) {
            let (u, v) = WallItem::local(r.facing, r.at, p);
            let du = (r.from - u).max(u - r.to).max(0.0);
            let dv = (-2.0 - v).max(v - (kind.reach() + FACE)).max(0.0);
            // A divider's face doesn't reach through the outer walls.
            let out =
                if r.outer { 0.0 } else { (-p[0]).max(p[0] - fp.span[0]).max(-p[1]).max(p[1] - fp.span[1]).max(0.0) };
            let d = du.hypot(dv).max(out);
            if d > slop.max(0.0) + EPS {
                continue;
            }
            let place = self.placed(fp, kind, &r, u);
            // Lower sorts first: in front of it and placeable (or with one there already), in front
            // of it, near it and placeable; then nearer, then on the side the wall faces (a divider's two faces),
            // then nearer its line.
            let bad = place.result.is_err_and(|e| e != ItemError::Taken);
            let key = (d > EPS, bad, d, v < 0.0, v.abs());
            if best.as_ref().is_none_or(|(k, _)| key < *k) {
                best = Some((key, place));
            }
        }
        best.map(|(_, pl)| pl)
    }

    /// What a click `u` along the wall that `on` stands on adds there, over or under it.
    pub fn place_with(&self, fp: &Footprint, kind: ItemKind, on: &WallItem, u: f64) -> Option<Placement> {
        Some(self.placed(fp, kind, &self.run_of(fp, on)?, u))
    }

    fn placed(&self, fp: &Footprint, kind: ItemKind, r: &WallRun, u: f64) -> Placement {
        let (it, free) = self.default_item(kind, r, u);
        let item = self.snap_item(fp, it);
        let result = self.check_item(fp, kind, &item, None);
        Placement { item, result: if free { result } else { result.and(Err(ItemError::Taken)) } }
    }

    /// The item a click `u` along run `r` adds: across the compartment there, less any stretch
    /// other label tabs (for a tab) or this wall's scoops (for a scoop) already take, keeping the
    /// free part `u` is in or nearest; and whether there is any, else it is the whole stretch.
    fn default_item(&self, kind: ItemKind, r: &WallRun, u: f64) -> (WallItem, bool) {
        let [a, b] = r.span_at(u);
        let full = WallItem::new(r.facing, r.at, a, b);
        let (k0, k1) = if r.facing.axis() == Axis::X { (0, 2) } else { (1, 3) };
        let mut free = vec![[a, b]];
        for o in self.items(kind) {
            // Scoops on the walls round the corner run into this one.
            let takes = match kind {
                ItemKind::Tab => clash(&full, o).is_some(),
                ItemKind::Scoop => o.facing == r.facing && (o.at - r.at).abs() < EPS,
            };
            if !takes {
                continue;
            }
            let q = o.rect(kind.reach());
            let (lo, hi) = (q[k0], q[k1]);
            free = free
                .into_iter()
                .flat_map(|[x, y]| [[x, y.min(lo)], [x.max(hi), y]])
                .filter(|[x, y]| y - x > EPS)
                .collect();
        }
        let gap = free.into_iter().filter(|[x, y]| y - x >= ITEM_MIN - EPS).min_by(|g, h| {
            let dist = |[x, y]: [f64; 2]| (x - u).max(u - y).max(0.0);
            dist(*g).total_cmp(&dist(*h))
        });
        match gap {
            Some([x, y]) => (WallItem { from: x, to: y, ..full }, true),
            None => (full, false),
        }
    }

    /// The tab or scoop whose footprint holds `p` (within 1 mm), the one nearest its wall first.
    pub fn item_near(&self, p: [f64; 2]) -> Option<(ItemKind, usize)> {
        self.item_near_of(&ItemKind::ALL, p)
    }

    /// [`Inside::item_near`] among the `kinds` given: the Label tool grabs tabs and places over
    /// scoops, and the Scoop tool the other way round.
    pub fn item_near_of(&self, kinds: &[ItemKind], p: [f64; 2]) -> Option<(ItemKind, usize)> {
        kinds
            .iter()
            .copied()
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
        if kind == ItemKind::Tab {
            for (i, o) in self.tabs.iter().enumerate() {
                if Some((ItemKind::Tab, i)) != except
                    && let Some(e) = clash(it, o)
                {
                    return Err(e);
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
    /// (back wall for a tab, front wall for a scoop), else the first free compartment along a
    /// wall. A tab goes clear of every other tab and scoop if it can. A scoop goes on an outer
    /// wall while one has room, under a tab if need be, then on a divider, and over another scoop
    /// only when every wall has one.
    pub fn add_anywhere(&mut self, fp: &Footprint, kind: ItemKind) -> Result<usize, ItemError> {
        let classic = Inside::classic(fp, kind);
        let mut tries: Vec<(bool, WallItem)> = classic.iter().map(|it| (true, *it)).collect();
        let mut runs = self.walls(fp);
        runs.sort_by_key(|r| {
            (!r.outer, [Facing::Front, Facing::Back, Facing::Right, Facing::Left].iter().position(|f| *f == r.facing))
        });
        for r in runs.iter().filter(|r| Some(r.facing) == classic.map(|c| c.facing)).chain(runs.iter()) {
            for w in r.stops.windows(2) {
                tries.push((r.outer, WallItem::new(r.facing, r.at, w[0].at, w[1].at)));
            }
        }
        let meets = |k: ItemKind, it: &WallItem| {
            let r = self.snap_item(fp, *it).rect(kind.reach());
            self.items(k).iter().any(|o| overlap(r, o.rect(k.reach())))
        };
        // A scoop along the same wall, rather than one that meets it in a corner.
        let taken = |it: &WallItem| {
            let same = |o: &&WallItem| o.facing == it.facing && (o.at - it.at).abs() < EPS;
            self.scoops.iter().filter(same).any(|o| o.to.min(it.to) - o.from.max(it.from) > EPS)
        };
        tries.sort_by_cached_key(|(outer, it)| {
            let met = meets(ItemKind::Tab, it) || meets(ItemKind::Scoop, it);
            match kind {
                ItemKind::Tab => (met, false, false),
                ItemKind::Scoop => (taken(it), !outer, met),
            }
        });
        let mut err = ItemError::NotOnWall;
        for (_, it) in tries {
            match self.add_item(fp, kind, it) {
                Ok(i) => return Ok(i),
                Err(e) => err = e,
            }
        }
        Err(err)
    }

    /// The ends of the other tabs and scoops on item `i`'s wall, for its ends to line up with.
    fn other_ends(&self, kind: ItemKind, i: usize, it: &WallItem) -> Vec<f64> {
        ItemKind::ALL
            .into_iter()
            .flat_map(|k| self.items(k).iter().enumerate().map(move |(j, o)| (k, j, o)))
            .filter(|&(k, j, o)| (k, j) != (kind, i) && o.facing == it.facing && (o.at - it.at).abs() < EPS)
            .flat_map(|(_, _, o)| [o.from, o.to])
            .collect()
    }

    /// `u` pulled onto a corner within the margin, else onto another item's end within
    /// `ITEM_SNAP`.
    fn snap_to(run: &WallRun, ends: &[f64], u: f64) -> f64 {
        let s = run.snap_end(u);
        if (s - u).abs() > 1e-9 {
            return s;
        }
        ends.iter()
            .copied()
            .filter(|e| (e - u).abs() < ITEM_SNAP && *e >= run.from - EPS && *e <= run.to + EPS)
            .min_by(|a, b| (a - u).abs().total_cmp(&(b - u).abs()))
            .unwrap_or(u)
    }

    /// Item `i` slid `by` mm along its wall at the same width, kept on its wall, and pulled onto a
    /// corner that an end comes within the margin of (or another item's end within `ITEM_SNAP`).
    pub fn slid(&self, fp: &Footprint, kind: ItemKind, i: usize, by: f64) -> Option<WallItem> {
        let it = *self.items(kind).get(i)?;
        let Some(run) = self.run_of(fp, &it) else { return Some(it) };
        let ends = self.other_ends(kind, i, &it);
        let w = it.width();
        let from = (it.from + by).clamp(run.from, (run.to - w).max(run.from));
        let (a, b) = (Self::snap_to(&run, &ends, from), Self::snap_to(&run, &ends, from + w));
        let shift = if (a - from).abs() > 1e-9 { a - from } else { b - (from + w) };
        Some(WallItem { from: from + shift, to: from + w + shift, ..it })
    }

    /// Item `i` nudged from the keyboard: slid `by` mm along its wall, or with `resize` its far
    /// end moved `by` mm. An end on a corner steps straight past the margin, so small steps can
    /// leave a corner as well as reach one; a step that changes nothing gives `None`.
    pub fn nudged(&self, fp: &Footprint, kind: ItemKind, i: usize, by: f64, resize: bool) -> Option<WallItem> {
        let it = *self.items(kind).get(i)?;
        let run = self.run_of(fp, &it)?;
        let on = |u: f64| run.stops.iter().any(|s| (s.at - u).abs() < EPS && s.kind != StopKind::Free);
        // Leaving a corner or divider, a short step jumps the margin.
        let step = |u: f64| if on(u) && by.abs() < ITEM_MARGIN { by.signum() * ITEM_MARGIN } else { by };
        let next = if resize {
            let to = run.snap_end((it.to + step(it.to)).clamp(run.from, run.to));
            WallItem { to: to.max((it.from + ITEM_MIN).min(run.to)), ..it }
        } else {
            let (lead, trail) = if by > 0.0 { (it.to, it.from) } else { (it.from, it.to) };
            let by = if on(lead) || on(trail) { step(if on(lead) { lead } else { trail }) } else { by };
            let w = it.width();
            let from = (it.from + by).clamp(run.from, (run.to - w).max(run.from));
            // The leading end is pulled forward onto a corner or divider within the margin.
            let lead = if by > 0.0 { from + w } else { from };
            let ahead = run.snap_end(lead) - lead;
            let shift = if ahead * by > 1e-9 { ahead } else { 0.0 };
            WallItem { from: from + shift, to: from + w + shift, ..it }
        };
        ((next.from - it.from).abs() > 1e-9 || (next.to - it.to).abs() > 1e-9).then_some(next)
    }

    /// Item `i` with one end (its `to` end when `far`) moved to `u` along its wall, snapped to a
    /// corner within the margin (or another item's end within `ITEM_SNAP`), at least the
    /// narrowest width.
    pub fn stretched(&self, fp: &Footprint, kind: ItemKind, i: usize, far: bool, u: f64) -> Option<WallItem> {
        let it = *self.items(kind).get(i)?;
        let Some(run) = self.run_of(fp, &it) else { return Some(it) };
        let ends = self.other_ends(kind, i, &it);
        let u = Self::snap_to(&run, &ends, u.clamp(run.from, run.to));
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
        Some(WallItem::new(if back { Facing::Front } else { Facing::Back }, y, x0, x1))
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
        for p in &mut self.pockets {
            p.mend();
        }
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
                let fits = |r: &&WallRun| r.facing == it.facing;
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
                let clash = kind == ItemKind::Tab && kept.iter().any(|o| clash(o, &it).is_some());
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
