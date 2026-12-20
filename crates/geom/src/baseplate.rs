//! Spacerless baseplate pieces: the standard 0.7 / 1.8 / 2.15 mm profile on a straight skirt,
//! padded out to the drawer walls, with jigsaw joints in floor strips along each seam.

use gridplanner_core::{BASEPLATE_H, Edge, GridLayout, PITCH, PROFILE_H, Piece, SKIRT_H, Seam};

use crate::Mesh;
use crate::shape::{cuboid, cylinder, inset, loft, mesh, solid, subtract, union};

/// Thickness of the floor strips that carry the joints (bins rest 0.45 mm above them).
pub const FLOOR_H: f64 = 1.6;
/// Width of a floor strip on each side of a seam.
pub const STRIP_W: f64 = 14.0;
const PLATE_RADIUS: f64 = 4.0;
/// Width of the flat ridge left on top of the walls between cells.
const RIDGE_TOP: f64 = 0.1;
/// Material kept beside the grid's outer cells before a padding trough starts.
const PAD_RIDGE: f64 = 1.2;
/// Outer wall along the drawer.
const PAD_WALL: f64 = 2.0;
/// Narrower padding stays solid.
const PAD_HOLLOW_MIN: f64 = PAD_WALL + PAD_RIDGE + 1.6;
const KNOB_CLEAR: f64 = 0.2;

/// The opening one cell cuts through the plate, centred on the cell.
fn cell_cutter(c: [f64; 2]) -> Mesh {
    let f = |z: f64, i: f64| inset(z, PITCH, PITCH, PLATE_RADIUS, i);
    let z0 = SKIRT_H;
    loft(
        c,
        &[
            f(-1.0, 2.85),
            f(z0, 2.85),
            f(z0 + 0.7, 2.15),
            f(z0 + 2.5, 2.15),
            f(z0 + PROFILE_H - RIDGE_TOP, RIDGE_TOP),
            f(BASEPLATE_H + 1.0, RIDGE_TOP),
        ],
    )
}

/// A joint knob (or, grown by the clearance, its socket) in seam coordinates: `u` across the
/// seam into the neighbour, `v` along it.
fn knob(grow: f64, z0: f64, z1: f64, at: impl Fn(f64, f64) -> [f64; 2]) -> Vec<Mesh> {
    let neck_w = 2.5 + grow;
    let (u0, u1) = (if grow > 0.0 { -1.0 } else { -2.0 }, 4.5 + grow);
    let q = [at(u0, -neck_w), at(u1, -neck_w), at(u1, neck_w), at(u0, neck_w)];
    let (lo, hi) = (
        [q.iter().map(|p| p[0]).fold(f64::MAX, f64::min), q.iter().map(|p| p[1]).fold(f64::MAX, f64::min)],
        [q.iter().map(|p| p[0]).fold(f64::MIN, f64::max), q.iter().map(|p| p[1]).fold(f64::MIN, f64::max)],
    );
    vec![cuboid(lo[0], lo[1], hi[0], hi[1], z0, z1), cylinder(at(6.5, 0.0), 3.5 + grow, z0, z1)]
}

/// One baseplate piece in drawer coordinates (z = 0 on the drawer floor).
pub fn piece(grid: &GridLayout, p: &Piece) -> Mesh {
    let [x0, y0, x1, y1] = p.rect;
    let top = BASEPLATE_H;
    let mut s = solid(&cuboid(x0, y0, x1, y1, 0.0, top));

    // Cell openings and the padding trough, all disjoint, cut in one pass.
    let mut cut: Vec<Mesh> = Vec::new();
    for cx in p.cols[0]..p.cols[1] {
        for cy in p.rows[0]..p.rows[1] {
            let o = grid.cell_origin(cx, cy);
            cut.push(cell_cutter([o[0] + PITCH / 2.0, o[1] + PITCH / 2.0]));
        }
    }
    let g0 = grid.cell_origin(p.cols[0], p.rows[0]);
    let g1 = grid.cell_origin(p.cols[1], p.rows[1]);
    let grid_edge = [g0[0], g0[1], g1[0], g1[1]];
    let mut outer = [0.0; 4];
    let mut keep = [0.0; 4];
    for k in 0..4 {
        let sign = if k < 2 { 1.0 } else { -1.0 };
        let pad = (grid_edge[k] - p.rect[k]) * sign;
        match p.edges[k] {
            Edge::Seam(_) => {
                outer[k] = p.rect[k] - sign;
                keep[k] = p.rect[k] - 5.0 * sign;
            }
            Edge::Drawer => {
                outer[k] = if pad >= PAD_HOLLOW_MIN { p.rect[k] + PAD_WALL * sign } else { grid_edge[k] };
                keep[k] = grid_edge[k] - PAD_RIDGE * sign;
            }
        }
    }
    let has_cells = p.cols[1] > p.cols[0] && p.rows[1] > p.rows[0];
    let pads_hollow = (0..4).any(|k| p.edges[k] == Edge::Drawer && outer[k] != grid_edge[k]);
    if has_cells && pads_hollow {
        let trough = subtract(
            &solid(&cuboid(outer[0], outer[1], outer[2], outer[3], FLOOR_H, top + 1.0)),
            &cuboid(keep[0], keep[1], keep[2], keep[3], FLOOR_H - 1.0, top + 2.0),
        );
        let t = mesh(&trough);
        if !t.tri.is_empty() {
            cut.push(t);
        }
    }
    if !cut.is_empty() {
        s = subtract(&s, &Mesh::concat(cut));
    }

    // Floor strips along every seam, with knobs on male sides and sockets in female ones.
    let mut sockets = Vec::new();
    for k in 0..4 {
        let Edge::Seam(kind) = p.edges[k] else { continue };
        let strip = match k {
            0 => cuboid(x0, y0, (x0 + STRIP_W).min(x1), y1, 0.0, FLOOR_H),
            1 => cuboid(x0, y0, x1, (y0 + STRIP_W).min(y1), 0.0, FLOOR_H),
            2 => cuboid((x1 - STRIP_W).max(x0), y0, x1, y1, 0.0, FLOOR_H),
            _ => cuboid(x0, (y1 - STRIP_W).max(y0), x1, y1, 0.0, FLOOR_H),
        };
        s = union(&s, &strip);
        let along = if k % 2 == 0 { p.rows } else { p.cols };
        for cell in along[0]..along[1] {
            let o = grid.cell_origin(if k % 2 == 0 { 0 } else { cell }, if k % 2 == 0 { cell } else { 0 });
            let v0 = if k % 2 == 0 { o[1] } else { o[0] } + PITCH / 2.0;
            let seam = p.rect[k];
            // Unit vector pointing out of this piece across the seam.
            let out = if k < 2 { -1.0 } else { 1.0 };
            let at = move |u: f64, v: f64| {
                if k % 2 == 0 { [seam + out * u, v0 + v] } else { [v0 + v, seam + out * u] }
            };
            match kind {
                Seam::Male => {
                    let parts = knob(0.0, 0.0, FLOOR_H, at);
                    let k = union(&solid(&parts[0]), &parts[1]);
                    s = union(&s, &mesh(&k));
                }
                Seam::Female => {
                    // A socket faces into this piece: flip u.
                    let inward = move |u: f64, v: f64| at(-u, v);
                    let parts = knob(KNOB_CLEAR, -1.0, FLOOR_H + 0.3, inward);
                    sockets.push(mesh(&union(&solid(&parts[0]), &parts[1])));
                }
            }
        }
    }
    if !sockets.is_empty() {
        s = subtract(&s, &Mesh::concat(sockets));
    }
    mesh(&s)
}

/// The inside walls of one cell's opening (open at both ends, facing inward), for drawing a
/// cheap preview of the baseplate: no booleans.
pub fn pocket_walls(c: [f64; 2]) -> Mesh {
    let f = |z: f64, i: f64| inset(z, PITCH, PITCH, PLATE_RADIUS, i);
    let z0 = SKIRT_H;
    let mut m = loft(
        c,
        &[f(0.0, 2.85), f(z0, 2.85), f(z0 + 0.7, 2.15), f(z0 + 2.5, 2.15), f(BASEPLATE_H - RIDGE_TOP, RIDGE_TOP)],
    );
    let caps = 2 * (m.pos.len() - 2) / 5;
    m.tri.truncate(m.tri.len() - caps);
    for t in &mut m.tri {
        t.swap(1, 2);
    }
    m
}
