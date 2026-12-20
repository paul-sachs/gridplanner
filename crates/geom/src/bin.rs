//! Rectangular bins aimed at gridfinity-rebuilt dimensions, with optional dividers, a label tab
//! and a finger scoop inside, optionally extended by exact millimetres into the partial cells of a
//! spacerless frame's padding.

use boolmesh::prelude::{Manifold, OpType, compute_boolean};
use gridplanner_core::{Axis, DIVIDER_T, INSIDE_DROP, INSIDE_MIN_UNITS, Inside, LIP, PITCH, UNIT};

use crate::Mesh;
use crate::shape::{Ring, cuboid, inset, loft, loft_points, mesh, orient, solid, subtract, union};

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
/// How far the label tab reaches out from the back wall, and the thickness of its front edge;
/// below that its underside slopes back to the wall at 45° so it prints without supports.
pub const TAB_DEPTH: f64 = 14.0;
const TAB_EDGE: f64 = 1.2;
/// The finger scoop's radius, at most; shorter bins get a smaller one.
pub const SCOOP_R: f64 = 12.0;
/// Insides reach this far into the outer walls (from the grid edge), so they fuse with them.
const WALL_REACH: f64 = BIN_CLEARANCE / 2.0 + 0.7;
/// Insides are trimmed to the bin's outline inset this far, so nothing pokes through the walls'
/// rounded corners.
const CLIP_INSET: f64 = 0.6;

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
    if units < INSIDE_MIN_UNITS {
        return Vec::new();
    }
    let f = footprint(gx, gy, ext);
    let span = [f[2] - f[0], f[3] - f[1]];
    let (z0, z1) = (CAVITY_FLOOR - 0.1, inside_top(units));
    let t = DIVIDER_T / 2.0;
    inside
        .dividers
        .iter()
        .map(|d| {
            let k = if d.axis == Axis::X { 0 } else { 1 };
            let run = [d.from.max(WALL_REACH), d.to.min(span[k] - WALL_REACH)];
            let [x0, x1, y0, y1] = match d.axis {
                Axis::X => [run[0], run[1], d.at - t, d.at + t],
                Axis::Y => [d.at - t, d.at + t, run[0], run[1]],
            };
            [x0 + f[0], y0 + f[1], z0, x1 + f[0], y1 + f[1], z1]
        })
        .collect()
}

/// The cells a bin covers, partial cells included, [x0, y0, x1, y1] mm about its whole cells'
/// centre.
fn footprint(gx: u32, gy: u32, ext: [f64; 4]) -> [f64; 4] {
    let (hw, hd) = (gx.max(1) as f64 * PITCH / 2.0, gy.max(1) as f64 * PITCH / 2.0);
    let ext = ext.map(|e| e.max(0.0));
    [-hw - ext[0], -hd - ext[1], hw + ext[2], hd + ext[3]]
}

/// The label tab: a ledge along the back wall, flat on top, with a 45° underside.
fn tab(w: f64, d: f64, units: u32) -> Mesh {
    let top = inside_top(units);
    let wall = d / 2.0 - WALL + 0.6;
    let front = d / 2.0 - WALL - TAB_DEPTH;
    let under = top - TAB_EDGE;
    // The underside meets the wall (or the floor, in a short bin) going back at 45°.
    let reach = wall - front;
    let mut poly = vec![[front, top], [front, under]];
    if under - reach >= CAVITY_FLOOR {
        poly.push([wall, under - reach]);
    } else {
        poly.push([front + (under - CAVITY_FLOOR), CAVITY_FLOOR - 0.1]);
        poly.push([wall, CAVITY_FLOOR - 0.1]);
    }
    poly.push([wall, top]);
    let x = w / 2.0;
    let ring = |x: f64| poly.iter().map(|&[y, z]| [x, y, z]).collect();
    orient(loft_points(vec![ring(-x), ring(x)]))
}

/// The finger scoop: a concave fillet between the front wall and the floor.
fn scoop(w: f64, d: f64, units: u32) -> Manifold {
    let r = SCOOP_R.min(0.75 * (inside_top(units) - CAVITY_FLOOR));
    let wall = -(d / 2.0 - WALL);
    let x = w / 2.0;
    let block = cuboid(-x, wall - 0.6, x, wall + r, CAVITY_FLOOR - 0.1, CAVITY_FLOOR + r);
    let n = 48;
    let ring = |x: f64| -> Vec<[f64; 3]> {
        (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                [x, wall + r + r * a.cos(), CAVITY_FLOOR + r + r * a.sin()]
            })
            .collect()
    };
    let rod = orient(loft_points(vec![ring(-x - 1.0), ring(x + 1.0)]));
    subtract(&solid(&block), &rod)
}

/// A bin with its insides: dividers, a label tab and a finger scoop, all ending below the
/// stacking lip. A bin under `INSIDE_MIN_UNITS` tall is built plain.
///
/// `ext` grows it past its whole cells by that many mm on each side (left, front, right, back):
/// the walls, cavity and lip move out by exactly that much, and each partial cell under the
/// extension gets its own foot, the standard foot profile inset from the partial cell like a whole
/// cell's, so it seats in a spacerless frame's partial pockets (rimmed, open at the wall, or cut
/// straight through at a corner) and nests in the lip of an extended bin below. Insides span the
/// whole footprint, extensions included. The origin stays at the centre of the whole cells.
pub fn bin_ext_with(gx: u32, gy: u32, units: u32, ext: [f64; 4], inside: &Inside) -> Mesh {
    let (gx, gy, units) = (gx.max(1), gy.max(1), units.max(1));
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
    let feet = Mesh::concat(
        rows.iter()
            .flat_map(|&r| cols.iter().map(move |&c| (c, r)))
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
    let mut s = union(&solid(&body), &feet);
    // Cavity: walls, a 45° support chamfer under the lip, then the lip's 0.7 / 1.8 / 1.9 mm
    // profile, leaving a 0.5 mm rim; the last ring overshoots the top so the cut is clean.
    let floor = CAVITY_FLOOR;
    let cav = |z: f64, i: f64| Ring { z, ..inset(z, w, d, BIN_RADIUS, i) };
    let cavity = loft(
        [0.0, 0.0],
        &[
            cav(floor, WALL),
            cav((top - 1.9).max(floor + 0.2), WALL),
            cav(top, 3.1),
            cav(top + 0.7, 2.4),
            cav(top + 2.5, 2.4),
            cav(lip, 0.5),
            cav(lip + 1.0, -0.5),
        ],
    );
    s = subtract(&s, &cavity);
    if units < INSIDE_MIN_UNITS || inside.is_plain() {
        return mesh(&s).translate([c[0], c[1], 0.0]);
    }
    let mut parts: Option<Manifold> = None;
    let mut add = |m: Manifold| {
        parts = Some(match parts.take() {
            None => m,
            Some(p) => compute_boolean(&p, &m, OpType::Add).expect("union insides"),
        })
    };
    for [x0, y0, z0, x1, y1, z1] in divider_boxes_ext(gx, gy, units, ext, inside) {
        add(solid(&cuboid(x0 - c[0], y0 - c[1], x1 - c[0], y1 - c[1], z0, z1)));
    }
    if inside.label {
        add(solid(&tab(w, d, units)));
    }
    if inside.scoop {
        add(scoop(w, d, units));
    }
    if let Some(parts) = parts {
        let clip = loft(
            [0.0, 0.0],
            &[
                inset(floor - 0.5, w, d, BIN_RADIUS, CLIP_INSET),
                inset(inside_top(units) + 0.5, w, d, BIN_RADIUS, CLIP_INSET),
            ],
        );
        let parts = compute_boolean(&parts, &solid(&clip), OpType::Intersect).expect("trim insides");
        s = compute_boolean(&s, &parts, OpType::Add).expect("add insides");
    }
    mesh(&s).translate([c[0], c[1], 0.0])
}
