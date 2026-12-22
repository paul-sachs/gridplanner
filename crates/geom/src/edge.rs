//! Floating extension edges: the outline of a bin whose side's extension hangs over its partial
//! cell (see `gridplanner_core::EdgeProfile`), coming in up the underside with its corners rounded
//! like the bin's others, and the matching rise of its cavity's floor, so the overhang is a hollow
//! ramp with an even floor rather than a solid block.

use gridplanner_core::{EDGE_BASE, EdgeProfile, edge_cap};

use crate::hollow::{Ball, FACETS};
use crate::region::Region;
use crate::shape::{Outline, ROUND_MIN};
use crate::{BIN_CLEARANCE, BIN_RADIUS};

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
    /// With a `fillet` its edges are rounded (see [`rounded`]), those that stick out only if `all`.
    pub fn sides(
        ext: [f64; 4],
        edges: &[EdgeProfile; 4],
        units: u32,
        lines: [f64; 4],
        fillet: f64,
        all: bool,
    ) -> Vec<Floating> {
        (0..4)
            .filter(|&k| ext[k] > 0.0 && edges[k].is_floating())
            .map(|k| Floating {
                side: k,
                line: lines[k],
                width: ext[k],
                under: rounded(edges[k].underside(ext[k], edge_cap(units)), ext[k] - BIN_CLEARANCE / 2.0, fillet, all),
            })
            .collect()
    }

    pub(crate) fn rises(&self) -> bool {
        self.under.iter().any(|p| p[1] > 1e-6)
    }

    /// The height from which the side stands whole.
    pub fn top(&self) -> f64 {
        EDGE_BASE + self.rising().last().map_or(0.0, |p| p[1]) + FLAT_RISE
    }

    /// The underside up to where it stops rising (any flat ceiling at its end left off).
    fn rising(&self) -> &[[f64; 2]] {
        let top = self.under.iter().map(|p| p[1]).fold(0.0, f64::max);
        let end = self.under.iter().position(|p| p[1] >= top - 1e-9).map_or(0, |i| i + 1);
        &self.under[..end]
    }

    /// The heights where the underside runs level.
    pub fn ledges(&self) -> Vec<f64> {
        level(&self.under)
    }

    /// The heights where an upright stretch ends and turns out.
    pub fn flares(&self) -> Vec<f64> {
        let upright = |a: [f64; 2], b: [f64; 2]| b[0] - a[0] < 1e-9 && b[1] - a[1] > 0.3;
        let ends = |s: &&[[f64; 2]]| upright(s[0], s[1]) && !upright(s[1], s[2]);
        self.rising().windows(3).filter(ends).map(|s| EDGE_BASE + s[1][1]).collect()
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
        out.extend(pts.windows(2).filter(|s| s[1][1] - s[0][1] < 1e-9).map(|s| EDGE_BASE + s[0][1] + FLAT_RISE));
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
        // At a level stretch, where it starts: the ring just above has where it ends.
        let mut best = f64::MAX;
        for s in pts.windows(2) {
            let ([u0, r0], [u1, r1]) = (s[0], s[1]);
            if h >= r0 - 1e-9 && h <= r1 + 1e-9 && r1 - r0 > 1e-9 {
                best = best.min(u0 + (h - r0).max(0.0) / (r1 - r0) * (u1 - u0));
            }
        }
        Some(if best == f64::MAX { pts[0][0] } else { best })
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

    /// The cavity's floor over this side: the underside moved square to itself by the floor's
    /// thickness, as (u, height) points from where it leaves the bin's own floor.
    pub fn floor(&self) -> Option<Vec<[f64; 2]>> {
        if !self.rises() {
            return None;
        }
        let mut path: Vec<[f64; 2]> = vec![[-6.0, 0.0]];
        // From the grid line itself, without the feet's chamfer a rounded one starts up.
        let start = self.under.iter().position(|p| p[0] > -1e-9).unwrap_or(0);
        if start > 0 {
            path.push([0.0, 0.0]);
        }
        path.extend(self.under[start..].iter().copied());
        path.push([self.width + 6.0, self.under.last()?[1]]);
        path.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
        let mut out: Vec<[f64; 2]> =
            offset_left(&path, EDGE_FLOOR).into_iter().skip(1).map(|[u, r]| [u, EDGE_BASE + r]).collect();
        // It rises or runs level, never back.
        for i in 1..out.len() {
            out[i] = [out[i][0].max(out[i - 1][0]), out[i][1].max(out[i - 1][1])];
        }
        Some(out)
    }
}

/// An underside with its edges rounded: where it turns down (a step's inside corner, a capped
/// slope) tightly, so that the floor above, which follows it, turns `fillet`; and where it comes
/// out to the outer face at `face` by `fillet`, or as much as there is room for. An underside that
/// starts straight up from the feet starts up their 45° chamfer, without the ledge between.
fn rounded(under: Vec<[f64; 2]>, face: f64, fillet: f64, all: bool) -> Vec<[f64; 2]> {
    if fillet < ROUND_MIN || under.len() < 2 || under.iter().all(|p| p[1] < 1e-6) {
        return under;
    }
    let width = under[under.len() - 1][0];
    let ledge = BIN_CLEARANCE / 2.0;
    let mut path: Vec<[f64; 2]> = Vec::new();
    for w in under.windows(2) {
        if w[0][0] >= face - 1e-9 {
            break;
        }
        if path.is_empty() {
            if w[1][0] - w[0][0] < 1e-3 * (w[1][1] - w[0][1]) || w[0][1] == 0.0 && w[1][1] > 2.0 * (w[1][0] - w[0][0]) {
                path.extend([[-ledge, 0.0], [0.0, ledge]]);
            } else {
                path.push(w[0]);
            }
        }
        // Points a hair apart (a cove's first ones, by the chamfer's end) merge.
        let next = if w[1][0] > face {
            let t = (face - w[0][0]) / (w[1][0] - w[0][0]);
            [face, w[0][1] + t * (w[1][1] - w[0][1])]
        } else {
            w[1]
        };
        if path.last().is_none_or(|p| next[1] - p[1] > 1e-6 || next[0] - p[0] > 1e-6 && next[1] >= p[1]) {
            path.push(next);
        }
    }
    let Some(&end) = path.last() else { return under };
    path.push([face, end[1] + 100.0]);
    let n = path.len();
    let len = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut out = vec![path[0]];
    for k in 1..n - 1 {
        let (a, v, b) = (path[k - 1], path[k], path[k + 1]);
        let (la, lb) = (len(a, v), len(v, b));
        let (d, e) = ([(v[0] - a[0]) / la, (v[1] - a[1]) / la], [(b[0] - v[0]) / lb, (b[1] - v[1]) / lb]);
        let turn = (d[0] * e[1] - d[1] * e[0]).atan2(d[0] * e[0] + d[1] * e[1]);
        // (Where a wall leaves the feet's chamfer it keeps their profile.)
        if turn.abs() < 0.3 || k == 1 && a[0] < 0.0 || turn > 0.0 && !all {
            out.push(v);
            continue;
        }
        // Rounding the last corner keeps clear of the lip; the others share their edges' room.
        let room = |l: f64, end: bool| if end { l } else { l / 2.0 };
        let most = room(la, k == 1).min(if k == n - 2 { 2.0 } else { room(lb, false) }) - 0.02;
        let half = (turn.abs() / 2.0).tan();
        let want = if turn < 0.0 { (fillet - EDGE_FLOOR).max(0.3) } else { fillet };
        let r = want.min(most / half);
        if r < 0.1 {
            out.push(v);
            continue;
        }
        let steps = ((turn.abs().to_degrees() / 15.0).round() as usize).max(2);
        let t = r * half;
        let p = [v[0] - d[0] * t, v[1] - d[1] * t];
        // The centre is to the side it turns to.
        let s = turn.signum();
        let c = [p[0] - s * d[1] * r, p[1] + s * d[0] * r];
        let a0 = (p[1] - c[1]).atan2(p[0] - c[0]);
        out.extend((0..=steps).map(|i| {
            let a = a0 + turn * i as f64 / steps as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        }));
    }
    let up = out[out.len() - 1][1];
    out.push([width, up]);
    out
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
    pub fn ring(&self, z: f64, inset: f64, less: f64) -> Vec<[f64; 3]> {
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

    /// The body's plans from `z0` to `z1` (see `stack`), its underside's edges rounded `fillet`. Where an underside only
    /// slopes, its corners' rounding does that; a level one meets the standing sides (and any other
    /// underside) squarely, and a ball rolled round the inside rounds those edges.
    pub fn body(&self, z0: f64, z1: f64, fillet: f64) -> Vec<(f64, Region)> {
        let flats: Vec<f64> = self.sides.iter().flat_map(|f| level(f.rising())).collect();
        if flats.is_empty() || fillet < ROUND_MIN {
            let mut zs: Vec<f64> = self.sides.iter().flat_map(Floating::breaks).collect();
            zs.retain(|z| *z > z0 + 1e-6 && *z < z1 - 1e-6);
            zs.extend([z0, z1]);
            zs.sort_by(f64::total_cmp);
            zs.dedup_by(|b, a| *b - *a < 1e-6);
            return zs.into_iter().map(|z| (z, self.plan(z))).collect();
        }
        let r = fillet;
        // Up to here a wall follows the feet's chamfer, whose edges stay.
        let feet = self.sides.iter().filter(|s| s.under[0][0] < 0.0).map(|s| z0 + s.under[1][1]).fold(z0, f64::max);
        let plan = |z: f64| {
            // Just over a level underside, all of it.
            let z = if flats.iter().any(|f| (z - f).abs() < 1e-7) { z + 1e-6 } else { z.max(feet) };
            self.plan(z)
        };
        let (mut heights, mut zs, mut slopes) = (vec![z0], vec![z0, z1], Vec::new());
        let mut top = z0;
        for f in self.sides {
            for w in f.rising().windows(2) {
                let (run, up) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                let z = EDGE_BASE + w[0][1];
                if up < 1e-9 {
                    heights.push(z + r);
                    zs.extend(
                        (0..=FACETS)
                            .map(|i| z + r - r * (std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64).cos()),
                    );
                } else {
                    let lift = r * run / run.hypot(up);
                    slopes.push(lift);
                    heights.extend([z + lift, z + up + lift]);
                    zs.push(z);
                }
                top = f64::max(top, z + up);
            }
        }
        // Past the last facet of an underside's round the ball is out to the face.
        zs.extend([top + 0.1 * r, top + r]);
        // A corner's round changes where the wall under it ends: by degrees.
        zs.extend(self.sides.iter().flat_map(Floating::flares).map(|z| z - 0.15));
        zs.extend(self.sides.iter().flat_map(Floating::breaks));
        zs.retain(|z| *z >= z0 - 1e-9 && *z <= z1 + 1e-9);
        zs.sort_by(f64::total_cmp);
        // (A plan just over a level underside says no more than the one at it.)
        zs.retain(|z| flats.iter().all(|f| *z <= *f || *z > f + 0.025));
        zs.dedup_by(|b, a| *b - *a < 0.012 && !flats.contains(b));
        let mut ball = Ball {
            r,
            centre: Box::new(|c| {
                let hs = (0..=12)
                    .map(|i| r * (std::f64::consts::FRAC_PI_2 * i as f64 / 12.0).sin())
                    .chain(flats.iter().map(|f| c - f + 1e-6).filter(|h| *h > 0.0 && *h < r));
                let mut need: Vec<(Region, f64)> = Vec::new();
                for h in hs {
                    let (p, rho) = (plan(c - h), (r * r - h * h).max(0.0).sqrt());
                    match need.iter_mut().find(|n| n.0 == p) {
                        Some(n) => n.1 = n.1.max(rho),
                        None => need.push((p, rho)),
                    }
                }
                need.into_iter().map(|(p, rho)| p.shrink(rho)).reduce(|a, b| a.intersect(&b)).unwrap_or_default()
            }),
            plan: Box::new(plan),
            heights,
            touching: Box::new(move |z| slopes.iter().map(|l| z + l).collect()),
            steady: vec![[top + r, f64::MAX]],
            over: false,
            seen: Default::default(),
        };
        let foot = plan(feet).open(r);
        zs.iter().map(|&z| (z, if z <= feet { self.plan(z).intersect(&foot) } else { ball.reach(z) })).collect()
    }

    fn plan(&self, z: f64) -> Region {
        Region::ring(&self.ring(z, 0.0, 0.0).iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>())
    }
}

/// The heights where an underside's points run level.
fn level(under: &[[f64; 2]]) -> Vec<f64> {
    let flat = |s: &&[[f64; 2]]| s[1][1] - s[0][1] < 1e-9 && s[1][0] - s[0][0] > 1e-9;
    under.windows(2).filter(flat).map(|s| EDGE_BASE + s[0][1]).collect()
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
