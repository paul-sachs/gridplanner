//! Drawer in, printable kit out: every baseplate piece and bin as STL, plus a parts list.

use std::collections::BTreeMap;
use std::fmt::Write;

use gridplanner_core::{Edge, LIP, PITCH, Plan, PlateLayout, UNIT};

use crate::{bin, piece};

/// The files of a kit, ready to zip.
pub struct Kit {
    pub layout: PlateLayout,
    /// (file name, contents), parts list first.
    pub files: Vec<(String, Vec<u8>)>,
}

impl Kit {
    pub fn zip(&self) -> Vec<u8> {
        crate::zip(&self.files)
    }

    pub fn parts_list(&self) -> &str {
        std::str::from_utf8(&self.files[0].1).unwrap_or_default()
    }
}

/// Builds every part of the plan. Identical bins share one STL.
pub fn kit(plan: &Plan) -> Kit {
    let layout = PlateLayout::new(&plan.drawer);
    let g = layout.grid;
    let d = &plan.drawer;
    let mut files = Vec::new();
    let mut list = String::new();
    let _ = writeln!(list, "GridPlanner kit\n===============\n");
    let _ = writeln!(
        list,
        "Drawer (inside): {:.1} × {:.1} × {:.1} mm, {:.1} mm headroom",
        d.width, d.depth, d.height, d.clearance
    );
    let [pl, pf, pr, pb] = g.padding();
    let _ = writeln!(
        list,
        "Grid: {} × {} cells of {PITCH} mm; padding left {pl:.2} / right {pr:.2} / front {pf:.2} / back {pb:.2} mm",
        g.cols, g.rows
    );
    let [bw, bd] = d.printer.bed();
    let _ = writeln!(list, "Printer: {} ({bw:.0} × {bd:.0} mm bed)\n", d.printer.name());

    let _ =
        writeln!(list, "Baseplate: {} piece{}", layout.pieces.len(), if layout.pieces.len() == 1 { "" } else { "s" });
    if !layout.fits {
        let _ = writeln!(list, "  WARNING: some pieces are larger than the printer's bed.");
    }
    for p in &layout.pieces {
        let m = piece(&g, p);
        let (lo, _) = m.bounds();
        let m = m.translate([-lo[0], -lo[1], -lo[2]]);
        let [w, dd] = p.size();
        let [pw, pd] = p.print_size();
        let joints: Vec<&str> = ["left", "front", "right", "back"]
            .iter()
            .zip(p.edges)
            .filter_map(|(n, e)| match e {
                Edge::Seam(gridplanner_core::Seam::Male) => Some(*n),
                _ => None,
            })
            .collect();
        let name = format!("{}.stl", p.name());
        let _ = writeln!(
            list,
            "  {name:<20} {w:>6.1} × {dd:>6.1} mm ({pw:.1} × {pd:.1} with knobs), {} × {} cells{}",
            p.cols[1] - p.cols[0],
            p.rows[1] - p.rows[0],
            if joints.is_empty() { String::new() } else { format!(", knobs on {}", joints.join(" + ")) }
        );
        files.push((name, m.stl(&p.name())));
    }
    if layout.pieces.len() > 1 {
        let _ = writeln!(
            list,
            "  Assembly: letters are rows front to back, numbers columns left to right. Lay A1 in the\n  front-left corner, then press each next piece down over the knobs of its neighbours.",
        );
    }

    let mut bins: BTreeMap<(i32, i32, u32), usize> = BTreeMap::new();
    for b in &plan.bins {
        *bins.entry((b.w, b.d, b.h)).or_default() += 1;
    }
    let _ = writeln!(list, "\nBins: {} total, {} distinct", plan.bins.len(), bins.len());
    for (&(w, dd, h), &n) in &bins {
        let name = format!("bin-{w}x{dd}x{h}.stl");
        let _ =
            writeln!(list, "  {n} × {name:<20} {w} × {dd} cells, {h} units ({:.0} mm + {LIP} mm lip)", h as f64 * UNIT);
        let m = bin(w as u32, dd as u32, h);
        files.push((name, m.stl(&format!("bin {w}x{dd}x{h}"))));
    }

    let issues = plan.issues();
    if !issues.is_empty() {
        let _ = writeln!(list, "\nWarnings:");
        for i in issues {
            let _ = writeln!(list, "  - {}", i.message(plan));
        }
    }
    files.insert(0, ("parts-list.txt".to_string(), list.into_bytes()));
    Kit { layout, files }
}
