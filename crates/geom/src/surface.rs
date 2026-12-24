//! The parts of a bin's own surface that are one of its label tabs', scoops' or tool pockets', to
//! light up just that; and the plain shape of a tab or scoop there is no surface for yet.

use gridplanner_core::{DIVIDER_T, Footprint, Inside, ItemKind, Pocket, StopKind, WallItem};

use crate::Mesh;
use crate::bin::{BIN_CLEARANCE, CAVITY_FLOOR, FACE, TAB_EDGE, WALL, face_of, inside_top, scoop_r};

/// A scoop's section in this many chords.
const CHORDS: usize = 12;
/// A tab's or scoop's surface may be this far off its plain shape, mm: facets, and the start of
/// the fillets round it.
const OFF: f64 = 0.2;

type P = [f64; 3];

/// What of the tab or scoop `it` stands clear of the walls it runs into: from, to along its wall.
fn ends(fp: &Footprint, inside: &Inside, it: &WallItem) -> [f64; 2] {
    let run = inside.run_of(fp, it);
    let by = |u: f64| match run.as_ref().and_then(|r| r.stop_at(u)) {
        Some(StopKind::Corner) => FACE,
        Some(StopKind::Divider | StopKind::Free) => DIVIDER_T / 2.0,
        _ => 0.0,
    };
    [it.from + by(it.from), it.to - by(it.to)]
}

/// A scoop's curve from its wall down to the floor: (out from the wall's face, above the floor).
fn curve(units: u32) -> Vec<[f64; 2]> {
    let r = scoop_r(units);
    let turn = |k: usize| (std::f64::consts::FRAC_PI_2 * k as f64 / CHORDS as f64).sin_cos();
    (0..=CHORDS).map(turn).map(|(s, c)| [r * (1.0 - c), r * (1.0 - s)]).collect()
}

/// The surface of the tab or scoop `it` in `m`, the mesh of its bin (`units` tall, with `inside` in
/// the footprint `fp`, extended by `ext`; all as `bin_filleted` takes and gives them).
pub fn item_surface(
    m: &Mesh,
    fp: &Footprint,
    ext: [f64; 4],
    inside: &Inside,
    units: u32,
    kind: ItemKind,
    it: &WallItem,
) -> Mesh {
    let face = face_of(inside.run_of(fp, it).as_ref());
    let [from, to] = ends(fp, inside, it);
    // In its wall's frame: along, out from the wall's face, up. Kept is what is on the inner side
    // of every plane (a, b, c, w) of one of these: a·u + b·v + c·z <= w.
    let mut within: Vec<Vec<[f64; 4]>> = Vec::new();
    let along = [[-1.0, 0.0, 0.0, -from], [1.0, 0.0, 0.0, to]];
    match kind {
        ItemKind::Tab => {
            let top = inside_top(units);
            let slope = std::f64::consts::FRAC_1_SQRT_2;
            let mut planes = along.to_vec();
            planes.extend([
                [0.0, -1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, kind.reach() + OFF],
                [0.0, 0.0, 1.0, top + OFF],
                [0.0, slope, -slope, slope * (kind.reach() - top + TAB_EDGE) + OFF],
            ]);
            within.push(planes);
        }
        ItemKind::Scoop => {
            let c = curve(units);
            for w in c.windows(2) {
                let ([v0, h0], [v1, h1]) = (w[0], w[1]);
                let len = (v1 - v0).hypot(h0 - h1);
                let (a, b) = ((h0 - h1) / len, (v1 - v0) / len);
                let mut planes = along.to_vec();
                planes.extend([
                    [0.0, -1.0, 0.0, -v0],
                    [0.0, 1.0, 0.0, v1],
                    [0.0, 0.0, -1.0, OFF - CAVITY_FLOOR],
                    [0.0, 0.0, 1.0, CAVITY_FLOOR + h0 + OFF],
                    [0.0, a, b, a * v0 + b * (h0 + CAVITY_FLOOR) + OFF],
                ]);
                within.push(planes);
            }
        }
    }
    let to_local = |p: P| {
        let (u, v) = WallItem::local(it.facing, it.at, [p[0], p[1]]);
        [u, v - face, p[2]]
    };
    let o = origin(fp, ext);
    let mut out = Mesh { pos: Vec::new(), tri: Vec::new() };
    for t in &m.tri {
        let tri = t.map(|i| m.pos[i]);
        let local = tri.map(|p| to_local([p[0] + o[0], p[1] + o[1], p[2]]));
        for planes in &within {
            // (Corners of what is left, by where they are and by where that is in the mesh.)
            let mut left: Vec<(P, P)> = local.into_iter().zip(tri).collect();
            for q in planes {
                left = clip(&left, q);
                if left.len() < 3 {
                    break;
                }
            }
            if left.len() >= 3 {
                let k = out.pos.len();
                out.pos.extend(left.iter().map(|c| c.1));
                out.tri.extend((2..left.len()).map(|i| [k, k + i - 1, k + i]));
            }
        }
    }
    out
}

/// What of a polygon is on the inner side of the plane `q`.
fn clip(poly: &[(P, P)], q: &[f64; 4]) -> Vec<(P, P)> {
    let off = |p: &P| q[0] * p[0] + q[1] * p[1] + q[2] * p[2] - q[3];
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        let (x, y) = (off(&a.0), off(&b.0));
        if x <= 0.0 {
            out.push(*a);
        }
        if (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0) {
            let t = x / (x - y);
            let mid = |a: P, b: P| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            out.push((mid(a.0, b.0), mid(a.1, b.1)));
        }
    }
    out
}

/// Where the origin of a bin's mesh (its whole cells' centre) is in its footprint, extended by
/// `ext`.
fn origin(fp: &Footprint, ext: [f64; 4]) -> [f64; 2] {
    [0, 1].map(|k| ext[k] + (fp.span[k] - ext[k] - ext[k + 2]) / 2.0)
}

/// The surface of `inside.pockets[index]` in `m`, the mesh of its bin (see [`item_surface`]): what
/// is cut for the tool and its finger holes, rims and floors too.
pub fn pocket_surface(m: &Mesh, fp: &Footprint, ext: [f64; 4], inside: &Inside, units: u32, index: usize) -> Mesh {
    let top = inside_top(units) - 1e-3;
    let rings: Vec<Vec<Vec<[f64; 2]>>> =
        inside.pockets.iter().map(|q: &Pocket| q.top_cut().into_iter().flatten().collect()).collect();
    let o = origin(fp, ext);
    let edge = BIN_CLEARANCE / 2.0 + WALL - 0.05;
    let mut out = Mesh { pos: Vec::new(), tri: Vec::new() };
    for t in &m.tri {
        let tri = t.map(|i| m.pos[i]);
        let mid = |k: usize| (tri[0][k] + tri[1][k] + tri[2][k]) / 3.0;
        let p = [mid(0) + o[0], mid(1) + o[1]];
        // In a filled bin all there is below the fill's top, inside its walls, is its pockets'.
        let walled = [[-edge, -edge], [edge, -edge], [edge, edge], [-edge, edge]];
        if mid(2) >= top
            || mid(2) < CAVITY_FLOOR - 0.1
            || !walled.iter().all(|d| fp.contains([p[0] + d[0], p[1] + d[1]]))
        {
            continue;
        }
        let nearest = (0..rings.len()).min_by(|a, b| off(&rings[*a], p).total_cmp(&off(&rings[*b], p)));
        if nearest == Some(index) {
            let k = out.pos.len();
            out.pos.extend(tri);
            out.tri.push([k, k + 1, k + 2]);
        }
    }
    out
}

/// How far outside `rings` (even-odd) a point is; less than 0 inside them.
fn off(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> f64 {
    let (mut inside, mut near) = (false, f64::MAX);
    for (a, b) in rings.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1))) {
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        let t =
            (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
        near = near.min((p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1]));
    }
    if inside { -near } else { near }
}

/// The plain shape of a tab or scoop on its wall, unrounded and open where it meets the wall and
/// floor: for one that is being put somewhere, before its bin is built with it. As the mesh of a
/// bin `units` tall, with `inside` in the footprint `fp`, has it.
pub fn item_shape(fp: &Footprint, ext: [f64; 4], inside: &Inside, units: u32, kind: ItemKind, it: &WallItem) -> Mesh {
    let face = face_of(inside.run_of(fp, it).as_ref());
    let o = origin(fp, ext);
    // Its section from the wall round to the wall or floor, and the corner its ends fan from.
    let (section, corner): (Vec<[f64; 2]>, [f64; 2]) = match kind {
        ItemKind::Tab => {
            let (top, out) = (inside_top(units), kind.reach());
            (vec![[0.0, top], [out, top], [out, top - TAB_EDGE], [0.0, top - TAB_EDGE - out]], [0.0, top - TAB_EDGE])
        }
        ItemKind::Scoop => {
            (curve(units).into_iter().map(|[v, h]| [v, h + CAVITY_FLOOR]).collect(), [0.0, CAVITY_FLOOR])
        }
    };
    let [from, to] = ends(fp, inside, it);
    let at = |u: f64, [v, z]: [f64; 2]| {
        let p = it.point(u, v + face);
        [p[0] - o[0], p[1] - o[1], z]
    };
    // (A facing's frame may be a mirror image: then each triangle turns round.)
    let [a, b, c] = [it.point(0.0, 0.0), it.point(1.0, 0.0), it.point(0.0, 1.0)];
    let mirrored = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) < 0.0;
    let mut out = Mesh { pos: Vec::new(), tri: Vec::new() };
    let mut tri = |p: [P; 3]| {
        let k = out.pos.len();
        out.pos.extend(p);
        out.tri.push(if mirrored { [k, k + 1, k + 2] } else { [k, k + 2, k + 1] });
    };
    for w in section.windows(2) {
        let [p, q, r, s] = [at(from, w[0]), at(to, w[0]), at(to, w[1]), at(from, w[1])];
        tri([p, s, r]);
        tri([p, r, q]);
        tri([at(from, corner), at(from, w[1]), at(from, w[0])]);
        tri([at(to, corner), at(to, w[0]), at(to, w[1])]);
    }
    out
}

#[cfg(test)]
mod tests {
    use gridplanner_core::{Axis, Divider, EdgeProfile, Facing};

    use super::*;
    use crate::{bin_filleted, item_seen};

    fn it(facing: Facing, at: f64, from: f64, to: f64) -> WallItem {
        WallItem::new(facing, at, from, to)
    }

    /// How far along a ray from `o` (footprint terms) a mesh is first met.
    fn met(m: &Mesh, c: [f64; 2], o: P, d: P) -> Option<f64> {
        let sub = |a: P, b: P| [0, 1, 2].map(|k| a[k] - b[k]);
        let dot = |a: P, b: P| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: P, b: P| [0, 1, 2].map(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3]);
        let hit = |t: &[usize; 3]| {
            let [a, b, e] = t.map(|i| [m.pos[i][0] + c[0], m.pos[i][1] + c[1], m.pos[i][2]]);
            let (x, y) = (sub(b, a), sub(e, a));
            let h = cross(d, y);
            let det = dot(x, h);
            let s = sub(o, a);
            let q = cross(s, x);
            let (u, v, t) = (dot(s, h) / det, dot(d, q) / det, dot(y, q) / det);
            (det.abs() > 1e-12 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
        };
        m.tri.iter().filter_map(hit).min_by(f64::total_cmp)
    }

    /// Lines of sight over a 2 × 2 bin, from above and aslant.
    fn sights() -> impl Iterator<Item = (P, P)> {
        [[0.0, 0.0, -1.0], [0.35, 0.3, -0.887], [-0.4, 0.1, -0.911]].into_iter().flat_map(|d: P| {
            (0..40).flat_map(move |i| {
                (0..40).map(move |j| {
                    let (x, y) = (1.3 + i as f64 * 2.09, 1.1 + j as f64 * 2.09);
                    ([x - 200.0 * d[0], y - 200.0 * d[1], 15.0 - 200.0 * d[2]], d)
                })
            })
        })
    }

    #[test]
    fn a_tabs_or_scoops_surface_is_what_shows_of_it() {
        let mut inside = Inside::default();
        let (fp, ext) = (Footprint::new(2, 2, [0.0; 4], &[]), [0.0; 4]);
        inside.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
        for s in
            [it(Facing::Left, 42.0, 0.0, 84.0), it(Facing::Right, 42.0, 20.0, 60.0), it(Facing::Back, 0.0, 42.0, 84.0)]
        {
            inside.add_item(&fp, ItemKind::Scoop, s).unwrap();
        }
        inside.add_item(&fp, ItemKind::Tab, it(Facing::Front, 84.0, 42.0, 70.0)).unwrap();
        let m = bin_filleted(2, 2, 5, ext, &[EdgeProfile::Straight; 4], &[], &inside, 1.5);
        for kind in ItemKind::ALL {
            for (i, item) in inside.items(kind).iter().enumerate() {
                let part = item_surface(&m, &fp, ext, &inside, 5, kind, item);
                assert!(part.tri.len() > 8, "{kind:?} {i}");
                let (mut lit, mut stray, mut clear, mut missed) = (0, 0, 0, 0);
                for (o, d) in sights() {
                    let all = met(&m, [42.0; 2], o, d);
                    let shows = met(&part, [42.0; 2], o, d).zip(all).is_some_and(|(a, b)| (a - b).abs() < 1e-6);
                    let seen = item_seen(&fp, &inside, 5, o, d).filter(|s| (s.kind, s.index) == (kind, i));
                    lit += shows as usize;
                    // (Its foot runs out into the floor.)
                    let foot = all.is_some_and(|t| kind == ItemKind::Scoop && o[2] + d[2] * t < CAVITY_FLOOR + 0.4);
                    stray += (shows && seen.is_none() && !foot) as usize;
                    // Clear of the rounds along its edges, and where scoops run into each other.
                    let (u, v) =
                        seen.map_or((-1.0, 0.0), |s| WallItem::local(item.facing, item.at, [s.at[0], s.at[1]]));
                    if u > item.from + 14.0 && u < item.to - 4.0 && v > FACE && v < 0.8 * kind.reach() {
                        clear += 1;
                        missed += !shows as usize;
                    }
                }
                let at = format!("{kind:?} {i}: {stray} stray of {lit}, {missed} missed of {clear}");
                assert!(lit > 60 && clear > 20 && stray * 25 <= lit && missed * 50 <= clear, "{at}");
            }
        }
    }

    #[test]
    fn a_scoop_bent_round_shows_its_curve_not_its_box() {
        let mut inside = Inside::default();
        let (fp, ext) = (Footprint::new(2, 2, [0.0; 4], &[]), [0.0; 4]);
        let item = it(Facing::Back, 0.0, 20.0, 60.0);
        inside.add_item(&fp, ItemKind::Scoop, item).unwrap();
        let m = bin_filleted(2, 2, 5, ext, &[EdgeProfile::Straight; 4], &[], &inside, 1.5);
        let part = item_surface(&m, &fp, ext, &inside, 5, ItemKind::Scoop, &item);
        let r = scoop_r(5);
        for p in &part.pos {
            let (v, h) = (p[1] + 42.0 - FACE, p[2] - CAVITY_FLOOR);
            // On the curve, or on the round at one of its ends.
            let end = (p[0] + 42.0 - 20.0).min(60.0 - 42.0 - p[0]);
            let off = (r - v).hypot(r - h) - r;
            assert!(off > -0.35 && (off < 0.15 || end < 1.6), "{p:?}: {off} off, {end} from its end");
        }
        let shape = item_shape(&fp, ext, &inside, 5, ItemKind::Scoop, &item);
        assert!(shape.pos.iter().all(|p| (r - (p[1] + 42.0 - FACE)).hypot(r - p[2] + CAVITY_FLOOR) >= r - 1e-9));
    }

    #[test]
    fn a_shape_not_built_yet_faces_out_on_every_wall() {
        let (fp, ext, inside) = (Footprint::new(2, 2, [0.0; 4], &[]), [0.0; 4], Inside::default());
        for (facing, at) in [(Facing::Back, 0.0), (Facing::Front, 84.0), (Facing::Right, 0.0), (Facing::Left, 84.0)] {
            for kind in ItemKind::ALL {
                let m = item_shape(&fp, ext, &inside, 5, kind, &it(facing, at, 20.0, 60.0));
                let c = [0, 1, 2].map(|k| m.pos.iter().map(|p| p[k]).sum::<f64>() / m.pos.len() as f64);
                for t in &m.tri {
                    let [a, b, d] = t.map(|i| m.pos[i]);
                    let (x, y) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| d[k] - a[k]));
                    let n = [0, 1, 2].map(|k| x[(k + 1) % 3] * y[(k + 2) % 3] - x[(k + 2) % 3] * y[(k + 1) % 3]);
                    let up = n[2] * (a[2] - c[2]);
                    let out = n[0] * (a[0] - c[0]) + n[1] * (a[1] - c[1]) + up;
                    // (A scoop is hollow: only its ends face away from its middle.)
                    assert!(
                        kind == ItemKind::Scoop && n[2] >= -1e-9 || out > -1e-9,
                        "{kind:?} facing {facing:?}: {n:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_pockets_surface_is_its_cut_and_nothing_of_the_bins() {
        let square = |r: f64| vec![[-r, -r], [r, -r], [r, r], [-r, r]];
        let mut inside = Inside::default();
        for x in [24.0, 60.0] {
            inside.pockets.push(Pocket::from_rings("tool", &[square(9.0)], [x, 45.0]).unwrap());
        }
        let (fp, ext) = (Footprint::new(2, 2, [0.0; 4], &[]), [0.0; 4]);
        let m = bin_filleted(2, 2, 5, ext, &[EdgeProfile::Straight; 4], &[], &inside, 1.5);
        let parts = [0, 1].map(|i| pocket_surface(&m, &fp, ext, &inside, 5, i));
        for (part, q) in parts.iter().zip(&inside.pockets) {
            let rings: Vec<_> = q.top_cut().into_iter().flatten().collect();
            assert!(
                part.pos.iter().all(|p| off(&rings, [p[0] + 42.0, p[1] + 42.0]) < 1.6 && p[2] > CAVITY_FLOOR - 0.1)
            );
            // From above, the whole of its cut shows.
            for (o, d) in sights().filter(|(_, d)| d[2] == -1.0) {
                let p = [o[0], o[1]];
                if off(&rings, p) < -0.1 {
                    assert!(met(part, [42.0; 2], o, d).is_some(), "{p:?}");
                }
            }
        }
    }
}
