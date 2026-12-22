//! Builds a solid from its plan at a stack of heights: between two heights its surface runs from
//! one plan's edge to the other's, so a wall is where they coincide and a slope, a round or a flat
//! step is where they don't. Any plan may follow any other: pieces can join, split and end.

use std::collections::{HashMap, HashSet};

use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::Mesh;
use crate::region::{Pt, Region, unsnap};

type Edge = (usize, usize);

fn key(a: usize, b: usize) -> Edge {
    (a.min(b), a.max(b))
}

fn sub(a: Pt, b: Pt) -> [i64; 2] {
    [a[0] as i64 - b[0] as i64, a[1] as i64 - b[1] as i64]
}

fn cross(a: [i64; 2], b: [i64; 2]) -> i128 {
    a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128
}

fn dot(a: [i64; 2], b: [i64; 2]) -> i128 {
    a[0] as i128 * b[0] as i128 + a[1] as i128 * b[1] as i128
}

/// Points this few grid steps apart, or off an edge, are on it: a few millionths of a millimetre.
const SAME: i32 = 4;

/// One point for each lot of points a hair apart, whichever plan they are in.
#[derive(Default)]
struct Points(HashMap<Pt, Vec<Pt>>);

impl Points {
    fn one(&mut self, p: Pt) -> Pt {
        let cell = |v: i32| v.div_euclid(4 * SAME);
        let c = [cell(p[0]), cell(p[1])];
        for i in -1..=1 {
            for j in -1..=1 {
                let near = |q: &&Pt| (p[0] - q[0]).abs() <= SAME && (p[1] - q[1]).abs() <= SAME;
                if let Some(q) = self.0.get(&[c[0] + i, c[1] + j]).and_then(|l| l.iter().find(near)) {
                    return *q;
                }
            }
        }
        self.0.entry(c).or_default().push(p);
        p
    }

    fn snap(&mut self, plan: &mut Region) {
        for ring in &mut plan.0 {
            for p in ring.iter_mut() {
                *p = self.one(*p);
            }
            ring.dedup();
            while ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
        }
        plan.0.retain(|r| r.len() > 2);
    }
}

/// Whether `p` lies on the edge `a`–`b` between its ends, to within a hair.
fn on_edge(p: Pt, a: Pt, b: Pt) -> bool {
    if p == a || p == b {
        return false;
    }
    let (d, u) = (sub(b, a), sub(p, a));
    let l2 = dot(d, d);
    let t = dot(u, d);
    if t <= 0 || t >= l2 {
        return false;
    }
    let c = cross(d, u) as f64;
    c.abs() <= SAME as f64 * (l2 as f64).sqrt()
}

/// Where two edges cross in their middles.
fn meet(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let (r, s) = (sub(b, a), sub(d, c));
    let side = |o: Pt, v: [i64; 2], p: Pt| cross(v, sub(p, o)).signum();
    if side(a, r, c) * side(a, r, d) >= 0 || side(c, s, a) * side(c, s, b) >= 0 {
        return None;
    }
    let t = cross(sub(c, a), s) as f64 / cross(r, s) as f64;
    let p = [0, 1].map(|k| (a[k] as f64 + t * r[k] as f64).round() as i32);
    Some(p)
}

/// Lines a hair apart along one axis are one: every coordinate moved to the commonest within
/// `CLOSE` grid steps, so walls that ran a little off true stand upright and fall together.
fn straighten(plans: &mut [Region]) {
    for k in 0..2 {
        let mut count: HashMap<i32, usize> = HashMap::new();
        for p in plans.iter().flat_map(|p| p.0.iter().flatten()) {
            *count.entry(p[k]).or_default() += 1;
        }
        let mut all: Vec<i32> = count.keys().copied().collect();
        all.sort_unstable();
        let mut first = all.clone();
        first.sort_by_key(|v| (std::cmp::Reverse(count[v]), *v));
        let mut to: HashMap<i32, i32> = HashMap::with_capacity(all.len());
        for v in first.into_iter().filter(|v| count[v] > 1) {
            if !to.contains_key(&v) {
                let near = &all[all.partition_point(|o| *o < v - CLOSE)..all.partition_point(|o| *o <= v + CLOSE)];
                near.iter().for_each(|o| {
                    to.entry(*o).or_insert(v);
                });
            }
        }
        for p in plans.iter_mut().flat_map(|p| p.0.iter_mut().flatten()) {
            p[k] = to.get(&p[k]).copied().unwrap_or(p[k]);
        }
    }
}

/// See [`straighten`]: about a ten-thousandth of a millimetre.
const CLOSE: i32 = 128;

/// Every ring's points, with those another plan has along its edges (or where the two cross) put
/// into it too, so that where neighbouring plans share an edge they share its ends.
fn share_points(plans: &mut [Region], points: &mut Points) {
    for p in plans.iter_mut() {
        points.snap(p);
    }
    type Ins = Vec<(usize, usize, Pt)>;
    let clash = |a: &Region, b: &Region, points: &mut Points| -> (Ins, Ins) {
        let (mut ia, mut ib) = (Vec::new(), Vec::new());
        // Edges of b by their left end, so each edge of a only meets those that overlap it.
        let mut eb: Vec<(i32, i32, usize, usize)> = Vec::new();
        for (r, ring) in b.0.iter().enumerate() {
            for i in 0..ring.len() {
                let (p, q) = (ring[i][0], ring[(i + 1) % ring.len()][0]);
                eb.push((p.min(q), p.max(q), r, i));
            }
        }
        eb.sort_unstable();
        let widest = eb.iter().map(|e| e.1 as i64 - e.0 as i64).max().unwrap_or(0);
        for (r, ring) in a.0.iter().enumerate() {
            for i in 0..ring.len() {
                let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
                let (x0, x1) = (p[0].min(q[0]) as i64 - 2, p[0].max(q[0]) as i64 + 2);
                let (y0, y1) = (p[1].min(q[1]) - 2, p[1].max(q[1]) + 2);
                let start = eb.partition_point(|e| (e.0 as i64) < x0 - widest);
                for &(lo, hi, rb, j) in &eb[start..] {
                    if lo as i64 > x1 {
                        break;
                    }
                    let other = &b.0[rb];
                    let (c, d) = (other[j], other[(j + 1) % other.len()]);
                    if (hi as i64) < x0 || c[1].max(d[1]) < y0 || c[1].min(d[1]) > y1 {
                        continue;
                    }
                    if on_edge(c, p, q) {
                        ia.push((r, i, c));
                    }
                    if on_edge(p, c, d) {
                        ib.push((rb, j, p));
                    }
                    if p != c
                        && p != d
                        && q != c
                        && q != d
                        && !on_edge(c, p, q)
                        && !on_edge(d, p, q)
                        && !on_edge(p, c, d)
                        && !on_edge(q, c, d)
                        && let Some(x) = meet(p, q, c, d).map(|x| points.one(x))
                    {
                        if x != p && x != q {
                            ia.push((r, i, x));
                        }
                        if x != c && x != d {
                            ib.push((rb, j, x));
                        }
                    }
                }
            }
        }
        (ia, ib)
    };
    let insert = |plan: &mut Region, mut ins: Ins, points: &mut Points| {
        // From the last place back, and along an edge from its far end, so indices hold.
        ins.sort_by(|x, y| {
            let far = |e: &(usize, usize, Pt)| {
                let a = plan.0[e.0][e.1];
                dot(sub(e.2, a), sub(e.2, a))
            };
            (y.0, y.1).cmp(&(x.0, x.1)).then_with(|| far(y).cmp(&far(x)))
        });
        ins.dedup();
        for (r, i, p) in ins {
            plan.0[r].insert(i + 1, p);
        }
        points.snap(plan);
    };
    let n = plans.len();
    let mut dirty = vec![true; n];
    let mut touched = vec![true; n];
    for round in 0..12 {
        let mut next = vec![false; n];
        for k in 0..n.saturating_sub(1) {
            // Up, then down, so what one plan passes on gets all the way along a wall.
            let k = if round % 2 == 0 { k } else { n - 2 - k };
            if !(dirty[k] || dirty[k + 1] || next[k] || next[k + 1]) {
                continue;
            }
            // Its own points on its own edges too, where it touches itself.
            for j in [k, k + 1] {
                if touched[j] {
                    touched[j] = false;
                    let (ia, _) = clash(&plans[j], &plans[j], points);
                    if !ia.is_empty() {
                        insert(&mut plans[j], ia, points);
                        next[j] = true;
                    }
                }
            }
            if plans[k] == plans[k + 1] {
                continue;
            }
            let (ia, ib) = clash(&plans[k], &plans[k + 1], points);
            if !ia.is_empty() {
                insert(&mut plans[k], ia, points);
                (next[k], touched[k]) = (true, true);
            }
            if !ib.is_empty() {
                insert(&mut plans[k + 1], ib, points);
                (next[k + 1], touched[k + 1]) = (true, true);
            }
        }
        dirty = next;
        if !dirty.iter().any(|d| *d) {
            break;
        }
    }
}

/// Points put into the long straight edges of `b` opposite the corners of `a` beside them (no
/// more than `reach` mm off), so the surface between the two follows `a`'s bends instead of
/// spanning them in one long facet.
fn match_corners(a: &Region, b: &mut Region, reach: f64) {
    let edges: HashSet<(Pt, Pt)> =
        a.0.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).collect();
    for ring in &mut b.0 {
        let n = ring.len();
        let mut out = Vec::with_capacity(n + 8);
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            out.push(p);
            let d = sub(q, p);
            let l = (dot(d, d) as f64).sqrt();
            if l < NEAR || edges.contains(&(p, q)) {
                continue;
            }
            let mut add: Vec<(f64, Pt)> = Vec::new();
            for &c in a.0.iter().flatten() {
                let u = sub(c, p);
                let (t, off) = (dot(u, d) as f64 / l, (cross(d, u) as f64).abs() / l);
                if off > reach * NEAR || t < NEAR / 20.0 || l - t < NEAR / 20.0 {
                    continue;
                }
                if add.iter().all(|o| (o.0 - t).abs() > NEAR / 20.0) {
                    add.push((t, [0, 1].map(|k| (p[k] as f64 + t / l * d[k] as f64).round() as i32)));
                }
            }
            add.sort_by(|x, y| x.0.total_cmp(&y.0));
            out.extend(add.into_iter().map(|x| x.1));
        }
        *ring = out;
    }
}

/// One millimetre, about, in grid steps.
const NEAR: f64 = 1e6;

/// The closed solid whose plan at each height is the region given for it, bottom to top. Two
/// plans at one height make a flat step.
pub(crate) fn stack(levels: Vec<(f64, Region)>) -> Mesh {
    let (mut zs, mut plans): (Vec<f64>, Vec<Region>) = levels.into_iter().unzip();
    let (Some(&first), Some(&last)) = (zs.first(), zs.last()) else { return Mesh::default() };
    // Heights a rounding error apart are one.
    for k in 1..zs.len() {
        if zs[k] - zs[k - 1] < 1e-6 {
            zs[k] = zs[k - 1];
        }
    }
    zs.insert(0, first);
    plans.insert(0, Region::default());
    zs.push(last.max(zs[zs.len() - 1]));
    plans.push(Region::default());
    straighten(&mut plans);
    let mut points = Points::default();
    share_points(&mut plans, &mut points);
    for k in 1..plans.len() {
        let (low, high) = plans.split_at_mut(k);
        let (a, b) = (&mut low[k - 1], &mut high[0]);
        if zs[k - 1] < zs[k] && a != b {
            let reach = 2.0 * (zs[k] - zs[k - 1]) + 0.3;
            match_corners(a, b, reach);
            match_corners(b, a, reach);
        }
    }
    share_points(&mut plans, &mut points);
    // Heights that are equal share their points.
    let mut level = vec![0; zs.len()];
    for k in 1..zs.len() {
        level[k] = if zs[k] == zs[k - 1] { level[k - 1] } else { k };
    }
    let mut out = Out { zs: &zs, steps: Vec::new(), step: 0, ids: HashMap::new(), mesh: Mesh::default() };
    for k in 0..plans.len() - 1 {
        out.step = k;
        between(&plans[k], &plans[k + 1], level[k], level[k + 1], &mut out);
    }
    part(&mut out.mesh, &out.steps);
    out.mesh
}

/// Where the surfaces just under and just over a plan both cut the same corner, flat, their
/// triangles would share an edge: one's gets a point of its own along it. `steps` says which two
/// plans each triangle is between.
fn part(mesh: &mut Mesh, steps: &[usize]) {
    let mut steps = steps.to_vec();
    for round in 0..8 {
        let mut flat: Vec<(Edge, usize)> = Vec::new();
        for (f, t) in mesh.tri.iter().enumerate() {
            for k in 0..3 {
                let e = key(t[k], t[(k + 1) % 3]);
                if mesh.pos[e.0][2] == mesh.pos[e.1][2] {
                    flat.push((e, f));
                }
            }
        }
        flat.sort_unstable();
        let mut done: HashSet<usize> = HashSet::new();
        let mut again = false;
        for l in flat.chunk_by(|a, b| a.0 == b.0).filter(|l| l.len() > 2) {
            let mut all: Vec<usize> = l.iter().map(|x| x.1).collect();
            all.sort_by_key(|&f| steps[f]);
            // Faces of one step either side of the edge are a chord's; one alone is an outline's.
            let steps_of: Vec<Vec<usize>> =
                all.chunk_by(|&a, &b| steps[a] == steps[b]).map(<[usize]>::to_vec).collect();
            let chords = steps_of.iter().filter(|c| c.len() == 2);
            for (i, two) in chords.skip(steps_of.iter().all(|c| c.len() == 2) as usize).enumerate() {
                again = true;
                if two.iter().any(|f| done.contains(f)) {
                    continue;
                }
                done.extend(two);
                let (a, b) = l[0].0;
                let at = 1.0 / (2 + i + round) as f64;
                let (p, q) = (mesh.pos[a], mesh.pos[b]);
                mesh.pos.push([0, 1, 2].map(|k| p[k] + at * (q[k] - p[k])));
                let m = mesh.pos.len() - 1;
                for &f in two {
                    let t = mesh.tri[f];
                    mesh.tri[f] = t.map(|v| if v == b { m } else { v });
                    mesh.tri.push(t.map(|v| if v == a { m } else { v }));
                    steps.push(steps[f]);
                }
            }
        }
        if !again {
            break;
        }
    }
}

struct Out<'a> {
    zs: &'a [f64],
    /// Which plan each triangle stands on.
    steps: Vec<usize>,
    step: usize,
    ids: HashMap<(Pt, usize), usize>,
    mesh: Mesh,
}

impl Out<'_> {
    fn id(&mut self, p: Pt, level: usize) -> usize {
        *self.ids.entry((p, level)).or_insert_with(|| {
            let [x, y] = unsnap(p);
            self.mesh.pos.push([x, y, self.zs[level]]);
            self.mesh.pos.len() - 1
        })
    }

    /// A flat or upright polygon of three or four points, repeats dropped.
    fn face(&mut self, pts: &[(Pt, usize)]) {
        let mut ids: Vec<usize> = pts.iter().map(|&(p, l)| self.id(p, l)).collect();
        ids.dedup();
        while ids.len() > 1 && ids.first() == ids.last() {
            ids.pop();
        }
        for i in 1..ids.len().saturating_sub(1) {
            let t = [ids[0], ids[i], ids[i + 1]];
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                self.mesh.tri.push(t);
                self.steps.push(self.step);
            }
        }
    }
}

/// The surface between plan `a` at height `la` and plan `b` at height `lb` above it.
fn between(a: &Region, b: &Region, la: usize, lb: usize, out: &mut Out) {
    let mut pts: Vec<Pt> = Vec::new();
    let mut ids: HashMap<Pt, usize> = HashMap::new();
    // How often each edge is on each plan's outline.
    let mut lines: HashMap<Edge, [u8; 2]> = HashMap::new();
    // Which way the first plan's outline runs along each: from its key's first point or its second.
    let mut ways: HashMap<Edge, bool> = HashMap::new();
    for (which, plan) in [a, b].into_iter().enumerate() {
        for ring in &plan.0 {
            let ring: Vec<usize> = ring
                .iter()
                .map(|&p| {
                    *ids.entry(p).or_insert_with(|| {
                        pts.push(p);
                        pts.len() - 1
                    })
                })
                .collect();
            for i in 0..ring.len() {
                let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
                if p != q {
                    lines.entry(key(p, q)).or_default()[which] += 1;
                    if which == 0 {
                        ways.insert(key(p, q), p < q);
                    }
                }
            }
        }
    }
    lines.retain(|_, n| n[0] % 2 + n[1] % 2 > 0);
    if a != b {
        faces(&pts, &lines, &ways, la, lb, out);
    }
    if la == lb {
        return;
    }
    // Upright walls where both outlines run together.
    for ring in &a.0 {
        for i in 0..ring.len() {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            let (Some(&ip), Some(&iq)) = (ids.get(&p), ids.get(&q)) else { continue };
            if p == q || lines.get(&key(ip, iq)).is_none_or(|n| n.map(|c| c % 2) != [1, 1]) {
                continue;
            }
            if b.0.iter().any(|r| (0..r.len()).any(|j| r[j] == p && r[(j + 1) % r.len()] == q)) {
                out.face(&[(p, la), (q, la), (q, lb), (p, lb)]);
            }
        }
    }
}

/// The surface where one plan covers ground the other doesn't.
fn faces(pts: &[Pt], lines: &HashMap<Edge, [u8; 2]>, ways: &HashMap<Edge, bool>, la: usize, lb: usize, out: &mut Out) {
    let mut edges: Vec<[usize; 2]> = lines.keys().map(|e| [e.0, e.1]).collect();
    edges.sort_unstable();
    let verts: Vec<Point2<f64>> = pts.iter().map(|p| Point2::new(p[0] as f64, p[1] as f64)).collect();
    if verts.len() < 3 {
        return;
    }
    let cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::try_bulk_load_cdt(verts, edges, |_| ())
        .expect("plans have finite points");
    let index: HashMap<Pt, usize> = pts.iter().enumerate().map(|(i, &p)| (p, i)).collect();
    let tris: Vec<[usize; 3]> = cdt
        .inner_faces()
        .map(|f| f.vertices().map(|v| index[&[v.position().x as i32, v.position().y as i32]]))
        .collect();
    let mut sides: HashMap<Edge, [Option<usize>; 2]> = HashMap::with_capacity(tris.len() * 2);
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let s = sides.entry(key(t[k], t[(k + 1) % 3])).or_default();
            if s[0].is_none() { s[0] = Some(i) } else { s[1] = Some(i) }
        }
    }
    // Which plans cover each triangle: worked in from outside, changing at each outline.
    let line = |e: &Edge| lines.get(e).map_or([false; 2], |n| [n[0] % 2 == 1, n[1] % 2 == 1]);
    let mut inside: Vec<Option<[bool; 2]>> = vec![None; tris.len()];
    let mut todo: Vec<(usize, [bool; 2])> =
        sides.iter().filter(|(_, s)| s[1].is_none()).filter_map(|(e, s)| s[0].map(|i| (i, line(e)))).collect();
    while let Some((i, st)) = todo.pop() {
        if inside[i].is_some() {
            continue;
        }
        inside[i] = Some(st);
        let t = tris[i];
        for k in 0..3 {
            let e = key(t[k], t[(k + 1) % 3]);
            let l = line(&e);
            for j in sides[&e].into_iter().flatten() {
                if j != i && inside[j].is_none() {
                    todo.push((j, [st[0] ^ l[0], st[1] ^ l[1]]));
                }
            }
        }
    }
    // An outline edge's height, beside ground only one plan covers.
    let height = |e: &Edge| match line(e) {
        [false, false] => None,
        [false, true] => Some(lb),
        _ => Some(la),
    };
    // Neighbours of each point along walls the two outlines share.
    let mut shared: HashMap<usize, Vec<usize>> = HashMap::new();
    for e in lines.keys().filter(|e| line(e) == [true; 2]) {
        shared.entry(e.0).or_default().push(e.1);
        shared.entry(e.1).or_default().push(e.0);
    }
    // The first outline met turning about a triangle's corner, one way or the other.
    let turn = |i: usize, p: usize, ccw: bool| {
        let (mut i, mut from) = (i, usize::MAX);
        for _ in 0..tris.len() {
            let t = tris[i];
            let k = t.iter().position(|&v| v == p).unwrap_or(0);
            let next = t[(k + if ccw { 2 } else { 1 }) % 3];
            let e = key(p, next);
            if let Some(h) = height(&e) {
                return Some((next, h));
            }
            (from, i) = (i, sides[&e].into_iter().flatten().find(|&j| j != i && j != from)?);
        }
        None
    };
    // How far the edge from `p` to `q` turns off the walls that end at `p`.
    let bend = |p: usize, q: usize| {
        let d = sub(pts[q], pts[p]).map(|v| v as f64);
        let near = |&s: &usize| {
            let w = sub(pts[p], pts[s]).map(|v| v as f64);
            1.0 - (d[0] * w[0] + d[1] * w[1]) / (d[0].hypot(d[1]) * w[0].hypot(w[1]))
        };
        shared.get(&p).into_iter().flatten().map(near).fold(f64::MAX, f64::min)
    };
    // A triangle's corner between two outlines at different heights goes with the one that turns
    // off; the wall runs on up along the other.
    let corner = |i: usize, p: usize| match (turn(i, p, true), turn(i, p, false)) {
        (Some((_, h)), Some((_, g))) if h == g => h,
        (Some((q, h)), Some((r, g))) => {
            if bend(p, q) >= bend(p, r) {
                h
            } else {
                g
            }
        }
        (Some((_, h)), None) | (None, Some((_, h))) => h,
        (None, None) => la,
    };
    // Upright walls end at these points, facing so.
    let mut walls: HashMap<usize, Vec<[f64; 3]>> = HashMap::new();
    if la != lb {
        for (e, way) in ways {
            if line(e) == [true; 2] {
                let (p, q) = if *way { *e } else { (e.1, e.0) };
                let d = sub(pts[q], pts[p]).map(|v| v as f64);
                let l = d[0].hypot(d[1]);
                for v in [p, q] {
                    walls.entry(v).or_default().push([d[1] / l, -d[0] / l, 0.0]);
                }
            }
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut skin: Vec<[(usize, usize); 3]> = Vec::new();
    for first in 0..tris.len() {
        let st = inside[first].unwrap_or([false; 2]);
        if seen[first] || st[0] == st[1] {
            continue;
        }
        // One stretch of ground only one plan covers, and the outlines round it.
        let (mut piece, mut todo, mut rim) = (Vec::new(), vec![first], Vec::new());
        seen[first] = true;
        while let Some(i) = todo.pop() {
            piece.push(i);
            for k in 0..3 {
                let (p, q) = (tris[i][k], tris[i][(k + 1) % 3]);
                if let Some(h) = height(&key(p, q)) {
                    rim.push((p, q, h));
                    continue;
                }
                for j in sides[&key(p, q)].into_iter().flatten() {
                    if !seen[j] {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
        }
        // Ground gained going up is the solid's underside; ground lost is its top.
        if la != lb
            && let Some(strip) = zip(pts, &rim, &walls, [la, lb], st[1], out.zs)
        {
            for c in strip {
                out.face(&c.map(|(v, h)| (pts[v], h)));
            }
            continue;
        }
        for i in piece {
            let mut c = tris[i].map(|v| (v, corner(i, v)));
            if st[1] {
                c.swap(1, 2);
            }
            skin.push(c);
        }
    }
    if la != lb {
        let at = |(v, l): (usize, usize)| {
            let [x, y] = unsnap(pts[v]);
            [x, y, out.zs[l]]
        };
        smooth(&mut skin, &|a, b| height(&key(a.0, b.0)).is_some(), &at);
    }
    for c in skin {
        out.face(&c.map(|(v, h)| (pts[v], h)));
        for k in 0..3 {
            let ((p, hp), (q, hq)) = (c[k], c[(k + 1) % 3]);
            if let Some(h) = height(&key(p, q))
                && (h != hp || h != hq)
            {
                out.face(&[(pts[p], h), (pts[q], h), (pts[q], hq), (pts[p], hp)]);
            }
        }
    }
}

type Corner = (usize, usize);

/// The surface between one stretch of the lower outline and one of the upper that run along each
/// other: of all the ways to join them, the one that bends least. `rim` is the edges round the
/// ground between them, that ground on their left; `None` if they aren't such a pair.
fn zip(
    pts: &[Pt],
    rim: &[(usize, usize, usize)],
    walls: &HashMap<usize, Vec<[f64; 3]>>,
    [la, lb]: [usize; 2],
    under: bool,
    zs: &[f64],
) -> Option<Vec<[Corner; 3]>> {
    let mut next: HashMap<usize, (usize, usize)> = HashMap::with_capacity(rim.len());
    for &(p, q, h) in rim {
        if next.insert(p, (q, h)).is_some() {
            return None;
        }
    }
    let mut loops: Vec<Vec<Corner>> = Vec::new();
    while let Some(&from) = next.keys().min() {
        let (mut ring, mut p) = (Vec::new(), from);
        while let Some((q, h)) = next.remove(&p) {
            ring.push((p, h));
            p = q;
        }
        if p != from {
            return None;
        }
        loops.push(ring);
    }
    // Each side's points, both running the same way.
    let (a, b): (Vec<usize>, Vec<usize>) = match loops.as_slice() {
        [r] => {
            let n = r.len();
            let mut turns = (0..n).filter(|&i| r[i].1 != r[(i + n - 1) % n].1);
            let (i, j) = (turns.next()?, turns.next()?);
            if turns.next().is_some() {
                return None;
            }
            let (i, j) = if r[i].1 == la { (i, j) } else { (j, i) };
            let run = |i: usize, j: usize| (0..=(j + n - i) % n).map(|k| r[(i + k) % n].0).collect::<Vec<_>>();
            let mut b = run(j, i);
            b.reverse();
            (run(i, j), b)
        }
        [r, s] => {
            let (r, s) = if r[0].1 == la { (r, s) } else { (s, r) };
            if r.iter().any(|p| p.1 != la) || s.iter().any(|p| p.1 != lb) {
                return None;
            }
            let mut a: Vec<usize> = r.iter().map(|p| p.0).collect();
            let mut b: Vec<usize> = s.iter().rev().map(|p| p.0).collect();
            // Both round from where they are nearest.
            let apart = |i: usize, j: usize| {
                let d = sub(pts[a[i]], pts[b[j]]);
                dot(d, d)
            };
            let (_, i, j) =
                (0..a.len()).flat_map(|i| (0..b.len()).map(move |j| (i, j))).map(|(i, j)| (apart(i, j), i, j)).min()?;
            a.rotate_left(i);
            b.rotate_left(j);
            a.push(a[0]);
            b.push(b[0]);
            (a, b)
        }
        _ => return None,
    };
    let (m, n) = (a.len(), b.len());
    if m * n > 200_000 {
        return None;
    }
    let at = |v: usize, l: usize| {
        let [x, y] = unsnap(pts[v]);
        [x, y, zs[l]]
    };
    let (pa, pb): (Vec<[f64; 3]>, Vec<[f64; 3]>) =
        (a.iter().map(|&v| at(v, la)).collect(), b.iter().map(|&v| at(v, lb)).collect());
    let tall = zs[lb] - zs[la];
    // The way a triangle faces, if it isn't folded over in plan (by more than the outlines are
    // rough, on a steep surface) or too thin to say.
    let fold = (0.1 * tall).min(0.02);
    let facing = |p: [f64; 3], q: [f64; 3], r: [f64; 3]| -> Option<[f64; 3]> {
        let (u, v) = ([q[0] - p[0], q[1] - p[1], q[2] - p[2]], [r[0] - p[0], r[1] - p[1], r[2] - p[2]]);
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let w = [q[0] - r[0], q[1] - r[1]];
        let long = u[0].hypot(u[1]).max(v[0].hypot(v[1])).max(w[0].hypot(w[1]));
        if c[2] < -fold * long {
            return None;
        }
        let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        let s = if under { -1.0 } else { 1.0 };
        Some(if l < 1e-7 { [0.0; 3] } else { c.map(|v| s * v / l) })
    };
    let bent = |a: [f64; 3], b: [f64; 3]| 1.0 - (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
    // By how far along each side: the least bend to there with the last triangle standing on
    // `a` (0) or `b` (1), the way it faces and which kind came before.
    let blank = [(f64::MAX, [0.0; 3], 0u8); 2];
    let mut best = vec![blank; m * n];
    let wall =
        |v: usize, f: [f64; 3]| walls.get(&v).map_or(0.0, |w| w.iter().map(|w| bent(*w, f)).fold(f64::MAX, f64::min));
    let ends = a[0] == b[0];
    for i in 0..m {
        for j in 0..n {
            for kind in 0..2 {
                if [i, j][kind] == 0 {
                    continue;
                }
                let (i0, j0) = if kind == 0 { (i - 1, j) } else { (i, j - 1) };
                let f = if kind == 0 { facing(pa[i0], pa[i], pb[j]) } else { facing(pa[i], pb[j], pb[j0]) };
                let Some(f) = f else { continue };
                let mut least = (f64::MAX, 0u8);
                if i0 + j0 == 0 {
                    least = (if ends { tall * wall(a[0], f) } else { 0.0 }, 2);
                } else {
                    let (p, q) = (pa[i0], pb[j0]);
                    let l = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + tall * tall).sqrt();
                    for (k, was) in best[i0 * n + j0].iter().enumerate() {
                        // Bends alike, the shorter way across.
                        let cost = was.0 + l * (bent(was.1, f) + 0.002);
                        if was.0 < f64::MAX && cost < least.0 {
                            least = (cost, k as u8);
                        }
                    }
                }
                if i == m - 1 && j == n - 1 && ends {
                    least.0 += tall * wall(a[i], f);
                }
                best[i * n + j][kind] = (least.0, f, least.1);
            }
        }
    }
    let last = best[m * n - 1];
    let mut kind = if last[0].0 <= last[1].0 { 0 } else { 1 };
    if last[kind].0 == f64::MAX {
        return None;
    }
    let (mut i, mut j) = (m - 1, n - 1);
    let mut strip = Vec::with_capacity(m + n);
    while i + j > 0 {
        let was = best[i * n + j][kind].2;
        let mut c = if kind == 0 {
            i -= 1;
            [(a[i], la), (a[i + 1], la), (b[j], lb)]
        } else {
            j -= 1;
            [(a[i], la), (b[j + 1], lb), (b[j], lb)]
        };
        if under {
            c.swap(1, 2);
        }
        strip.push(c);
        kind = was as usize % 2;
    }
    Some(strip)
}

/// Turns the diagonals of a surface's triangles, where neither end needs them, whichever way
/// bends it least: between two plans of a slope or a round, that joins points facing alike.
fn smooth(
    skin: &mut [[(usize, usize); 3]],
    fixed: &dyn Fn((usize, usize), (usize, usize)) -> bool,
    at: &dyn Fn((usize, usize)) -> [f64; 3],
) {
    type P = (usize, usize);
    let order = |a: P, b: P| (a.min(b), a.max(b));
    let normal = |t: [P; 3]| {
        let [a, b, c] = t.map(at);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // Its normal, and how far from flat across: slivers count for nothing.
        (n.map(|x| x / l.max(1e-12)), l)
    };
    // How hard the surface bends along an edge: its length counts, but a sliver's face doesn't
    // say which way it goes, so it counts as the worst.
    let bent = |a: ([f64; 3], f64), b: ([f64; 3], f64), (p, q): (P, P)| {
        let (p, q) = (at(p), at(q));
        let l = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        if a.1 < 1e-9 || b.1 < 1e-9 {
            return 4.0 * l;
        }
        l * (1.0 - (a.0[0] * b.0[0] + a.0[1] * b.0[1] + a.0[2] * b.0[2]))
    };
    let mut sides: HashMap<(P, P), Vec<usize>> = HashMap::new();
    for (i, t) in skin.iter().enumerate() {
        for k in 0..3 {
            sides.entry(order(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let mut todo: Vec<(P, P)> = sides.keys().copied().collect();
    todo.sort_unstable();
    let mut left = todo.len() * 12;
    while let Some((a, b)) = todo.pop() {
        if left == 0 {
            break;
        }
        left -= 1;
        if fixed(a, b) {
            continue;
        }
        let Some(&[i, j]) = sides.get(&(a, b)).map(Vec::as_slice) else { continue };
        // Triangle i as (p, q, r) and j as (q, p, s), about the diagonal p–q.
        let Some(k) = (0..3).find(|&k| order(skin[i][k], skin[i][(k + 1) % 3]) == (a, b)) else { continue };
        let (p, q, r) = (skin[i][k], skin[i][(k + 1) % 3], skin[i][(k + 2) % 3]);
        let Some(&s) = skin[j].iter().find(|v| **v != p && **v != q) else { continue };
        // A chord along one plan could be the next surface's too.
        if r.0 == s.0 || r.1 == s.1 || sides.contains_key(&order(r, s)) {
            continue;
        }
        // Turned, both must still face the way they did in plan.
        let flat = |t: [P; 3]| {
            let [a, b, c] = t.map(at);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let (now, new) = ([[p, q, r], [q, p, s]], [[r, s, q], [s, r, p]]);
        let way = flat(now[0]).signum();
        if new.iter().any(|t| flat(*t) * way < 1e-9) {
            continue;
        }
        let beside = |x: P, y: P, not: usize| {
            sides.get(&order(x, y)).and_then(|f| f.iter().find(|&&f| f != not)).map(|&f| normal(skin[f]))
        };
        let round = [(q, r), (r, p), (p, s), (s, q)];
        let around = [beside(q, r, i), beside(r, p, i), beside(p, s, j), beside(s, q, j)];
        let bend = |mid: f64, own: [([f64; 3], f64); 4]| {
            mid + around.iter().zip(own).zip(round).filter_map(|((n, o), e)| n.map(|n| bent(n, o, e))).sum::<f64>()
        };
        let (n0, n1) = (normal(now[0]), normal(now[1]));
        let (m0, m1) = (normal(new[0]), normal(new[1]));
        let was = bend(bent(n0, n1, (p, q)), [n0, n0, n1, n1]);
        let will = bend(bent(m0, m1, (r, s)), [m0, m1, m1, m0]);
        if will >= was - 1e-6 {
            continue;
        }
        sides.remove(&(a, b));
        sides.insert(order(r, s), vec![i, j]);
        // i keeps q–r and gains s–q; j keeps p–s and gains r–p.
        for (x, y, from, to) in [(r, p, i, j), (s, q, j, i)] {
            if let Some(f) = sides.get_mut(&order(x, y)).and_then(|f| f.iter_mut().find(|f| **f == from)) {
                *f = to;
            }
        }
        (skin[i], skin[j]) = (new[0], new[1]);
        todo.extend([order(q, r), order(r, p), order(p, s), order(s, q)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check;

    fn sound(name: &str, m: &Mesh, volume: f64) {
        let c = check(m);
        assert!(c.watertight(), "{name}: {c:?}");
        assert!((c.volume_mm3 - volume).abs() < 1e-3, "{name}: {} vs {volume}", c.volume_mm3);
    }

    #[test]
    fn plans_stack_into_closed_solids() {
        let r = Region::rect;
        sound("box", &stack(vec![(0.0, r(0., 0., 10., 5.)), (3.0, r(0., 0., 10., 5.))]), 150.0);
        // Slopes on one side only, sharing the other walls.
        sound("ramp", &stack(vec![(0.0, r(0., 0., 10., 5.)), (4.0, r(0., 0., 14., 5.))]), 240.0);
        // A flat step out, and two legs joining.
        let step = vec![
            (0.0, r(0., 0., 10., 5.)),
            (2.0, r(0., 0., 10., 5.)),
            (2.0, r(-2., 0., 14., 5.)),
            (3.0, r(-2., 0., 14., 5.)),
        ];
        sound("step", &stack(step), 180.0);
        let legs = r(0., 0., 2., 5.).union(&r(8., 1., 10., 4.));
        let table = vec![(0.0, legs.clone()), (4.0, legs), (4.0, r(0., 0., 10., 5.)), (5.0, r(0., 0., 10., 5.))];
        sound("table", &stack(table), 64.0 + 50.0);
        // One edge comes in as another goes out: the outlines cross.
        let c = check(&stack(vec![(0.0, r(0., 0., 10., 5.)), (1.0, r(1., 1., 12., 4.)), (2.0, r(0., 2., 9., 7.))]));
        assert!(c.watertight(), "{c:?}");
        // A hole that closes over.
        let ring = r(0., 0., 10., 10.).minus(&r(3., 3., 7., 7.));
        let lid = vec![(0.0, ring.clone()), (1.0, ring), (3.0, r(0., 0., 10., 10.))];
        assert!(check(&stack(lid)).watertight());
    }
}
