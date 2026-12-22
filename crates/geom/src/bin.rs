//! Rectangular bins aimed at gridfinity-rebuilt dimensions, with optional dividers, label tabs
//! and finger scoops inside, optionally extended by exact millimetres into the partial cells of a
//! spacerless frame's padding.

use boolmesh::prelude::{Manifold, OpType, compute_boolean};
use gridplanner_core::{
    Axis, DIVIDER_T, Divider, EDGE_BASE, EdgeProfile, Facing, Footprint, INSIDE_DROP, INSIDE_MIN_UNITS, Inside,
    ItemKind, LIP, PITCH, Print, StopKind, UNIT, WallItem,
};

use crate::Mesh;
use crate::edge::{EDGE_FLOOR, Envelope, Floating, clip_boxes};
use crate::shape::{Outline, Ring, cuboid, inset, loft, loft_points, loft_poly, mesh, orient, solid, subtract, union};

/// Each bin is this much smaller than its cells, in total per axis.
pub const BIN_CLEARANCE: f64 = 0.5;
/// Outer corner radius.
pub const BIN_RADIUS: f64 = 3.75;
/// The standard foot: 0.8 mm 45° chamfer, 1.8 mm straight, 2.15 mm 45° chamfer.
pub const FOOT_H: f64 = 4.75;
const WALL: f64 = 1.2;
const FLOOR: f64 = 1.2;
/// Where the cavity's floor is, above the bin's feet.
pub const CAVITY_FLOOR: f64 = FOOT_H + FLOOR;
/// How far a label tab reaches out from its wall (see `gridplanner_core::TAB_DEPTH`).
pub const TAB_DEPTH: f64 = gridplanner_core::TAB_DEPTH;
/// The thickness of a label tab's front edge; below that its underside slopes back to the wall
/// at 45° so it prints without supports.
const TAB_EDGE: f64 = 1.2;
/// The finger scoop's radius, at most; shorter bins get a smaller one.
pub const SCOOP_R: f64 = gridplanner_core::SCOOP_R;
/// Insides reach this far into the outer walls (from the grid edge), so they fuse with them.
const WALL_REACH: f64 = BIN_CLEARANCE / 2.0 + 0.7;
/// Insides are trimmed to the bin's outline inset this far, so nothing pokes through the walls'
/// rounded corners.
const CLIP_INSET: f64 = 0.6;
/// Over a floating side the cavity stays this far in from the outline (just outside its walls),
/// so round the corners the underside rounds the walls keep their thickness.
const KEEP_INSET: f64 = 1.15;

/// A wall's inner face, in from the grid edge it stands on.
const FACE: f64 = BIN_CLEARANCE / 2.0 + WALL;
/// Fillets reach this far back into the walls they join, so they fuse with them.
const FILLET_BACK: f64 = 0.4;
/// Fillets smaller than this are left out.
const FILLET_MIN: f64 = 0.3;

/// Partial-cell feet need this much width at their base, in mm; narrower extensions are carried by
/// the body alone, above the frame.
pub const EXT_FOOT_MIN: f64 = 7.0;

/// A plain bin `gx` × `gy` cells and `units` × 7 mm tall, with a stacking lip and an open cavity.
/// Its feet stand on z = 0, centred on the origin.
pub fn bin(gx: u32, gy: u32, units: u32) -> Mesh {
    bin_ext_with(gx, gy, units, [0.0; 4], &Inside::default())
}

/// A plain bin like [`bin`], grown past its whole cells by `ext` mm on each side (see
/// [`bin_ext_with`]).
pub fn bin_ext(gx: u32, gy: u32, units: u32, ext: [f64; 4]) -> Mesh {
    bin_ext_with(gx, gy, units, ext, &Inside::default())
}

/// A bin with its insides (see [`bin_ext_with`]), not extended.
pub fn bin_with(gx: u32, gy: u32, units: u32, inside: &Inside) -> Mesh {
    bin_ext_with(gx, gy, units, [0.0; 4], inside)
}

/// The top of a bin's dividers and label tab above its feet: just below where its stacking lip
/// begins and a stacked bin's feet rest.
pub fn inside_top(units: u32) -> f64 {
    units as f64 * UNIT - INSIDE_DROP
}

/// Every divider of a bin as a box [x0, y0, z0, x1, y1, z1], centred like the bin. Dividers end
/// inside the outer walls at the bin's edges and on the centre line of a wall they meet.
/// Empty when the bin is too short for insides.
pub fn divider_boxes(gx: u32, gy: u32, units: u32, inside: &Inside) -> Vec<[f64; 6]> {
    divider_boxes_ext(gx, gy, units, [0.0; 4], inside)
}

/// [`divider_boxes`] for a bin extended by `ext` mm (left, front, right, back): divider positions
/// are measured from the extended footprint's front-left corner, and the boxes are centred like the
/// bin's mesh, on its whole cells.
pub fn divider_boxes_ext(gx: u32, gy: u32, units: u32, ext: [f64; 4], inside: &Inside) -> Vec<[f64; 6]> {
    divider_boxes_shape(gx, gy, units, ext, &[], inside)
}

/// [`divider_boxes_ext`] for a shaped bin, `off` cells turned off: an end that meets a wall where
/// the shape turns ends inside that wall too.
pub fn divider_boxes_shape(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    off: &[[i32; 2]],
    inside: &Inside,
) -> Vec<[f64; 6]> {
    divider_boxes_with(gx, gy, units, ext, off, inside, Print::FILLET)
}

/// The straight runs of a bin's dividers as boxes, cut back where a bend or a free end is rounded
/// (see [`divider_fillets_preview`]), for a bin whose inside corners are filleted `fillet`.
fn divider_boxes_with(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Vec<[f64; 6]> {
    if units < INSIDE_MIN_UNITS {
        return Vec::new();
    }
    let f = footprint(gx, gy, ext);
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    layout(gx, gy, units, ext, off, inside, fillet)
        .rects
        .iter()
        .map(|&[x0, y0, x1, y1]| [x0 + f[0], y0 + f[1], z0, x1 + f[0], y1 + f[1], z1])
        .collect()
}

/// A divider as built, in mm from the footprint's front-left corner.
struct Wall {
    d: Divider,
    /// Where it runs, ends reaching into the walls they meet.
    run: [f64; 2],
    /// The inner face of the wall each end meets (the outer wall, or one where the shape turns).
    face: [Option<f64>; 2],
}

impl Wall {
    /// [x0, y0, x1, y1].
    fn rect(&self) -> [f64; 4] {
        let t = DIVIDER_T / 2.0;
        match self.d.axis {
            Axis::X => [self.run[0], self.d.at - t, self.run[1], self.d.at + t],
            Axis::Y => [self.d.at - t, self.run[0], self.d.at + t, self.run[1]],
        }
    }

    fn k(&self) -> usize {
        if self.d.axis == Axis::X { 0 } else { 1 }
    }
}

fn walls(gx: u32, gy: u32, ext: [f64; 4], off: &[[i32; 2]], inside: &Inside) -> Vec<Wall> {
    let f = footprint(gx, gy, ext);
    let span = [f[2] - f[0], f[3] - f[1]];
    let fp = Footprint::new(gx.max(1) as i32, gy.max(1) as i32, ext.map(|e| e.max(0.0)), off);
    inside
        .dividers
        .iter()
        .map(|d| {
            let k = if d.axis == Axis::X { 0 } else { 1 };
            let open = |u: f64| {
                let p = if k == 0 { [u, d.at] } else { [d.at, u] };
                fp.contains(p)
            };
            let from_wall = d.from > 1e-9 && !open(d.from - 0.5);
            let to_wall = d.to < span[k] - 1e-9 && !open(d.to + 0.5);
            let from = if from_wall { d.from + WALL_REACH } else { d.from };
            let to = if to_wall { d.to - WALL_REACH } else { d.to };
            let face = [
                (from_wall || d.from <= 1e-9).then_some(d.from + FACE),
                (to_wall || d.to >= span[k] - 1e-9).then_some(d.to - FACE),
            ];
            Wall { d: *d, run: [from.max(WALL_REACH), to.min(span[k] - WALL_REACH)], face }
        })
        .collect()
}

/// [`divider_boxes_shape`] for a bin with floating edges: where a divider runs out over a floating
/// side it is cut into slices that stand on the overhang's raised floor, as the built bin has it.
pub fn divider_boxes_edges(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
) -> Vec<[f64; 6]> {
    divider_boxes_fillet(gx, gy, units, ext, edges, off, inside, Print::FILLET)
}

/// [`divider_boxes_edges`] for a bin whose inside corners are filleted `fillet` (which decides how
/// far a wall's box stops short of a bend it rounds).
#[allow(clippy::too_many_arguments)]
pub fn divider_boxes_fillet(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Vec<[f64; 6]> {
    let boxes = divider_boxes_with(gx, gy, units, ext, off, inside, fillet);
    let (hw, hd) = (gx.max(1) as f64 * PITCH / 2.0, gy.max(1) as f64 * PITCH / 2.0);
    let sides = Floating::sides(ext.map(|e| e.max(0.0)), edges, units.max(1), [-hw, -hd, hw, hd]);
    clip_boxes(boxes, &sides, 2.0)
}

/// The fillets in a bin's inside corners where its dividers meet each other and the walls, as
/// separate solids in mm about the whole cells' centre (like [`divider_boxes_shape`]): upright
/// fillets of radius up to `fillet` in each corner, smaller in a narrow compartment. Each reaches
/// a little back into the walls it joins. Empty when the bin is too short for insides.
pub fn divider_fillets(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Vec<Mesh> {
    if units < INSIDE_MIN_UNITS {
        return Vec::new();
    }
    let f = footprint(gx, gy, ext);
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    layout(gx, gy, units, ext, off, inside, fillet)
        .corners
        .into_iter()
        .map(|(p, q, r)| corner_fillet([p[0] + f[0], p[1] + f[1]], q, r, z0, z1))
        .collect()
}

/// Where [`divider_fillets`] puts its fillets: each corner's point (in mm from the footprint's
/// corner), the quadrant it opens to (±1, ±1) and its radius.
fn fillet_corners(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Vec<([f64; 2], [f64; 2], f64)> {
    if units < INSIDE_MIN_UNITS || fillet < FILLET_MIN || inside.dividers.is_empty() {
        return Vec::new();
    }
    let fp = Footprint::new(gx.max(1) as i32, gy.max(1) as i32, ext.map(|e| e.max(0.0)), off);
    let walls = walls(gx, gy, ext, off, inside);
    let rects: Vec<[f64; 4]> = walls.iter().map(Wall::rect).collect();
    let t = DIVIDER_T / 2.0;
    let free = |p: [f64; 2], k: usize, s: f64| free(&fp, &rects, p, k, s);
    // Corners: (point, quadrant direction, how far the wall along x and along y runs on).
    let mut corners: Vec<([f64; 2], [f64; 2], [f64; 2])> = Vec::new();
    for w in &walls {
        let k = w.k();
        for (end, s) in [(0, 1.0), (1, -1.0)] {
            let Some(face) = w.face[end] else { continue };
            let len = (w.run[1] - w.run[0]).max(0.0);
            for side in [-1.0, 1.0] {
                let (mut p, mut q, mut run) = ([0.0; 2], [0.0; 2], [f64::MAX; 2]);
                p[k] = face;
                p[1 - k] = w.d.at + side * t;
                q[k] = s;
                q[1 - k] = side;
                run[k] = len;
                corners.push((p, q, run));
            }
        }
    }
    for a in walls.iter().filter(|w| w.d.axis == Axis::X) {
        for b in walls.iter().filter(|w| w.d.axis == Axis::Y) {
            let eps = 1e-6;
            let meet = |w: &Wall, at: f64| w.d.from - eps <= at && at <= w.d.to + eps;
            if !meet(a, b.d.at) || !meet(b, a.d.at) {
                continue;
            }
            for sx in [-1.0, 1.0] {
                let a_on = if sx > 0.0 { a.run[1] - (b.d.at + t) } else { (b.d.at - t) - a.run[0] };
                for sy in [-1.0, 1.0] {
                    let b_on = if sy > 0.0 { b.run[1] - (a.d.at + t) } else { (a.d.at - t) - b.run[0] };
                    if a_on > eps && b_on > eps {
                        corners.push(([b.d.at + sx * t, a.d.at + sy * t], [sx, sy], [a_on, b_on]));
                    }
                }
            }
        }
    }
    corners
        .into_iter()
        .filter_map(|(p, q, run)| {
            let step = |k: usize| {
                let mut s = p;
                s[1 - k] += q[1 - k] * 0.01;
                free(s, k, q[k]).min(run[k])
            };
            let r = fillet.min(step(0) / 2.0 - 0.05).min(step(1) / 2.0 - 0.05);
            (r >= FILLET_MIN).then_some((p, q, r))
        })
        .collect()
}

/// The rounded pieces and fillets a bin's dividers get, for drawing over
/// [`divider_boxes_fillet`]'s boxes: their bends and free ends, the upright fillets of
/// [`divider_fillets`] and each divider again with its foot flared into the floor, as one mesh of
/// overlapping solids in the same frame. Over a floating side, as there, these stand on the
/// underside and lose their flare, so nothing shows under the overhang.
#[allow(clippy::too_many_arguments)]
pub fn divider_fillets_preview(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Mesh {
    if units < INSIDE_MIN_UNITS || inside.dividers.is_empty() {
        return Mesh::default();
    }
    let f = footprint(gx, gy, ext);
    let (hw, hd) = (gx.max(1) as f64 * PITCH / 2.0, gy.max(1) as f64 * PITCH / 2.0);
    let sides: Vec<Floating> = Floating::sides(ext.map(|e| e.max(0.0)), edges, units.max(1), [-hw, -hd, hw, hd])
        .into_iter()
        .filter(Floating::rises)
        .collect();
    // For each rising side: the axis across it, and which way is out.
    let across = |s: &Floating| {
        let axis = if s.side.is_multiple_of(2) { 0 } else { 1 };
        let sign = if s.side < 2 { -1.0 } else { 1.0 };
        (axis, sign)
    };
    // Where something reaching from `lo` to `hi` (about the whole cells' centre) must stand, to
    // stay above every underside.
    let bottom = |lo: [f64; 2], hi: [f64; 2], z0: f64| {
        let mut z = z0;
        for s in &sides {
            let (axis, sign) = across(s);
            let u = [lo[axis], hi[axis]].map(|v| sign * (v - s.line));
            let u = u[0].max(u[1]);
            if u > -EDGE_FLOOR {
                z = z.max(EDGE_BASE + s.rise_at(u));
            }
        }
        z
    };
    let l = layout(gx, gy, units, ext, off, inside, fillet);
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    let flares =
        l.walls.iter().zip(&l.rects).zip(&l.rfs).filter(|(_, rf)| **rf >= FILLET_MIN).filter_map(|((w, r), &rf)| {
            let mut r = [r[0] + f[0], r[1] + f[1], r[2] + f[0], r[3] + f[1]];
            for s in &sides {
                let (axis, sign) = across(s);
                let cut = s.line - sign * EDGE_FLOOR;
                if sign > 0.0 {
                    r[axis + 2] = r[axis + 2].min(cut);
                } else {
                    r[axis] = r[axis].max(cut);
                }
            }
            (r[2] - r[0] > 0.5 && r[3] - r[1] > 0.5).then(|| filleted_divider(r, w.d.axis, rf, z0, z1))
        });
    let corners = l.corners.iter().filter_map(|&(p, q, r)| {
        let p = [p[0] + f[0], p[1] + f[1]];
        let ends = [p[0] - q[0] * FILLET_BACK, p[1] - q[1] * FILLET_BACK];
        let far = [p[0] + q[0] * r, p[1] + q[1] * r];
        let lo = [ends[0].min(far[0]), ends[1].min(far[1])];
        let hi = [ends[0].max(far[0]), ends[1].max(far[1])];
        let b = bottom(lo, hi, z0);
        (b < z1 - 0.1).then(|| corner_fillet(p, q, r, b, z1))
    });
    let joints = l.joints.iter().filter_map(|j| {
        let j = j.moved([f[0], f[1]]);
        let (lo, hi) = j.bounds();
        let b = bottom(lo, hi, z0);
        (b < z1 - 0.1).then(|| Mesh::concat(j.solids(b, z1, b <= z0)))
    });
    Mesh::concat(flares.chain(corners).chain(joints))
}

/// How a bin's dividers are built, in mm from the footprint's corner.
struct Layout {
    walls: Vec<Wall>,
    /// Each wall's box [x0, y0, x1, y1], cut back where a joint rounds it.
    rects: Vec<[f64; 4]>,
    /// Each wall's floor fillet.
    rfs: Vec<f64>,
    /// The upright fillets in inside corners (see [`fillet_corners`]), bar those of bends.
    corners: Vec<([f64; 2], [f64; 2], f64)>,
    joints: Vec<Joint>,
}

/// Where a divider's box gives way to a rounded piece. `rf` is its floor fillet.
#[derive(Clone, Copy, Debug)]
enum Joint {
    /// Two walls meeting in an L, opening to quadrant `q` (±1, ±1): the inside corner rounded
    /// `ri` about `c` (the inside corner's fillet, or sharp), the outside `ri` plus the wall's
    /// thickness about the same centre, so the wall keeps its thickness round the bend.
    Bend { c: [f64; 2], q: [f64; 2], ri: f64, rf: f64 },
    /// A wall ending free, rounded right across about `c` on its line, facing `dir`.
    Tip { c: [f64; 2], dir: [f64; 2], rf: f64 },
}

/// A rounded piece runs on this far straight into the walls it joins, so it overlaps them.
const JOINT_OVERLAP: f64 = 0.3;

/// The unit vector at angle `a`, exact on the axes.
fn unit(a: f64) -> [f64; 2] {
    let snap = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    [snap(a.cos()), snap(a.sin())]
}

impl Joint {
    fn moved(self, o: [f64; 2]) -> Joint {
        let m = |c: [f64; 2]| [c[0] + o[0], c[1] + o[1]];
        match self {
            Joint::Bend { c, q, ri, rf } => Joint::Bend { c: m(c), q, ri, rf },
            Joint::Tip { c, dir, rf } => Joint::Tip { c: m(c), dir, rf },
        }
    }

    /// Its centre, the outside radius, the angles it sweeps and the arc segments it takes.
    fn sweep(&self) -> ([f64; 2], f64, f64, f64, usize) {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
        match *self {
            Joint::Bend { c, q, ri, .. } => {
                let mid = (-q[1]).atan2(-q[0]);
                (c, ri + DIVIDER_T, mid - FRAC_PI_4, mid + FRAC_PI_4, 4)
            }
            Joint::Tip { c, dir, .. } => {
                let mid = dir[1].atan2(dir[0]);
                (c, DIVIDER_T / 2.0, mid - FRAC_PI_2, mid + FRAC_PI_2, 8)
            }
        }
    }

    /// The box it stays within, flares included.
    fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        let (c, ro, ..) = self.sweep();
        let rf = match *self {
            Joint::Bend { rf, .. } | Joint::Tip { rf, .. } => rf,
        };
        let e = ro + rf;
        ([c[0] - e, c[1] - e], [c[0] + e, c[1] + e])
    }

    /// The piece from `z0` to `z1` and, if `flared`, its foot's flares into the floor, as
    /// overlapping solids.
    fn solids(&self, z0: f64, z1: f64, flared: bool) -> Vec<Mesh> {
        let (c, ro, a0, a1, n) = self.sweep();
        let (ri, rf) = match *self {
            Joint::Bend { ri, rf, .. } => (ri, rf),
            Joint::Tip { rf, .. } => (0.0, rf),
        };
        let at = |r: f64, a: f64| {
            let u = unit(a);
            [c[0] + r * u[0], c[1] + r * u[1]]
        };
        let angle = |i: usize| a0 + (a1 - a0) * i as f64 / n as f64;
        // Back along the walls from each end of the arcs.
        let (u0, u1) = (unit(a0), unit(a1));
        let (t0, t1) =
            ([u0[1] * JOINT_OVERLAP, -u0[0] * JOINT_OVERLAP], [-u1[1] * JOINT_OVERLAP, u1[0] * JOINT_OVERLAP]);
        let back = |p: [f64; 2], t: [f64; 2]| [p[0] + t[0], p[1] + t[1]];
        let mut poly = vec![back(at(ro, a0), t0)];
        poly.extend((0..=n).map(|i| at(ro, angle(i))));
        poly.push(back(at(ro, a1), t1));
        if let Joint::Bend { .. } = self {
            poly.push(back(at(ri, a1), t1));
            if ri >= 0.05 {
                poly.extend((0..=n).rev().map(|i| at(ri, angle(i))));
            } else {
                poly.push(c);
            }
            poly.push(back(at(ri, a0), t0));
        }
        let ring = |z: f64| poly.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>();
        let mut parts = vec![orient(loft_poly(vec![ring(z0), ring(z1)]))];
        if flared {
            // Its flares run on past the arcs into the walls' flares, kept a little smaller than
            // those (and sunk a little into the floor) so the two never share a face.
            let (b0, b1) = (a0 - FLARE_OVERLAP, a1 + FLARE_OVERLAP);
            let outer = flare(ro, 1.0, rf, z0);
            if !outer.is_empty() {
                parts.push(lathe(c, &outer, b0, b1, n + 2));
            }
            // Inside a bend, as far as there is room before its centre.
            if ri >= 0.05 {
                let inner = flare(ri, -1.0, rf.min(ri - 0.15), z0);
                if !inner.is_empty() {
                    parts.push(lathe(c, &inner, b0, b1, n + 2));
                }
            }
        }
        parts
    }
}

/// A joint's flares sweep this far (radians) past its arcs, into the walls' flares.
const FLARE_OVERLAP: f64 = 0.1;

/// The (radius, z) section of a floor fillet `rf` at the foot of a face at radius `r0`, on its
/// outside (`s` 1) or inside (`s` -1), reaching back into the wall; smaller by a margin than the
/// walls' own (see [`Joint::solids`]). Empty if too small to keep.
fn flare(r0: f64, s: f64, rf: f64, z0: f64) -> Vec<[f64; 2]> {
    let (r0, rf, floor) = (r0 - s * 0.05, rf - 0.05, CAVITY_FLOOR - 0.01);
    if rf < FILLET_MIN {
        return Vec::new();
    }
    let mut out = vec![[r0 - s * 0.2, z0], [r0 + s * rf, z0]];
    out.extend((0..=6).map(|i| {
        let g = std::f64::consts::FRAC_PI_2 * i as f64 / 6.0;
        [r0 + s * (rf - rf * g.sin()), floor + rf - rf * g.cos()]
    }));
    out.push([r0 - s * 0.2, floor + rf]);
    out
}

/// A solid of revolution about the upright through `c`: the (radius, z) polygon `prof`, clear of
/// the axis, swept from angle `a0` to `a1` in `n` steps.
fn lathe(c: [f64; 2], prof: &[[f64; 2]], a0: f64, a1: f64, n: usize) -> Mesh {
    let mut prof = prof.to_vec();
    let area: f64 = (0..prof.len())
        .map(|i| {
            let (p, q) = (prof[i], prof[(i + 1) % prof.len()]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum();
    if area < 0.0 {
        prof.reverse();
    }
    let rings = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f64 / n as f64;
            prof.iter().map(|&[r, z]| [r, z, a]).collect()
        })
        .collect();
    let mut m = loft_poly(rings);
    for v in &mut m.pos {
        let [r, z, a] = *v;
        *v = [c[0] + r * a.cos(), c[1] + r * a.sin(), z];
    }
    orient(m)
}

/// A bin's dividers as built (see [`Layout`]): where two walls meet in an L the bend is rounded,
/// inside by the corner's fillet and outside by that plus the wall, and a wall's free end is
/// rounded right across; their boxes stop where the rounding starts.
fn layout(gx: u32, gy: u32, units: u32, ext: [f64; 4], off: &[[i32; 2]], inside: &Inside, fillet: f64) -> Layout {
    let fillet = if fillet >= FILLET_MIN { fillet } else { 0.0 };
    let fp = Footprint::new(gx.max(1) as i32, gy.max(1) as i32, ext.map(|e| e.max(0.0)), off);
    let walls = walls(gx, gy, ext, off, inside);
    let rfs = floor_fillets(&fp, &walls, fillet);
    let mut corners = fillet_corners(gx, gy, units, ext, off, inside, fillet);
    let mut rects: Vec<[f64; 4]> = walls.iter().map(Wall::rect).collect();
    let mut joints = Vec::new();
    let mut rounded = vec![[false; 2]; walls.len()];
    let (t, eps) = (DIVIDER_T / 2.0, 1e-6);
    // Which end of `w` (0 from, 1 to) is on the line at `at`.
    let end_on = |w: &Wall, at: f64| {
        if (w.d.to - at).abs() < eps {
            Some(1)
        } else if (w.d.from - at).abs() < eps {
            Some(0)
        } else {
            None
        }
    };
    // Moves end `e` of the box along axis `k` to `to`, if that leaves it some length.
    let cut = |r: &mut [f64; 4], k: usize, e: usize, to: f64| {
        let mut n = *r;
        n[k + 2 * e] = to;
        let ok = n[k + 2] - n[k] > 0.1;
        if ok {
            *r = n;
        }
        ok
    };
    for (i, a) in walls.iter().enumerate().filter(|(_, w)| w.d.axis == Axis::X) {
        for (j, b) in walls.iter().enumerate().filter(|(_, w)| w.d.axis == Axis::Y) {
            let (Some(ea), Some(eb)) = (end_on(a, b.d.at), end_on(b, a.d.at)) else { continue };
            if a.face[ea].is_some() || b.face[eb].is_some() {
                continue;
            }
            let q = [if ea == 1 { -1.0 } else { 1.0 }, if eb == 1 { -1.0 } else { 1.0 }];
            let p = [b.d.at + q[0] * t, a.d.at + q[1] * t];
            let at = corners.iter().position(|&(cp, cq, _)| (cp[0] - p[0]).hypot(cp[1] - p[1]) < 1e-6 && cq == q);
            let ri = at.map_or(0.0, |k| corners[k].2);
            let c = [p[0] + q[0] * ri, p[1] + q[1] * ri];
            let (ra, rb) = (rects[i], rects[j]);
            if !cut(&mut rects[i], 0, ea, c[0]) || !cut(&mut rects[j], 1, eb, c[1]) {
                (rects[i], rects[j]) = (ra, rb);
                continue;
            }
            if let Some(k) = at {
                corners.remove(k);
            }
            rounded[i][ea] = true;
            rounded[j][eb] = true;
            joints.push(Joint::Bend { c, q, ri, rf: rfs[i].min(rfs[j]) });
        }
    }
    for ((i, w), done) in walls.iter().enumerate().zip(&rounded) {
        let k = w.k();
        for (e, (&done, face)) in done.iter().zip(w.face).enumerate() {
            if done || face.is_some() {
                continue;
            }
            let at = if e == 0 { w.d.from } else { w.d.to };
            let met = walls.iter().any(|o| {
                o.d.axis != w.d.axis
                    && (o.d.at - at).abs() <= t + eps
                    && w.d.at >= o.d.from - t - eps
                    && w.d.at <= o.d.to + t + eps
            });
            if met {
                continue;
            }
            let s = if e == 0 { -1.0 } else { 1.0 };
            let mut c = [0.0; 2];
            c[k] = at - s * t;
            c[1 - k] = w.d.at;
            let mut dir = [0.0; 2];
            dir[k] = s;
            if cut(&mut rects[i], k, e, c[k]) {
                joints.push(Joint::Tip { c, dir, rf: rfs[i] });
            }
        }
    }
    Layout { walls, rects, rfs, corners, joints }
}

/// How far a compartment runs from `p` along axis `k` in direction `s` (±1) before the face of an
/// outer wall or of one of the dividers `rects`, in mm from the footprint's corner.
fn free(fp: &Footprint, rects: &[[f64; 4]], p: [f64; 2], k: usize, s: f64) -> f64 {
    let across = p[1 - k];
    let mut best = f64::MAX;
    for [a, b] in fp.runs(k == 0, across, 0.0) {
        if p[k] > a - 1e-6 && p[k] < b + 1e-6 {
            best = if s > 0.0 { b - FACE - p[k] } else { p[k] - a - FACE };
        }
    }
    for r in rects {
        let (lo, hi, a, b) = if k == 0 { (r[1], r[3], r[0], r[2]) } else { (r[0], r[2], r[1], r[3]) };
        if across > lo && across < hi {
            let gap = if s > 0.0 { a - p[k] } else { p[k] - b };
            if gap > -1e-6 {
                best = best.min(gap);
            }
        }
    }
    best.max(0.0)
}

/// The floor fillet beside each divider: up to `fillet`, but no more than a third of the room on
/// either side of it (sampled along it), in the order of `walls`.
fn floor_fillets(fp: &Footprint, walls: &[Wall], fillet: f64) -> Vec<f64> {
    let rects: Vec<[f64; 4]> = walls.iter().map(Wall::rect).collect();
    walls
        .iter()
        .zip(&rects)
        .map(|(w, r)| {
            let k = w.k();
            let mut rf = fillet;
            for u in [0.1, 0.5, 0.9] {
                let along = w.run[0] + u * (w.run[1] - w.run[0]);
                for (s, face) in [(-1.0, r[1 - k]), (1.0, r[3 - k])] {
                    let mut p = [0.0; 2];
                    p[k] = along;
                    p[1 - k] = face;
                    rf = rf.min(free(fp, &rects, p, 1 - k, s) / 3.0);
                }
            }
            rf
        })
        .collect()
}

/// An upright fillet in the corner at `p` opening towards `q` (±1, ±1), radius `r`.
fn corner_fillet(p: [f64; 2], q: [f64; 2], r: f64, z0: f64, z1: f64) -> Mesh {
    let at = |u: f64, v: f64| [p[0] + q[0] * u, p[1] + q[1] * v];
    let e = FILLET_BACK;
    let mut poly = vec![at(-e, -e), at(r, -e)];
    let n = 4;
    for i in 0..=n {
        let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
        poly.push(at(r - r * a.sin(), r - r * a.cos()));
    }
    poly.push(at(-e, r));
    if q[0] * q[1] < 0.0 {
        poly.reverse();
    }
    let ring = |z: f64| poly.iter().map(|&[x, y]| [x, y, z]).collect();
    orient(loft_poly(vec![ring(z0), ring(z1)]))
}

/// A divider standing on the floor with a fillet `rf` either side of its foot: the box
/// [x0, y0, x1, y1] from `z0` to `z1`, running along `axis`.
fn filleted_divider(rect: [f64; 4], axis: Axis, rf: f64, z0: f64, z1: f64) -> Mesh {
    let k = if axis == Axis::X { 0 } else { 1 };
    let (a, b) = (rect[1 - k], rect[3 - k]);
    let (mid, t) = ((a + b) / 2.0, (b - a) / 2.0);
    let floor = CAVITY_FLOOR;
    let n = 6;
    // The cross-section (across, up), counter-clockwise.
    let mut prof = vec![[-t - rf, z0], [t + rf, z0]];
    for i in 0..=n {
        let g = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
        prof.push([t + rf - rf * g.sin(), floor + rf - rf * g.cos()]);
    }
    prof.extend([[t, z1], [-t, z1]]);
    for i in 0..=n {
        let g = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
        prof.push([-t - rf + rf * g.cos(), floor + rf - rf * g.sin()]);
    }
    let ring = |s: f64| prof.iter().map(|&[u, z]| [u, z, s]).collect();
    let mut m = loft_poly(vec![ring(rect[k]), ring(rect[k + 2])]);
    for v in &mut m.pos {
        let [u, z, s] = *v;
        *v = if k == 0 { [s, mid + u, z] } else { [mid + u, s, z] };
    }
    orient(m)
}

/// The cells a bin covers, partial cells included, [x0, y0, x1, y1] mm about its whole cells'
/// centre.
fn footprint(gx: u32, gy: u32, ext: [f64; 4]) -> [f64; 4] {
    let (hw, hd) = (gx.max(1) as f64 * PITCH / 2.0, gy.max(1) as f64 * PITCH / 2.0);
    let ext = ext.map(|e| e.max(0.0));
    [-hw - ext[0], -hd - ext[1], hw + ext[2], hd + ext[3]]
}

/// A point in a tab's or scoop's own frame (`u` along its wall, `v` across it, the item reaching
/// toward -v) in the bin's frame, for an item facing `f`: a quarter turn per facing, so triangles
/// keep their winding.
fn turn(f: Facing, [u, v, z]: [f64; 3]) -> [f64; 3] {
    match f {
        Facing::Front => [u, v, z],
        Facing::Back => [-u, -v, z],
        Facing::Right => [-v, u, z],
        Facing::Left => [v, -u, z],
    }
}

/// The inverse of [`turn`] in plan: (u, v) for a point (x, y).
fn unturn(f: Facing, [x, y]: [f64; 2]) -> [f64; 2] {
    match f {
        Facing::Front => [x, y],
        Facing::Back => [-x, -y],
        Facing::Right => [y, -x],
        Facing::Left => [-y, x],
    }
}

fn turned(mut m: Mesh, f: Facing) -> Mesh {
    for p in &mut m.pos {
        *p = turn(f, *p);
    }
    m
}

/// A label tab from `u0` to `u1` along a wall whose face is at `v = face`, in its own frame
/// (see [`turn`]): a ledge flat on top, its underside sloping back to the wall at 45° (or to the
/// floor, in a short bin) so it prints without supports.
fn tab_at(u0: f64, u1: f64, face: f64, units: u32) -> Mesh {
    let top = inside_top(units);
    let wall = face + 0.6;
    let front = face - TAB_DEPTH;
    let under = top - TAB_EDGE;
    let reach = wall - front;
    let mut poly = vec![[front, top], [front, under]];
    if under - reach >= CAVITY_FLOOR {
        poly.push([wall, under - reach]);
    } else {
        poly.push([front + (under - CAVITY_FLOOR), CAVITY_FLOOR - 0.1]);
        poly.push([wall, CAVITY_FLOOR - 0.1]);
    }
    poly.push([wall, top]);
    let ring = |u: f64| poly.iter().map(|&[v, z]| [u, v, z]).collect();
    orient(loft_points(vec![ring(u0), ring(u1)]))
}

/// A finger scoop from `u0` to `u1` along a wall whose face is at `v = face`, in its own frame: a
/// concave fillet between the wall and the floor.
fn scoop_at(u0: f64, u1: f64, face: f64, units: u32) -> Mesh {
    let r = SCOOP_R.min(0.75 * (inside_top(units) - CAVITY_FLOOR));
    let block = cuboid(u0, face - r, u1, face + 0.6, CAVITY_FLOOR - 0.1, CAVITY_FLOOR + r);
    let n = 48;
    let ring = |u: f64| -> Vec<[f64; 3]> {
        (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                [u, face - r + r * a.cos(), CAVITY_FLOOR + r + r * a.sin()]
            })
            .collect()
    };
    let rod = orient(loft_points(vec![ring(u0 - 1.0), ring(u1 + 1.0)]));
    mesh(&subtract(&solid(&block), &rod))
}

/// Every tab and scoop of a bin as a solid in the bin's frame (`off` moves the footprint's
/// mm onto it). An end on a corner reaches into the wall it meets (the outer walls' trim cuts it
/// back), one at a divider to the divider's middle, and a free end stops square. On a divider's
/// rounded parts (its `joints`, see [`layout`]) an end stops where the rounding starts: short of a
/// free end's round, and on the outside of a bend where the arc begins.
///
/// Scoops that overlap or touch along one wall are built as one, so they join without seams;
/// scoops on walls that meet in a corner are unioned, giving one continuous scoop round it (the
/// two quarter-rounds mitre along the corner's diagonal). Tabs over scoops are unioned too: a
/// scoop is solid down to the floor, so the union's only overhang is the tab's 45° underside.
fn wall_items(fp: &Footprint, inside: &Inside, units: u32, off: [f64; 2], joints: &[Joint]) -> Vec<Mesh> {
    let t = DIVIDER_T / 2.0;
    // On the outside of a bend: how far short of the other wall's line an end there stops.
    let bend_out = |it: &WallItem, u: f64| {
        let normal = match it.facing {
            Facing::Front => [0.0, -1.0],
            Facing::Back => [0.0, 1.0],
            Facing::Left => [-1.0, 0.0],
            Facing::Right => [1.0, 0.0],
        };
        let k = if it.facing.axis() == Axis::X { 1 } else { 0 };
        joints.iter().find_map(|j| match *j {
            Joint::Bend { c, q, ri, .. } => {
                let line = c[k] - q[k] * (ri + t);
                let other = c[1 - k] - q[1 - k] * (ri + t);
                ((it.at - line).abs() < 1e-6 && (u - other).abs() < 1e-6 && normal[k] == -q[k]).then_some(ri + t)
            }
            Joint::Tip { .. } => None,
        })
    };
    let walls = inside.walls(fp);
    let mut out = Vec::new();
    for kind in ItemKind::ALL {
        let items = match kind {
            ItemKind::Tab => inside.tabs.clone(),
            ItemKind::Scoop => merged(&inside.scoops),
        };
        for it in &items {
            let run = walls.iter().find(|r| {
                r.facing == it.facing && (r.at - it.at).abs() < 1e-6 && it.from >= r.from - 1e-6 && it.to <= r.to + 1e-6
            });
            let outer = run.is_none_or(|r| r.outer);
            let reach = |u: f64| match run.and_then(|r| r.stop_at(u)) {
                Some(StopKind::Corner) => 1.0,
                Some(StopKind::Open) => BIN_CLEARANCE / 2.0 + WALL,
                Some(StopKind::Divider) => bend_out(it, u).map_or(t, |back| -back),
                Some(StopKind::Free) => -t,
                None => 0.0,
            };
            let face = if outer { BIN_CLEARANCE / 2.0 + WALL } else { DIVIDER_T / 2.0 };
            let a = it.point(it.from - reach(it.from), face);
            let b = it.point(it.to + reach(it.to), face);
            let [ua, v] = unturn(it.facing, [a[0] + off[0], a[1] + off[1]]);
            let [ub, _] = unturn(it.facing, [b[0] + off[0], b[1] + off[1]]);
            let (u0, u1) = (ua.min(ub), ua.max(ub));
            let m = match kind {
                ItemKind::Tab => tab_at(u0, u1, v, units),
                ItemKind::Scoop => scoop_at(u0, u1, v, units),
            };
            out.push(turned(m, it.facing));
        }
    }
    out
}

/// Items on the same wall line that overlap or touch, joined into one run each.
fn merged(items: &[WallItem]) -> Vec<WallItem> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| {
        (a.facing as u8, a.at, a.from).partial_cmp(&(b.facing as u8, b.at, b.from)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out: Vec<WallItem> = Vec::new();
    for it in sorted {
        match out.last_mut() {
            Some(o) if o.facing == it.facing && (o.at - it.at).abs() < 1e-6 && it.from <= o.to + 1e-6 => {
                o.to = o.to.max(it.to)
            }
            _ => out.push(it),
        }
    }
    out
}

/// A bin with its insides: dividers, label tabs and finger scoops, all ending below the
/// stacking lip. A bin under `INSIDE_MIN_UNITS` tall is built plain.
///
/// `ext` grows it past its whole cells by that many mm on each side (left, front, right, back):
/// the walls, cavity and lip move out by exactly that much, and each partial cell under the
/// extension gets its own foot, the standard foot profile inset from the partial cell like a whole
/// cell's, so it seats in a spacerless frame's partial pockets (rimmed, open at the wall, or cut
/// straight through at a corner) and nests in the lip of an extended bin below. Insides span the
/// whole footprint, extensions included. The origin stays at the centre of the whole cells.
pub fn bin_ext_with(gx: u32, gy: u32, units: u32, ext: [f64; 4], inside: &Inside) -> Mesh {
    build(gx, gy, units, ext, &[EdgeProfile::Straight; 4], &[], inside, Print::FILLET, false)
}

/// A shaped bin: a `gx` × `gy` box of cells with the `off` cells ([column, row] from its
/// front-left whole cell) turned off, otherwise like [`bin_ext_with`]. Its outer walls, cavity and
/// stacking lip follow the outline (outside corners rounded, inside corners square), each cell
/// that is on gets a foot, and tabs and scoops go on the walls they are placed on. Extensions grow the cells along that side that are on. The origin is the centre of the
/// whole box of cells.
pub fn bin_shape_with(gx: u32, gy: u32, units: u32, ext: [f64; 4], off: &[[i32; 2]], inside: &Inside) -> Mesh {
    build(gx, gy, units, ext, &[EdgeProfile::Straight; 4], off, inside, Print::FILLET, false)
}

/// A bin like [`bin_shape_with`] whose extended sides may float (`edges`, left, front, right,
/// back): a floating side has no feet in its partial cells, and its underside rises from the
/// body's bottom at the last whole cell's grid line along the profile to the outer face (capped
/// 4 mm under the top), with the cavity's floor raised to follow it 1.2 mm above. Dividers, tabs
/// and scoops are trimmed to the underside. Straight sides, and sides that aren't extended, are
/// built as before.
#[allow(clippy::too_many_arguments)]
pub fn bin_edges_with(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
) -> Mesh {
    build(gx, gy, units, ext, edges, off, inside, Print::FILLET, false)
}

/// [`bin_edges_with`] with fillets of radius `fillet` (0 for none) in its inside corners: where
/// dividers meet each other and the walls, along the floor's edges, and (keeping the wall's
/// thickness) at a shaped bin's inside corners, whose outside corner is rounded `fillet` less the
/// wall. Fillets shrink to fit narrow compartments; over a floating side they are trimmed to the
/// underside with everything else.
#[allow(clippy::too_many_arguments)]
pub fn bin_filleted(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Mesh {
    build(gx, gy, units, ext, edges, off, inside, fillet, false)
}

/// A bin like [`bin_filleted`] with its tabs and scoops but without its divider walls or their
/// fillets (the walls still decide where tabs and scoops end): for a preview that draws dividers
/// itself.
#[allow(clippy::too_many_arguments)]
pub fn bin_shape_items(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
) -> Mesh {
    build_with(gx, gy, units, ext, edges, off, inside, fillet, false, false)
}

/// Builds a bin; `general` takes the shaped-bin path even for a rectangle (for tests).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
    general: bool,
) -> Mesh {
    build_with(gx, gy, units, ext, edges, off, inside, fillet, general, true)
}

/// [`build`], leaving the divider walls and their fillets out unless `with_walls`.
#[allow(clippy::too_many_arguments)]
fn build_with(
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    edges: &[EdgeProfile; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
    general: bool,
    with_walls: bool,
) -> Mesh {
    let fillet = if fillet >= FILLET_MIN { fillet } else { 0.0 };
    let (gx, gy, units) = (gx.max(1), gy.max(1), units.max(1));
    let ext = ext.map(|e| e.max(0.0));
    let (hw, hd) = (gx as f64 * PITCH / 2.0, gy as f64 * PITCH / 2.0);
    // Built about the whole footprint's centre `c`, then moved so the whole cells are centred.
    let f = footprint(gx, gy, ext);
    let c = [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0];
    let floating = Floating::sides(ext, edges, units, [-hw - c[0], -hd - c[1], hw - c[0], hd - c[1]]);
    // A side whose underside rises is built from the outline, rounded where it comes in.
    let rising: Vec<Floating> = Floating::sides(ext, edges, units, [-hw - c[0], -hd - c[1], hw - c[0], hd - c[1]])
        .into_iter()
        .filter(Floating::rises)
        .collect();
    let shaped = general || !off.is_empty() || !rising.is_empty();
    let (w, d) = (f[2] - f[0] - BIN_CLEARANCE, f[3] - f[1] - BIN_CLEARANCE);
    let top = units as f64 * UNIT;
    let lip = top + LIP;
    let body = loft([0.0, 0.0], &[inset(FOOT_H, w, d, BIN_RADIUS, 0.0), inset(lip, w, d, BIN_RADIUS, 0.0)]);
    // Columns and rows of cells: whole ones, then any partial ones at either end.
    let bands = |n: u32, h: f64, lo: f64, hi: f64, c: f64| {
        let mut out = Vec::new();
        if lo > 0.0 {
            out.push((-h - lo - c, -h - c));
        }
        out.extend((0..n).map(|i| (-h + i as f64 * PITCH - c, -h + (i + 1) as f64 * PITCH - c)));
        if hi > 0.0 {
            out.push((h - c, h + hi - c));
        }
        out
    };
    let cols = bands(gx, hw, ext[0], ext[2], c[0]);
    let rows = bands(gy, hd, ext[1], ext[3], c[1]);
    let fp = Footprint::new(gx as i32, gy as i32, ext, off);
    let floats = |k: usize| floating.iter().any(|f| f.side == k);
    // Partial cells under a floating side get no foot.
    let (nc, nr) = (cols.len(), rows.len());
    let footless = |i: usize, j: usize| {
        (floats(0) && i == 0) || (floats(2) && i == nc - 1) || (floats(1) && j == 0) || (floats(3) && j == nr - 1)
    };
    let feet = Mesh::concat(
        rows.iter()
            .enumerate()
            .flat_map(|(j, &r)| cols.iter().enumerate().map(move |(i, &c)| (i, j, c, r)))
            .filter(|&(i, j, _, _)| fp.cell(i as i64, j as i64) && !footless(i, j))
            .map(|(_, _, c, r)| (c, r))
            .filter(|((a, b), (e, f))| (b - a).min(f - e) >= EXT_FOOT_MIN - 1e-9)
            .map(|((a, b), (e, f))| {
                let (fw, fd) = (b - a - BIN_CLEARANCE, f - e - BIN_CLEARANCE);
                let ring = |z: f64, i: f64| inset(z, fw, fd, BIN_RADIUS, i);
                loft(
                    [(a + b) / 2.0, (e + f) / 2.0],
                    &[ring(0.0, 2.95), ring(0.8, 2.15), ring(2.6, 2.15), ring(FOOT_H, 0.0), ring(FOOT_H + 0.6, 0.0)],
                )
            }),
    );
    // A shaped bin's outline: its cells' outline pulled in by the clearance, about `c`.
    let pulled = shaped.then(|| {
        let half = BIN_CLEARANCE / 2.0;
        let corner = [f[0] - c[0], f[1] - c[1]];
        let poly: Vec<[f64; 2]> = fp.outline().iter().map(|p| [p[0] + corner[0], p[1] + corner[1]]).collect();
        let n = poly.len();
        // Each corner moves in along both edges' inward normals.
        let pulled: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                let (p, v, q) = (poly[(k + n - 1) % n], poly[k], poly[(k + 1) % n]);
                let sign = |x: f64| {
                    if x > 1e-9 {
                        1.0
                    } else if x < -1e-9 {
                        -1.0
                    } else {
                        0.0
                    }
                };
                let d1 = [sign(v[0] - p[0]), sign(v[1] - p[1])];
                let d2 = [sign(q[0] - v[0]), sign(q[1] - v[1])];
                [v[0] + half * (-d1[1] - d2[1]), v[1] + half * (d1[0] + d2[0])]
            })
            .collect();
        pulled
    });
    let notch = (fillet > 0.0).then_some((fillet - WALL).max(0.0));
    let outline = pulled.as_ref().map(|p| Outline::new(p, BIN_RADIUS, notch));
    let envelope = pulled.as_ref().map(|p| Envelope { poly: p, r: BIN_RADIUS, fillet: notch, sides: &rising });
    let body = match (&outline, &envelope) {
        (_, Some(e)) if !rising.is_empty() => e.loft(&[(FOOT_H, 0.0), (lip, 0.0)], 0.0),
        (Some(o), _) => o.loft(&[(FOOT_H, 0.0), (lip, 0.0)]),
        _ => body,
    };
    let mut s = union(&solid(&body), &feet);
    // Cavity: walls, a 45° support chamfer under the lip, then the lip's 0.7 / 1.8 / 1.9 mm
    // profile, leaving a 0.5 mm rim; the last ring overshoots the top so the cut is clean.
    let floor = CAVITY_FLOOR;
    let walls_from = (top - 1.9).max(floor + 0.2);
    // The floor's edge rounds into the walls along a quarter circle.
    let rf = fillet.min(walls_from - floor - 0.2);
    let mut prof = Vec::new();
    if rf >= FILLET_MIN {
        let n = 4;
        for i in 0..n {
            let g = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
            prof.push((floor + rf - rf * g.cos(), WALL + rf - rf * g.sin()));
        }
        prof.push((floor + rf, WALL));
    } else {
        prof.push((floor, WALL));
    }
    prof.extend([(walls_from, WALL), (top, 3.1), (top + 0.7, 2.4), (top + 2.5, 2.4), (lip, 0.5), (lip + 1.0, -0.5)]);
    let cavity = match &outline {
        Some(o) => o.loft(&prof),
        None => {
            let rings: Vec<Ring> = prof.iter().map(|&(z, i)| Ring { z, ..inset(z, w, d, BIN_RADIUS, i) }).collect();
            loft([0.0, 0.0], &rings)
        }
    };
    // Over a floating side the cavity's floor rises with the underside, and its walls keep their
    // thickness round the corners the underside rounds.
    let reach = hw.max(hd) + 60.0;
    let mut cavity = rising.iter().filter_map(|f| f.floor_cut(reach)).fold(solid(&cavity), |m, cut| subtract(&m, &cut));
    if let Some(e) = envelope.as_ref().filter(|_| !rising.is_empty()) {
        let keep =
            e.loft(&[(EDGE_BASE - 0.5, KEEP_INSET), (top - 2.5, KEEP_INSET), (top, -1.5), (lip + 2.0, -1.5)], 0.0);
        cavity = compute_boolean(&cavity, &solid(&keep), OpType::Intersect).expect("cavity round the corners");
    }
    s = compute_boolean(&s, &cavity, OpType::Subtract).expect("subtract cavity");
    let plain = if with_walls {
        inside.is_plain()
    } else {
        inside.tabs.is_empty() && inside.scoops.is_empty() && inside.pockets.is_empty()
    };
    if units < INSIDE_MIN_UNITS || plain {
        return mesh(&s).translate([c[0], c[1], 0.0]);
    }
    let mut parts: Option<Manifold> = None;
    let mut add = |m: Manifold| {
        parts = Some(match parts.take() {
            None => m,
            Some(p) => compute_boolean(&p, &m, OpType::Add).expect("union insides"),
        })
    };
    if with_walls {
        let l = layout(gx, gy, units, ext, off, inside, fillet);
        let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
        let o = [f[0] - c[0], f[1] - c[1]];
        for ((wall, r), &rf) in l.walls.iter().zip(&l.rects).zip(&l.rfs) {
            let rect = [r[0] + o[0], r[1] + o[1], r[2] + o[0], r[3] + o[1]];
            if rf >= FILLET_MIN {
                add(solid(&filleted_divider(rect, wall.d.axis, rf, z0, z1)));
            } else {
                add(solid(&cuboid(rect[0], rect[1], rect[2], rect[3], z0, z1)));
            }
        }
        for &(p, q, r) in &l.corners {
            add(solid(&corner_fillet([p[0] + o[0], p[1] + o[1]], q, r, z0, z1)));
        }
        for m in l.joints.iter().flat_map(|j| j.moved(o).solids(z0, z1, true)) {
            add(solid(&m));
        }
    }
    let joints =
        if inside.dividers.is_empty() { Vec::new() } else { layout(gx, gy, units, ext, off, inside, fillet).joints };
    for m in wall_items(&fp, inside, units, [f[0] - c[0], f[1] - c[1]], &joints) {
        add(solid(&m));
    }
    // A bin with pockets is filled solid to just under its lip; the pockets are cut into it below.
    if !inside.pockets.is_empty() {
        add(solid(&cuboid(f[0] - c[0], f[1] - c[1], f[2] - c[0], f[3] - c[1], floor - 0.1, inside_top(units))));
    }
    if let Some(parts) = parts {
        // Trimmed inside the walls and, over a floating side, inside its underside.
        let clip = match (&outline, &envelope) {
            (_, Some(e)) if !rising.is_empty() => {
                e.loft(&[(floor - 0.5, CLIP_INSET), (inside_top(units) + 0.5, CLIP_INSET)], 0.0)
            }
            (Some(o), _) => o.loft(&[(floor - 0.5, CLIP_INSET), (inside_top(units) + 0.5, CLIP_INSET)]),
            _ => loft(
                [0.0, 0.0],
                &[
                    inset(floor - 0.5, w, d, BIN_RADIUS, CLIP_INSET),
                    inset(inside_top(units) + 0.5, w, d, BIN_RADIUS, CLIP_INSET),
                ],
            ),
        };
        let parts = compute_boolean(&parts, &solid(&clip), OpType::Intersect).expect("trim insides");
        s = compute_boolean(&s, &parts, OpType::Add).expect("add insides");
    }
    if let Some(cuts) = pocket_cuts(inside, units, [f[0] - c[0], f[1] - c[1]]) {
        // Only ever the fill: the walls, floor and any risen underside keep their thickness.
        let cuts = compute_boolean(&cuts, &cavity, OpType::Intersect).expect("trim pockets");
        s = compute_boolean(&s, &cuts, OpType::Subtract).expect("cut pockets");
    }
    mesh(&s).translate([c[0], c[1], 0.0])
}

/// A ring counter-clockwise.
fn ccw(r: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = r.len();
    let a: f64 = (0..n).map(|i| r[i][0] * r[(i + 1) % n][1] - r[(i + 1) % n][0] * r[i][1]).sum();
    if a < 0.0 { r.iter().rev().copied().collect() } else { r.to_vec() }
}

/// A straight prism over a ring that may be concave, moved by `o`.
fn ring_prism(r: &[[f64; 2]], o: [f64; 2], z0: f64, z1: f64) -> Mesh {
    let r = ccw(r);
    let at = |z: f64| r.iter().map(|p| [p[0] + o[0], p[1] + o[1], z]).collect();
    loft_poly(vec![at(z0), at(z1)])
}

/// What a bin's pockets cut, footprint moved by `o`: each tool's outline grown by its clearance
/// from its floor up past the fill (islands left standing), and its finger holes from theirs,
/// up to `FINGER_EXTRA` deeper. None without pockets, or in a bin too short for insides.
fn pocket_cuts(inside: &Inside, units: u32, o: [f64; 2]) -> Option<Manifold> {
    if inside.pockets.is_empty() || units < INSIDE_MIN_UNITS {
        return None;
    }
    let mut all: Option<Manifold> = None;
    let mut add = |m: Manifold| {
        all = Some(match all.take() {
            None => m,
            Some(a) => compute_boolean(&a, &m, OpType::Add).expect("union pockets"),
        })
    };
    for p in &inside.pockets {
        let [top, floor, finger] = p.levels(units);
        for shape in p.cut() {
            let Some((outer, holes)) = shape.split_first() else { continue };
            let mut m = solid(&ring_prism(outer, o, floor, top + 1.0));
            for h in holes {
                m = subtract(&m, &ring_prism(h, o, floor - 1.0, top + 2.0));
            }
            add(m);
        }
        for r in p.finger_rings() {
            add(solid(&ring_prism(&r, o, finger, top + 1.0)));
        }
    }
    all
}
