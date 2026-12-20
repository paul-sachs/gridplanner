//! Spacerless baseplate pieces: a plain frame of the standard 0.7 / 1.8 / 2.15 mm profile,
//! padded out to the drawer walls, with tapered filament-pin holes across every seam.

use gridplanner_core::{BASEPLATE_H, Edge, GridLayout, PITCH, Piece, Pins};

use crate::Mesh;
use crate::shape::{cuboid, inset, loft, loft_points, mesh, solid, subtract};

const PLATE_RADIUS: f64 = 4.0;
/// Width of the flat ridge left on top of the walls between cells.
const RIDGE_TOP: f64 = 0.1;
/// Height of a pin hole's axis above the drawer floor, as in KrissGrab's pin test plates: inside
/// the wall arms' straight section (4.3 mm wide from 0.7 to 2.5 mm up).
pub const PIN_Z: f64 = 2.1;
/// The 45° countersink at each hole's mouth, as in KrissGrab's pin test plates.
pub const PIN_CHAMFER: f64 = 0.6;
/// Padding narrower than this beside the grid can't hold a pin hole at the grid's edge.
const PIN_EDGE_MIN: f64 = 2.5;

/// The opening one cell cuts through the plate, centred on the cell.
fn cell_cutter(c: [f64; 2]) -> Mesh {
    let f = |z: f64, i: f64| inset(z, PITCH, PITCH, PLATE_RADIUS, i);
    loft(
        c,
        &[
            f(-1.0, 2.85),
            f(0.0, 2.85),
            f(0.7, 2.15),
            f(2.5, 2.15),
            f(BASEPLATE_H - RIDGE_TOP, RIDGE_TOP),
            f(BASEPLATE_H + 1.0, RIDGE_TOP),
        ],
    )
}

/// A tapered hole into a piece from its face at `face`, going `dir` (±1) along x (`along_x`)
/// or y, centred on `v` across and `PIN_Z` up: a 0.6 mm 45° countersink down to `mouth`, then
/// narrowing to `end` at `depth` from the face. It starts 1 mm outside the face for a clean cut.
pub(crate) fn pin_hole(pins: &Pins, along_x: bool, face: f64, dir: f64, v: f64) -> Mesh {
    let n = 32;
    let ring = |depth: f64, r: f64| -> Vec<[f64; 3]> {
        let u = face + dir * depth;
        (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                let (s, c) = (r * a.sin(), r * a.cos());
                if along_x { [u, v + c, PIN_Z + s] } else { [v + s, u, PIN_Z + c] }
            })
            .collect()
    };
    let rm = pins.mouth / 2.0;
    let mut m = loft_points(vec![
        ring(-1.0, rm + PIN_CHAMFER + 1.0),
        ring(0.0, rm + PIN_CHAMFER),
        ring(PIN_CHAMFER, rm),
        ring(pins.depth, pins.end / 2.0),
    ]);
    // Which way the rings wind depends on the axis and direction: turn it outward.
    if crate::check(&m).volume_mm3 < 0.0 {
        for t in &mut m.tri {
            t.swap(1, 2);
        }
    }
    m
}

/// Where pins cross each seam of a piece: for each side (left, front, right, back), the
/// positions along it. Every grid line inside the seam gets one, plus the seam's ends where the
/// drawer-side padding is wide enough to hold the hole.
pub fn pin_positions(grid: &GridLayout, p: &Piece) -> [Vec<f64>; 4] {
    let pad = grid.padding();
    let mut out: [Vec<f64>; 4] = Default::default();
    for (k, side_pins) in out.iter_mut().enumerate() {
        if p.edges[k] != Edge::Seam {
            continue;
        }
        // Along a left/right seam pins sit on row lines; along front/back seams on column lines.
        let (span, lo_side, hi_side, origin, cells) =
            if k % 2 == 0 { (p.rows, 1, 3, grid.grid[1], grid.rows) } else { (p.cols, 0, 2, grid.grid[0], grid.cols) };
        for line in span[0]..=span[1] {
            let at_lo = line == span[0];
            let at_hi = line == span[1];
            let ok = if at_lo || at_hi {
                let side = if at_lo { lo_side } else { hi_side };
                let grid_edge = if at_lo { line == 0 } else { line == cells };
                p.edges[side] == Edge::Drawer && grid_edge && pad[side] >= PIN_EDGE_MIN
            } else {
                true
            };
            if ok {
                side_pins.push(origin + line as f64 * PITCH);
            }
        }
    }
    out
}

/// The holes cut into one piece.
fn holes(grid: &GridLayout, p: &Piece, pins: &Pins) -> Vec<Mesh> {
    let mut out = Vec::new();
    for (k, along) in pin_positions(grid, p).iter().enumerate() {
        let inward = if k < 2 { 1.0 } else { -1.0 };
        for &v in along {
            out.push(pin_hole(pins, k % 2 == 0, p.rect[k], inward, v));
        }
    }
    out
}

/// One baseplate piece in drawer coordinates (z = 0 on the drawer floor).
pub fn piece(grid: &GridLayout, p: &Piece, pins: &Pins) -> Mesh {
    piece_with(grid, p, pins, true)
}

pub(crate) fn piece_with(grid: &GridLayout, p: &Piece, pins: &Pins, with_holes: bool) -> Mesh {
    let [x0, y0, x1, y1] = p.rect;
    let s = solid(&cuboid(x0, y0, x1, y1, 0.0, BASEPLATE_H));
    let mut cut: Vec<Mesh> = Vec::new();
    for cx in p.cols[0]..p.cols[1] {
        for cy in p.rows[0]..p.rows[1] {
            let o = grid.cell_origin(cx, cy);
            cut.push(cell_cutter([o[0] + PITCH / 2.0, o[1] + PITCH / 2.0]));
        }
    }
    if with_holes {
        cut.extend(holes(grid, p, pins));
    }
    if cut.is_empty() { mesh(&s) } else { mesh(&subtract(&s, &Mesh::concat(cut))) }
}

/// A short bar with five tapered holes whose mouths step 2.15, 2.20, … 2.35 mm (ending at the
/// plan's narrow end), to find which mouth grips your filament best before printing a whole plate.
pub fn pin_fit_test(pins: &Pins) -> (Mesh, Vec<f64>) {
    let mouths: Vec<f64> = (0..5).map(|i| pins.mouth - 0.10 + 0.05 * i as f64).collect();
    let (w, d) = (5.0 * 8.0 + 4.0, pins.depth + 3.0);
    let s = solid(&cuboid(0.0, 0.0, w, d, 0.0, BASEPLATE_H));
    let cut: Vec<Mesh> = mouths
        .iter()
        .enumerate()
        .map(|(i, &m)| pin_hole(&Pins { mouth: m, ..*pins }, false, 0.0, 1.0, 6.0 + 8.0 * i as f64))
        .collect();
    (mesh(&subtract(&s, &Mesh::concat(cut))), mouths)
}

/// The inside walls of one cell's opening (open at both ends, facing inward), for drawing a
/// cheap preview of the baseplate: no booleans.
pub fn pocket_walls(c: [f64; 2]) -> Mesh {
    let f = |z: f64, i: f64| inset(z, PITCH, PITCH, PLATE_RADIUS, i);
    let mut m = loft(c, &[f(0.0, 2.85), f(0.7, 2.15), f(2.5, 2.15), f(BASEPLATE_H - RIDGE_TOP, RIDGE_TOP)]);
    let caps = 2 * (m.pos.len() - 2) / 4;
    m.tri.truncate(m.tri.len() - caps);
    for t in &mut m.tri {
        t.swap(1, 2);
    }
    m
}
