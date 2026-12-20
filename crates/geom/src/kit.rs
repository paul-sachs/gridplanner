//! Drawer in, printable kit out: every baseplate piece and bin as STL, plus a parts list.

use std::collections::BTreeMap;
use std::fmt::Write;

use gridplanner_core::{Inside, LIP, PITCH, Plan, PlateLayout, UNIT, fmt_mm, shape_kind};

use crate::{bin_shape_with, piece, pin_fit_test, pin_positions};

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

    if d.have_baseplate {
        let _ = writeln!(list, "Baseplate: you already have one, so the kit leaves it and its pins out.\n");
    } else {
        baseplate(plan, &layout, &mut list, &mut files);
    }

    // Identical bins share a file: same size, extensions (to 0.01 mm), shape and insides (as
    // built).
    type Key = (i32, i32, u32, [i64; 4], Vec<[i32; 2]>);
    let mut bins: Vec<(Key, Inside, usize)> = Vec::new();
    for b in &plan.bins {
        let inside = if b.has_room_inside() { b.inside.clone() } else { Inside::default() };
        let inside = Inside { grid: Default::default(), ..inside };
        let ext = plan.ext_mm(b).map(|e| (e * 100.0).round() as i64);
        let key = (b.w, b.d, b.h, ext, b.off.clone());
        match bins.iter_mut().find(|(k, i, _)| *k == key && *i == inside) {
            Some(e) => e.2 += 1,
            None => bins.push((key, inside, 1)),
        }
    }
    bins.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.dividers.len().cmp(&b.1.dividers.len())));
    let _ = writeln!(list, "\nBins: {} total, {} distinct", plan.bins.len(), bins.len());
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    for ((w, dd, h, ext, off), inside, n) in &bins {
        let (w, dd, h) = (*w, *dd, *h);
        let ext = ext.map(|e| e as f64 / 100.0);
        let mut tags = Vec::new();
        let mut words = Vec::new();
        let kind = shape_kind(w, dd, off);
        if let Some(k) = kind {
            let cells = w * dd - off.len() as i32;
            words.push(format!(
                "{}, {cells} of {} cells",
                if k == "shaped" { "shaped".to_string() } else { format!("{k}-shaped") },
                w * dd
            ));
        }
        let grown: Vec<String> = ["left", "front", "right", "back"]
            .iter()
            .zip(ext)
            .filter(|(_, e)| *e > 0.0)
            .map(|(side, e)| format!("+{} mm {side}", fmt_mm(e)))
            .collect();
        if !grown.is_empty() {
            words.push(format!("extended {} into the frame's partial cells", grown.join(", ")));
        }
        let k = inside.dividers.len();
        if k > 0 {
            tags.push(format!("{k}div"));
            words.push(format!("{k} divider{}", if k == 1 { "" } else { "s" }));
        }
        if inside.label {
            tags.push("tab".to_string());
            words.push("label tab".to_string());
        }
        if inside.scoop {
            tags.push("scoop".to_string());
            words.push("scoop".to_string());
        }
        let mut stem = bin_name(w, dd, h, ext);
        if let Some(k) = kind {
            stem = format!("{stem}-{k}");
        }
        for t in &tags {
            stem = format!("{stem}-{t}");
        }
        // Different divider layouts with the same tags get a letter.
        let seen = names.entry(stem.clone()).or_default();
        if *seen > 0 {
            stem = format!("{stem}-{}", (b'a' + *seen as u8) as char);
        }
        *seen += 1;
        let name = format!("{stem}.stl");
        let extra = if words.is_empty() { String::new() } else { format!(", {}", words.join(", ")) };
        let _ = writeln!(
            list,
            "  {n} × {name:<20} {w} × {dd} cells, {h} units ({:.0} mm + {LIP} mm lip){extra}",
            h as f64 * UNIT
        );
        if kind.is_some() {
            let _ = writeln!(list, "{}", shape_map(w, dd, off));
        }
        let m = bin_shape_with(w as u32, dd as u32, h, ext, off, inside);
        files.push((name, m.stl(&format!("bin {stem}"))));
    }
    if plan.bins.iter().any(|b| !b.has_room_inside() && !b.inside.is_plain()) {
        let _ = writeln!(list, "  (Bins under 2u are too short for dividers, tabs or scoops and are built plain.)");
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

/// A shaped bin's cells as a little map, back row first: "##" over "#.".
fn shape_map(w: i32, d: i32, off: &[[i32; 2]]) -> String {
    (0..d)
        .rev()
        .map(|j| {
            let row: String = (0..w).map(|i| if off.contains(&[i, j]) { '·' } else { '■' }).collect();
            format!("      {row}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A bin's file name without extension: "bin-2x1x3", or "bin-2x1x3-r9-b26" when it extends
/// into partial cells (sides l, f, r, b; mm).
pub fn bin_name(w: i32, d: i32, h: u32, ext: [f64; 4]) -> String {
    let mut s = format!("bin-{w}x{d}x{h}");
    for (k, e) in ext.iter().enumerate() {
        if *e > 0.0 {
            s.push_str(&format!("-{}{}", ["l", "f", "r", "b"][k], fmt_mm(*e)));
        }
    }
    s
}

/// Every baseplate piece, the pin count, and the pin-fit test bar.
fn baseplate(plan: &Plan, layout: &PlateLayout, list: &mut String, files: &mut Vec<(String, Vec<u8>)>) {
    let g = layout.grid;
    let pins = plan.drawer.pins;
    let n = layout.pieces.len();
    let _ = writeln!(list, "Baseplate: {n} piece{} (Spacerless frame, 4.2 mm tall)", if n == 1 { "" } else { "s" });
    if !layout.fits {
        let _ = writeln!(list, "  WARNING: some pieces are larger than the printer's bed.");
    }
    let mut pin_count = 0;
    let mut unpinned = Vec::new();
    for p in &layout.pieces {
        let m = piece(&g, p, &pins, &layout.label(p));
        let (lo, _) = m.bounds();
        let m = m.translate([-lo[0], -lo[1], -lo[2]]);
        let [w, dd] = p.size();
        let at = pin_positions(&g, p);
        // Each pin joins two pieces: count it on the right and back seams only.
        pin_count += at[2].len() + at[3].len();
        for (k, side) in ["left", "front", "right", "back"].iter().enumerate() {
            if p.edges[k] == gridplanner_core::Edge::Seam && at[k].is_empty() && k >= 2 {
                unpinned.push(format!("{} {side}", layout.label(p)));
            }
        }
        let name = format!("{}.stl", layout.name(p));
        let _ = writeln!(
            list,
            "  {name:<20} {w:>6.1} × {dd:>6.1} mm, {} × {} cells",
            p.cols[1] - p.cols[0],
            p.rows[1] - p.rows[0]
        );
        files.push((name, m.stl(&layout.name(p))));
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
        let (test, mouths) = pin_fit_test(&pins);
        let list_m: Vec<String> = mouths.iter().map(|m| format!("{m:.2}")).collect();
        let _ = writeln!(
            list,
            "  pin-fit-test.stl: holes left to right with mouths {} mm; print it first and set the mouth that grips best.",
            list_m.join(" / ")
        );
        files.push(("pin-fit-test.stl".to_string(), test.stl("pin fit test")));
    }
    let _ = writeln!(list);
}
