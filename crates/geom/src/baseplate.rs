//! Spacerless baseplate pieces as KrissGrab's Spacerless generator makes them: a plain frame of
//! the 0.7 / 1.8 / 2.15 mm profile cut flat at 4.2 mm, padded out to the drawer walls with partial
//! cells, tapered filament-pin holes on the grid lines that cross each seam, and a column/row label
//! in each piece's back-left cell.

use gridplanner_core::{BASEPLATE_H, Edge, GridLayout, PITCH, Piece, Pins};

use crate::Mesh;
use crate::shape::{Ring, cuboid, inset, loft, loft_points, mesh, prism, solid, subtract, union};

const PLATE_RADIUS: f64 = 4.0;
/// Height of a pin hole's axis above the drawer floor: inside the wall arms' straight section
/// (4.3 mm wide from 0.7 to 2.5 mm up).
pub const PIN_Z: f64 = 2.1;
/// The 45° countersink at each hole's mouth.
pub const PIN_CHAMFER: f64 = 0.6;
/// Padding narrower than this is left open at the drawer wall, without a rim.
pub const RIM_MIN: f64 = 11.0;
/// How far an opening reaches past an open side, so no wall is left there.
const OPEN_REACH: f64 = 10.0;
/// The label plate: 0.4 mm thick and 20 mm deep across its cell, with the digits cut through.
const LABEL_T: f64 = 0.4;
const LABEL_D: f64 = 20.0;

/// The cell profile as (height, inset from the opening's outline), bottom to top.
const PROFILE: [(f64, f64); 6] =
    [(-1.0, 2.85), (0.0, 2.85), (0.7, 2.15), (2.5, 2.15), (BASEPLATE_H, 0.45), (BASEPLATE_H + 1.0, 0.45)];

/// One opening through a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    /// [x0, y0, x1, y1] in drawer coordinates.
    pub rect: [f64; 4],
    /// Left, front, right, back sides left open (no wall) because they meet the drawer across
    /// padding narrower than `RIM_MIN`.
    pub open: [bool; 4],
    /// A corner of padding with a narrow side: cut straight through, no walls of its own.
    pub bare: bool,
}

impl Opening {
    /// The outline its profile is inset from: past the plate on open sides.
    fn reach(&self) -> [f64; 4] {
        let o = self.open.map(|o| if o { OPEN_REACH } else { 0.0 });
        let [x0, y0, x1, y1] = self.rect;
        [x0 - o[0], y0 - o[1], x1 + o[2], y1 + o[3]]
    }

    /// A loft of the opening's profile rings, inset from `outline`.
    fn loft(&self, outline: [f64; 4], profile: &[(f64, f64)]) -> Mesh {
        let [x0, y0, x1, y1] = outline;
        let (w, d) = (x1 - x0, y1 - y0);
        let rings: Vec<Ring> = profile
            .iter()
            .map(|&(z, i)| if self.bare { inset(z, w, d, 0.0, 0.0) } else { inset(z, w, d, PLATE_RADIUS, i) })
            .collect();
        loft([(x0 + x1) / 2.0, (y0 + y1) / 2.0], &rings)
    }

    fn cutter(&self) -> Mesh {
        if self.bare {
            let [x0, y0, x1, y1] = self.reach();
            return cuboid(x0, y0, x1, y1, -1.0, BASEPLATE_H + 1.0);
        }
        self.loft(self.reach(), &PROFILE)
    }
}

/// Every opening through a piece: its whole cells, and the partial cells filling its padding.
/// Padding of `RIM_MIN` or more gets a rim at the drawer wall; narrower padding is open there,
/// and a corner where either padding is narrow is cut straight through.
pub fn openings(grid: &GridLayout, p: &Piece) -> Vec<Opening> {
    let pad = grid.padding();
    // Bands along one axis: (from, to, which padding side or None for a cell).
    let bands = |lo: f64, hi: f64, cells: [i32; 2], g0: f64, side_lo: usize, side_hi: usize, edges: [Edge; 2]| {
        let mut out = Vec::new();
        if edges[0] == Edge::Drawer && pad[side_lo] > 1e-6 {
            out.push((lo, g0 + cells[0] as f64 * PITCH, Some(side_lo)));
        }
        for c in cells[0]..cells[1] {
            out.push((g0 + c as f64 * PITCH, g0 + (c + 1) as f64 * PITCH, None));
        }
        if edges[1] == Edge::Drawer && pad[side_hi] > 1e-6 {
            out.push((g0 + cells[1] as f64 * PITCH, hi, Some(side_hi)));
        }
        out
    };
    let xs = bands(p.rect[0], p.rect[2], p.cols, grid.grid[0], 0, 2, [p.edges[0], p.edges[2]]);
    let ys = bands(p.rect[1], p.rect[3], p.rows, grid.grid[1], 1, 3, [p.edges[1], p.edges[3]]);
    let mut out = Vec::new();
    for &(y0, y1, ys) in &ys {
        for &(x0, x1, xs) in &xs {
            let mut open = [false; 4];
            for side in [xs, ys].into_iter().flatten() {
                open[side] = pad[side] < RIM_MIN;
            }
            let bare = xs.is_some() && ys.is_some() && open.iter().any(|o| *o);
            out.push(Opening { rect: [x0, y0, x1, y1], open, bare });
        }
    }
    out
}

/// The piece's label, KrissGrab's "column/row" counted from the back-left, as seven-segment
/// digits cut through a thin plate across its back-left whole cell.
fn label(grid: &GridLayout, p: &Piece, text: &str) -> Mesh {
    let o = grid.cell_origin(p.cols[0], p.rows[1] - 1);
    let c = [o[0] + PITCH / 2.0, o[1] + PITCH / 2.0];
    let plate = solid(&cuboid(o[0], c[1] - LABEL_D / 2.0, o[0] + PITCH, c[1] + LABEL_D / 2.0, 0.0, LABEL_T));
    mesh(&subtract(&plate, &Mesh::concat(glyphs(text, c))))
}

/// Seven-segment glyphs for digits and '/', centred on `c`, as convex prisms through the label.
fn glyphs(text: &str, c: [f64; 2]) -> Vec<Mesh> {
    const W: f64 = 0.7715;
    const FLAT: f64 = 1.6715;
    const TIP: f64 = 2.7;
    const SLASH_GAP: f64 = 11.167;
    const ADVANCE: f64 = 8.6;
    let (a, b) = text.split_once('/').unwrap_or((text, ""));
    let mut at: Vec<(char, f64)> = Vec::new();
    for (i, ch) in a.chars().rev().enumerate() {
        at.push((ch, -SLASH_GAP - ADVANCE * i as f64));
    }
    at.push(('/', 0.0));
    for (i, ch) in b.chars().enumerate() {
        at.push((ch, SLASH_GAP + ADVANCE * i as f64));
    }
    let reach = at.iter().map(|(_, x)| x.abs() + 4.3).fold(0.0, f64::max);
    let k = (17.0 / reach).min(1.0);
    let seg = |cx: f64, cy: f64, along_x: bool| -> Vec<[f64; 2]> {
        let pts = [[-TIP, 0.0], [-FLAT, -W], [FLAT, -W], [TIP, 0.0], [FLAT, W], [-FLAT, W]];
        pts.iter().map(|&[u, v]| if along_x { [cx + u, cy + v] } else { [cx - v, cy + u] }).collect()
    };
    let mut out = Vec::new();
    for (ch, x) in at {
        let polys: Vec<Vec<[f64; 2]>> = if ch == '/' {
            vec![vec![
                [-2.491, -6.166],
                [-1.198, -5.024],
                [2.628, 4.446],
                [2.491, 6.166],
                [1.198, 5.024],
                [-2.628, -4.446],
            ]]
        } else {
            // a b c d e f g
            let on: [bool; 7] = match ch {
                '0' => [true, true, true, true, true, true, false],
                '1' => [false, true, true, false, false, false, false],
                '2' => [true, true, false, true, true, false, true],
                '3' => [true, true, true, true, false, false, true],
                '4' => [false, true, true, false, false, true, true],
                '5' => [true, false, true, true, false, true, true],
                '6' => [true, false, true, true, true, true, true],
                '7' => [true, true, true, false, false, false, false],
                '8' => [true; 7],
                '9' => [true, true, true, true, false, true, true],
                _ => [false; 7],
            };
            // KrissGrab's '1' is a single stroke down the digit's middle.
            let right = if ch == '1' { 0.0 } else { 3.5 };
            let segs = [
                seg(0.0, 7.0, true),
                seg(right, 3.5, false),
                seg(right, -3.5, false),
                seg(0.0, -7.0, true),
                seg(-3.5, -3.5, false),
                seg(-3.5, 3.5, false),
                seg(0.0, 0.0, true),
            ];
            segs.into_iter().zip(on).filter(|(_, on)| *on).map(|(s, _)| s).collect()
        };
        for poly in polys {
            let pts: Vec<[f64; 2]> = poly.iter().map(|&[u, v]| [c[0] + (x + u) * k, c[1] + v * k]).collect();
            out.push(prism(&pts, -1.0, LABEL_T + 1.0));
        }
    }
    out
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
/// positions along it. As in KrissGrab's tiles, every grid line strictly inside the seam gets one;
/// the seam's ends (a grid edge or another seam) get none.
pub fn pin_positions(grid: &GridLayout, p: &Piece) -> [Vec<f64>; 4] {
    let mut out: [Vec<f64>; 4] = Default::default();
    for (k, side_pins) in out.iter_mut().enumerate() {
        if p.edges[k] != Edge::Seam {
            continue;
        }
        // Along a left/right seam pins sit on row lines; along front/back seams on column lines.
        let (span, origin) = if k % 2 == 0 { (p.rows, grid.grid[1]) } else { (p.cols, grid.grid[0]) };
        for line in span[0] + 1..span[1] {
            side_pins.push(origin + line as f64 * PITCH);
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

/// One baseplate piece in drawer coordinates (z = 0 on the drawer floor), labelled `label`.
pub fn piece(grid: &GridLayout, p: &Piece, pins: &Pins, label: &str) -> Mesh {
    piece_with(grid, p, pins, true, label)
}

pub(crate) fn piece_with(grid: &GridLayout, p: &Piece, pins: &Pins, with_holes: bool, text: &str) -> Mesh {
    let [x0, y0, x1, y1] = p.rect;
    let [px0, py0, px1, py1] = grid.plate;
    // The whole plate's outline rounds the drawer corners.
    let (w, d) = (px1 - px0, py1 - py0);
    let outline = loft(
        [(px0 + px1) / 2.0, (py0 + py1) / 2.0],
        &[inset(-1.0, w, d, PLATE_RADIUS, 0.0), inset(BASEPLATE_H + 1.0, w, d, PLATE_RADIUS, 0.0)],
    );
    let body = boolmesh::prelude::compute_boolean(
        &solid(&cuboid(x0, y0, x1, y1, 0.0, BASEPLATE_H)),
        &solid(&outline),
        boolmesh::prelude::OpType::Intersect,
    )
    .expect("piece outline");
    let mut cut: Vec<Mesh> = openings(grid, p).iter().map(Opening::cutter).collect();
    if with_holes {
        cut.extend(holes(grid, p, pins));
    }
    let frame = subtract(&body, &Mesh::concat(cut));
    if text.is_empty() { mesh(&frame) } else { mesh(&union(&frame, &label(grid, p, text))) }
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

/// A cheap preview of one piece for the 3D view, without booleans: `frame` is every opening's
/// walls and the piece's outer faces, with open padding drawn open at the drawer wall (only the
/// cell walls run through to the edge); `label` is the piece's label plate with its digits cut
/// through (empty for no label).
pub struct PiecePreview {
    pub frame: Mesh,
    pub label: Mesh,
}

pub fn piece_preview(grid: &GridLayout, p: &Piece, text: &str) -> PiecePreview {
    let open = openings(grid, p);
    let mut parts = Vec::new();
    for o in &open {
        // The walls of its cutter (open at top and bottom, facing into the opening), trimmed to
        // the piece: on an open side they run out past the edge and are cut off there.
        let mut m = if o.bare {
            let [x0, y0, x1, y1] = o.reach();
            prism(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], 0.0, BASEPLATE_H)
        } else {
            o.loft(o.reach(), &PROFILE[1..5])
        };
        let caps = 2 * (m.pos.len() - 2) / 4;
        let caps = if o.bare { 2 * 4 } else { caps };
        m.tri.truncate(m.tri.len() - caps);
        for t in &mut m.tri {
            t.swap(1, 2);
        }
        parts.push(crate::mesh::clip_xy(&m, p.rect));
    }
    for k in 0..4 {
        parts.push(edge_face(p, &open, k));
    }
    let label = if text.is_empty() { Mesh::default() } else { label(grid, p, text) };
    PiecePreview { frame: Mesh::concat(parts), label }
}

/// The material of one outer side of a piece (left, front, right, back), facing out: the whole
/// side, less the openings that run out through it.
fn edge_face(p: &Piece, open: &[Opening], k: usize) -> Mesh {
    let face = p.rect[k];
    // Along a left/right side the face runs in y, along front/back in x.
    let (a0, a1) = if k.is_multiple_of(2) { (p.rect[1], p.rect[3]) } else { (p.rect[0], p.rect[2]) };
    let mut cuts: Vec<(f64, f64, bool)> = open
        .iter()
        .filter(|o| o.open[k] && (o.rect[k] - face).abs() < 1e-6)
        .map(|o| if k.is_multiple_of(2) { (o.rect[1], o.rect[3], o.bare) } else { (o.rect[0], o.rect[2], o.bare) })
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Solid stretches at height z, from one end of the side to the other.
    let solid_at = |i: f64| -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        let mut at = a0;
        for &(c0, c1, bare) in &cuts {
            let i = if bare { 0.0 } else { i };
            out.push([at, (c0 + i).max(at)]);
            at = c1 - i;
        }
        out.push([at, a1]);
        out
    };
    let mut m = Mesh::default();
    let pt = |u: f64, z: f64| if k.is_multiple_of(2) { [face, u, z] } else { [u, face, z] };
    let levels: Vec<(f64, f64)> =
        if cuts.is_empty() { vec![(0.0, 0.0), (BASEPLATE_H, 0.0)] } else { PROFILE[1..5].to_vec() };
    // Faces on the right and back wind one way to face out, left and front the other.
    let flip = k == 0 || k == 3;
    for w in levels.windows(2) {
        let (lo, hi) = (solid_at(w[0].1), solid_at(w[1].1));
        for (b, t) in lo.iter().zip(&hi) {
            if b[1] - b[0] < 1e-9 && t[1] - t[0] < 1e-9 {
                continue;
            }
            let o = m.pos.len();
            m.pos.extend([pt(b[0], w[0].0), pt(b[1], w[0].0), pt(t[1], w[1].0), pt(t[0], w[1].0)]);
            if flip {
                m.tri.extend([[o, o + 2, o + 1], [o, o + 3, o + 2]]);
            } else {
                m.tri.extend([[o, o + 1, o + 2], [o, o + 2, o + 3]]);
            }
        }
    }
    m
}
