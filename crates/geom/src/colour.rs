//! A bin's coloured areas as solids of their own. The bin is built whole first, as it is in one
//! colour, then cut up: put back together, the bodies are that bin exactly, but for its labels'
//! text, filled up flush. So what it's coloured never changes how it fits. A slicer gets them as
//! parts of one object, each with its filament.

use boolmesh::prelude::{Manifold, OpType, compute_boolean};
use gridplanner_core::{Colours, Footprint, INSIDE_MIN_UNITS, Inside, LIP, Lining, Pocket, Rim, UNIT, fmt_mm};

use crate::Mesh;
use crate::bin::{footprint, inside_top, pocket_fillet};
use crate::label::{LABEL_DEPTH, lettering};
use crate::region::Region;
use crate::shape::{closed, cuboid, mesh};
use crate::stack::stack;

/// How far a pocket's lining goes into the solid round it, mm: two lines of a 0.4 mm nozzle, or
/// four 0.2 mm layers, so that the body doesn't show through.
pub const LINING: f64 = 0.8;
/// Cuts miss the bin's own flats and edges by this much, mm (too little to change which layer
/// anything is in), the first that works: solids cut right along a face may not close.
const MISS: [f64; 4] = [0.013, 0.021, 0.034, 0.008];

/// Part of a bin that prints in one filament.
#[derive(Clone, Debug)]
pub struct Body {
    /// What it is, as the slicer lists it.
    pub name: String,
    pub filament: u8,
    pub mesh: Mesh,
}

/// Cuts up `whole`, a bin as [`crate::bin_filleted`] builds it from the same measures, by its
/// `colours`: its body, then each coloured area it has. None if the cuts don't close.
#[allow(clippy::too_many_arguments)]
pub fn colour_bodies(
    whole: &Mesh,
    gx: u32,
    gy: u32,
    units: u32,
    ext: [f64; 4],
    off: &[[i32; 2]],
    inside: &Inside,
    fillet: f64,
    colours: &Colours,
) -> Option<Vec<Body>> {
    let f = footprint(gx, gy, ext);
    let room = units >= INSIDE_MIN_UNITS;
    let solid = closed(whole)?;
    let cut = |miss: f64| -> Option<Vec<Body>> {
        let mut rest = solid.clone();
        let mut out = Vec::new();
        let mut take = |tool: Mesh, name: String, filament: u8| -> Option<()> {
            let tool = closed(&tool)?;
            let part = sound(compute_boolean(&rest, &tool, OpType::Intersect).ok()?)?;
            rest = compute_boolean(&rest, &tool, OpType::Subtract).ok()?;
            out.push(Body { name, filament, mesh: part });
            Some(())
        };
        if let Some(l) = colours.pocket.filter(|_| room && !inside.pockets.is_empty()) {
            take(lining(inside, units, [f[0], f[1]], fillet, l, miss), "Pocket".into(), l.filament)?;
        }
        if let Some(Rim { filament, height }) = colours.rim {
            let top = units as f64 * UNIT + LIP;
            let tool = cuboid(f[0] - 1.0, f[1] - 1.0, f[2] + 1.0, f[3] + 1.0, top - height + miss, top + 1.0);
            take(tool, format!("Top {} mm", fmt_mm(height)), filament)?;
        }
        out.insert(0, Body { name: "Bin".into(), filament: 1, mesh: sound(rest)? });
        Some(out)
    };
    let mut out = MISS.into_iter().find_map(cut)?;
    // The letters fill what is cut for them, up to the tab's top.
    if let Some(filament) = colours.text.filter(|_| room && inside.pockets.is_empty()) {
        let fp = Footprint::new(gx.max(1) as i32, gy.max(1) as i32, ext.map(|e| e.max(0.0)), off);
        let letters = lettering(&fp, inside, [f[0], f[1]]);
        if !letters.is_empty() {
            let top = inside_top(units);
            let m = sound(closed(&stack(vec![(top - LABEL_DEPTH, letters.clone()), (top, letters)]))?)?;
            out.push(Body { name: "Label text".into(), filament, mesh: m });
        }
    }
    Some(out)
}

/// A solid as a mesh, if there is any of it and it is closed.
fn sound(m: Manifold) -> Option<Mesh> {
    let m = mesh(&m);
    crate::check(&m).watertight().then_some(m)
}

/// How high up a pocket's walls its lining goes, in a bin `units` tall: to the top of the fill, or
/// just over the rounds at the floor's edge.
pub fn lined_to(p: &Pocket, units: u32, fillet: f64, l: Lining) -> f64 {
    let [top, floor, _] = p.levels(units);
    if l.walls { top } else { (floor + pocket_fillet(p, fillet)).min(top) }
}

/// The space in and round a bin's pockets that takes in their lining: `LINING` past what is cut,
/// from under each floor up to the top of the fill, or only over the rounds at its foot. Finger
/// holes are lined up to there from their own deeper floors.
fn lining(inside: &Inside, units: u32, o: [f64; 2], fillet: f64, l: Lining, miss: f64) -> Mesh {
    let moved = |r: &[[f64; 2]]| r.iter().map(|p| [p[0] + o[0], p[1] + o[1]]).collect::<Vec<_>>();
    // What is taken in from one height to another.
    let mut spans: Vec<(f64, f64, Region)> = Vec::new();
    for p in &inside.pockets {
        let [_, floor, finger] = p.levels(units);
        let to = lined_to(p, units, fillet, l) + miss;
        let mut cut = Region::default();
        for shape in p.cut() {
            let Some((outer, holes)) = shape.split_first() else { continue };
            cut = cut.union(&holes.iter().fold(Region::ring(&moved(outer)), |r, h| r.minus(&Region::ring(&moved(h)))));
        }
        let fingers = p.finger_rings().iter().fold(Region::default(), |a, r| a.union(&Region::ring(&moved(r))));
        spans.push((floor - LINING - miss, to, cut.grow(LINING)));
        spans.push((finger - LINING - miss, to, fingers.grow(LINING)));
    }
    let mut zs: Vec<f64> = spans.iter().flat_map(|s| [s.0, s.1]).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let steps = zs.windows(2).flat_map(|z| {
        let mid = (z[0] + z[1]) / 2.0;
        let here = spans.iter().filter(|s| s.0 < mid && mid < s.1).map(|s| s.2.clone()).collect();
        let plan = Region::all(here);
        [(z[0], plan.clone()), (z[1], plan)]
    });
    stack(steps.collect())
}
