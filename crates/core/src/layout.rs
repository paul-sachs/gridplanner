//! Where the grid sits in the drawer, and how the baseplate splits into printable pieces.

use crate::{Drawer, PITCH, Pad};

/// The narrowest padding a bin may extend into, in mm (KrissGrab's extensions start at 1 mm).
pub const EXT_MIN: f64 = 1.0;

/// The grid inside a drawer: whole cells, with the leftover absorbed by padding on the sides the
/// drawer's `pad` picks.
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
        let fit = |len: f64, pad: Pad| {
            let plate = (len - 2.0 * d.wall_gap).max(0.0);
            let cells = (plate / PITCH + 1e-9).floor() as i32;
            let x0 = (len - plate) / 2.0;
            let left = plate - cells as f64 * PITCH;
            let g0 = x0
                + match pad {
                    Pad::Even => left / 2.0,
                    Pad::Start => left,
                    Pad::End => 0.0,
                };
            (cells, x0, x0 + plate, g0, g0 + cells as f64 * PITCH)
        };
        let (cols, px0, px1, gx0, gx1) = fit(d.width, d.pad[0]);
        let (rows, py0, py1, gy0, gy1) = fit(d.depth, d.pad[1]);
        GridLayout { cols, rows, plate: [px0, py0, px1, py1], grid: [gx0, gy0, gx1, gy1] }
    }

    /// Padding the plate adds beyond the grid on each side: [left, front, right, back] mm.
    pub fn padding(&self) -> [f64; 4] {
        let [px0, py0, px1, py1] = self.plate;
        let [gx0, gy0, gx1, gy1] = self.grid;
        [gx0 - px0, gy0 - py0, px1 - gx1, py1 - gy1]
    }

    /// The partial cell's width on one side (left, front, right, back), if bins may extend into it.
    pub fn partial(&self, side: usize) -> Option<f64> {
        let pad = self.padding()[side];
        (pad >= EXT_MIN - 1e-9).then_some(pad)
    }

    /// Whole cells along an axis (0 = x, 1 = y).
    pub fn cells(&self, axis: usize) -> i32 {
        if axis == 0 { self.cols } else { self.rows }
    }

    /// Where a grid line lies along an axis, in drawer mm. Lines run 0..=cells across the whole
    /// cells; line -1 and line cells + 1 are the plate's edges, past the partial cells.
    pub fn line_mm(&self, axis: usize, line: i32) -> f64 {
        let n = self.cells(axis);
        if line < 0 {
            self.plate[axis]
        } else if line > n {
            self.plate[axis + 2]
        } else {
            self.grid[axis] + line as f64 * PITCH
        }
    }

    /// The extended lines a bin's edge may sit on along an axis: from -1 when the low side has a
    /// partial cell (else 0) to cells + 1 when the high side has one (else cells).
    pub fn line_range(&self, axis: usize) -> (i32, i32) {
        let n = self.cells(axis);
        (if self.partial(axis).is_some() { -1 } else { 0 }, n + self.partial(axis + 2).is_some() as i32)
    }

    /// The usable line nearest a position along an axis, in mm.
    pub fn nearest_line(&self, axis: usize, mm: f64) -> i32 {
        let (lo, hi) = self.line_range(axis);
        (lo..=hi)
            .min_by(|&a, &b| (self.line_mm(axis, a) - mm).abs().total_cmp(&(self.line_mm(axis, b) - mm).abs()))
            .unwrap_or(0)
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
    /// Another piece, joined to this one by pins.
    Seam,
}

/// One printable baseplate piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Column and row of the piece in the split, from the front-left.
    pub index: [usize; 2],
    /// Outline in drawer coordinates: [x0, y0, x1, y1] mm.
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

    /// KrissGrab's tile label: column from the left / row from the back, both from 1.
    pub fn label(&self, rows: usize) -> String {
        format!("{}/{}", self.index[0] + 1, rows - self.index[1])
    }

    pub fn name(&self, rows: usize) -> String {
        format!("baseplate-{}", self.label(rows).replace('/', "-"))
    }
}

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
                let side = |outer: bool| if outer { Edge::Drawer } else { Edge::Seam };
                let edges = [side(ix == 0), side(iy == 0), side(ix + 1 == xb.len()), side(iy + 1 == yb.len())];
                pieces.push(Piece { index: [ix, iy], rect: [x0, y0, x1, y1], cols: [c0, c1], rows: [r0, r1], edges });
            }
        }
        let fits = pieces.iter().all(|p| fits_bed(p.size(), usable));
        PlateLayout { grid, pieces, fits }
    }
}

impl PlateLayout {
    /// Rows of pieces, front to back.
    pub fn piece_rows(&self) -> usize {
        self.pieces.iter().map(|p| p.index[1] + 1).max().unwrap_or(0)
    }

    /// A piece's label, KrissGrab's "column/row" from the back-left.
    pub fn label(&self, p: &Piece) -> String {
        p.label(self.piece_rows())
    }

    /// A piece's file name, without extension.
    pub fn name(&self, p: &Piece) -> String {
        p.name(self.piece_rows())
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

/// Splits one axis the way KrissGrab's tiling does: from the left (or front), each piece takes as
/// many whole cells as fit `cap`, padding included, and the last takes what is left.
fn split_axis(cells: i32, p0: f64, p1: f64, g0: f64, cap: f64) -> Split {
    let n = cells.max(0);
    let edge = |i: i32| {
        if i == 0 {
            p0
        } else if i == n {
            p1
        } else {
            g0 + i as f64 * PITCH
        }
    };
    let mut cuts = Vec::new();
    let mut fits = true;
    let mut start = 0;
    while start < n {
        let mut end = start + 1;
        while end < n && edge(end + 1) - edge(start) <= cap + 1e-6 {
            end += 1;
        }
        fits &= edge(end) - edge(start) <= cap + 1e-6;
        if end < n {
            cuts.push(end);
        }
        start = end;
    }
    if n == 0 {
        fits = p1 - p0 <= cap + 1e-6;
    }
    Split { cuts, fits }
}
