//! Where the grid sits in the drawer, and how the baseplate splits into printable pieces.

use crate::{Drawer, FIT_GAP, PITCH};

/// The grid inside a drawer: whole cells, centred, with the leftover absorbed by padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub cols: i32,
    pub rows: i32,
    /// The baseplate's outline in drawer coordinates: [x0, y0, x1, y1] mm.
    pub plate: [f64; 4],
    /// The grid's outline in drawer coordinates: [x0, y0, x1, y1] mm.
    pub grid: [f64; 4],
}

impl GridLayout {
    pub fn new(d: &Drawer) -> GridLayout {
        let fit = |len: f64| {
            let plate = (len - FIT_GAP).max(0.0);
            let cells = (plate / PITCH + 1e-9).floor() as i32;
            let x0 = (len - plate) / 2.0;
            let g0 = x0 + (plate - cells as f64 * PITCH) / 2.0;
            (cells, x0, x0 + plate, g0, g0 + cells as f64 * PITCH)
        };
        let (cols, px0, px1, gx0, gx1) = fit(d.width);
        let (rows, py0, py1, gy0, gy1) = fit(d.depth);
        GridLayout { cols, rows, plate: [px0, py0, px1, py1], grid: [gx0, gy0, gx1, gy1] }
    }

    /// Padding the plate adds beyond the grid on each side: [left, front, right, back] mm.
    pub fn padding(&self) -> [f64; 4] {
        let [px0, py0, px1, py1] = self.plate;
        let [gx0, gy0, gx1, gy1] = self.grid;
        [gx0 - px0, gy0 - py0, px1 - gx1, py1 - gy1]
    }

    /// Drawer coordinates of a cell's minimum corner.
    pub fn cell_origin(&self, x: i32, y: i32) -> [f64; 2] {
        [self.grid[0] + x as f64 * PITCH, self.grid[1] + y as f64 * PITCH]
    }
}

/// What a piece's side meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The drawer wall.
    Drawer,
    /// Another piece. `Male` sides carry the joint knobs, `Female` sides the sockets.
    Seam(Seam),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seam {
    Male,
    Female,
}

/// One printable baseplate piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Column and row of the piece in the split, from the front-left.
    pub index: [usize; 2],
    /// Outline in drawer coordinates: [x0, y0, x1, y1] mm, without joint knobs.
    pub rect: [f64; 4],
    /// The cells it holds: columns cols[0]..cols[1], rows rows[0]..rows[1].
    pub cols: [i32; 2],
    pub rows: [i32; 2],
    /// Left, front, right, back.
    pub edges: [Edge; 4],
}

impl Piece {
    pub fn size(&self) -> [f64; 2] {
        [self.rect[2] - self.rect[0], self.rect[3] - self.rect[1]]
    }

    /// Footprint on the bed, including knobs sticking out of male sides.
    pub fn print_size(&self) -> [f64; 2] {
        let [w, d] = self.size();
        let reach = |e: Edge| if e == Edge::Seam(Seam::Male) { KNOB_REACH } else { 0.0 };
        [w + reach(self.edges[0]) + reach(self.edges[2]), d + reach(self.edges[1]) + reach(self.edges[3])]
    }

    pub fn name(&self) -> String {
        format!("baseplate-{}{}", (b'A' + self.index[1] as u8) as char, self.index[0] + 1)
    }
}

/// How far a joint knob reaches past its seam, in mm.
pub const KNOB_REACH: f64 = 10.0;

/// The baseplate split into pieces that fit the printer.
#[derive(Clone, Debug, PartialEq)]
pub struct PlateLayout {
    pub grid: GridLayout,
    pub pieces: Vec<Piece>,
    /// Whether every piece fits the bed (false only for beds smaller than one cell plus padding).
    pub fits: bool,
}

impl PlateLayout {
    pub fn new(d: &Drawer) -> PlateLayout {
        let grid = GridLayout::new(d);
        let usable = d.printer.usable();
        let try_caps = |cap_x: f64, cap_y: f64| {
            let xs = split_axis(grid.cols, grid.plate[0], grid.plate[2], grid.grid[0], cap_x);
            let ys = split_axis(grid.rows, grid.plate[1], grid.plate[3], grid.grid[1], cap_y);
            (xs, ys)
        };
        let a = try_caps(usable[0], usable[1]);
        let b = try_caps(usable[1], usable[0]);
        let count = |(x, y): &(Split, Split)| {
            (x.cuts.len() + 1) * (y.cuts.len() + 1) + if x.fits && y.fits { 0 } else { 10_000 }
        };
        let (xs, ys) = if count(&b) < count(&a) { b } else { a };
        let mut pieces = Vec::new();
        let xb = bounds(&xs, grid.cols);
        let yb = bounds(&ys, grid.rows);
        for (iy, &(r0, r1)) in yb.iter().enumerate() {
            for (ix, &(c0, c1)) in xb.iter().enumerate() {
                let x0 = if ix == 0 { grid.plate[0] } else { grid.grid[0] + c0 as f64 * PITCH };
                let x1 = if ix + 1 == xb.len() { grid.plate[2] } else { grid.grid[0] + c1 as f64 * PITCH };
                let y0 = if iy == 0 { grid.plate[1] } else { grid.grid[1] + r0 as f64 * PITCH };
                let y1 = if iy + 1 == yb.len() { grid.plate[3] } else { grid.grid[1] + r1 as f64 * PITCH };
                let side = |first: bool, low: bool| match (first, low) {
                    (true, _) => Edge::Drawer,
                    (false, true) => Edge::Seam(Seam::Female),
                    (false, false) => Edge::Seam(Seam::Male),
                };
                let edges = [
                    side(ix == 0, true),
                    side(iy == 0, true),
                    side(ix + 1 == xb.len(), false),
                    side(iy + 1 == yb.len(), false),
                ];
                pieces.push(Piece { index: [ix, iy], rect: [x0, y0, x1, y1], cols: [c0, c1], rows: [r0, r1], edges });
            }
        }
        let fits = pieces.iter().all(|p| fits_bed(p.print_size(), usable));
        PlateLayout { grid, pieces, fits }
    }
}

fn fits_bed(size: [f64; 2], bed: [f64; 2]) -> bool {
    let e = 1e-6;
    (size[0] <= bed[0] + e && size[1] <= bed[1] + e) || (size[0] <= bed[1] + e && size[1] <= bed[0] + e)
}

struct Split {
    /// Cell indices where one piece ends and the next begins.
    cuts: Vec<i32>,
    fits: bool,
}

fn bounds(s: &Split, cells: i32) -> Vec<(i32, i32)> {
    let mut edges = vec![0];
    edges.extend(&s.cuts);
    edges.push(cells);
    edges.windows(2).map(|w| (w[0], w[1])).collect()
}

/// Splits one axis into as few pieces as fit `cap`, balancing their widths. Every piece but the
/// last grows by a knob's reach on its far side.
fn split_axis(cells: i32, p0: f64, p1: f64, g0: f64, cap: f64) -> Split {
    let n = cells.max(0) as usize;
    let edge = |i: usize| {
        if i == 0 {
            p0
        } else if i == n {
            p1
        } else {
            g0 + i as f64 * PITCH
        }
    };
    let width = |a: usize, b: usize| edge(b) - edge(a) + if b < n { KNOB_REACH } else { 0.0 };
    if n <= 1 {
        return Split { cuts: vec![], fits: width(0, n) <= cap + 1e-6 };
    }
    for k in 1..=n {
        // best[j][i]: the smallest worst width covering cells 0..i with j pieces, and the last cut.
        let mut best = vec![vec![(f64::INFINITY, 0usize); n + 1]; k + 1];
        best[0][0] = (0.0, 0);
        for j in 1..=k {
            for i in j..=n {
                for c in (j - 1)..i {
                    let prev = best[j - 1][c].0;
                    if !prev.is_finite() {
                        continue;
                    }
                    let w = prev.max(width(c, i));
                    if w < best[j][i].0 {
                        best[j][i] = (w, c);
                    }
                }
            }
        }
        if best[k][n].0 <= cap + 1e-6 || k == n {
            let mut cuts = Vec::new();
            let mut i = n;
            for j in (1..=k).rev() {
                let c = best[j][i].1;
                if c > 0 {
                    cuts.push(c as i32);
                }
                i = c;
            }
            cuts.reverse();
            return Split { cuts, fits: best[k][n].0 <= cap + 1e-6 };
        }
    }
    unreachable!()
}
