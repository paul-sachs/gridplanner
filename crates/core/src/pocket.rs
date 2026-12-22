//! Tool pockets: a traced outline (from an SVG, see `svg`) sunk into a bin filled solid, grown by a
//! clearance so the tool drops in, with finger holes along its edge to lift the tool out. A pocket's
//! outline is kept in mm about its own middle; `pos` and `angle` place it in the bin, in mm from
//! the bin's front-left grid corner like dividers, so it moves with the bin.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use serde::{Deserialize, Serialize};

use crate::svg::{SvgError, SvgPart, area, svg_parts};
use crate::{Footprint, INSIDE_DROP, UNIT};

/// Room left round the tool, mm, by default.
pub const POCKET_CLEARANCE: f64 = 0.5;
/// The clearance's range, mm.
pub const POCKET_CLEARANCES: (f64, f64) = (0.0, 3.0);
/// How deep a new pocket is, mm.
pub const POCKET_DEPTH: f64 = 12.0;
/// The shallowest pocket, mm.
pub const POCKET_DEPTH_MIN: f64 = 2.0;
/// A new finger hole's diameter, mm: room for a fingertip.
pub const FINGER_D: f64 = 20.0;
/// The finger hole diameter's range, mm.
pub const FINGER_DS: (f64, f64) = (10.0, 40.0);
/// How much deeper than its pocket a finger hole goes, where the floor allows, so a fingertip gets
/// under the tool.
pub const FINGER_EXTRA: f64 = 3.0;
/// The top of the bin's floor above its feet (the geometry's cavity floor): pockets and finger
/// holes stop here, leaving the floor whole.
pub const POCKET_FLOOR: f64 = 4.75 + POCKET_MIN_FLOOR;
/// The floor left under a pocket at its deepest, mm: the bin's own floor over its feet.
pub const POCKET_MIN_FLOOR: f64 = 1.2;
/// Pockets and finger holes stay this far in from the bin's grid edge: clear of its walls (whose
/// inner face is 1.45 mm in) by about half a millimetre.
pub const POCKET_WALL: f64 = 2.0;
/// Points of a finger hole's circle.
const FINGER_SEGMENTS: usize = 40;

/// A finger hole: a round cut centred on the pocket's edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FingerHole {
    /// Where along the tool's outer outline, as a fraction of its length (0 to 1) from its first
    /// point, counter-clockwise.
    pub at: f64,
    /// Diameter, mm.
    pub d: f64,
}

/// A tool pocket.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pocket {
    /// The tool's name, from its file.
    #[serde(default)]
    pub name: String,
    /// The tool's outline in mm about its middle (the middle of its bounds), y back: outer rings
    /// counter-clockwise, holes (islands left standing in the pocket) clockwise.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// Where its middle is, mm from the bin's front-left grid corner.
    pub pos: [f64; 2],
    /// Turned counter-clockwise this many degrees, seen from above.
    #[serde(default)]
    pub angle: f64,
    /// How deep, mm, from the top of the fill (just under the stacking lip).
    pub depth: f64,
    /// Room round the tool, mm.
    pub clearance: f64,
    /// At least one, so the tool can be lifted out.
    #[serde(default)]
    pub fingers: Vec<FingerHole>,
}

/// Why a pocket change didn't happen, or why a pocket can't stay where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PocketError {
    /// Every pocket keeps at least one finger hole.
    LastFinger,
    /// It or a finger hole runs into the bin's walls (or past a cell that is off).
    Walls,
    /// It overlaps another pocket.
    Overlap,
}

impl PocketError {
    pub fn message(self) -> &'static str {
        match self {
            PocketError::LastFinger => "A pocket needs at least one finger hole to lift the tool out.",
            PocketError::Walls => "it runs into the bin's walls; move or turn it, or make the bin bigger",
            PocketError::Overlap => "it overlaps another pocket",
        }
    }
}

/// How near, mm, a dragged pocket's middle comes onto the bin's middle lines, or its edge onto
/// the closest it may come to a wall.
pub const POCKET_SNAP: f64 = 2.0;

/// Shapes as i_overlay gives them: each an outer contour (counter-clockwise) and its holes.
pub type Shapes = Vec<Vec<Vec<[f64; 2]>>>;

/// A circle's points, counter-clockwise.
pub fn circle(c: [f64; 2], d: f64) -> Vec<[f64; 2]> {
    (0..FINGER_SEGMENTS)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / FINGER_SEGMENTS as f64;
            [c[0] + d / 2.0 * a.cos(), c[1] + d / 2.0 * a.sin()]
        })
        .collect()
}

fn shapes_area(s: &Shapes) -> f64 {
    s.iter().flatten().map(|r| area(r)).sum()
}

fn bounds(rings: &[Vec<[f64; 2]>]) -> [f64; 4] {
    rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    })
}

impl Pocket {
    /// A pocket for the shapes in an SVG, as one tool: shapes that overlap merge, and shapes
    /// filled white (Tracefinity's holes through a tool) are islands left standing. Centred at
    /// `pos`, with one finger hole.
    pub fn from_svg(name: &str, src: &str, pos: [f64; 2]) -> Result<Pocket, SvgError> {
        let parts = svg_parts(src)?;
        if Pocket::outlines(&parts) > 1 {
            return Err(SvgError::ManyOutlines);
        }
        Pocket::from_parts(name, &parts, pos).ok_or(SvgError::NoShapes)
    }

    /// How many separate outlines an SVG's shapes make, once overlapping ones merge.
    fn outlines(parts: &[SvgPart]) -> usize {
        let solid: Shapes = parts.iter().filter(|p| !p.white).fold(Vec::new(), |acc: Shapes, p| {
            let shape: Shapes = p.rings.simplify_shape(FillRule::EvenOdd);
            if acc.is_empty() { shape } else { acc.overlay(&shape, OverlayRule::Union, FillRule::NonZero) }
        });
        solid.len()
    }

    /// A pocket for an SVG's shapes (see [`Pocket::from_svg`]); None when they enclose nothing.
    pub fn from_parts(name: &str, parts: &[SvgPart], pos: [f64; 2]) -> Option<Pocket> {
        let fill = |white: bool| -> Shapes {
            parts.iter().filter(|p| p.white == white).fold(Vec::new(), |acc: Shapes, p| {
                let shape: Shapes = p.rings.simplify_shape(FillRule::EvenOdd);
                if acc.is_empty() { shape } else { acc.overlay(&shape, OverlayRule::Union, FillRule::NonZero) }
            })
        };
        let (solid, holes) = (fill(false), fill(true));
        let shapes =
            if holes.is_empty() { solid } else { solid.overlay(&holes, OverlayRule::Difference, FillRule::NonZero) };
        Pocket::from_shapes(name, shapes, pos)
    }

    /// A pocket for outlines in mm (any winding; even-odd decides what is inside), centred at
    /// `pos`, with one finger hole; None when they enclose nothing.
    pub fn from_rings(name: &str, rings: &[Vec<[f64; 2]>], pos: [f64; 2]) -> Option<Pocket> {
        Pocket::from_shapes(name, rings.to_vec().simplify_shape(FillRule::EvenOdd), pos)
    }

    fn from_shapes(name: &str, shapes: Shapes, pos: [f64; 2]) -> Option<Pocket> {
        let mut flat: Vec<Vec<[f64; 2]>> = shapes.into_iter().flatten().filter(|r| r.len() >= 3).collect();
        if flat.is_empty() || flat.iter().map(|r| area(r)).sum::<f64>() < 1.0 {
            return None;
        }
        let b = bounds(&flat);
        let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        for r in &mut flat {
            for p in r.iter_mut() {
                *p = [r2(p[0] - mid[0]), r2(p[1] - mid[1])];
            }
            r.dedup();
        }
        // The largest outer ring first: finger holes run along it.
        flat.sort_by(|a, b| area(b).total_cmp(&area(a)));
        let mut p = Pocket {
            name: name.to_string(),
            rings: flat,
            pos,
            angle: 0.0,
            depth: POCKET_DEPTH,
            clearance: POCKET_CLEARANCE,
            fingers: Vec::new(),
        };
        p.fingers.push(FingerHole { at: p.default_finger_at(), d: FINGER_D });
        Some(p)
    }

    /// The tool's outer outline (its largest ring), about its middle.
    pub fn outer(&self) -> &[[f64; 2]] {
        self.rings.first().map_or(&[], |r| r.as_slice())
    }

    /// The tool's size along x and y about its middle, before turning.
    pub fn size(&self) -> [f64; 2] {
        let b = bounds(&self.rings);
        [b[2] - b[0], b[3] - b[1]]
    }

    /// A point of the outline (about its middle) placed in the bin.
    pub fn place(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        [self.pos[0] + c * p[0] - s * p[1], self.pos[1] + s * p[0] + c * p[1]]
    }

    /// A point in the bin in the outline's own terms (about its middle, unturned).
    pub fn unplace(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        let (x, y) = (p[0] - self.pos[0], p[1] - self.pos[1]);
        [c * x + s * y, -s * x + c * y]
    }

    /// The tool's outline placed in the bin.
    pub fn placed(&self) -> Vec<Vec<[f64; 2]>> {
        self.rings.iter().map(|r| r.iter().map(|&p| self.place(p)).collect()).collect()
    }

    /// The point `at` (a fraction of the outer outline's length) along the outer outline, and the
    /// outward normal there, about the middle.
    fn along(&self, at: f64) -> ([f64; 2], [f64; 2]) {
        let r = self.outer();
        let n = r.len();
        if n < 2 {
            return ([0.0, 0.0], [0.0, -1.0]);
        }
        let len = |i: usize| {
            let (a, b) = (r[i], r[(i + 1) % n]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        };
        let total: f64 = (0..n).map(len).sum();
        let mut left = at.rem_euclid(1.0) * total;
        for i in 0..n {
            let l = len(i);
            if left <= l || i == n - 1 {
                let (a, b) = (r[i], r[(i + 1) % n]);
                let t = if l > 0.0 { (left / l).clamp(0.0, 1.0) } else { 0.0 };
                let d = if l > 0.0 { [(b[0] - a[0]) / l, (b[1] - a[1]) / l] } else { [1.0, 0.0] };
                // Counter-clockwise, so outward is to the right of the direction of travel.
                return ([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])], [d[1], -d[0]]);
            }
            left -= l;
        }
        (r[0], [0.0, -1.0])
    }

    /// The fraction along the outer outline nearest a point about the middle.
    fn nearest(&self, q: [f64; 2]) -> f64 {
        let r = self.outer();
        let n = r.len();
        let (mut best, mut best_at, mut run) = (f64::MAX, 0.0, 0.0);
        let mut total = 0.0;
        for i in 0..n {
            let (a, b) = (r[i], r[(i + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            let t = if l > 0.0 {
                (((q[0] - a[0]) * (b[0] - a[0]) + (q[1] - a[1]) * (b[1] - a[1])) / (l * l)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            let dist = (p[0] - q[0]).hypot(p[1] - q[1]);
            if dist < best - 1e-9 {
                best = dist;
                best_at = run + t * l;
            }
            run += l;
            total += l;
        }
        if total > 0.0 { best_at / total } else { 0.0 }
    }

    /// Where a new pocket's finger hole goes: the point of its edge nearest its middle, where a
    /// long tool is narrowest across and easiest to pinch.
    pub fn default_finger_at(&self) -> f64 {
        self.nearest([0.0, 0.0])
    }

    /// The fraction along the outer outline nearest a point in the bin: where a finger hole dragged
    /// there goes.
    pub fn finger_at_near(&self, p: [f64; 2]) -> f64 {
        self.nearest(self.unplace(p))
    }

    /// A finger hole's centre in the bin: on the pocket's edge (the outline grown by the
    /// clearance).
    pub fn finger_centre(&self, f: &FingerHole) -> [f64; 2] {
        let (p, n) = self.along(f.at);
        self.place([p[0] + n[0] * self.clearance, p[1] + n[1] * self.clearance])
    }

    /// What is cut for the tool, in the bin: its outline grown by the clearance (islands shrink).
    pub fn cut(&self) -> Shapes {
        let placed = self.placed();
        if self.clearance <= 1e-6 {
            return placed.simplify_shape(FillRule::EvenOdd);
        }
        let shapes: Shapes = placed.simplify_shape(FillRule::EvenOdd);
        let style = OutlineStyle::new(self.clearance).line_join(LineJoin::Round(0.2));
        shapes.outline(&style)
    }

    /// The finger holes' circles, in the bin.
    pub fn finger_rings(&self) -> Vec<Vec<[f64; 2]>> {
        self.fingers.iter().map(|f| circle(self.finger_centre(f), f.d)).collect()
    }

    /// Everything cut at the pocket's depth: the tool's cut and its finger holes.
    pub fn top_cut(&self) -> Shapes {
        let fingers: Vec<Vec<[f64; 2]>> = self.finger_rings();
        self.cut().overlay(&fingers, OverlayRule::Union, FillRule::NonZero)
    }

    /// Heights above the feet for a bin `units` tall: the top of the fill, the pocket's floor
    /// and its finger holes' floor. Both floors stop at the bin's floor; a finger hole goes
    /// `FINGER_EXTRA` deeper than the pocket where the floor allows.
    pub fn levels(&self, units: u32) -> [f64; 3] {
        let top = units as f64 * UNIT - INSIDE_DROP;
        let floor = (top - self.depth.max(POCKET_DEPTH_MIN)).max(POCKET_FLOOR);
        [top, floor, (floor - FINGER_EXTRA).max(POCKET_FLOOR)]
    }

    /// The deepest pocket a bin `units` tall holds, mm.
    pub fn max_depth(units: u32) -> f64 {
        units as f64 * UNIT - INSIDE_DROP - POCKET_FLOOR
    }

    /// Whether the pocket and its finger holes lie inside the bin, clear of its walls.
    pub fn fits(&self, fp: &Footprint) -> bool {
        let room = vec![room(fp)];
        let out: Shapes = self.top_cut().overlay(&room, OverlayRule::Difference, FillRule::NonZero);
        shapes_area(&out) < 0.5
    }

    /// Whether two pockets' cuts (finger holes included) overlap.
    pub fn overlaps(&self, other: &Pocket) -> bool {
        let out: Shapes = self.top_cut().overlay(&other.top_cut(), OverlayRule::Intersect, FillRule::NonZero);
        shapes_area(&out) > 0.5
    }

    /// Where a pocket dragged to `pos` goes in a bin `span` mm across: in half-millimetre steps,
    /// its middle onto the bin's middle lines and its edges onto the closest they may come to the
    /// walls, each within `POCKET_SNAP`.
    pub fn snapped(&self, span: [f64; 2], pos: [f64; 2]) -> [f64; 2] {
        let mut q = self.clone();
        q.pos = [0.0, 0.0];
        let e = q.extent();
        [0, 1].map(|k| {
            let v = (pos[k] * 2.0).round() / 2.0;
            let (lo, hi) = (POCKET_WALL - e[k], span[k] - POCKET_WALL - e[k + 2]);
            [span[k] / 2.0, lo, hi]
                .into_iter()
                .filter(|t| (pos[k] - t).abs() <= POCKET_SNAP)
                .min_by(|a, b| (pos[k] - a).abs().total_cmp(&(pos[k] - b).abs()))
                .unwrap_or(v)
        })
    }

    /// The pocket's bounds in the bin with its finger holes: [x0, y0, x1, y1].
    pub fn extent(&self) -> [f64; 4] {
        let mut all: Vec<Vec<[f64; 2]>> = self.cut().into_iter().flatten().collect();
        all.extend(self.finger_rings());
        bounds(&all)
    }

    /// Moves it so its cut and finger holes lie in the bin's box, clear of the walls, as far as
    /// they can.
    pub fn keep_in(&mut self, span: [f64; 2]) {
        let e = self.extent();
        for k in 0..2 {
            let (lo, hi) = (e[k] - self.pos[k], e[k + 2] - self.pos[k]);
            let (min, max) = (POCKET_WALL - lo, span[k] - POCKET_WALL - hi);
            self.pos[k] = if min > max { span[k] / 2.0 } else { self.pos[k].clamp(min, max) };
        }
    }

    /// Adds a finger hole at the edge point nearest `p` (in the bin).
    pub fn add_finger(&mut self, p: [f64; 2]) {
        let d = self.fingers.last().map_or(FINGER_D, |f| f.d);
        self.fingers.push(FingerHole { at: self.finger_at_near(p), d });
    }

    /// Removes finger hole `i`, unless it is the last.
    pub fn remove_finger(&mut self, i: usize) -> Result<(), PocketError> {
        if self.fingers.len() <= 1 {
            return Err(PocketError::LastFinger);
        }
        if i < self.fingers.len() {
            self.fingers.remove(i);
        }
        Ok(())
    }

    /// Whether `p` (in the bin) is in the pocket's cut or a finger hole.
    pub fn hit(&self, p: [f64; 2]) -> bool {
        let inside = |r: &[[f64; 2]]| {
            let n = r.len();
            let mut c = false;
            for i in 0..n {
                let (a, b) = (r[i], r[(i + n - 1) % n]);
                if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                    c = !c;
                }
            }
            c
        };
        self.top_cut().iter().flatten().filter(|r| inside(r)).count() % 2 == 1
    }

    /// The finger hole whose circle holds `p` (in the bin), nearest its centre.
    pub fn finger_near(&self, p: [f64; 2]) -> Option<usize> {
        self.fingers
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let c = self.finger_centre(f);
                ((c[0] - p[0]).hypot(c[1] - p[1]), i, f.d / 2.0)
            })
            .filter(|(dist, _, r)| dist <= r)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i, _)| i)
    }

    /// Mends a pocket from a file: one finger hole at least, sizes in range.
    pub(crate) fn mend(&mut self) {
        if self.fingers.is_empty() {
            self.fingers.push(FingerHole { at: self.default_finger_at(), d: FINGER_D });
        }
        for f in &mut self.fingers {
            f.d = f.d.clamp(FINGER_DS.0, FINGER_DS.1);
            f.at = f.at.rem_euclid(1.0);
        }
        self.depth = self.depth.max(POCKET_DEPTH_MIN);
        self.clearance = self.clearance.clamp(POCKET_CLEARANCES.0, POCKET_CLEARANCES.1);
    }
}

/// The room inside a bin's walls: its footprint's outline pulled in `POCKET_WALL`.
fn room(fp: &Footprint) -> Vec<[f64; 2]> {
    let poly = fp.outline();
    let n = poly.len();
    let unit = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-12);
        [dx / l, dy / l]
    };
    (0..n)
        .map(|k| {
            let (p, v, q) = (poly[(k + n - 1) % n], poly[k], poly[(k + 1) % n]);
            let (d1, d2) = (unit(p, v), unit(v, q));
            // The outline is rectilinear, so each corner moves in along both edges' inward normals.
            [v[0] + POCKET_WALL * (-d1[1] - d2[1]), v[1] + POCKET_WALL * (d1[0] + d2[0])]
        })
        .collect()
}
