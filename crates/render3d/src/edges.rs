//! Feature edges of a mesh for the line-work pass: creases are always drawn, gently bent edges
//! only where they turn into the silhouette.

use std::collections::HashMap;

use gridplanner_geom::Mesh;

/// One edge in drawer space (Y up, mm) with the normals of the faces either side of it.
#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub na: [f32; 3],
    pub nb: [f32; 3],
    /// Drawn only where it is on the silhouette (its faces meet at a shallow angle).
    pub silhouette_only: bool,
}

/// Faces meeting at more than this angle (40°) make a crease, drawn whenever it shows; a rounded
/// edge's facets meet at less, and are shaded as one surface.
pub(crate) const CREASE_COS: f64 = 0.766;
/// Faces closer to flat than this never draw their shared edge.
const FLAT_COS: f64 = 0.99995;

/// The edges of `m` (Z up) worth drawing, converted to drawer space (Y up). Vertices are matched
/// by position, so meshes that repeat vertices (or are left open) work too.
pub fn feature_edges(m: &Mesh) -> Vec<Edge> {
    let q = |p: [f64; 3]| p.map(|v| (v * 1e3).round() as i64);
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut pts: Vec<[f64; 3]> = Vec::new();
    let mut id = |p: [f64; 3]| {
        *ids.entry(q(p)).or_insert_with(|| {
            pts.push(p);
            pts.len() - 1
        })
    };
    let mut faces: HashMap<(usize, usize), Vec<[f64; 3]>> = HashMap::new();
    for t in &m.tri {
        let v = t.map(|i| m.pos[i]);
        let (u, w) = (
            [v[1][0] - v[0][0], v[1][1] - v[0][1], v[1][2] - v[0][2]],
            [v[2][0] - v[0][0], v[2][1] - v[0][1], v[2][2] - v[0][2]],
        );
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len < 1e-12 {
            continue;
        }
        let n = n.map(|c| c / len);
        let k = v.map(&mut id);
        for (a, b) in [(k[0], k[1]), (k[1], k[2]), (k[2], k[0])] {
            if a != b {
                faces.entry((a.min(b), a.max(b))).or_default().push(n);
            }
        }
    }
    let up = |p: [f64; 3]| [p[0] as f32, p[2] as f32, p[1] as f32];
    let mut out = Vec::new();
    for ((a, b), ns) in faces {
        let (na, nb, sil) = match ns.as_slice() {
            [n] => (*n, *n, false),
            [n1, n2] => {
                let d = n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2];
                if d > FLAT_COS {
                    continue;
                }
                (*n1, *n2, d > CREASE_COS)
            }
            _ => (ns[0], ns[1], false),
        };
        out.push(Edge { a: up(pts[a]), b: up(pts[b]), na: up(na), nb: up(nb), silhouette_only: sil });
    }
    out.sort_by(|x, y| x.a.partial_cmp(&y.a).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_twelve_creases_and_no_face_diagonals() {
        let p = |x: f64, y: f64, z: f64| [x, y, z];
        let pos = vec![
            p(0., 0., 0.),
            p(1., 0., 0.),
            p(1., 1., 0.),
            p(0., 1., 0.),
            p(0., 0., 1.),
            p(1., 0., 1.),
            p(1., 1., 1.),
            p(0., 1., 1.),
        ];
        let tri = vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let edges = feature_edges(&Mesh { pos, tri });
        assert_eq!(edges.len(), 12);
        assert!(edges.iter().all(|e| !e.silhouette_only));
    }
}
