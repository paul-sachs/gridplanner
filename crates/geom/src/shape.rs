//! Primitive solids (lofts of rounded rectangles, prisms, cylinders) and boolean helpers.

use boolmesh::prelude::*;

use crate::Mesh;

const SEG: usize = 8;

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

fn ring_points(c: [f64; 2], g: Ring) -> Vec<[f64; 3]> {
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
fn loft_points(rings: Vec<Vec<[f64; 3]>>) -> Mesh {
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

pub(crate) fn cylinder(c: [f64; 2], r: f64, z0: f64, z1: f64) -> Mesh {
    let n = 32;
    let poly: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect();
    prism(&poly, z0, z1)
}

pub(crate) fn solid(m: &Mesh) -> Manifold {
    let pos: Vec<f64> = m.pos.iter().flatten().copied().collect();
    let idx: Vec<usize> = m.tri.iter().flatten().copied().collect();
    Manifold::new(&pos, &idx).expect("primitive solids are manifold")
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
