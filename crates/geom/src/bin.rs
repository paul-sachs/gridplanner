//! Rectangular bins aimed at gridfinity-rebuilt dimensions, with optional dividers, label tabs
//! and finger scoops inside, optionally extended by exact millimetres into the partial cells of a
//! spacerless frame's padding.

use boolmesh::prelude::{Manifold, OpType, compute_boolean};
use gridplanner_core::{
    Axis, DIVIDER_T, Divider, EDGE_BASE, EdgeProfile, Facing, Footprint, INSIDE_DROP, INSIDE_MIN_UNITS, Inside,
    ItemKind, LIP, PITCH, Print, StopKind, UNIT,
};

use crate::Mesh;
use crate::edge::{EDGE_FLOOR, Floating, clip_boxes};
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
    if units < INSIDE_MIN_UNITS {
        return Vec::new();
    }
    let f = footprint(gx, gy, ext);
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    walls(gx, gy, ext, off, inside)
        .iter()
        .map(|w| {
            let [x0, y0, x1, y1] = w.rect();
            [x0 + f[0], y0 + f[1], z0, x1 + f[0], y1 + f[1], z1]
        })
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
    let boxes = divider_boxes_shape(gx, gy, units, ext, off, inside);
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
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    fillet_corners(gx, gy, units, ext, off, inside, fillet)
        .into_iter()
        .map(|(p, q, r)| corner_fillet(p, q, r, z0, z1))
        .collect()
}

/// Where [`divider_fillets`] puts its fillets: each corner's point (about the whole cells'
/// centre), the quadrant it opens to (±1, ±1) and its radius.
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
    let f = footprint(gx, gy, ext);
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
            (r >= FILLET_MIN).then_some(([p[0] + f[0], p[1] + f[1]], q, r))
        })
        .collect()
}

/// The fillets a bin's dividers get, for drawing over [`divider_boxes_edges`]'s boxes: the
/// upright ones of [`divider_fillets`] and each divider again with its foot flared into the floor,
/// as one mesh of overlapping solids in the same frame. Over a floating side, as there, upright
/// fillets stand on the underside and dividers lose their flare, so nothing shows under the
/// overhang.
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
    if units < INSIDE_MIN_UNITS || fillet < FILLET_MIN || inside.dividers.is_empty() {
        return Mesh::default();
    }
    let f = footprint(gx, gy, ext);
    let fp = Footprint::new(gx.max(1) as i32, gy.max(1) as i32, ext.map(|e| e.max(0.0)), off);
    let (hw, hd) = (gx.max(1) as f64 * PITCH / 2.0, gy.max(1) as f64 * PITCH / 2.0);
    let sides: Vec<Floating> = Floating::sides(ext.map(|e| e.max(0.0)), edges, units.max(1), [-hw, -hd, hw, hd])
        .into_iter()
        .filter(|s| s.under.iter().any(|p| p[1] > 1e-6))
        .collect();
    // For each rising side: the axis across it, the u of a coordinate, and where the overhang's
    // floor begins.
    let across = |s: &Floating| {
        let axis = if s.side.is_multiple_of(2) { 0 } else { 1 };
        let sign = if s.side < 2 { -1.0 } else { 1.0 };
        (axis, sign)
    };
    let walls = walls(gx, gy, ext, off, inside);
    let rfs = floor_fillets(&fp, &walls, fillet);
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    let flares = walls.iter().zip(rfs).filter(|(_, rf)| *rf >= FILLET_MIN).filter_map(|(w, rf)| {
        let [x0, y0, x1, y1] = w.rect();
        let mut r = [x0 + f[0], y0 + f[1], x1 + f[0], y1 + f[1]];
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
    let corners = fillet_corners(gx, gy, units, ext, off, inside, fillet).into_iter().filter_map(|(p, q, r)| {
        let mut bottom = z0;
        for s in &sides {
            let (axis, sign) = across(s);
            let u = [p[axis] - q[axis] * FILLET_BACK, p[axis] + q[axis] * r].map(|v| sign * (v - s.line));
            let u = u[0].max(u[1]);
            if u > -EDGE_FLOOR {
                bottom = bottom.max(EDGE_BASE + s.rise_at(u));
            }
        }
        (bottom < z1 - 0.1).then(|| corner_fillet(p, q, r, bottom, z1))
    });
    Mesh::concat(flares.chain(corners))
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
/// back), one at a divider to the divider's middle, and a free end stops square.
fn wall_items(fp: &Footprint, inside: &Inside, units: u32, off: [f64; 2]) -> Vec<Mesh> {
    let walls = inside.walls(fp);
    let mut out = Vec::new();
    for kind in ItemKind::ALL {
        for it in inside.items(kind) {
            let run = walls.iter().find(|r| {
                r.facing == it.facing && (r.at - it.at).abs() < 1e-6 && it.from >= r.from - 1e-6 && it.to <= r.to + 1e-6
            });
            let outer = run.is_none_or(|r| r.outer);
            let reach = |u: f64| match run.and_then(|r| r.stop_at(u)) {
                Some(StopKind::Corner) => 1.0,
                Some(StopKind::Open) => BIN_CLEARANCE / 2.0 + WALL,
                Some(StopKind::Divider) => DIVIDER_T / 2.0,
                Some(StopKind::Free) | None => 0.0,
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
    let shaped = general || !off.is_empty();
    let ext = ext.map(|e| e.max(0.0));
    let (hw, hd) = (gx as f64 * PITCH / 2.0, gy as f64 * PITCH / 2.0);
    // Built about the whole footprint's centre `c`, then moved so the whole cells are centred.
    let f = footprint(gx, gy, ext);
    let c = [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0];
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
    let floating = Floating::sides(ext, edges, units, [-hw - c[0], -hd - c[1], hw - c[0], hd - c[1]]);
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
    let outline = shaped.then(|| {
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
        Outline::new(&pulled, BIN_RADIUS, (fillet > 0.0).then_some((fillet - WALL).max(0.0)))
    });
    let body = match &outline {
        Some(o) => o.loft(&[(FOOT_H, 0.0), (lip, 0.0)]),
        None => body,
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
    // Over a floating side the cavity's floor rises with the underside, and the underside is cut
    // last, trimming anything inside that reaches below it.
    let reach = hw.max(hd) + 60.0;
    let cavity = floating.iter().filter_map(|f| f.floor_cut(reach)).fold(solid(&cavity), |m, cut| subtract(&m, &cut));
    s = compute_boolean(&s, &cavity, OpType::Subtract).expect("subtract cavity");
    let under = |s: Manifold| floating.iter().filter_map(|f| f.under_cut(reach)).fold(s, |m, cut| subtract(&m, &cut));
    let plain = if with_walls { inside.is_plain() } else { inside.tabs.is_empty() && inside.scoops.is_empty() };
    if units < INSIDE_MIN_UNITS || plain {
        return mesh(&under(s)).translate([c[0], c[1], 0.0]);
    }
    let mut parts: Option<Manifold> = None;
    let mut add = |m: Manifold| {
        parts = Some(match parts.take() {
            None => m,
            Some(p) => compute_boolean(&p, &m, OpType::Add).expect("union insides"),
        })
    };
    if with_walls {
        let walls = walls(gx, gy, ext, off, inside);
        let rfs = floor_fillets(&fp, &walls, fillet);
        let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
        for (wall, rf) in walls.iter().zip(rfs) {
            let [x0, y0, x1, y1] = wall.rect();
            let rect = [x0 + f[0] - c[0], y0 + f[1] - c[1], x1 + f[0] - c[0], y1 + f[1] - c[1]];
            if rf >= FILLET_MIN {
                add(solid(&filleted_divider(rect, wall.d.axis, rf, z0, z1)));
            } else {
                add(solid(&cuboid(rect[0], rect[1], rect[2], rect[3], z0, z1)));
            }
        }
        for m in divider_fillets(gx, gy, units, ext, off, inside, fillet) {
            add(solid(&m.translate([-c[0], -c[1], 0.0])));
        }
    }
    for m in wall_items(&fp, inside, units, [f[0] - c[0], f[1] - c[1]]) {
        add(solid(&m));
    }
    if let Some(parts) = parts {
        let clip = match &outline {
            Some(o) => o.loft(&[(floor - 0.5, CLIP_INSET), (inside_top(units) + 0.5, CLIP_INSET)]),
            None => loft(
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
    mesh(&under(s)).translate([c[0], c[1], 0.0])
}
