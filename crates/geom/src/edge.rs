//! Floating extension edges: the outline of a bin whose side's extension hangs over its partial
//! cell (see `gridplanner_core::EdgeProfile`), coming in up the underside with its corners rounded
//! like the bin's others, and the matching rise of its cavity's floor, so the overhang is a hollow
//! ramp with an even floor rather than a solid block.

use gridplanner_core::{EDGE_BASE, EdgeProfile, edge_cap};

use crate::shape::{Outline, ROUND_MIN, loft_points, loft_poly, orient};
use crate::{BIN_CLEARANCE, BIN_RADIUS, Mesh};

/// The floor over a floating edge is this thick, measured square to the underside (the bin's
/// floor thickness).
pub(crate) const EDGE_FLOOR: f64 = 1.2;
/// Where an underside ends in a flat ceiling, the side comes back out to its face over this
/// much height, so the outline's rings stay apart.
const FLAT_RISE: f64 = 0.02;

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

    pub(crate) fn rises(&self) -> bool {
        self.under.iter().any(|p| p[1] > 1e-6)
    }

    /// The underside up to where it stops rising (any flat ceiling at its end left off).
    fn rising(&self) -> &[[f64; 2]] {
        let top = self.under.iter().map(|p| p[1]).fold(0.0, f64::max);
        let end = self.under.iter().position(|p| p[1] >= top - 1e-9).map_or(0, |i| i + 1);
        &self.under[..end]
    }

    /// The heights where the underside turns, where it reaches the outer face, where a corner
    /// with another floating side starts to round (see [`Envelope::ring`]), and where a flat
    /// ceiling at its end meets the face.
    fn breaks(&self) -> Vec<f64> {
        let pts = self.rising();
        let mut out: Vec<f64> = pts.iter().map(|p| EDGE_BASE + p[1]).collect();
        let face = self.width - BIN_CLEARANCE / 2.0;
        for at in [face, face - (BIN_RADIUS - ROUND_MIN)] {
            for s in pts.windows(2) {
                let ([u0, r0], [u1, r1]) = (s[0], s[1]);
                if u0 < at && u1 > at {
                    out.push(EDGE_BASE + r0 + (at - u0) / (u1 - u0) * (r1 - r0));
                }
            }
        }
        if pts.len() < self.under.len()
            && let Some(p) = pts.last()
        {
            out.push(EDGE_BASE + p[1] + FLAT_RISE);
        }
        out
    }

    /// How far out from the grid line the side's material reaches at height `z`: up to its
    /// underside, or `None` above it, where the side stands whole.
    fn reach(&self, z: f64) -> Option<f64> {
        let pts = self.rising();
        let h = z - EDGE_BASE;
        let top = pts.last()?[1];
        if !self.rises() || h > top + 1e-9 {
            return None;
        }
        let mut best = f64::MIN;
        for s in pts.windows(2) {
            let ([u0, r0], [u1, r1]) = (s[0], s[1]);
            if h >= r0 - 1e-9 && h <= r1 + 1e-9 {
                let u = if r1 - r0 < 1e-12 { u1 } else { u0 + (h - r0).max(0.0) / (r1 - r0) * (u1 - u0) };
                best = best.max(u);
            }
        }
        Some(if best == f64::MIN { pts[0][0] } else { best })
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

/// A bin's rounded outline (see [`Outline`]) whose floating sides follow their undersides: at
/// each height a side's face comes in to where its material reaches, and the corners it makes
/// with the sides beside it are rounded like the bin's others, radius `r` (`fillet` as there).
pub(crate) struct Envelope<'a> {
    pub poly: &'a [[f64; 2]],
    pub r: f64,
    pub fillet: Option<f64>,
    pub sides: &'a [Floating],
}

impl Envelope<'_> {
    /// The ring `inset` in from the outline at height `z`, each floating side's face brought in
    /// `less` mm further than its underside. A corner between a face that comes in and one that
    /// stands keeps its radius; between two that come in, its centre stays and its radius shrinks
    /// by the lesser of the two, like the feet's chamfered corners, so the overhang there is no
    /// flatter than the faces'.
    fn ring(&self, z: f64, inset: f64, less: f64) -> Vec<[f64; 3]> {
        let mut poly = self.poly.to_vec();
        for f in self.sides {
            let Some(u) = f.reach(z) else { continue };
            let face = |v: f64| match f.side {
                0 | 1 => v.max(f.line - u + less),
                _ => v.min(f.line + u - less),
            };
            let k = f.side % 2;
            for p in &mut poly {
                p[k] = face(p[k]);
            }
        }
        let radii: Vec<f64> = poly
            .iter()
            .zip(self.poly)
            .map(|(p, q)| (self.r - (p[0] - q[0]).abs().min((p[1] - q[1]).abs())).max(0.0))
            .collect();
        Outline::with_radii(&poly, &radii, self.fillet).ring(z, inset)
    }

    /// A solid through rings (z, inset) bottom to top, with more rings between them wherever an
    /// underside turns (insets interpolated), each floating face `less` mm in from its underside.
    pub fn loft(&self, keys: &[(f64, f64)], less: f64) -> Mesh {
        let mut breaks: Vec<f64> = self.sides.iter().flat_map(Floating::breaks).collect();
        breaks.sort_by(f64::total_cmp);
        let mut rings = Vec::new();
        for w in keys.windows(2) {
            let ((za, ia), (zb, ib)) = (w[0], w[1]);
            rings.push(self.ring(za, ia, less));
            let mut last = za;
            for &z in &breaks {
                if z > last + 1e-6 && z < zb - 1e-6 {
                    rings.push(self.ring(z, ia + (ib - ia) * (z - za) / (zb - za), less));
                    last = z;
                }
            }
        }
        if let Some(&(z, i)) = keys.last() {
            rings.push(self.ring(z, i, less));
        }
        orient(loft_poly(rings))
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
