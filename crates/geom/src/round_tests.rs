//! Every edge of a bin is rounded: a check that walks built bins over a matrix of what they can
//! hold and lists the hard edges left outside the stacking lip and the feet.

use gridplanner_core::{
    Axis, Divider, EdgeProfile, Facing, FingerHole, Footprint, Inside, ItemKind, LABEL_MAX, LabelText, Pocket, Turn,
    UNIT, WallItem,
};

use crate::region::{Region, snap};
use crate::*;

/// Edges that turn more than this are hard: rounds are drawn in facets of 15° or so.
const HARD: f64 = 35.0;
/// Where two rounds meet in a tight spot their facets add up: there, for no more than this many mm,
/// they may turn a little more.
const SPOT: [f64; 2] = [0.6, 1.5];
const TIGHT: f64 = 50.0;

struct Case {
    name: String,
    size: [u32; 3],
    ext: [f64; 4],
    edges: [EdgeProfile; 4],
    off: Vec<[i32; 2]>,
    inside: Inside,
}

const ST: EdgeProfile = EdgeProfile::Straight;

impl Case {
    fn new(name: &str, size: [u32; 3]) -> Case {
        Case { name: name.into(), size, ext: [0.0; 4], edges: [ST; 4], off: vec![], inside: Inside::default() }
    }

    fn out(mut self, ext: [f64; 4], edges: [EdgeProfile; 4]) -> Case {
        (self.ext, self.edges) = (ext, edges);
        self
    }

    fn off(mut self, off: &[[i32; 2]]) -> Case {
        self.off = off.to_vec();
        self
    }

    fn footprint(&self) -> Footprint {
        Footprint::new(self.size[0] as i32, self.size[1] as i32, self.ext, &self.off)
    }

    fn wall(mut self, axis: Axis, at: f64, from: f64, to: f64) -> Case {
        let fp = self.footprint();
        self.inside
            .add(&fp, Divider { axis, at, from, to })
            .unwrap_or_else(|e| panic!("{}: {}", self.name, e.message()));
        self
    }

    /// A tab or scoop, checked as the app checks it.
    fn item(mut self, kind: ItemKind, facing: Facing, at: f64, from: f64, to: f64) -> Case {
        let fp = self.footprint();
        self.inside
            .add_item(&fp, kind, WallItem::new(facing, at, from, to))
            .unwrap_or_else(|e| panic!("{}: {}", self.name, e.message()));
        self
    }

    fn pocket(mut self, p: Pocket) -> Case {
        assert!(p.fits(&self.footprint()), "{}: the pocket fits", self.name);
        self.inside.pockets.push(p);
        self
    }

    fn build(&self, fillet: f64) -> Mesh {
        let [w, d, u] = self.size;
        bin_filleted(w, d, u, self.ext, &self.edges, &self.off, &self.inside, fillet)
    }

    /// Whether `p` is on the line down a corner where two sloping undersides meet. It stays as
    /// crisp as the slopes make it: rounded, it would overhang flatter than they do.
    fn mitre(&self, p: [f64; 3]) -> bool {
        let out = |k: usize| {
            let line = self.size[k % 2] as f64 * 21.0;
            if k < 2 { -p[k] - line } else { p[k - 2] - line }
        };
        let slopes = |k: usize| self.ext[k] > 0.0 && matches!(self.edges[k], EdgeProfile::Chamfer { .. });
        (0..4).any(|k| {
            let j = (k + 1) % 4;
            slopes(k) && slopes(j) && out(k) > -0.3 && (out(k) - out(j)).abs() < 0.6
        })
    }

    /// The hard edges left, but for the stacking lip and the feet, which keep their profile (up to
    /// where a rising side's wall leaves their chamfer).
    fn hard(&self, m: &Mesh) -> Vec<SharpEdge> {
        let top = self.size[2] as f64 * UNIT;
        let fp = self.footprint();
        let half =
            [self.size[0] as f64 * 21.0 + self.ext[0].max(0.0), self.size[1] as f64 * 21.0 + self.ext[1].max(0.0)];
        // Under the lip the walls come in 1.9 mm to carry it.
        let clear = Region::ring(&fp.outline()).shrink(0.25 + 1.2 + 1.9 + 0.4);
        // Letters keep their crisp edges: rounded over, they would blur. The tab round them doesn't.
        let off = [0, 1].map(|k| -(self.size[k] as f64 * 21.0) - self.ext[k].max(0.0));
        let letters = crate::label::lettering(&fp, &self.inside, off).grow(0.02);
        let sunk = |z: f64| z > inside_top(self.size[2]) - LABEL_DEPTH - 0.01 && z < inside_top(self.size[2]) + 0.01;
        let mut edges = sharp_edges(m, HARD);
        edges.dedup_by(|b, a| b.a == a.a && b.b == a.b);
        let edges: Vec<SharpEdge> = edges
            .into_iter()
            .filter(|e| {
                let p = e.mid();
                let lip = p[2] > top - 2.0 && !clear.holds(snap([p[0] + half[0], p[1] + half[1]]));
                let letter = sunk(p[2]) && letters.holds(snap([p[0], p[1]]));
                e.len() > 0.05
                    && !lip
                    && !letter
                    && !(e.convex && self.mitre(p))
                    && p[2] > FOOT_H + BIN_CLEARANCE / 2.0 + 0.02
            })
            .collect();
        // Those that run on from each other are one, however short their pieces.
        let mut run: Vec<usize> = (0..edges.len()).collect();
        for i in 0..edges.len() {
            for j in 0..i {
                let meet = [edges[i].a, edges[i].b].iter().any(|p| [edges[j].a, edges[j].b].contains(p));
                if meet && run[i] != run[j] {
                    let (from, to) = (run[i], run[j]);
                    run.iter_mut().filter(|r| **r == from).for_each(|r| *r = to);
                }
            }
        }
        let small = |r: usize| {
            let of = || edges.iter().zip(&run).filter(move |(_, s)| **s == r).map(|(e, _)| e);
            let long: f64 = of().map(SharpEdge::len).sum();
            long < SPOT[0] || long < SPOT[1] && of().all(|e| e.deg < TIGHT)
        };
        edges.iter().zip(&run).filter(|(_, r)| !small(**r)).map(|(e, _)| *e).collect()
    }
}

fn scoop(c: Case, f: Facing, at: f64, from: f64, to: f64) -> Case {
    c.item(ItemKind::Scoop, f, at, from, to)
}

fn tab(c: Case, f: Facing, at: f64, from: f64, to: f64) -> Case {
    c.item(ItemKind::Tab, f, at, from, to)
}

/// `c` with this text on its last tab.
fn says(mut c: Case, text: &str) -> Case {
    let fp = c.footprint();
    let last = c.inside.tabs.last_mut().unwrap();
    last.text = LabelText::new(text);
    let it = *last;
    assert!(label_size(&fp, &c.inside, &it).unwrap().is_ok(), "{}: “{text}” fits", c.name);
    c
}

fn chamfer(angle: f64) -> EdgeProfile {
    EdgeProfile::Chamfer { angle }
}

fn step(height: f64) -> EdgeProfile {
    EdgeProfile::Step { height }
}

fn cove(radius: f64) -> EdgeProfile {
    EdgeProfile::Cove { radius }
}

/// Paul's bin from his screenshot: 193.5 × 83.5 mm, a scoop down the left wall and the right
/// extension stepped up.
fn pauls() -> Case {
    scoop(
        Case::new("Paul's", [4, 2, 6]).out([0.0, 0.0, 26.0, 0.0], [ST, ST, step(7.0), ST]),
        Facing::Right,
        0.0,
        0.0,
        84.0,
    )
}

fn matrix() -> Vec<Case> {
    use Axis::{X, Y};
    use Facing::{Back, Front, Left, Right};
    let mut out = vec![Case::new("plain", [2, 1, 3]), Case::new("one unit", [2, 1, 1]), pauls()];
    // Scoops: along a wall, part of one, overlapping, round a corner, in a low bin.
    out.push(scoop(Case::new("scoop", [2, 1, 4]), Back, 0.0, 0.0, 84.0));
    out.push(scoop(Case::new("part scoop", [2, 1, 4]), Back, 0.0, 20.0, 60.0));
    out.push(scoop(Case::new("low scoop", [2, 1, 2]), Back, 0.0, 0.0, 50.0));
    out.push(scoop(scoop(Case::new("overlapping scoops", [2, 2, 4]), Back, 0.0, 10.0, 50.0), Back, 0.0, 40.0, 70.0));
    out.push(scoop(scoop(Case::new("corner scoops", [2, 2, 4]), Back, 0.0, 0.0, 60.0), Right, 0.0, 0.0, 84.0));
    // Tabs: along a wall, part of one, in a corner, over a scoop, in a low bin.
    out.push(tab(Case::new("tab", [2, 1, 4]), Front, 42.0, 0.0, 84.0));
    out.push(tab(Case::new("part tab", [2, 1, 4]), Front, 42.0, 20.0, 60.0));
    out.push(tab(Case::new("low tab", [2, 1, 2]), Front, 42.0, 0.0, 40.0));
    out.push(tab(scoop(Case::new("tab over scoop", [2, 2, 5]), Back, 0.0, 0.0, 84.0), Back, 0.0, 20.0, 60.0));
    out.push(tab(scoop(Case::new("tab over side scoop", [2, 2, 3]), Right, 0.0, 0.0, 84.0), Front, 84.0, 0.0, 50.0));
    // Text on tabs: on each side, in a corner, on a divider's faces, over a scoop.
    for (f, at) in [(Front, 84.0), (Back, 0.0), (Left, 84.0), (Right, 0.0)] {
        out.push(says(tab(Case::new(&format!("label {f:?}"), [2, 2, 3]), f, at, 20.0, 64.0), "Æg & 80%"));
    }
    // The same turned.
    for (f, at, turn) in [(Front, 84.0, 1), (Back, 0.0, 2), (Left, 84.0, 3), (Right, 0.0, 1)] {
        let mut c = says(tab(Case::new(&format!("label {f:?} turned"), [2, 2, 3]), f, at, 20.0, 64.0), "Å8g");
        c.inside.tabs[0].turn = Turn::ALL[turn];
        out.push(c);
    }
    out.push(says(tab(Case::new("label in a corner", [2, 1, 2]), Front, 42.0, 0.0, 42.0), "Bits"));
    let c = Case::new("labels on a divider", [2, 2, 4]).wall(X, 42.0, 0.0, 84.0);
    out.push(says(tab(says(tab(c, Front, 42.0, 0.0, 84.0), "Hex keys"), Back, 42.0, 10.0, 50.0), "M3 × 10"));
    let c = scoop(Case::new("label over a scoop", [2, 1, 4]), Back, 0.0, 0.0, 84.0);
    out.push(says(tab(c, Back, 0.0, 0.0, 84.0), "Screws"));
    // Dividers: across, T, L, cross, free ends, close together.
    out.push(Case::new("divider", [2, 1, 3]).wall(Y, 42.0, 0.0, 42.0));
    out.push(Case::new("T", [2, 2, 4]).wall(X, 42.0, 0.0, 84.0).wall(Y, 42.0, 42.0, 84.0));
    out.push(Case::new("L", [2, 2, 4]).wall(X, 42.0, 0.0, 42.0).wall(Y, 42.0, 42.0, 84.0));
    out.push(Case::new("cross", [2, 2, 4]).wall(X, 42.0, 0.0, 84.0).wall(Y, 42.0, 0.0, 84.0));
    out.push(Case::new("free end", [2, 2, 4]).wall(X, 42.0, 0.0, 50.0));
    out.push(Case::new("standing free", [2, 2, 4]).wall(X, 42.0, 20.0, 60.0));
    out.push(Case::new("free L", [2, 2, 4]).wall(X, 42.0, 21.0, 63.0).wall(Y, 63.0, 21.0, 42.0));
    out.push(Case::new("narrow", [2, 1, 4]).wall(Y, 21.0, 0.0, 42.0).wall(Y, 25.0, 0.0, 42.0).wall(Y, 31.0, 0.0, 42.0));
    // Dividers that stop just short of a wall or another: a slot the full fillet can't get into.
    out.push(Case::new("short of a wall", [2, 2, 4]).wall(X, 42.0, 0.0, 81.0));
    out.push(Case::new("hardly short of a wall", [2, 2, 4]).wall(X, 42.0, 0.0, 82.0));
    out.push(Case::new("short of a divider", [2, 2, 4]).wall(X, 42.0, 0.0, 84.0).wall(Y, 42.0, 0.0, 39.5));
    // Items against dividers.
    let c = Case::new("tabs and scoops by dividers", [2, 2, 5]).wall(X, 42.0, 0.0, 84.0).wall(Y, 42.0, 0.0, 84.0);
    let c = tab(tab(c, Front, 84.0, 0.0, 42.0), Front, 42.0, 0.0, 42.0);
    out.push(scoop(scoop(tab(c, Front, 84.0, 50.0, 74.0), Back, 0.0, 0.0, 42.0), Right, 0.0, 42.0, 84.0));
    out.push(tab(Case::new("tab on a free wall", [2, 2, 4]).wall(X, 42.0, 0.0, 60.0), Front, 42.0, 0.0, 60.0));
    // Scoops on dividers: a face, both, part of one, to a free end, facing another across a narrow
    // compartment, round corners with walls and dividers, either side of a bend, under tabs, low.
    let split = |name: &str, u: u32| Case::new(name, [2, 2, u]).wall(Y, 42.0, 0.0, 84.0);
    out.push(scoop(split("divider scoop", 4), Right, 42.0, 0.0, 84.0));
    out.push(scoop(scoop(split("both faces", 5), Right, 42.0, 0.0, 84.0), Left, 42.0, 0.0, 84.0));
    out.push(scoop(scoop(split("both faces, parts", 4), Right, 42.0, 10.0, 50.0), Left, 42.0, 30.0, 70.0));
    out.push(scoop(scoop(split("overlapping on a divider", 4), Right, 42.0, 10.0, 50.0), Right, 42.0, 40.0, 70.0));
    out.push(scoop(scoop(split("low divider scoops", 2), Right, 42.0, 0.0, 60.0), Left, 42.0, 20.0, 84.0));
    let c = Case::new("scoops on a free wall", [2, 2, 4]).wall(X, 42.0, 0.0, 60.0);
    out.push(scoop(scoop(c, Back, 42.0, 0.0, 60.0), Front, 42.0, 30.0, 60.0));
    let c = Case::new("scoop on a standing wall", [2, 2, 4]).wall(X, 42.0, 20.0, 60.0);
    out.push(scoop(c, Back, 42.0, 20.0, 60.0));
    for at in [15.0, 21.0, 27.0] {
        let c = Case::new(&format!("scoops face to face, {at} apart"), [2, 1, 4]).wall(Y, at, 0.0, 42.0);
        out.push(scoop(scoop(c, Right, 0.0, 0.0, 42.0), Left, at, 0.0, 42.0));
    }
    let c = split("divider corner scoops", 4);
    out.push(scoop(scoop(scoop(c, Right, 42.0, 0.0, 84.0), Back, 0.0, 42.0, 84.0), Left, 42.0, 30.0, 84.0));
    let c = Case::new("scoops round a cross", [2, 2, 4]).wall(X, 42.0, 0.0, 84.0).wall(Y, 42.0, 0.0, 84.0);
    let c = scoop(scoop(c, Right, 42.0, 42.0, 84.0), Back, 42.0, 42.0, 84.0);
    out.push(scoop(scoop(c, Left, 42.0, 0.0, 42.0), Front, 42.0, 0.0, 42.0));
    let bend = |name: &str| Case::new(name, [2, 2, 4]).wall(X, 42.0, 0.0, 42.0).wall(Y, 42.0, 0.0, 42.0);
    out.push(scoop(scoop(bend("scoops in a bend"), Front, 42.0, 0.0, 42.0), Left, 42.0, 0.0, 42.0));
    out.push(scoop(scoop(bend("scoops outside a bend"), Back, 42.0, 0.0, 42.0), Right, 42.0, 0.0, 42.0));
    let c = scoop(scoop(split("tabs over divider scoops", 5), Right, 42.0, 0.0, 84.0), Left, 42.0, 0.0, 84.0);
    out.push(tab(tab(c, Right, 42.0, 20.0, 60.0), Left, 42.0, 0.0, 84.0));
    let c = scoop(split("tab over a low divider scoop", 3), Right, 42.0, 0.0, 84.0);
    out.push(tab(c, Front, 84.0, 42.0, 84.0));
    // Every edge profile on each side, wide and narrow, then on two sides.
    let profiles =
        [ST, chamfer(45.0), chamfer(60.0), chamfer(30.0), cove(10.0), cove(30.0), step(7.0), step(3.0), step(0.0)];
    for p in profiles {
        out.push(
            Case::new(&format!("right 26 {}", p.describe()), [1, 1, 6]).out([0.0, 0.0, 26.0, 0.0], [ST, ST, p, ST]),
        );
        out.push(Case::new(&format!("left 9 {}", p.describe()), [1, 1, 4]).out([9.0, 0.0, 0.0, 0.0], [p, ST, ST, ST]));
    }
    for (p, q) in [
        (chamfer(45.0), chamfer(45.0)),
        (chamfer(45.0), step(7.0)),
        (step(5.0), step(7.0)),
        (step(7.0), step(7.0)),
        (cove(10.0), chamfer(60.0)),
        (cove(10.0), step(5.0)),
        (ST, step(7.0)),
        (chamfer(45.0), ST),
    ] {
        let name = format!("right {} back {}", p.describe(), q.describe());
        out.push(Case::new(&name, [1, 1, 6]).out([0.0, 0.0, 14.0, 26.0], [ST, ST, p, q]));
    }
    // Low ones, where the floor rises right up to the lip.
    for u in [2, 3, 4] {
        for p in profiles.into_iter().skip(1) {
            let name = |s: &str| format!("{s} {} {u} high", p.describe());
            out.push(Case::new(&name("low right 26"), [1, 1, u]).out([0.0, 0.0, 26.0, 0.0], [ST, ST, p, ST]));
            out.push(Case::new(&name("low back 14"), [1, 1, u]).out([0.0, 0.0, 0.0, 14.0], [ST, ST, ST, p]));
        }
    }
    // Things standing on risen floors.
    for p in [chamfer(45.0), cove(10.0), step(7.0)] {
        let name = |s: &str| format!("{s} over {}", p.describe());
        let base = |s: &str| Case::new(&name(s), [2, 2, 6]).out([0.0, 0.0, 26.0, 0.0], [ST, ST, p, ST]);
        out.push(base("dividers").wall(X, 42.0, 0.0, 110.0).wall(Y, 90.0, 42.0, 84.0).wall(Y, 42.0, 0.0, 42.0));
        out.push(base("free end").wall(X, 42.0, 42.0, 97.0));
        out.push(scoop(tab(base("scoop and tab"), Front, 84.0, 60.0, 110.0), Back, 0.0, 0.0, 110.0));
        out.push(scoop(base("scoop up"), Left, 110.0, 0.0, 84.0));
        out.push(scoop(scoop(base("corner scoop"), Left, 110.0, 0.0, 50.0), Back, 0.0, 20.0, 110.0));
        let c = base("divider scoops").wall(X, 42.0, 0.0, 110.0);
        out.push(scoop(scoop(c, Back, 42.0, 0.0, 110.0), Front, 42.0, 40.0, 110.0));
        let c = base("divider scoop up").wall(Y, 95.0, 0.0, 84.0);
        out.push(scoop(c, Left, 95.0, 0.0, 84.0));
    }
    // Shaped bins.
    out.push(Case::new("L shape", [2, 2, 4]).off(&[[1, 1]]));
    out.push(Case::new("U shape", [3, 2, 4]).off(&[[1, 1]]).wall(X, 21.0, 0.0, 126.0));
    let c = Case::new("U shape, divider scoops", [3, 2, 4]).off(&[[1, 1]]).wall(X, 21.0, 0.0, 126.0);
    out.push(scoop(scoop(c, Back, 21.0, 0.0, 42.0), Front, 21.0, 30.0, 126.0));
    let l = Case::new("L shape over a chamfer", [2, 2, 5]).off(&[[1, 1]]);
    out.push(l.out([0.0, 0.0, 14.0, 0.0], [ST, ST, chamfer(45.0), ST]).wall(Y, 21.0, 0.0, 84.0));
    let l = Case::new("L shape over a step", [2, 2, 5]).off(&[[1, 1]]);
    let l = l.out([0.0, 0.0, 14.0, 0.0], [ST, ST, step(7.0), ST]);
    out.push(tab(scoop(l, Right, 0.0, 0.0, 84.0), Front, 84.0, 0.0, 42.0));
    // Tool pockets: one with an island and finger holes, two side by side, a traced wrench, over
    // a risen floor.
    let tool = |at: [f64; 2], w: f64, d: f64, depth: f64| {
        let (x, y) = (w / 2.0, d / 2.0);
        let mut p = Pocket::from_rings("tool", &[vec![[-x, -y], [x, -y], [x, y], [-x, y]]], at).unwrap();
        p.depth = depth;
        p
    };
    let mut island = Pocket::from_rings(
        "island",
        &[vec![[-30., -10.], [30., -10.], [30., 10.], [-30., 10.]], vec![[8., -3.], [18., -3.], [18., 3.], [8., 3.]]],
        [42.0, 25.0],
    )
    .unwrap();
    island.fingers = vec![FingerHole { at: 0.2, d: 14.0 }];
    out.push(Case::new("pocket", [2, 1, 5]).pocket(island));
    let c = Case::new("two pockets", [2, 2, 4]).pocket(tool([42.0, 60.0], 50.0, 12.0, 8.0));
    out.push(c.pocket(tool([42.0, 24.0], 40.0, 10.0, 40.0)));
    let mut wrench =
        Pocket::from_svg("wrench", include_str!("../../app/scenes/combination-wrench.svg"), [84.0, 21.0]).unwrap();
    let at = wrench.fingers[0].at + 0.5;
    wrench.fingers.push(FingerHole { at, d: 20.0 });
    out.push(Case::new("wrench", [4, 1, 4]).pocket(wrench));
    let c = Case::new("pocket over a chamfer", [2, 1, 4]).out([0.0, 0.0, 20.0, 0.0], [ST, ST, chamfer(45.0), ST]);
    out.push(c.pocket(tool([55.0, 24.0], 60.0, 10.0, 40.0)));
    out
}

#[test]
fn every_edge_is_rounded() {
    let mut bad = Vec::new();
    for c in matrix() {
        let m = c.build(gridplanner_core::Print::FILLET);
        let k = check(&m);
        if !k.watertight() || k.euler % 2 != 0 || k.degenerate > 0 {
            bad.push(format!("{}: {k:?}", c.name));
        }
        let mut hard = c.hard(&m);
        hard.sort_by(|a, b| b.len().total_cmp(&a.len()));
        for e in hard.iter().take(4) {
            let kind = if e.convex { "convex" } else { "concave" };
            bad.push(format!("{}: {kind} {:.0}° over {:.2} mm, {:.2?} to {:.2?}", c.name, e.deg, e.len(), e.a, e.b));
        }
    }
    assert!(bad.is_empty(), "open meshes or hard edges:\n{}", bad.join("\n"));
}

/// The solid runs through Paul's bin at height `z`, and the one of them that holds `at`.
fn run(m: &Mesh, z: f64, along_x: bool, at: f64, holds: f64) -> [f64; 2] {
    let runs = crate::tests::section(m, z, along_x, at);
    runs.iter().copied().find(|r| r[0] <= holds && holds <= r[1]).unwrap_or_else(|| panic!("z {z}: {runs:?}"))
}

/// How far a seam's fillet of radius `r` comes out from one side, `d` from the other.
fn seam(r: f64, d: f64) -> f64 {
    r - (r * r - (r - d) * (r - d)).sqrt()
}

#[test]
fn the_edges_paul_circled_are_round() {
    let r = gridplanner_core::Print::FILLET;
    let m = pauls().build(r);
    let square = pauls().build(0.0);
    // About its whole cells' centre: the left wall's face, the back wall's, the right wall's.
    let (left, back, right) = (-84.0 + 1.45, 42.0 - 1.45, 84.0 + 26.0 - 1.45);
    let shelf = gridplanner_core::EDGE_BASE + 7.0 + 1.2;
    let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() < 0.12, "{what}: {a:.3}, want {b:.3}");

    // 1. The scoop's end runs into the back wall: 0.4 mm over its surface the wall has come out.
    let (z, x) = (CAVITY_FLOOR + 3.0, left + 3.0);
    let up = |x: f64| run(&m, z, true, 0.0, left - 0.5)[1] - x;
    assert!(up(x).abs() < 3.0, "the scoop is here");
    let surface = run(&m, z, true, 0.0, left - 0.5)[1];
    let wall = run(&m, z, false, surface + 0.4, back + 0.5)[0];
    assert!(back - wall > 0.4, "scoop to back wall: {:.3} out", back - wall);
    near(run(&square, z, false, surface + 0.4, back + 0.5)[0], back, "square there without a fillet");

    // 2. The step up to the shelf: its foot filled, its top edge rounded over.
    let face = run(&m, shelf - 3.0, true, 0.0, 83.5)[0];
    let foot = run(&m, CAVITY_FLOOR + 0.4, true, 0.0, 83.5)[0];
    near(face - foot, seam(r, 0.4), "foot of the step");
    let top = run(&m, shelf - 0.2, true, 0.0, 84.0 + 3.0)[0];
    assert!(top - face > 0.4, "top edge of the step: {:.3} in", top - face);
    // And the notch where it meets the back wall, rounded at least so: the outside corner behind
    // it is rounder.
    let notch = run(&m, shelf - 3.0, false, face - 0.4, back + 0.5)[0];
    assert!(back - notch > seam(r, 0.4) - 0.12, "step to back wall: {:.3} out", back - notch);

    // 3. The shelf's floor to the back and right walls.
    let s = run(&m, shelf + 0.4, false, 95.0, back + 0.5)[0];
    near(back - s, seam(r, 0.4), "shelf to back wall");
    let s = run(&m, shelf + 0.4, true, 0.0, right + 0.5)[0];
    near(right - s, seam(r, 0.4), "shelf to right wall");
    // The shelf keeps its thickness.
    let under = |m: &Mesh, z: f64| crate::tests::section(m, z, true, 0.0).iter().any(|s| s[0] < 95.0 && 95.0 < s[1]);
    assert!(under(&m, shelf - 0.03) && under(&m, shelf - 1.17) && !under(&m, shelf + 0.03) && !under(&m, shelf - 1.23));
}

/// Bins with everything at once, at random, all build into closed solids. Slow: run it after
/// changing how they are built, with `cargo test --profile dev-release -- --ignored random_bins`.
#[test]
#[ignore]
fn random_bins_are_closed_solids() {
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) % n
    };
    const LETTERS: [char; 24] = [
        'a', 'g', 'j', 'q', 'x', 'i', 'A', 'B', 'M', 'O', 'W', 'Ø', '8', '4', '%', '&', '@', '½', '(', '"', '.', '-',
        ' ', ' ',
    ];
    // Drawn on their own, so text leaves the bins as they are.
    let mut y = 0x2545_F491_4F6C_DD1D_u64;
    let mut pick = |n: usize| {
        y ^= y << 13;
        y ^= y >> 7;
        y ^= y << 17;
        (y >> 11) as usize % n
    };
    let mut z = 0xD1B5_4A32_D192_ED03_u64;
    let mut spin = |n: usize| {
        z ^= z << 13;
        z ^= z >> 7;
        z ^= z << 17;
        (z >> 11) as usize % n
    };
    let (mut on_dividers, mut labels, mut turned) = (0, 0, [0; 4]);
    for i in 0..300 {
        let size = [1 + any(3) as u32, 1 + any(3) as u32, 2 + any(6) as u32];
        let mut c = Case::new(&format!("random {i}"), size);
        for k in 0..4 {
            if any(3) == 0 {
                c.ext[k] = 3.0 + any(108) as f64 / 4.0;
            }
            c.edges[k] = match any(4) {
                0 => ST,
                1 => chamfer(30.0 + any(50) as f64),
                2 => cove(3.0 + any(30) as f64),
                _ => step(any(15) as f64),
            };
        }
        if size[0] > 1 && size[1] > 1 && any(4) == 0 {
            c.off = vec![[any(2) as i32 * (size[0] as i32 - 1), any(2) as i32 * (size[1] as i32 - 1)]];
        }
        let fp = c.footprint();
        let span = fp.span;
        // A stretch of a wall `long`, all of it half the time.
        let stretch = |any: &mut dyn FnMut(u64) -> u64, long: f64| {
            let a = any(long as u64) as f64;
            let b = (a + 5.0 + any(long as u64) as f64).min(long);
            if any(2) == 0 { (0.0, long) } else { (a, b) }
        };
        // What can't go where it lands is left out.
        for _ in 0..any(5) {
            let (axis, long, wide) =
                if any(2) == 0 { (Axis::X, span[0], span[1]) } else { (Axis::Y, span[1], span[0]) };
            let (from, to) = stretch(&mut any, long);
            let _ = c.inside.add(&fp, Divider { axis, at: any(wide as u64 * 4) as f64 / 4.0, from, to });
        }
        for _ in 0..any(5) {
            let facing = [Facing::Front, Facing::Back, Facing::Left, Facing::Right][any(4) as usize];
            let across = matches!(facing, Facing::Front | Facing::Back);
            let (long, wide) = if across { (span[0], span[1]) } else { (span[1], span[0]) };
            let ats: Vec<f64> = c.inside.dividers.iter().map(|d| d.at).chain([0.0, wide]).collect();
            let at = ats[any(ats.len() as u64) as usize];
            let (from, to) = stretch(&mut any, long);
            let kind = if any(2) == 0 { ItemKind::Tab } else { ItemKind::Scoop };
            let mut it = WallItem::new(facing, at, from, to);
            if kind == ItemKind::Tab {
                let text: String = (0..1 + pick(LABEL_MAX / 3)).map(|_| LETTERS[pick(LETTERS.len())]).collect();
                it.text = LabelText::new(&text);
            }
            let _ = c.inside.add_item(&fp, kind, it);
        }
        let sizes = c.inside.tabs.iter().filter_map(|t| label_size(&fp, &c.inside, t));
        labels += sizes.filter(|s| s.is_ok()).count();
        on_dividers += c.inside.scoops.iter().filter(|s| c.inside.dividers.iter().any(|d| s.is_on(d))).count();
        let fillet = [0.0, 1.0, 1.5, 2.5][any(4) as usize];
        let sound = |c: &Case| {
            let k = check(&c.build(fillet));
            let (size, ext, edges, inside) = (c.size, c.ext, c.edges, &c.inside);
            assert!(
                k.watertight() && k.degenerate == 0 && k.euler % 2 == 0,
                "{}: {k:?}\n{size:?} {ext:?} {edges:?} {:?}\n{inside:?}",
                c.name,
                c.off
            );
        };
        sound(&c);
        // Again with its text turned, and cut to about what fits sideways.
        for t in &mut c.inside.tabs {
            t.turn = Turn::ALL[spin(4)];
            if t.turn.is_sideways() {
                t.text = LabelText::new(&t.text.chars().take(1 + spin(4)).collect::<String>());
            }
        }
        for t in &c.inside.tabs {
            if label_size(&fp, &c.inside, t).is_some_and(|s| s.is_ok()) {
                turned[t.turn.degrees() as usize / 90] += 1;
            }
        }
        if !c.inside.tabs.is_empty() {
            c.name += " turned";
            sound(&c);
        }
    }
    assert!(on_dividers > 30, "scoops on dividers: {on_dividers}");
    assert!(labels > 60, "engraved labels: {labels}");
    assert!(turned.iter().all(|n| *n > 15), "engraved at each turn: {turned:?}");
    println!("{labels} labels engraved, then {turned:?} at each turn");
}
