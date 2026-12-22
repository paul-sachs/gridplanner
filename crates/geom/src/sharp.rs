//! Finds the hard edges of a mesh: where its surface turns sharply instead of round a fillet.

use std::collections::HashMap;

use crate::Mesh;

/// One hard edge: its ends, how far the surface turns there in degrees, and whether it is
/// convex (a corner sticking out) rather than concave (a seam).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharpEdge {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub deg: f64,
    pub convex: bool,
}

impl SharpEdge {
    pub fn len(&self) -> f64 {
        (0..3).map(|k| (self.a[k] - self.b[k]).powi(2)).sum::<f64>().sqrt()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0.0
    }

    pub fn mid(&self) -> [f64; 3] {
        [0, 1, 2].map(|k| (self.a[k] + self.b[k]) / 2.0)
    }
}

/// Faces narrower than this (mm, across the edge) are slivers: a hard edge hiding behind one
/// still counts, so the surface is followed across it to the next real face.
const SLIVER: f64 = 0.06;

/// Every edge of a closed mesh where its surface turns by more than `min_deg`, seen across any
/// slivers beside it. Rounded edges are made of facets that each turn less.
pub fn sharp_edges(m: &Mesh, min_deg: f64) -> Vec<SharpEdge> {
    let q = |p: [f64; 3]| p.map(|v| (v * 1e4).round() as i64);
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut pts: Vec<[f64; 3]> = Vec::new();
    let vert: Vec<usize> = m
        .pos
        .iter()
        .map(|&p| {
            *ids.entry(q(p)).or_insert_with(|| {
                pts.push(p);
                pts.len() - 1
            })
        })
        .collect();
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross =
        |u: [f64; 3], v: [f64; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let len = |u: [f64; 3]| dot(u, u).sqrt();
    let mut tris: Vec<([usize; 3], [f64; 3], f64)> = Vec::new();
    let mut sides: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for t in &m.tri {
        let t = t.map(|i| vert[i]);
        if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
            continue;
        }
        let n = cross(sub(pts[t[1]], pts[t[0]]), sub(pts[t[2]], pts[t[0]]));
        let twice = len(n);
        let unit = if twice > 0.0 { n.map(|v| v / twice) } else { [0.0; 3] };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            sides.entry((a.min(b), a.max(b))).or_default().push(tris.len());
        }
        tris.push((t, unit, twice));
    }
    let long = |a: usize, b: usize| len(sub(pts[a], pts[b]));
    // How wide a triangle is, square to its longest side.
    let width = |i: usize| {
        let (t, _, twice) = tris[i];
        twice / long(t[0], t[1]).max(long(t[1], t[2])).max(long(t[2], t[0]))
    };
    // The real faces met going from face `f` into triangle `i` across the edge `from`, each with
    // the edge on the way where the surface turns most.
    let beyond = |f: usize, i: usize, from: (usize, usize)| -> Vec<(usize, (usize, usize))> {
        struct At {
            i: usize,
            from: (usize, usize),
            n: [f64; 3],
            most: (f64, (usize, usize)),
        }
        let step = |n: [f64; 3], most: (f64, (usize, usize)), i: usize, e: (usize, usize)| {
            // A sliver of no width says nothing of where it faces.
            let to = if tris[i].2 < 1e-9 { n } else { tris[i].1 };
            let turn = dot(n, to);
            At { i, from: e, n: to, most: if turn < most.0 { (turn, e) } else { most } }
        };
        let (mut out, mut seen) = (Vec::new(), vec![i]);
        let mut todo = vec![step(tris[f].1, (f64::MAX, from), i, from)];
        while let Some(At { i, from, n, most }) = todo.pop() {
            if width(i) >= SLIVER {
                out.push((i, most.1));
                continue;
            }
            if seen.len() > 12 {
                break;
            }
            let t = tris[i].0;
            // Across the sliver: its long sides, not round its tips.
            for k in 0..3 {
                let e = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                if e == from || long(e.0, e.1) < SLIVER {
                    continue;
                }
                for &j in &sides[&e] {
                    if !seen.contains(&j) {
                        seen.push(j);
                        todo.push(step(n, most, j, e));
                    }
                }
            }
        }
        out
    };
    let mut out = Vec::new();
    for (&(a, b), faces) in &sides {
        if long(a, b) < SLIVER {
            continue;
        }
        for &f in faces {
            if width(f) < SLIVER {
                continue;
            }
            let (_, nf, _) = tris[f];
            let mut worst: Option<(f64, bool, (usize, usize))> = None;
            for &g in faces.iter().filter(|&&g| g != f) {
                for (h, at) in beyond(f, g, (a, b)) {
                    if h == f || (h == g && f > g) {
                        continue;
                    }
                    let (t, nh, _) = tris[h];
                    let deg = dot(nf, nh).clamp(-1.0, 1.0).acos().to_degrees();
                    if deg > min_deg && worst.is_none_or(|w| deg > w.0) {
                        let c = [0, 1, 2].map(|k| (pts[t[0]][k] + pts[t[1]][k] + pts[t[2]][k]) / 3.0);
                        worst = Some((deg, dot(nf, sub(c, pts[at.0])) < 0.0, at));
                    }
                }
            }
            if let Some((deg, convex, (a, b))) = worst {
                out.push(SharpEdge { a: pts[a], b: pts[b], deg, convex });
            }
        }
    }
    out.sort_by(|x, y| (x.a, x.b).partial_cmp(&(y.a, y.b)).unwrap_or(std::cmp::Ordering::Equal));
    out
}
