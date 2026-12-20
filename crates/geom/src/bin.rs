//! Plain rectangular bins aimed at gridfinity-rebuilt dimensions.

use gridplanner_core::{LIP, PITCH, UNIT};

use crate::Mesh;
use crate::shape::{Ring, inset, loft, mesh, solid, subtract, union};

/// Each bin is this much smaller than its cells, in total per axis.
pub const BIN_CLEARANCE: f64 = 0.5;
/// Outer corner radius.
pub const BIN_RADIUS: f64 = 3.75;
/// The standard foot: 0.8 mm 45° chamfer, 1.8 mm straight, 2.15 mm 45° chamfer.
pub const FOOT_H: f64 = 4.75;
const WALL: f64 = 1.2;
const FLOOR: f64 = 1.2;

/// A bin `gx` × `gy` cells and `units` × 7 mm tall, with a stacking lip and an open cavity.
/// Its feet stand on z = 0, centred on the origin.
pub fn bin(gx: u32, gy: u32, units: u32) -> Mesh {
    let (gx, gy, units) = (gx.max(1), gy.max(1), units.max(1));
    let (w, d) = (gx as f64 * PITCH - BIN_CLEARANCE, gy as f64 * PITCH - BIN_CLEARANCE);
    let top = units as f64 * UNIT;
    let lip = top + LIP;
    let body = loft([0.0, 0.0], &[inset(FOOT_H, w, d, BIN_RADIUS, 0.0), inset(lip, w, d, BIN_RADIUS, 0.0)]);
    let foot_w = PITCH - BIN_CLEARANCE;
    let feet = Mesh::concat((0..gx).flat_map(|ix| (0..gy).map(move |iy| (ix, iy))).map(|(ix, iy)| {
        let c =
            [(ix as f64 + 0.5) * PITCH - gx as f64 * PITCH / 2.0, (iy as f64 + 0.5) * PITCH - gy as f64 * PITCH / 2.0];
        let f = |z: f64, i: f64| inset(z, foot_w, foot_w, BIN_RADIUS, i);
        loft(c, &[f(0.0, 2.95), f(0.8, 2.15), f(2.6, 2.15), f(FOOT_H, 0.0), f(FOOT_H + 0.6, 0.0)])
    }));
    let mut s = union(&solid(&body), &feet);
    // Cavity: walls, a 45° support chamfer under the lip, then the lip's 0.7 / 1.8 / 1.9 mm
    // profile, leaving a 0.5 mm rim; the last ring overshoots the top so the cut is clean.
    let floor = FOOT_H + FLOOR;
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
    mesh(&s)
}
