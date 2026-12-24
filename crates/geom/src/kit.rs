//! Drawer in, printable kit out: every baseplate piece and bin as STL, the parts laid out on
//! plates as a 3MF project, and a parts list with filament and time totals.

use std::fmt::Write;

use gridplanner_core::{EdgeProfile, PITCH, Plan, PlateLayout, fmt_mm};

use crate::plates::{PartKind, PartStats, PrintSummary, part_specs, summary_of};
use crate::{Body, Mesh, pin_fit_test, pin_positions};

/// File name of the 3MF project inside a zip, and its suggested name on its own.
pub const PROJECT_NAME: &str = "gridplanner-kit.3mf";

/// The parts of a kit, ready to zip or lay out as a project.
pub struct Kit {
    pub layout: PlateLayout,
    /// (file name, contents), parts list first.
    pub files: Vec<(String, Vec<u8>)>,
    /// The parts on plates, with totals; meshes[k] is summary.parts[k].
    pub summary: PrintSummary,
    pub meshes: Vec<Mesh>,
    /// bodies[k] is summary.parts[k] cut up by filament; empty for a part of one colour.
    pub bodies: Vec<Vec<Body>>,
}

impl Kit {
    /// The STLs and parts list.
    pub fn zip(&self) -> Vec<u8> {
        crate::zip(&self.files)
    }

    /// The STLs, parts list and 3MF project in one zip.
    pub fn zip_with_project(&self) -> Vec<u8> {
        let mut files = self.files.clone();
        files.push((PROJECT_NAME.to_string(), self.three_mf()));
        crate::zip(&files)
    }

    /// The Bambu Studio / OrcaSlicer project, every part on its plate.
    pub fn three_mf(&self) -> Vec<u8> {
        crate::three_mf(&self.summary, &self.meshes, &self.bodies, "GridPlanner kit")
    }

    pub fn parts_list(&self) -> &str {
        std::str::from_utf8(&self.files[0].1).unwrap_or_default()
    }
}

/// Builds every part of the plan. Identical bins share one STL.
pub fn kit(plan: &Plan) -> Kit {
    let (layout, parts) = part_specs(plan);
    let meshes: Vec<Mesh> = parts.iter().map(|p| p.mesh()).collect();
    let bodies: Vec<Vec<Body>> = parts.iter().zip(&meshes).map(|(p, m)| p.bodies(m).unwrap_or_default()).collect();
    let uncut: Vec<String> = (parts.iter().zip(&bodies))
        .filter(|(p, b)| p.is_coloured() && b.is_empty())
        .map(|(p, _)| p.name.clone())
        .collect();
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

    if d.have_baseplate {
        let _ = writeln!(list, "Baseplate: you already have one, so the kit leaves it and its pins out.\n");
    } else {
        baseplate(plan, &layout, &parts, &meshes, &mut list, &mut files);
    }

    let bins: Vec<usize> = (0..parts.len()).filter(|&k| parts[k].kind == PartKind::Bin).collect();
    let distinct = bins.len();
    let _ = writeln!(list, "\nBins: {} total, {distinct} distinct", plan.bins.len());
    if distinct > 0 {
        let f = plan.print.fillet;
        let _ = if f > 0.0 {
            writeln!(list, "  Inside corners filleted {} mm (smaller in narrow compartments).", fmt_mm(f))
        } else {
            writeln!(list, "  Inside corners left square.")
        };
    }
    for k in bins {
        let (p, m) = (&parts[k], &meshes[k]);
        let name = format!("{}.stl", p.name);
        let _ = writeln!(list, "  {} × {name:<20} {}", p.count, p.detail);
        files.push((name, m.stl(&format!("bin {}", p.name))));
    }
    if parts.iter().any(|p| p.is_coloured()) {
        let _ = writeln!(
            list,
            "  Colours are in the 3MF project only: each coloured area is a part of its bin, set to the filament\n  listed (the rest is filament 1). Pick any filament for it in the slicer. The STLs are one colour, with\n  label text engraved."
        );
    }
    if plan.bins.iter().any(|b| !b.has_room_inside() && !b.inside.is_plain()) {
        let _ = writeln!(list, "  (Bins under 2u are too short for dividers, tabs or scoops and are built plain.)");
    }

    let stats: Vec<PartStats> = meshes.iter().map(PartStats::of).collect();
    let summary = summary_of(plan, &layout, parts, stats);
    let _ = writeln!(list);
    list.push_str(&summary.report());

    let issues = plan.issues();
    let edge_notes: Vec<String> = plan
        .bins
        .iter()
        .flat_map(|b| plan.edge_notes(b).into_iter().map(move |n| format!("Bin {}: {n}", b.id)))
        .collect();
    let labels = crate::label_problems(plan);
    if !issues.is_empty() || !edge_notes.is_empty() || !labels.is_empty() || !uncut.is_empty() {
        let _ = writeln!(list, "\nWarnings:");
        for i in issues {
            let _ = writeln!(list, "  - {}", i.message(plan));
        }
        for n in edge_notes {
            let _ = writeln!(list, "  - {n}");
        }
        for (id, text, why) in labels {
            let _ = writeln!(list, "  - Bin {id}: the label “{text}” is left off. {}", why.message());
        }
        for name in uncut {
            let _ = writeln!(list, "  - {name} couldn't be split by colour, so it is one colour.");
        }
    }
    files.insert(0, ("parts-list.txt".to_string(), list.into_bytes()));
    Kit { layout, files, summary, meshes, bodies }
}

/// A bin's file name without extension: "bin-2x1x3", or "bin-2x1x3-r9-b26" when it extends
/// into partial cells (sides l, f, r, b; mm).
pub fn bin_name(w: i32, d: i32, h: u32, ext: [f64; 4]) -> String {
    bin_name_edges(w, d, h, ext, &[EdgeProfile::Straight; 4])
}

/// [`bin_name`] with each floating side's profile after its extension: "bin-1x2x5-r9-b26c45"
/// (c chamfer angle, v cove radius, s step height).
pub fn bin_name_edges(w: i32, d: i32, h: u32, ext: [f64; 4], edges: &[EdgeProfile; 4]) -> String {
    let mut s = format!("bin-{w}x{d}x{h}");
    for (k, e) in ext.iter().enumerate() {
        if *e > 0.0 {
            s.push_str(&format!("-{}{}{}", ["l", "f", "r", "b"][k], fmt_mm(*e), edges[k].code()));
        }
    }
    s
}

/// Every baseplate piece, the pin count, and the pin-fit test bar.
fn baseplate(
    plan: &Plan,
    layout: &PlateLayout,
    parts: &[crate::PartSpec],
    meshes: &[Mesh],
    list: &mut String,
    files: &mut Vec<(String, Vec<u8>)>,
) {
    let g = layout.grid;
    let pins = plan.drawer.pins;
    let n = layout.pieces.len();
    let _ = writeln!(list, "Baseplate: {n} piece{} (Spacerless frame, 4.2 mm tall)", if n == 1 { "" } else { "s" });
    if !layout.fits {
        let _ = writeln!(list, "  WARNING: some pieces are larger than the printer's bed.");
    }
    let mut pin_count = 0;
    let mut unpinned = Vec::new();
    for (p, (spec, m)) in layout.pieces.iter().zip(parts.iter().zip(meshes)) {
        let at = pin_positions(&g, p);
        // Each pin joins two pieces: count it on the right and back seams only.
        pin_count += at[2].len() + at[3].len();
        for (k, side) in ["left", "front", "right", "back"].iter().enumerate() {
            if p.edges[k] == gridplanner_core::Edge::Seam && at[k].is_empty() && k >= 2 {
                unpinned.push(format!("{} {side}", layout.label(p)));
            }
        }
        let name = format!("{}.stl", spec.name);
        let _ = writeln!(list, "  {name:<20} {}", spec.detail);
        files.push((name, m.stl(&spec.name)));
    }
    if n > 1 {
        let _ = writeln!(
            list,
            "  Assembly: each piece is labelled column/row in its back-left cell, counted from the back-left (1/1).\n  Pins: {pin_count} × {:.2} mm filament, about {:.0} mm long (PETG a few mm longer), pushed into the\n  {:.2} → {:.2} mm tapered holes ({:.1} mm deep) on each side of a seam.",
            pins.end,
            1.5 * pins.depth,
            pins.mouth,
            pins.end,
            pins.depth
        );
        if !unpinned.is_empty() {
            let _ = writeln!(
                list,
                "  No pins on: {} (a seam one cell long has no grid line inside it).",
                unpinned.join(", ")
            );
        }
        let (_, mouths) = pin_fit_test(&pins);
        let list_m: Vec<String> = mouths.iter().map(|m| format!("{m:.2}")).collect();
        let _ = writeln!(
            list,
            "  pin-fit-test.stl: holes left to right with mouths {} mm; print it first and set the mouth that grips best.",
            list_m.join(" / ")
        );
        if let Some(k) = parts.iter().position(|p| p.kind == PartKind::PinTest) {
            files.push(("pin-fit-test.stl".to_string(), meshes[k].stl("pin fit test")));
        }
    }
    let _ = writeln!(list);
}
