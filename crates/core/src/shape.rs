//! Shaped bins: a bin's footprint is its box of whole cells with some cells turned off (KrissGrab's
//! "Crazy Grid"), kept in one piece and without holes. Cells are `[column, row]` from the box's
//! front-left cell.

use std::collections::VecDeque;
use std::ops::Index;

use crate::PITCH;

/// Why a cell couldn't be painted on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeError {
    /// It would leave no cells.
    Empty,
    /// It would split the bin in two.
    Split,
    /// It would close a hole inside the bin.
    Hole,
    /// The cell isn't in the bin's box.
    Outside,
}

impl ShapeError {
    pub fn message(self) -> &'static str {
        match self {
            ShapeError::Empty => "A bin needs at least one cell.",
            ShapeError::Split => "That would split the bin in two; bins stay in one piece.",
            ShapeError::Hole => "That would leave a hole inside the bin; open it to an edge first.",
            ShapeError::Outside => "Paint inside the bin's box; grow it with Width and Depth first.",
        }
    }
}

/// Whether cell `[i, j]` of a `w` × `d` box is on.
pub fn is_on(w: i32, d: i32, off: &[[i32; 2]], i: i32, j: i32) -> bool {
    (0..w).contains(&i) && (0..d).contains(&j) && !off.contains(&[i, j])
}

/// Checks a footprint: some cell on, the on cells one piece (side to side), and every off cell
/// open to the box's edge (so the outline is one loop without holes or cells meeting only at a
/// corner).
pub fn check(w: i32, d: i32, off: &[[i32; 2]]) -> Result<(), ShapeError> {
    let on = |i: i32, j: i32| is_on(w, d, off, i, j);
    let all: Vec<[i32; 2]> = (0..d).flat_map(|j| (0..w).map(move |i| [i, j])).collect();
    let count = all.iter().filter(|c| on(c[0], c[1])).count();
    let Some(start) = all.iter().copied().find(|c| on(c[0], c[1])) else { return Err(ShapeError::Empty) };
    let reach = |from: Vec<[i32; 2]>, keep: &dyn Fn(i32, i32) -> bool| {
        let mut seen = vec![false; (w * d).max(0) as usize];
        let mut q: VecDeque<[i32; 2]> = VecDeque::new();
        for c in from {
            if keep(c[0], c[1]) && !seen[(c[1] * w + c[0]) as usize] {
                seen[(c[1] * w + c[0]) as usize] = true;
                q.push_back(c);
            }
        }
        let mut n = 0;
        while let Some([i, j]) = q.pop_front() {
            n += 1;
            for [a, b] in [[i - 1, j], [i + 1, j], [i, j - 1], [i, j + 1]] {
                if (0..w).contains(&a) && (0..d).contains(&b) && keep(a, b) && !seen[(b * w + a) as usize] {
                    seen[(b * w + a) as usize] = true;
                    q.push_back([a, b]);
                }
            }
        }
        n
    };
    if reach(vec![start], &on) != count {
        return Err(ShapeError::Split);
    }
    let border: Vec<[i32; 2]> =
        all.iter().copied().filter(|c| c[0] == 0 || c[1] == 0 || c[0] == w - 1 || c[1] == d - 1).collect();
    let offs = all.len() - count;
    if reach(border, &|i, j| !on(i, j)) != offs {
        return Err(ShapeError::Hole);
    }
    Ok(())
}

/// Whether every row and column of the box has a cell on.
pub fn is_tight(w: i32, d: i32, off: &[[i32; 2]]) -> bool {
    (0..w).all(|i| (0..d).any(|j| is_on(w, d, off, i, j))) && (0..d).all(|j| (0..w).any(|i| is_on(w, d, off, i, j)))
}

/// Sorts the off cells and drops any outside the box.
pub fn tidy(w: i32, d: i32, off: &mut Vec<[i32; 2]>) {
    off.retain(|c| (0..w).contains(&c[0]) && (0..d).contains(&c[1]));
    off.sort_by_key(|c| (c[1], c[0]));
    off.dedup();
}

/// Trims empty rows and columns off the box's edges: returns the cells trimmed from the left
/// and front, and the new size, with `off` moved to match.
pub fn trim(w: i32, d: i32, off: &mut Vec<[i32; 2]>) -> ([i32; 2], [i32; 2]) {
    let col = |i: i32, off: &[[i32; 2]]| (0..d).any(|j| is_on(w, d, off, i, j));
    let row = |j: i32, off: &[[i32; 2]]| (0..w).any(|i| is_on(w, d, off, i, j));
    let x0 = (0..w).find(|&i| col(i, off)).unwrap_or(0);
    let x1 = (0..w).rev().find(|&i| col(i, off)).map_or(w, |i| i + 1);
    let y0 = (0..d).find(|&j| row(j, off)).unwrap_or(0);
    let y1 = (0..d).rev().find(|&j| row(j, off)).map_or(d, |j| j + 1);
    for c in off.iter_mut() {
        *c = [c[0] - x0, c[1] - y0];
    }
    tidy(x1 - x0, y1 - y0, off);
    ([x0, y0], [x1 - x0, y1 - y0])
}

/// The off cells of a `w` × `d` box turned a quarter clockwise (seen from above): the new box is
/// `d` × `w` and the cell at `[i, j]` moves to `[j, w - 1 - i]`.
pub fn rotate_cw(w: i32, _d: i32, off: &[[i32; 2]]) -> Vec<[i32; 2]> {
    let mut out: Vec<[i32; 2]> = off.iter().map(|&[i, j]| [j, w - 1 - i]).collect();
    out.sort_by_key(|c| (c[1], c[0]));
    out
}

/// A short name for common shapes: "L", "U", "T", "Z", "S", or "shaped"; None for a rectangle.
pub fn kind(w: i32, d: i32, off: &[[i32; 2]]) -> Option<&'static str> {
    if off.is_empty() {
        return None;
    }
    // Every orientation, looking for the missing cells as rectangles cut from the full box.
    let (mut w, mut d, mut off) = (w, d, off.to_vec());
    for _ in 0..4 {
        if let Some(k) = kind_upright(w, d, &off) {
            return Some(k);
        }
        off = rotate_cw(w, d, &off);
        (w, d) = (d, w);
    }
    Some("shaped")
}

/// Names an upright shape whose cut-away cells come in from the back edge (L, U, T) or from the
/// back on one side and the front on the other (Z, S).
fn kind_upright(w: i32, d: i32, off: &[[i32; 2]]) -> Option<&'static str> {
    let off_at = |i: i32, j: i32| off.contains(&[i, j]);
    // Each column's off cells must be one run in from the back or the front, the rest on.
    let mut back = Vec::new();
    let mut front = Vec::new();
    for i in 0..w {
        let kb = (0..d).rev().take_while(|&j| off_at(i, j)).count() as i32;
        let kf = (0..d).take_while(|&j| off_at(i, j)).count() as i32;
        if kb >= d || (kb > 0 && kf > 0) || (kf..d - kb).any(|j| off_at(i, j)) {
            return None;
        }
        back.push(kb);
        front.push(kf);
    }
    let runs = |v: &[i32]| {
        let mut r: Vec<i32> = Vec::new();
        for &k in v {
            if r.last() != Some(&k) {
                r.push(k);
            }
        }
        r
    };
    let (rb, rf) = (runs(&back), runs(&front));
    let notch = |r: &[i32]| r.iter().map(|k| *k > 0).collect::<Vec<bool>>();
    if front.iter().all(|k| *k == 0) {
        return match notch(&rb)[..] {
            [true, false] | [false, true] => Some("L"),
            [false, true, false] => Some("U"),
            [true, false, true] => Some("T"),
            _ => None,
        };
    }
    // One cut at the back on one side and one at the front on the other, full columns between.
    let side = |r: &[i32]| match notch(r)[..] {
        [true, false] => Some(0),
        [false, true] => Some(1),
        _ => None,
    };
    match (side(&rb), side(&rf)) {
        // Seen from above with the back at the top: the back row left, the front row right.
        (Some(1), Some(0)) => Some("Z"),
        (Some(0), Some(1)) => Some("S"),
        _ => None,
    }
}

/// A footprint in mm for laying out a bin's insides: column and row boundaries from the front-left
/// corner of the bin's box (partial cells included) and which of those cells are on.
#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    /// [width, depth] mm.
    pub span: [f64; 2],
    /// Column boundaries, 0 to `span[0]`.
    pub xs: Vec<f64>,
    /// Row boundaries, 0 to `span[1]`.
    pub ys: Vec<f64>,
    /// Row-major, `(xs.len() - 1) * (ys.len() - 1)`.
    pub on: Vec<bool>,
}

impl Index<usize> for Footprint {
    type Output = f64;
    fn index(&self, k: usize) -> &f64 {
        &self.span[k]
    }
}

impl Footprint {
    /// A plain rectangle.
    pub fn rect(span: [f64; 2]) -> Footprint {
        Footprint { span, xs: vec![0.0, span[0]], ys: vec![0.0, span[1]], on: vec![true] }
    }

    /// A box of `w` × `d` whole cells grown by `ext` mm (left, front, right, back) into partial
    /// cells, with `off` cells turned off. A partial cell is on when the whole cell beside it is.
    pub fn new(w: i32, d: i32, ext: [f64; 4], off: &[[i32; 2]]) -> Footprint {
        let bands = |n: i32, lo: f64, hi: f64| {
            let mut v = Vec::new();
            let mut idx = Vec::new();
            let mut at = 0.0;
            v.push(at);
            if lo > 1e-9 {
                at += lo;
                v.push(at);
                idx.push(0);
            }
            for i in 0..n {
                at += PITCH;
                v.push(at);
                idx.push(i);
            }
            if hi > 1e-9 {
                at += hi;
                v.push(at);
                idx.push(n - 1);
            }
            (v, idx)
        };
        let (xs, ci) = bands(w.max(1), ext[0], ext[2]);
        let (ys, ri) = bands(d.max(1), ext[1], ext[3]);
        let on =
            ri.iter().flat_map(|&j| ci.iter().map(move |&i| (i, j))).map(|(i, j)| !off.contains(&[i, j])).collect();
        Footprint { span: [*xs.last().unwrap(), *ys.last().unwrap()], xs, ys, on }
    }

    pub fn cols(&self) -> usize {
        self.xs.len() - 1
    }

    pub fn rows(&self) -> usize {
        self.ys.len() - 1
    }

    /// Whether cell (i, j) is on; false outside.
    pub fn cell(&self, i: i64, j: i64) -> bool {
        (0..self.cols() as i64).contains(&i)
            && (0..self.rows() as i64).contains(&j)
            && self.on[j as usize * self.cols() + i as usize]
    }

    pub fn is_rect(&self) -> bool {
        self.on.iter().all(|v| *v)
    }

    /// The cell holding a point, if it is in the box.
    pub fn cell_at(&self, p: [f64; 2]) -> Option<(usize, usize)> {
        let find = |v: &[f64], x: f64| (0..v.len() - 1).find(|&k| x >= v[k] && x < v[k + 1]);
        Some((find(&self.xs, p[0])?, find(&self.ys, p[1])?))
    }

    /// Whether a point lies on the footprint (in a cell that is on).
    pub fn contains(&self, p: [f64; 2]) -> bool {
        self.cell_at(p).is_some_and(|(i, j)| self.on[j * self.cols() + i])
    }

    /// The outline as one counter-clockwise loop of corners (x right, y back), straight runs merged.
    pub fn outline(&self) -> Vec<[f64; 2]> {
        // Each on cell's edges that face an off cell, counter-clockwise, keyed by start corner.
        let (nx, ny) = (self.cols() as i64, self.rows() as i64);
        let mut next: std::collections::HashMap<(i64, i64), (i64, i64)> = std::collections::HashMap::new();
        for j in 0..ny {
            for i in 0..nx {
                if !self.cell(i, j) {
                    continue;
                }
                if !self.cell(i, j - 1) {
                    next.insert((i, j), (i + 1, j));
                }
                if !self.cell(i + 1, j) {
                    next.insert((i + 1, j), (i + 1, j + 1));
                }
                if !self.cell(i, j + 1) {
                    next.insert((i + 1, j + 1), (i, j + 1));
                }
                if !self.cell(i - 1, j) {
                    next.insert((i, j + 1), (i, j));
                }
            }
        }
        let Some(&start) = next.keys().min() else { return Vec::new() };
        let mut loop_ = vec![start];
        let mut at = next[&start];
        while at != start && loop_.len() <= next.len() {
            loop_.push(at);
            at = next[&at];
        }
        // Keep only the corners.
        let n = loop_.len();
        let corners: Vec<(i64, i64)> = (0..n)
            .filter(|&k| {
                let (a, b, c) = (loop_[(k + n - 1) % n], loop_[k], loop_[(k + 1) % n]);
                (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) != 0
            })
            .map(|k| loop_[k])
            .collect();
        corners.iter().map(|&(i, j)| [self.xs[i as usize], self.ys[j as usize]]).collect()
    }

    /// Where a straight wall along an axis could stand on the line `at` (mm across it), as runs
    /// [from, to] along it: through the cells whose band `margin` mm either side of the line is
    /// all on.
    pub fn runs(&self, along_x: bool, at: f64, margin: f64) -> Vec<[f64; 2]> {
        let (along, across) = if along_x { (&self.xs, &self.ys) } else { (&self.ys, &self.xs) };
        let band: Vec<usize> = (0..across.len() - 1)
            .filter(|&r| across[r] < at + margin - 1e-9 && across[r + 1] > at - margin + 1e-9)
            .collect();
        if band.is_empty() {
            return Vec::new();
        }
        let ok = |c: usize| {
            band.iter().all(|&r| if along_x { self.cell(c as i64, r as i64) } else { self.cell(r as i64, c as i64) })
        };
        let mut out: Vec<[f64; 2]> = Vec::new();
        for c in 0..along.len() - 1 {
            if !ok(c) {
                continue;
            }
            match out.last_mut() {
                Some(r) if (r[1] - along[c]).abs() < 1e-9 => r[1] = along[c + 1],
                _ => out.push([along[c], along[c + 1]]),
            }
        }
        out
    }

    /// The longest straight outer wall facing back (`back`) or front: (x0, x1, y) mm, with whether
    /// each end turns inward (a convex corner) rather than meeting a wall going on outward.
    pub fn wall(&self, back: bool) -> Option<([f64; 3], [bool; 2])> {
        let (nx, ny) = (self.cols() as i64, self.rows() as i64);
        let mut best: Option<([f64; 3], [bool; 2])> = None;
        for j in 0..ny {
            let out = if back { j + 1 } else { j - 1 };
            let y = if back { self.ys[j as usize + 1] } else { self.ys[j as usize] };
            let mut i = 0;
            while i < nx {
                if !(self.cell(i, j) && !self.cell(i, out)) {
                    i += 1;
                    continue;
                }
                let a = i;
                while i < nx && self.cell(i, j) && !self.cell(i, out) {
                    i += 1;
                }
                let (x0, x1) = (self.xs[a as usize], self.xs[i as usize]);
                let convex = [!self.cell(a - 1, j), !self.cell(i, j)];
                let len = x1 - x0;
                let better = match &best {
                    None => true,
                    Some(([b0, b1, by], _)) => {
                        let bl = b1 - b0;
                        len > bl + 1e-9 || ((len - bl).abs() < 1e-9 && if back { y > by + 1e-9 } else { y < by - 1e-9 })
                    }
                };
                if better {
                    best = Some(([x0, x1, y], convex));
                }
            }
        }
        best
    }
}
