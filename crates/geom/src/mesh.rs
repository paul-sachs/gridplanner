use std::collections::{HashMap, HashSet};

/// An indexed triangle mesh in mm, Z up, triangles counter-clockwise seen from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub pos: Vec<[f64; 3]>,
    pub tri: Vec<[usize; 3]>,
}

impl Mesh {
    /// Joins meshes without merging anything: disjoint solids become one multi-part mesh.
    pub fn concat(parts: impl IntoIterator<Item = Mesh>) -> Mesh {
        let mut out = Mesh::default();
        for m in parts {
            let o = out.pos.len();
            out.pos.extend(m.pos);
            out.tri.extend(m.tri.into_iter().map(|t| t.map(|i| i + o)));
        }
        out
    }

    /// Axis-aligned bounds: (min, max).
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    pub fn size(&self) -> [f64; 3] {
        let (lo, hi) = self.bounds();
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
    }

    pub fn translate(mut self, d: [f64; 3]) -> Mesh {
        for p in &mut self.pos {
            for k in 0..3 {
                p[k] += d[k];
            }
        }
        self
    }

    /// Binary STL bytes.
    pub fn stl(&self, name: &str) -> Vec<u8> {
        let mut out = vec![0u8; 80];
        let n = name.len().min(80);
        out[..n].copy_from_slice(&name.as_bytes()[..n]);
        out.extend((self.tri.len() as u32).to_le_bytes());
        for t in &self.tri {
            let [a, b, c] = t.map(|i| self.pos[i]);
            let n = normal(a, b, c);
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            for x in n {
                out.extend(((x / l) as f32).to_le_bytes());
            }
            for p in [a, b, c] {
                for x in p {
                    out.extend((x as f32).to_le_bytes());
                }
            }
            out.extend([0u8, 0]);
        }
        out
    }
}

/// The parts of a mesh's triangles inside the vertical prism over `rect` ([x0, y0, x1, y1]),
/// for drawing; the cut edges are left open.
pub(crate) fn clip_xy(m: &Mesh, rect: [f64; 4]) -> Mesh {
    let mut out = Mesh::default();
    for t in &m.tri {
        let mut poly: Vec<[f64; 3]> = t.iter().map(|&i| m.pos[i]).collect();
        for (k, keep_above) in [(0, true), (1, true), (2, false), (3, false)] {
            let axis = k % 2;
            let inside = |p: &[f64; 3]| if keep_above { p[axis] >= rect[k] } else { p[axis] <= rect[k] };
            let mut next = Vec::with_capacity(poly.len() + 2);
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                if inside(&a) {
                    next.push(a);
                }
                if inside(&a) != inside(&b) {
                    let u = (rect[k] - a[axis]) / (b[axis] - a[axis]);
                    next.push([0, 1, 2].map(|j| a[j] + u * (b[j] - a[j])));
                }
            }
            poly = next;
            if poly.len() < 3 {
                break;
            }
        }
        if poly.len() >= 3 {
            let o = out.pos.len();
            out.pos.extend(&poly);
            out.tri.extend((1..poly.len() - 1).map(|i| [o, o + i, o + i + 1]));
        }
    }
    out
}

fn normal(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

/// Edge-manifold, consistently oriented and closed, with Euler characteristic and signed volume.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub triangles: usize,
    pub vertices: usize,
    pub boundary_edges: usize,
    pub nonmanifold_edges: usize,
    pub misoriented_edges: usize,
    pub degenerate: usize,
    pub euler: i64,
    pub volume_mm3: f64,
}

impl Check {
    pub fn watertight(&self) -> bool {
        self.triangles > 0
            && self.boundary_edges == 0
            && self.nonmanifold_edges == 0
            && self.misoriented_edges == 0
            && self.volume_mm3 > 0.0
    }
}

pub fn check(m: &Mesh) -> Check {
    let mut directed: HashMap<(usize, usize), u32> = HashMap::new();
    let (mut vol, mut degenerate) = (0.0, 0);
    for t in &m.tri {
        for k in 0..3 {
            *directed.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
        let [a, b, c] = t.map(|i| m.pos[i]);
        let cr = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
        vol += (a[0] * cr[0] + a[1] * cr[1] + a[2] * cr[2]) / 6.0;
        let n = normal(a, b, c);
        if (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() < 1e-12 {
            degenerate += 1;
        }
    }
    let (mut boundary, mut nonmanifold, mut misoriented) = (0, 0, 0);
    let mut undirected: HashMap<(usize, usize), u32> = HashMap::new();
    for (&(a, b), &n) in &directed {
        if n > 1 {
            misoriented += 1;
        }
        if !directed.contains_key(&(b, a)) {
            boundary += 1;
        }
        *undirected.entry((a.min(b), a.max(b))).or_default() += n;
    }
    nonmanifold += undirected.values().filter(|&&n| n > 2).count();
    let used: HashSet<usize> = m.tri.iter().flatten().copied().collect();
    let euler = used.len() as i64 - undirected.len() as i64 + m.tri.len() as i64;
    Check {
        triangles: m.tri.len(),
        vertices: used.len(),
        boundary_edges: boundary,
        nonmanifold_edges: nonmanifold,
        misoriented_edges: misoriented,
        degenerate,
        euler,
        volume_mm3: vol,
    }
}
