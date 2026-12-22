//! Primitive solids (lofts of rounded rectangles, prisms, cylinders) and boolean helpers.

use boolmesh::prelude::*;

use crate::Mesh;

const SEG: usize = 8;
/// The smallest rounded corner an outline keeps; a smaller one is left sharp.
pub(crate) const ROUND_MIN: f64 = 0.3;

/// One horizontal ring of a rounded-rectangle loft: height, half extents and corner radius.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ring {
    pub z: f64,
    pub hx: f64,
    pub hy: f64,
    pub r: f64,
}

/// A ring inset `inset` mm from a `w` × `d` rounded rectangle of corner radius `r`.
pub(crate) fn inset(z: f64, w: f64, d: f64, r: f64, inset: f64) -> Ring {
    Ring { z, hx: w / 2.0 - inset, hy: d / 2.0 - inset, r: r - inset }
}

pub(crate) fn ring_points(c: [f64; 2], g: Ring) -> Vec<[f64; 3]> {
    let r = g.r.min(g.hx.min(g.hy) - 0.05).max(0.3);
    let corners = [
        (g.hx - r, g.hy - r, 0.0),
        (-(g.hx - r), g.hy - r, 90.0),
        (-(g.hx - r), -(g.hy - r), 180.0),
        (g.hx - r, -(g.hy - r), 270.0),
    ];
    let mut out = Vec::with_capacity(4 * (SEG + 1));
    for (cx, cy, a0) in corners {
        for i in 0..=SEG {
            let a = (a0 + 90.0 * i as f64 / SEG as f64).to_radians();
            out.push([c[0] + cx + r * a.cos(), c[1] + cy + r * a.sin(), g.z]);
        }
    }
    out
}

/// A closed solid through rings of equal point counts (bottom to top, each counter-clockwise),
/// capped by fans from each end ring's centroid.
pub(crate) fn loft_points(rings: Vec<Vec<[f64; 3]>>) -> Mesh {
    let n = rings[0].len();
    let mut m = Mesh::default();
    let centroid = |r: &[[f64; 3]]| {
        let s = r.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
        s.map(|v| v / r.len() as f64)
    };
    let (bc, tc) = (centroid(&rings[0]), centroid(&rings[rings.len() - 1]));
    let k = rings.len();
    for r in rings {
        m.pos.extend(r);
    }
    for j in 0..k - 1 {
        let (a, b) = (j * n, (j + 1) * n);
        for i in 0..n {
            let q = (i + 1) % n;
            m.tri.push([a + i, a + q, b + q]);
            m.tri.push([a + i, b + q, b + i]);
        }
    }
    let (bot, top) = (m.pos.len(), m.pos.len() + 1);
    m.pos.push(bc);
    m.pos.push(tc);
    let last = (k - 1) * n;
    for i in 0..n {
        let q = (i + 1) % n;
        m.tri.push([bot, q, i]);
        m.tri.push([top, last + i, last + q]);
    }
    m
}

/// A rounded-rectangle loft centred at `c`.
pub(crate) fn loft(c: [f64; 2], rings: &[Ring]) -> Mesh {
    loft_points(rings.iter().map(|g| ring_points(c, *g)).collect())
}

/// A straight prism over a convex counter-clockwise polygon.
pub(crate) fn prism(poly: &[[f64; 2]], z0: f64, z1: f64) -> Mesh {
    let ring = |z: f64| poly.iter().map(|p| [p[0], p[1], z]).collect();
    loft_points(vec![ring(z0), ring(z1)])
}

pub(crate) fn cuboid(x0: f64, y0: f64, x1: f64, y1: f64, z0: f64, z1: f64) -> Mesh {
    prism(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], z0, z1)
}

/// Turns a closed mesh's triangles outward if they wind inward.
pub(crate) fn orient(mut m: Mesh) -> Mesh {
    if crate::check(&m).volume_mm3 < 0.0 {
        for t in &mut m.tri {
            t.swap(1, 2);
        }
    }
    m
}

pub(crate) fn solid(m: &Mesh) -> Manifold {
    closed(m).expect("primitive solids are manifold")
}

/// A mesh as a solid, if it is a closed one.
pub(crate) fn closed(m: &Mesh) -> Option<Manifold> {
    let pos: Vec<f64> = m.pos.iter().flatten().copied().collect();
    let idx: Vec<usize> = m.tri.iter().flatten().copied().collect();
    Manifold::new(&pos, &idx).ok()
}

pub(crate) fn mesh(m: &Manifold) -> Mesh {
    let pos = m.ps.iter().map(|p| [p.x, p.y, p.z]).collect();
    let idx: Vec<usize> = m.hs.iter().map(|h| h.tail).collect();
    Mesh { pos, tri: idx.chunks(3).map(|c| [c[0], c[1], c[2]]).collect() }
}

pub(crate) fn union(a: &Manifold, b: &Mesh) -> Manifold {
    compute_boolean(a, &solid(b), OpType::Add).expect("union")
}

pub(crate) fn subtract(a: &Manifold, b: &Mesh) -> Manifold {
    compute_boolean(a, &solid(b), OpType::Subtract).expect("subtract")
}

/// A rectilinear outline (counter-clockwise corners) for lofting at different insets: convex
/// corners are rounded with radius `r` at inset 0 (and `r - inset` further in), as an opening of
/// the polygon by a disc of radius `r` gives them. Inside corners stay sharp, or with a fillet `fr`
/// are rounded with radius `fr` at inset 0 and `fr + inset` further in, so a wall between two
/// insets keeps its thickness round the corner.
pub(crate) struct Outline {
    /// The polygon pulled in by `r`: arcs are centred on its convex corners.
    core: Vec<[f64; 2]>,
    /// The polygon's corners themselves.
    corners: Vec<[f64; 2]>,
    /// Each corner's inward normals of the edges into and out of it, and whether it is convex.
    normals: Vec<([f64; 2], [f64; 2], bool)>,
    /// Each convex corner's radius at inset 0.
    r: Vec<f64>,
    fillet: Option<f64>,
}

impl Outline {
    /// `poly` is the outline at inset 0, before rounding.
    pub(crate) fn new(poly: &[[f64; 2]], r: f64, fillet: Option<f64>) -> Outline {
        Outline::with_radii(poly, &vec![r; poly.len()], fillet)
    }

    /// Like [`Outline::new`] with each corner's own radius `r[k]` (used where it is convex).
    pub(crate) fn with_radii(poly: &[[f64; 2]], r: &[f64], fillet: Option<f64>) -> Outline {
        let n = poly.len();
        let unit = |a: [f64; 2], b: [f64; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            [dx / l, dy / l]
        };
        let mut core = Vec::with_capacity(n);
        let mut normals = Vec::with_capacity(n);
        for k in 0..n {
            let (p, v, q) = (poly[(k + n - 1) % n], poly[k], poly[(k + 1) % n]);
            let (d1, d2) = (unit(p, v), unit(v, q));
            let (n1, n2) = ([-d1[1], d1[0]], [-d2[1], d2[0]]);
            let convex = d1[0] * d2[1] - d1[1] * d2[0] > 0.0;
            core.push([v[0] + r[k] * (n1[0] + n2[0]), v[1] + r[k] * (n1[1] + n2[1])]);
            normals.push((n1, n2, convex));
        }
        Outline { core, corners: poly.to_vec(), normals, r: r.to_vec(), fillet }
    }

    /// The ring `inset` mm in from the rounded outline, at height `z`: the same number of points at
    /// every inset, so rings loft into each other.
    pub(crate) fn ring(&self, z: f64, inset: f64) -> Vec<[f64; 3]> {
        let mut out = Vec::new();
        for (((c, v), &(n1, n2, convex)), r) in self.core.iter().zip(&self.corners).zip(&self.normals).zip(&self.r) {
            let rho = (r - inset).max(ROUND_MIN);
            if let (false, Some(fr)) = (convex, self.fillet) {
                // Tangent to both edges' insets: centred out past the corner, the same centre at
                // every inset (bar a sliver kept where an outward inset would close the arc).
                let rho = (fr + inset).max(0.05);
                let k = inset - rho;
                let o = [v[0] + k * (n1[0] + n2[0]), v[1] + k * (n1[1] + n2[1])];
                let a0 = n1[1].atan2(n1[0]);
                let mut sweep = n2[1].atan2(n2[0]) - a0;
                while sweep > std::f64::consts::PI {
                    sweep -= std::f64::consts::TAU;
                }
                while sweep <= -std::f64::consts::PI {
                    sweep += std::f64::consts::TAU;
                }
                for i in 0..=SEG / 2 {
                    let a = a0 + sweep * i as f64 / (SEG / 2) as f64;
                    out.push([o[0] + rho * a.cos(), o[1] + rho * a.sin(), z]);
                }
            } else if convex && r - inset <= ROUND_MIN + 1e-9 {
                // Too small to round, at this inset: a sharp corner, with the arc's points spread
                // along its edges.
                let p = [v[0] + inset * (n1[0] + n2[0]), v[1] + inset * (n1[1] + n2[1])];
                let (d1, d2) = ([n1[1], -n1[0]], [n2[1], -n2[0]]);
                for i in 0..=SEG {
                    let s = ROUND_MIN * (1.0 - 2.0 * i as f64 / SEG as f64);
                    let d = if s >= 0.0 { [-d1[0] * s, -d1[1] * s] } else { [-d2[0] * s, -d2[1] * s] };
                    out.push([p[0] + d[0], p[1] + d[1], z]);
                }
            } else if convex {
                let a0 = (-n1[1]).atan2(-n1[0]);
                let a1 = (-n2[1]).atan2(-n2[0]);
                let mut sweep = a1 - a0;
                while sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                for i in 0..=SEG {
                    let a = a0 + sweep * i as f64 / SEG as f64;
                    out.push([c[0] + rho * a.cos(), c[1] + rho * a.sin(), z]);
                }
            } else {
                out.push([c[0] - rho * (n1[0] + n2[0]), c[1] - rho * (n1[1] + n2[1]), z]);
            }
        }
        out
    }

    /// A solid through rings of this outline: (z, inset) bottom to top.
    pub(crate) fn loft(&self, rings: &[(f64, f64)]) -> Mesh {
        loft_poly(rings.iter().map(|&(z, i)| self.ring(z, i)).collect())
    }
}

/// Like [`loft_points`], for rings that may be concave: the end caps are ear-clipped.
pub(crate) fn loft_poly(rings: Vec<Vec<[f64; 3]>>) -> Mesh {
    let n = rings[0].len();
    let k = rings.len();
    let cap = triangulate(&rings[0].iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>());
    let mut m = Mesh::default();
    for r in rings {
        m.pos.extend(r);
    }
    for j in 0..k - 1 {
        let (a, b) = (j * n, (j + 1) * n);
        for i in 0..n {
            let q = (i + 1) % n;
            m.tri.push([a + i, a + q, b + q]);
            m.tri.push([a + i, b + q, b + i]);
        }
    }
    let last = (k - 1) * n;
    for [a, b, c] in cap {
        m.tri.push([a, c, b]);
        m.tri.push([last + a, last + b, last + c]);
    }
    m
}

/// Ear-clipping triangulation of a simple counter-clockwise polygon: triangles of its indices,
/// counter-clockwise.
pub(crate) fn triangulate(p: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(p.len().saturating_sub(2));
    while idx.len() > 3 {
        let n = idx.len();
        let mut cut = None;
        for k in 0..n {
            let (a, b, c) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
            if cross(p[a], p[b], p[c]) <= 1e-12 {
                continue;
            }
            let inside = idx.iter().any(|&o| {
                o != a
                    && o != b
                    && o != c
                    && cross(p[a], p[b], p[o]) >= -1e-12
                    && cross(p[b], p[c], p[o]) >= -1e-12
                    && cross(p[c], p[a], p[o]) >= -1e-12
            });
            if !inside {
                cut = Some(k);
                break;
            }
        }
        // A degenerate remainder (collinear points): clip the flattest corner anyway.
        let k = cut.unwrap_or(0);
        let (a, b, c) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
        if cross(p[a], p[b], p[c]).abs() > 1e-12 {
            out.push([a, b, c]);
        }
        idx.remove(k);
    }
    if idx.len() == 3 && cross(p[idx[0]], p[idx[1]], p[idx[2]]).abs() > 1e-12 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}
