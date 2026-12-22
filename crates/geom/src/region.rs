//! Plane regions on a fine whole-number grid: unions, differences and rounding by a disc, for
//! building a bin's inside height by height (see `stack`). Points that ought to coincide do so
//! exactly, so regions at neighbouring heights line up without slivers.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::Overlay;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::point::IntPoint;

/// Grid steps per mm: about a millionth of a millimetre each.
const SCALE: f64 = (1 << 20) as f64;
/// Discs are polygons of this many sides, corners on the axes, so walls along the axes stay put.
pub(crate) const SIDES: usize = 32;

pub(crate) type Pt = [i32; 2];

pub(crate) fn snap(p: [f64; 2]) -> Pt {
    p.map(|v| (v * SCALE).round() as i32)
}

pub(crate) fn unsnap(p: Pt) -> [f64; 2] {
    p.map(|v| v as f64 / SCALE)
}

/// A region: outer rings counter-clockwise, holes clockwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Region(pub Vec<Vec<Pt>>);

fn cross(a: [i64; 2], b: [i64; 2]) -> i64 {
    a[0] * b[1] - a[1] * b[0]
}

fn between(a: Pt, b: Pt) -> [i64; 2] {
    [b[0] as i64 - a[0] as i64, b[1] as i64 - a[1] as i64]
}

/// Twice a ring's area in grid steps, positive counter-clockwise.
fn area2(r: &[Pt]) -> i128 {
    (0..r.len())
        .map(|i| {
            let (p, q) = (r[i], r[(i + 1) % r.len()]);
            p[0] as i128 * q[1] as i128 - q[0] as i128 * p[1] as i128
        })
        .sum()
}

/// Whether `p` is inside the rings by their even-odd count.
fn holds(rings: &[Vec<Pt>], p: Pt) -> bool {
    let mut odd = false;
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let side = cross(between(a, b), between(a, p));
                if (side > 0) == (b[1] > a[1]) {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// Edges shorter than this many grid steps don't say which way they run.
const SHORT: i64 = 48;

/// A ring without its very short edges: of each one's ends, the one that bends the outline less
/// goes.
fn tidy(r: &[Pt]) -> Vec<Pt> {
    let mut r = r.to_vec();
    let mut i = 0;
    while i < r.len() && r.len() > 3 {
        let n = r.len();
        let j = (i + 1) % n;
        let d = between(r[i], r[j]);
        if d[0].abs() > SHORT || d[1].abs() > SHORT {
            i += 1;
            continue;
        }
        let off = |k: usize| {
            let (p, q) = (r[(k + n - 1) % n], r[(k + 1) % n]);
            let e = between(p, q);
            cross(e, between(p, r[k])).abs() as f64 / (e[0] as f64).hypot(e[1] as f64).max(1.0)
        };
        let k = if off(i) <= off(j) { i } else { j };
        r.remove(k);
        i = i.saturating_sub(1);
    }
    r
}

/// A convex ring cut down to the left of each line (a point and a direction).
fn clipped(mut r: Vec<Pt>, lines: impl Iterator<Item = (Pt, [i64; 2])>) -> Region {
    for (p, d) in lines {
        let side: Vec<i64> = r.iter().map(|&q| cross(d, between(p, q))).collect();
        // Within a grid step of the line counts as on it.
        let slack = -(d[0].abs().max(d[1].abs()));
        if side.iter().all(|s| *s >= slack) {
            continue;
        }
        let n = r.len();
        let mut next = Vec::with_capacity(n + 1);
        for i in 0..n {
            let (a, b, sa, sb) = (r[i], r[(i + 1) % n], side[i], side[(i + 1) % n]);
            if sa >= 0 {
                next.push(a);
            }
            if (sa > 0 && sb < 0) || (sa < 0 && sb > 0) {
                let t = sa as f64 / (sa as f64 - sb as f64);
                next.push([0, 1].map(|k| (a[k] as f64 + t * (b[k] as f64 - a[k] as f64)).round() as i32));
            }
        }
        next.dedup();
        while next.len() > 1 && next.first() == next.last() {
            next.pop();
        }
        if next.len() < 3 {
            return Region::default();
        }
        r = next;
    }
    if area2(&r) <= 0 { Region::default() } else { Region(vec![r]) }
}

impl Region {
    /// The region enclosed by one ring in mm, whichever way it winds.
    pub fn ring(r: &[[f64; 2]]) -> Region {
        let mut r: Vec<Pt> = r.iter().map(|&p| snap(p)).collect();
        r.dedup();
        while r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        if r.len() < 3 {
            return Region::default();
        }
        if area2(&r) < 0 {
            r.reverse();
        }
        Region(vec![r])
    }

    pub fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Region {
        if x1 <= x0 || y1 <= y0 {
            return Region::default();
        }
        Region::ring(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// [x0, y0, x1, y1] in grid steps.
    fn bounds(&self) -> [i32; 4] {
        self.0.iter().flatten().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }

    /// In mm².
    pub fn area(&self) -> f64 {
        self.0.iter().map(|r| area2(r)).sum::<i128>() as f64 / 2.0 / SCALE / SCALE
    }

    fn op(&self, clip: &Region, rule: OverlayRule, fill: FillRule) -> Region {
        let conv = |r: &Region| -> Vec<Vec<IntPoint<i32>>> {
            r.0.iter().map(|c| c.iter().map(|p| IntPoint::new(p[0], p[1])).collect()).collect()
        };
        let shapes = Overlay::<i32>::from_subj_and_clip(&conv(self), &conv(clip)).overlay(rule, fill);
        Region(shapes.into_iter().flatten().map(|c| c.iter().map(|p| [p.x, p.y]).collect()).collect())
    }

    /// Overlapping rings merged (each counted positive where it winds counter-clockwise).
    pub fn merged(self) -> Region {
        if self.is_empty() { self } else { self.op(&Region::default(), OverlayRule::Subject, FillRule::Positive) }
    }

    pub fn union(&self, o: &Region) -> Region {
        match (self.is_empty(), o.is_empty()) {
            (_, true) => self.clone(),
            (true, _) => o.clone(),
            _ => self.op(o, OverlayRule::Union, FillRule::NonZero),
        }
    }

    pub fn intersect(&self, o: &Region) -> Region {
        if self.is_empty() || o.is_empty() {
            return Region::default();
        }
        if self == o {
            return self.clone();
        }
        // Two plain shapes, as most are, don't need the general way.
        if let (Some(a), Some(b)) = (self.convex(), o.convex()) {
            let n = b.len();
            return clipped(a.to_vec(), (0..n).map(|i| (b[i], between(b[i], b[(i + 1) % n]))));
        }
        self.op(o, OverlayRule::Intersect, FillRule::NonZero)
    }

    pub fn is_convex(&self) -> bool {
        self.is_empty() || self.convex().is_some()
    }

    /// Its ring, if it is one with no corner sticking in by more than a hair.
    fn convex(&self) -> Option<&[Pt]> {
        let [r] = self.0.as_slice() else { return None };
        let n = r.len();
        let turns = |i: usize| {
            let (d, e) = (between(r[i], r[(i + 1) % n]), between(r[(i + 1) % n], r[(i + 2) % n]));
            let long = |v: [i64; 2]| v[0].abs().max(v[1].abs());
            cross(d, e) >= -2 * (long(d) + long(e)) && d[0] * e[0] + d[1] * e[1] > -long(d) * long(e)
        };
        (0..n).all(turns).then_some(r)
    }

    /// Whether it is one plain ring that holds all of `o`, to within a hair.
    pub fn covers(&self, o: &Region) -> bool {
        let Some(r) = self.convex() else { return false };
        let n = r.len();
        (0..n).all(|i| {
            let d = between(r[i], r[(i + 1) % n]);
            let slack = -4 * d[0].abs().max(d[1].abs());
            o.0.iter().flatten().all(|&p| cross(d, between(r[i], p)) >= slack)
        })
    }

    /// The union of many regions.
    pub fn all(parts: Vec<Region>) -> Region {
        let mut keep: Vec<Region> = Vec::new();
        for p in parts {
            if p.is_empty() || keep.iter().any(|k| k.covers(&p)) {
                continue;
            }
            keep.retain(|k| !p.covers(k));
            keep.push(p);
        }
        // A few at a time: many outlines a hair apart take far longer to merge all at once.
        while keep.len() > 1 {
            keep = keep.chunks(4).map(|c| Region(c.iter().flat_map(|p| p.0.clone()).collect()).merged()).collect();
        }
        keep.pop().unwrap_or_default()
    }

    /// This less every ring of `o`.
    pub fn minus(&self, o: &Region) -> Region {
        if self.is_empty() || o.is_empty() {
            return self.clone();
        }
        // Cutting a side straight off is common, and quick.
        let mut out = self.clone();
        let mut rest = Vec::new();
        let b = out.bounds();
        for r in &o.0 {
            let c = Region(vec![r.clone()]);
            let e = c.bounds();
            if e[0] >= b[2] || e[1] >= b[3] || e[2] <= b[0] || e[3] <= b[1] {
                continue;
            }
            let boxed =
                r.len() == 4 && r.iter().all(|p| (p[0] == e[0] || p[0] == e[2]) && (p[1] == e[1] || p[1] == e[3]));
            let over = |k: usize| e[k] <= b[k] && e[k + 2] >= b[k + 2];
            let side = if !boxed {
                None
            } else if over(0) && over(1) {
                return Region::default();
            } else if over(1) && e[2] >= b[2] {
                Some(([e[0], 0], [0, 1]))
            } else if over(1) && e[0] <= b[0] {
                Some(([e[2], 0], [0, -1]))
            } else if over(0) && e[3] >= b[3] {
                Some(([0, e[1]], [-1, 0]))
            } else if over(0) && e[1] <= b[1] {
                Some(([0, e[3]], [1, 0]))
            } else {
                None
            };
            match (side, out.convex()) {
                (Some(line), Some(ring)) => {
                    out = clipped(ring.to_vec(), std::iter::once(line));
                    if out.is_empty() {
                        return out;
                    }
                }
                _ => rest.push(r.clone()),
            }
        }
        if rest.is_empty() {
            return out;
        }
        out.op(&Region(rest), OverlayRule::Difference, FillRule::NonZero)
    }

    /// Whether they share any ground.
    pub fn touches(&self, o: &Region) -> bool {
        !self.intersect(o).is_empty()
    }

    /// Its rings with points left out where that moves them less than `tol` mm.
    pub fn simple(&self, tol: f64) -> Region {
        let tol2 = (tol * SCALE).powi(2);
        let thin = |ring: &Vec<Pt>| {
            let n = ring.len();
            if n < 8 {
                return ring.clone();
            }
            // From two points far apart, so neither half is folded.
            let away = |a: Pt| {
                (0..n).max_by_key(|&i| {
                    let d = between(a, ring[i]);
                    d[0] as i128 * d[0] as i128 + d[1] as i128 * d[1] as i128
                })
            };
            let a = away(ring[0]).unwrap_or(0);
            let b = away(ring[a]).unwrap_or(0);
            let (a, b) = (a.min(b), a.max(b));
            let mut keep = vec![false; n];
            (keep[a], keep[b]) = (true, true);
            let mut todo = vec![(a, b), (b, a + n)];
            while let Some((i, j)) = todo.pop() {
                let (p, q) = (ring[i % n], ring[j % n]);
                let d = between(p, q).map(|v| v as f64);
                let l2 = d[0] * d[0] + d[1] * d[1];
                let mut worst = (tol2, 0);
                for k in i + 1..j {
                    let u = between(p, ring[k % n]).map(|v| v as f64);
                    let t = if l2 > 0.0 { ((u[0] * d[0] + u[1] * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    let off = (u[0] - t * d[0]).powi(2) + (u[1] - t * d[1]).powi(2);
                    if off > worst.0 {
                        worst = (off, k);
                    }
                }
                if worst.0 > tol2 {
                    keep[worst.1 % n] = true;
                    todo.push((i, worst.1));
                    todo.push((worst.1, j));
                }
            }
            ring.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
        };
        Region(self.0.iter().map(thin).filter(|r| r.len() >= 3).collect())
    }

    /// Whether `p` is in it.
    #[cfg(test)]
    pub fn holds(&self, p: Pt) -> bool {
        holds(&self.0, p)
    }

    /// Its separate pieces, each with its holes.
    pub fn pieces(&self) -> Vec<Region> {
        let (outer, holes): (Vec<_>, Vec<_>) = self.0.iter().cloned().partition(|r| area2(r) > 0);
        let mut out: Vec<Region> = outer.into_iter().map(|r| Region(vec![r])).collect();
        for h in holes {
            if let Some(r) = out.iter_mut().find(|r| {
                let m = h[0];
                holds(&r.0[..1], m) || r.0[0].contains(&m)
            }) {
                r.0.push(h);
            }
        }
        out
    }

    /// Grown by a disc of radius `r` mm, corners rounded.
    pub fn grow(&self, r: f64) -> Region {
        self.offset(r, false)
    }

    /// Shrunk by a disc of radius `r` mm: where the disc's centre can go and stay inside.
    pub fn shrink(&self, r: f64) -> Region {
        self.offset(r, true)
    }

    fn offset(&self, r: f64, inward: bool) -> Region {
        if r <= 0.0 || self.is_empty() {
            return self.clone();
        }
        let step = std::f64::consts::TAU / SIDES as f64;
        let disc: Vec<Pt> = (0..SIDES)
            .map(|k| {
                let (s, c) = (k as f64 * step).sin_cos();
                snap([r * c, r * s])
            })
            .collect();
        let at = |p: Pt, k: usize| [p[0] + disc[k][0], p[1] + disc[k][1]];
        let convex = self.convex().is_some();
        let mut out = Vec::with_capacity(self.0.len());
        for ring in self.0.iter().map(|r| tidy(r)) {
            let n = ring.len();
            // The disc's corner furthest out (or in) from each edge.
            let far: Vec<usize> = (0..n)
                .map(|i| {
                    let d = between(ring[i], ring[(i + 1) % n]);
                    let a = if inward { (d[0] as f64).atan2(-d[1] as f64) } else { (-d[0] as f64).atan2(d[1] as f64) };
                    // Ties (an edge along one of the disc's sides) go one way.
                    ((a / step - 1e-6).round() as i64).rem_euclid(SIDES as i64) as usize
                })
                .collect();
            if convex && inward {
                let edges = (0..n).map(|i| (at(ring[i], far[i]), between(ring[i], ring[(i + 1) % n])));
                return clipped(ring.clone(), edges);
            }
            let mut path = Vec::with_capacity(n * 2);
            for i in 0..n {
                let (a, b) = (far[(i + n - 1) % n], far[i]);
                let p = ring[i];
                let turn = cross(between(ring[(i + n - 1) % n], p), between(p, ring[(i + 1) % n]));
                path.push(at(p, a));
                if a == b {
                    continue;
                }
                if (turn > 0) != inward {
                    // Round the outside of the corner.
                    let mut k = a;
                    while k != b {
                        k = if inward { (k + SIDES - 1) % SIDES } else { (k + 1) % SIDES };
                        path.push(at(p, k));
                    }
                } else {
                    // Back through the corner: the loop this makes winds the other way and drops out.
                    path.push(p);
                    path.push(at(p, b));
                }
            }
            path.dedup();
            out.push(path);
        }
        if convex { Region(out) } else { Region(out).merged() }
    }

    /// Its corners that stick in (as seen from inside it, its convex ones) rounded to `r`: every
    /// place a disc of radius `r` can reach within it.
    pub fn open(&self, r: f64) -> Region {
        self.shrink(r).grow(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_rounds_a_boxs_corners_and_keeps_its_sides() {
        let b = Region::rect(0.0, 0.0, 20.0, 10.0);
        assert!((b.area() - 200.0).abs() < 1e-6);
        let inner = b.shrink(1.5);
        assert!((inner.area() - 17.0 * 7.0).abs() < 1e-4, "{}", inner.area());
        let o = b.open(1.5);
        let gone = 200.0 - o.area();
        assert!((gone - (4.0 - std::f64::consts::PI) * 2.25).abs() < 0.06, "{gone}");
        let xs: Vec<f64> = o.0[0].iter().map(|&p| unsnap(p)[0]).collect();
        assert_eq!(xs.iter().copied().fold(f64::MAX, f64::min), 0.0);
        assert_eq!(xs.iter().copied().fold(f64::MIN, f64::max), 20.0);
        assert!(b.shrink(5.5).is_empty());
        assert!((o.open(1.5).area() - o.area()).abs() < 1e-4, "rounding twice changes nothing");
    }

    #[test]
    fn holes_grow_and_shrink_the_other_way() {
        let b = Region::rect(0.0, 0.0, 20.0, 20.0).minus(&Region::rect(8.0, 8.0, 12.0, 12.0));
        assert_eq!(b.0.len(), 2);
        assert!((b.shrink(1.0).area() - (324.0 - (16.0 + 16.0 + 3.121))).abs() < 0.05);
        assert_eq!(b.grow(2.1).0.len(), 1, "the hole closes");
        let two = Region::rect(0.0, 0.0, 1.0, 1.0).union(&Region::rect(2.0, 0.0, 3.0, 1.0));
        assert_eq!(two.pieces().len(), 2);
    }
}
