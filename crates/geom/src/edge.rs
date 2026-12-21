//! Floating extension edges: the solids cut from a bin under a side whose extension hangs over
//! its partial cell (see `gridplanner_core::EdgeProfile`), and the matching rise of its cavity's
//! floor, so the overhang is a hollow ramp with an even floor rather than a solid block.

use gridplanner_core::{EDGE_BASE, EdgeProfile, edge_cap};

use crate::Mesh;
use crate::shape::{loft_points, orient};

/// The floor over a floating edge is this thick, measured square to the underside (the bin's
/// floor thickness).
pub(crate) const EDGE_FLOOR: f64 = 1.2;

/// One floating side of a bin being built: which side (0 left, 1 front, 2 right, 3 back), where
/// its last whole cell's grid line is in the build's coordinates, and its underside as (u, rise)
/// points (see `EdgeProfile::underside`).
pub(crate) struct Floating {
    pub side: usize,
    pub line: f64,
    pub width: f64,
    pub under: Vec<[f64; 2]>,
}

impl Floating {
    /// The floating sides of a bin `units` tall extended by `ext` mm, with grid lines `lines`
    /// (left x, front y, right x, back y) in the build's coordinates. A profile that stays level
    /// with the body's bottom (a step of 0, or a bin too short to rise at all) only drops the feet.
    pub fn sides(ext: [f64; 4], edges: &[EdgeProfile; 4], units: u32, lines: [f64; 4]) -> Vec<Floating> {
        (0..4)
            .filter(|&k| ext[k] > 0.0 && edges[k].is_floating())
            .map(|k| Floating {
                side: k,
                line: lines[k],
                width: ext[k],
                under: edges[k].underside(ext[k], edge_cap(units)),
            })
            .collect()
    }

    fn rises(&self) -> bool {
        self.under.iter().any(|p| p[1] > 1e-6)
    }

    /// The underside's rise above the body's bottom at `u` mm out from the grid line.
    pub fn rise_at(&self, u: f64) -> f64 {
        if u <= 0.0 {
            return 0.0;
        }
        let mut best: f64 = 0.0;
        for s in self.under.windows(2) {
            let ([u0, z0], [u1, z1]) = (s[0], s[1]);
            if u >= u0 - 1e-12 && u <= u1 + 1e-12 {
                let z = if u1 - u0 < 1e-12 { z1 } else { z0 + (u - u0) / (u1 - u0) * (z1 - z0) };
                best = best.max(z);
            }
        }
        if u > self.width {
            best = self.under.last().map_or(0.0, |p| p[1]);
        }
        best
    }

    /// A point `u` mm out from the grid line and `s` mm along it, at height `z`.
    fn at(&self, u: f64, s: f64, z: f64) -> [f64; 3] {
        match self.side {
            0 => [self.line - u, -s, z],
            1 => [s, self.line - u, z],
            2 => [self.line + u, s, z],
            _ => [-s, self.line + u, z],
        }
    }

    /// A prism along the side over a convex (u, z) polygon, reaching `reach` mm each way.
    fn prism(&self, poly: &[[f64; 2]], reach: f64) -> Mesh {
        let ring = |s: f64| poly.iter().map(|&[u, z]| self.at(u, s, z)).collect::<Vec<_>>();
        orient(loft_points(vec![ring(-reach), ring(reach)]))
    }

    /// The solid under the underside, from below the feet up to the profile: cut from the bin.
    pub fn under_cut(&self, reach: f64) -> Option<Mesh> {
        if !self.rises() {
            return None;
        }
        let end = self.width + 2.0;
        let last = self.under.last()?[1];
        let mut poly = vec![[0.0, -1.0]];
        poly.extend(self.under.iter().map(|&[u, r]| [u, EDGE_BASE + r]));
        poly.push([end, EDGE_BASE + last]);
        poly.push([end, -1.0]);
        Some(self.prism(&poly, reach))
    }

    /// The underside moved square to itself by the floor's thickness, from a little inside the
    /// grid line: the solid taken out of the cavity so its floor follows the underside.
    pub fn floor_cut(&self, reach: f64) -> Option<Mesh> {
        if !self.rises() {
            return None;
        }
        let t = EDGE_FLOOR;
        let end = self.width + 2.0;
        let last = self.under.last()?[1];
        let mut path: Vec<[f64; 2]> = vec![[-6.0, 0.0]];
        path.extend(self.under.iter().copied());
        path.push([end, last]);
        path.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
        let off = offset_left(&path, t);
        // Start at the corner where the lead-in's offset meets the first rising segment's.
        let rest = &off[1..];
        let mut poly = vec![[rest[0][0], -1.0]];
        poly.extend(rest.iter().map(|&[u, r]| [u, EDGE_BASE + r]));
        poly.push([rest[rest.len() - 1][0], -1.0]);
        Some(self.prism(&poly, reach))
    }
}

/// A polyline moved `t` to the left of its direction, corners mitred.
fn offset_left(p: &[[f64; 2]], t: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let dir = |i: usize| {
        let (dx, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]);
        let l = dx.hypot(dy);
        [dx / l, dy / l]
    };
    let left = |d: [f64; 2]| [-d[1], d[0]];
    let mut out = Vec::with_capacity(n);
    let n0 = left(dir(0));
    out.push([p[0][0] + t * n0[0], p[0][1] + t * n0[1]]);
    for (i, q) in p.iter().enumerate().take(n - 1).skip(1) {
        let (a, b) = (left(dir(i - 1)), left(dir(i)));
        let m = [a[0] + b[0], a[1] + b[1]];
        let dot = 1.0 + a[0] * b[0] + a[1] * b[1];
        // The mitre: along the bisector, t / cos(half the turn) out.
        let k = if dot < 1e-9 { t } else { 2.0 * t / dot };
        out.push([q[0] + k * m[0] / 2.0, q[1] + k * m[1] / 2.0]);
    }
    let nl = left(dir(n - 2));
    out.push([p[n - 1][0] + t * nl[0], p[n - 1][1] + t * nl[1]]);
    out
}

/// Splits divider boxes (see `divider_boxes`) where they cross into a floating side, into slices
/// at most `step` mm wide whose bottoms sit on the underside at the slice's outer end, so no
/// divider pokes out under the overhang. Boxes are in the same coordinates as the sides' lines.
pub(crate) fn clip_boxes(boxes: Vec<[f64; 6]>, sides: &[Floating], step: f64) -> Vec<[f64; 6]> {
    let mut out = boxes;
    for f in sides.iter().filter(|f| f.rises()) {
        let axis = if f.side.is_multiple_of(2) { 0 } else { 1 };
        let sign = if f.side < 2 { -1.0 } else { 1.0 };
        // u of a coordinate along the side's axis.
        let u = |v: f64| sign * (v - f.line);
        let start = -EDGE_FLOOR;
        let mut next = Vec::with_capacity(out.len());
        for b in out {
            let (lo, hi) = (b[axis], b[axis + 3]);
            let (ua, ub) = (u(lo).min(u(hi)), u(lo).max(u(hi)));
            if ub <= start {
                next.push(b);
                continue;
            }
            if ua < start {
                let mut keep = b;
                let cut = f.line + sign * start;
                if sign > 0.0 {
                    keep[axis + 3] = cut;
                } else {
                    keep[axis] = cut;
                }
                next.push(keep);
            }
            let mut a = ua.max(start);
            while a < ub - 1e-9 {
                let e = (a + step).min(ub);
                let z0 = b[2].max(EDGE_BASE + f.rise_at(e));
                if z0 < b[5] - 1e-6 {
                    let mut s = b;
                    let (va, ve) = (f.line + sign * a, f.line + sign * e);
                    s[axis] = va.min(ve);
                    s[axis + 3] = va.max(ve);
                    s[2] = z0;
                    next.push(s);
                }
                a = e;
            }
        }
        out = next;
    }
    out
}
