use gridplanner_core::*;

use crate::*;

fn assert_watertight(name: &str, m: &Mesh) -> Check {
    let c = check(m);
    assert!(c.watertight(), "{name} is not watertight: {c:?}");
    assert_eq!(c.degenerate, 0, "{name} has degenerate triangles: {c:?}");
    c
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn bins_are_watertight_with_gridfinity_dimensions() {
    for (gx, gy, u) in [(1, 1, 1), (1, 1, 3), (2, 1, 3), (3, 2, 6)] {
        let m = bin(gx, gy, u);
        let c = assert_watertight(&format!("bin {gx}x{gy}x{u}"), &m);
        assert_eq!(c.euler, 2, "one solid with no holes");
        let [w, d, h] = m.size();
        assert!(close(w, gx as f64 * 42.0 - 0.5, 1e-6), "width {w}");
        assert!(close(d, gy as f64 * 42.0 - 0.5, 1e-6), "depth {d}");
        assert!(close(h, u as f64 * 7.0 + LIP, 1e-6), "height {h}");
        // The feet's bottoms are 41.5 - 2 * 2.95 = 35.6 mm squares, one per cell.
        let (lo, _) = m.bounds();
        let base: Vec<_> = m.pos.iter().filter(|p| p[2].abs() < 1e-9).collect();
        let span =
            base.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - base.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!(close(span, gx as f64 * 42.0 - 0.5 - 2.0 * 2.95, 1e-6), "foot span {span}");
        assert!(close(lo[2], 0.0, 1e-9));
    }
}

fn layout(width: f64, depth: f64, printer: Printer) -> (Drawer, PlateLayout) {
    let d = Drawer { width, depth, printer, ..Drawer::default() };
    (d, PlateLayout::new(&d))
}

#[test]
fn a_single_piece_baseplate_fills_the_drawer() {
    let (d, l) = layout(200.0, 150.0, Printer::BambuLarge);
    assert_eq!(l.pieces.len(), 1);
    let m = piece(&l.grid, &l.pieces[0], &d.pins, "");
    let c = assert_watertight("plate", &m);
    let [w, dd, h] = m.size();
    assert!(close(w, 199.0, 1e-6) && close(dd, 149.0, 1e-6), "{w} × {dd}");
    assert!(close(h, BASEPLATE_H, 1e-6) && close(BASEPLATE_H, 4.2, 1e-9), "KrissGrab's 4.2 mm frame");
    // 4 × 3 cells, with 15.5 mm padding at the sides and 11.5 mm front and back: wide enough for
    // rims, so every partial cell is a closed opening too. 30 openings through one body.
    let pad = l.grid.padding();
    assert!(close(pad[0], 15.5, 1e-9) && close(pad[1], 11.5, 1e-9), "{pad:?}");
    assert_eq!(openings(&l.grid, &l.pieces[0]).len(), 12 + 2 * 4 + 2 * 3 + 4);
    assert_eq!(c.euler, 2 - 2 * 30, "{c:?}");

    // Narrow padding is open at the drawer wall: those partial cells break through the edge.
    let mut d = d;
    d.width = 4.0 * 42.0 + 10.0;
    let l = PlateLayout::new(&d);
    let o = openings(&l.grid, &l.pieces[0]);
    assert!(o.iter().filter(|o| o.open[0]).count() == 3 + 2 && o.iter().filter(|o| o.bare).count() == 4, "{o:?}");
    assert_watertight("narrow", &piece(&l.grid, &l.pieces[0], &d.pins, "1/1"));
}

/// Volume of the part of a pin hole inside a piece (from the seam face to its end), as the
/// 32-sided polygon the hole is built from: the countersink, then the taper.
fn hole_volume(pins: &Pins) -> f64 {
    let area = |r: f64| 16.0 * r * r * (std::f64::consts::TAU / 32.0).sin();
    let frustum = |r0: f64, r1: f64, h: f64| h / 3.0 * (area(r0) + area(r1) + (area(r0) * area(r1)).sqrt());
    let rm = pins.mouth / 2.0;
    frustum(rm + PIN_CHAMFER, rm, PIN_CHAMFER) + frustum(rm, pins.end / 2.0, pins.depth - PIN_CHAMFER)
}

#[test]
fn split_pieces_are_watertight_with_pin_holes_inside_the_frame() {
    let (d, l) = layout(400.0, 300.0, Printer::A1Mini);
    assert!(l.pieces.len() >= 4, "{}", l.pieces.len());
    let meshes: Vec<Mesh> = l.pieces.iter().map(|p| piece(&l.grid, p, &d.pins, &l.label(p))).collect();
    let mut total_pins = 0;
    for (p, m) in l.pieces.iter().zip(&meshes) {
        assert_watertight(&l.name(p), m);
        let (lo, hi) = m.bounds();
        let [px, py] = p.size();
        assert!(close(hi[0] - lo[0], px, 1e-6) && close(hi[1] - lo[1], py, 1e-6), "{} {:?}", l.name(p), (lo, hi));
        assert!(close(lo[2], 0.0, 1e-9) && close(hi[2], BASEPLATE_H, 1e-6));
        // Every hole lies wholly inside the frame's material: the piece loses exactly the holes'
        // volume, so none breaks into a cell opening or out of the top or bottom.
        let holes: usize = pin_positions(&l.grid, p).iter().map(Vec::len).sum();
        assert!(holes > 0, "{} has seams, so it has pin holes", l.name(p));
        total_pins += holes;
        let full = check(&crate::baseplate::piece_with(&l.grid, p, &d.pins, false, &l.label(p))).volume_mm3;
        let lost = full - check(m).volume_mm3;
        let expected = holes as f64 * hole_volume(&d.pins);
        assert!(
            (lost - expected).abs() < 0.01 * expected,
            "{}: lost {lost:.2} mm³, holes are {expected:.2}",
            l.name(p)
        );
    }
    assert_eq!(total_pins % 2, 0, "each pin has a hole on both sides of its seam");
    // Neighbours meet at the seam without overlapping.
    let b = l.pieces.iter().position(|p| p.index == [1, 0]).unwrap();
    let joined = boolmesh::prelude::compute_boolean(
        &crate::shape::solid(&meshes[0]),
        &crate::shape::solid(&meshes[b]),
        boolmesh::prelude::OpType::Intersect,
    );
    let overlap = match joined {
        Ok(m) => check(&crate::shape::mesh(&m)).volume_mm3,
        Err(e) if e.contains("empty") => 0.0,
        Err(e) => panic!("{e}"),
    };
    assert!(overlap.abs() < 1e-3, "pieces overlap by {overlap} mm³");
}

#[test]
fn the_pin_fit_test_is_printable() {
    let (m, mouths) = pin_fit_test(&Pins::default());
    assert_watertight("pin fit test", &m);
    assert_eq!(mouths.len(), 5);
    assert!(close(mouths[2], 2.25, 1e-9), "the middle hole is KrissGrab's published 2.25 mm mouth");
}

#[test]
fn kits_zip_every_part_with_a_parts_list() {
    let mut plan =
        Plan::new(Drawer { width: 260.0, depth: 180.0, height: 60.0, printer: Printer::A1Mini, ..Drawer::default() });
    plan.add(0, 0, 2, 1, 3, 0);
    plan.add(2, 0, 2, 1, 3, 0);
    plan.add(0, 0, 1, 1, 6, 0);
    let k = kit(&plan);
    let names: Vec<&str> = k.files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names[0], "parts-list.txt");
    assert!(names.contains(&"bin-2x1x3.stl") && names.contains(&"bin-1x1x6.stl"));
    assert!(names.contains(&"baseplate-1-1.stl"), "{names:?}");
    assert_eq!(names.iter().filter(|n| n.starts_with("baseplate-")).count(), k.layout.pieces.len());
    assert!(k.layout.pieces.len() > 1 && names.contains(&"pin-fit-test.stl"));
    let list = k.parts_list();
    assert!(list.contains("2 × bin-2x1x3.stl"), "{list}");
    assert!(list.contains("Pins: ") && list.contains("filament"), "{list}");
    assert!(list.contains("Warnings"), "the 1x1x6 overhangs a 2x1 bin: {list}");
    for (name, bytes) in &k.files[1..] {
        let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        assert_eq!(bytes.len(), 84 + 50 * n, "{name}");
    }
    let z = k.zip();
    assert_eq!(&z[..4], b"PK\x03\x04");
    let eocd = &z[z.len() - 22..];
    assert_eq!(&eocd[..4], b"PK\x05\x06");
    assert_eq!(u16::from_le_bytes([eocd[10], eocd[11]]) as usize, k.files.len());

    // With a baseplate already in the drawer, the kit is bins only.
    plan.drawer.have_baseplate = true;
    let k = kit(&plan);
    assert!(
        k.files.iter().all(|f| !f.0.starts_with("baseplate-") && !f.0.starts_with("pin")),
        "{:?}",
        k.files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    assert!(k.parts_list().contains("already have"));
    assert_eq!(k.files.len(), 3);
}

/// Material area of a horizontal slice through a mesh at `z`, by scanlines 0.5 mm apart.
fn slice_area(m: &Mesh, z: f64) -> f64 {
    let mut segs = Vec::new();
    for t in &m.tri {
        let p = t.map(|i| m.pos[i]);
        let mut pts = Vec::new();
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (za, zb) = (p[a][2] - z, p[b][2] - z);
            if (za < 0.0) != (zb < 0.0) {
                let u = za / (za - zb);
                pts.push([p[a][0] + u * (p[b][0] - p[a][0]), p[a][1] + u * (p[b][1] - p[a][1])]);
            }
        }
        if pts.len() == 2 {
            segs.push([pts[0], pts[1]]);
        }
    }
    let (lo, hi) = m.bounds();
    let mut area = 0.0;
    let mut y = lo[1] + 0.25;
    while y < hi[1] {
        let mut xs: Vec<f64> = segs
            .iter()
            .filter(|[a, b]| (a[1] < y) != (b[1] < y))
            .map(|[a, b]| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .collect();
        xs.sort_by(f64::total_cmp);
        area += xs.chunks(2).filter(|c| c.len() == 2).map(|c| (c[1] - c[0]) * 0.5).sum::<f64>();
        y += 0.5;
    }
    area
}

/// Paul's frame, regenerated with KrissGrab's Spacerless generator from his settings and measured
/// (tests/fixtures/krissgrab-472x363.json): our pieces for the same drawer must be interchangeable
/// with his. Outlines, labels, heights and pin-hole positions match exactly; volume within 0.5 %
/// and slice areas within 1 % (corner arcs use fewer segments than his).
#[test]
fn pauls_frame_matches_krissgrab() {
    let fx: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/krissgrab-472x363.json")).unwrap();
    let d = Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        printer: Printer::BambuLarge,
        wall_gap: 0.5,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    };
    let l = PlateLayout::new(&d);
    let theirs = fx["pieces"].as_array().unwrap();
    assert_eq!(l.pieces.len(), theirs.len());
    let f = |v: &serde_json::Value| v.as_f64().unwrap();
    for t in theirs {
        let label = t["label"].as_str().unwrap();
        let p = l.pieces.iter().find(|p| l.label(p) == label).unwrap_or_else(|| panic!("no piece {label}"));
        let rect: Vec<f64> = t["rect"].as_array().unwrap().iter().map(f).collect();
        for k in 0..4 {
            assert!(close(p.rect[k], rect[k], 0.01), "{label} outline {:?} vs {rect:?}", p.rect);
        }
        let m = piece(&l.grid, p, &d.pins, label);
        assert_watertight(label, &m);
        assert!(close(m.size()[2], f(&t["height"]), 0.01));
        let mut ours: Vec<[f64; 2]> = Vec::new();
        for (k, along) in pin_positions(&l.grid, p).iter().enumerate() {
            for &v in along {
                ours.push(if k % 2 == 0 { [p.rect[k], v] } else { [v, p.rect[k]] });
            }
        }
        let mut want: Vec<[f64; 2]> =
            t["hole_mouths"].as_array().unwrap().iter().map(|h| [f(&h[0]), f(&h[1])]).collect();
        let key = |a: &[f64; 2], b: &[f64; 2]| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1]));
        ours.sort_by(key);
        want.sort_by(key);
        assert_eq!(ours.len(), want.len(), "{label} holes {ours:?} vs {want:?}");
        for (a, b) in ours.iter().zip(&want) {
            assert!(close(a[0], b[0], 0.01) && close(a[1], b[1], 0.01), "{label} hole {a:?} vs {b:?}");
        }
        let v = check(&m).volume_mm3;
        let tv = f(&t["volume_mm3"]);
        assert!((v - tv).abs() < 0.005 * tv, "{label} volume {v:.0} vs {tv:.0}");
        for (z, a) in t["slice_area_mm2"].as_object().unwrap() {
            let z: f64 = z.parse().unwrap();
            let ours = slice_area(&m, z);
            assert!((ours - f(a)).abs() < 0.01 * f(a), "{label} slice at {z}: {ours:.0} vs {}", f(a));
        }
    }
}

#[test]
fn extended_bins_are_watertight_and_grow_by_exact_millimetres() {
    for (gx, gy, u, ext) in [
        (1, 1, 3, [0.0, 0.0, 9.0, 0.0]),
        (2, 1, 3, [0.0, 0.0, 9.0, 26.0]),
        (1, 2, 6, [26.0, 4.5, 0.0, 0.0]),
        (3, 2, 2, [41.0, 0.0, 1.0, 12.0]),
    ] {
        let name = bin_name(gx as i32, gy as i32, u, ext);
        let m = bin_ext(gx, gy, u, ext);
        let c = assert_watertight(&name, &m);
        assert_eq!(c.euler, 2, "{name}: one solid with no holes");
        let (lo, hi) = m.bounds();
        let (hw, hd) = (gx as f64 * 21.0, gy as f64 * 21.0);
        assert!(
            close(lo[0], -hw - ext[0] + 0.25, 1e-6) && close(hi[0], hw + ext[2] - 0.25, 1e-6),
            "{name} x {lo:?} {hi:?}"
        );
        assert!(
            close(lo[1], -hd - ext[1] + 0.25, 1e-6) && close(hi[1], hd + ext[3] - 0.25, 1e-6),
            "{name} y {lo:?} {hi:?}"
        );
        assert!(close(hi[2], u as f64 * 7.0 + LIP, 1e-6) && close(lo[2], 0.0, 1e-9));
        // Feet reach into partial cells at least EXT_FOOT_MIN wide, standing inset 2.95 mm
        // from the partial cell's outline like a whole cell's; narrower ones have none.
        let base: Vec<_> = m.pos.iter().filter(|p| p[2].abs() < 1e-9).collect();
        let reach = [
            -base.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
            -base.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
            base.iter().map(|p| p[0]).fold(f64::MIN, f64::max),
            base.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
        ];
        for k in 0..4 {
            let h = if k % 2 == 0 { hw } else { hd };
            let want = if ext[k] >= EXT_FOOT_MIN { h + ext[k] - 0.25 - 2.95 } else { h - 0.25 - 2.95 };
            assert!(close(reach[k], want, 1e-6), "{name} side {k}: foot reaches {} not {want}", reach[k]);
        }
    }
    // No extension is the plain bin.
    assert_eq!(check(&bin_ext(2, 1, 3, [0.0; 4])).volume_mm3, check(&bin(2, 1, 3)).volume_mm3);
}

/// Solid intervals of a mesh's horizontal section at `z` along a line: x at y = `at`
/// (`along_x`), or y at x = `at`.
pub(crate) fn section(m: &Mesh, z: f64, along_x: bool, at: f64) -> Vec<[f64; 2]> {
    let (u, v) = if along_x { (0, 1) } else { (1, 0) };
    let mut hits = Vec::new();
    for t in &m.tri {
        let p = t.map(|i| m.pos[i]);
        let mut pts = Vec::new();
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (za, zb) = (p[a][2] - z, p[b][2] - z);
            if (za < 0.0) != (zb < 0.0) {
                let s = za / (za - zb);
                pts.push([p[a][0] + s * (p[b][0] - p[a][0]), p[a][1] + s * (p[b][1] - p[a][1])]);
            }
        }
        if let [a, b] = pts[..]
            && (a[v] < at) != (b[v] < at)
        {
            hits.push(a[u] + (at - a[v]) / (b[v] - a[v]) * (b[u] - a[u]));
        }
    }
    hits.sort_by(f64::total_cmp);
    hits.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]).collect()
}

/// An extended bin seated in Paul's KrissGrab frame: a 1 × 2 bin in the back-right whole cells
/// (column 10, rows 6–7), grown 9 mm right and 26 mm back into the partial cells, sliced along
/// the fixture's lines through those cells. At every height its feet must stay clear of the
/// frame's material (measured from his 3MF), and they must reach down into each partial cell.
#[test]
fn extended_bins_seat_in_pauls_frame_partial_cells() {
    let fx: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/krissgrab-472x363.json")).unwrap();
    let mut plan = Plan::new(Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        wall_gap: 0.5,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    let id = plan.add(10, 6, 1, 2, 3, 0);
    plan.place(id, 11, 7);
    let b = plan.bin(id).unwrap().clone();
    assert_eq!(b.ext, [false, false, true, true]);
    let ext = plan.ext_mm(&b);
    assert_eq!(ext, [0.0, 0.0, 9.0, 26.0]);
    let g = plan.grid();
    let o = g.cell_origin(b.x, b.y);
    let centre = [o[0] + b.w as f64 * PITCH / 2.0, o[1] + b.d as f64 * PITCH / 2.0];
    let m = bin_ext(b.w as u32, b.d as u32, b.h, ext).translate([centre[0], centre[1], BIN_REST_Z]);
    let f = plan.footprint_mm(&b);
    assert!(close(m.bounds().1[0], f[2] - 0.25, 1e-6) && close(m.bounds().1[1], f[3] - 0.25, 1e-6));

    let lines = fx["partial_cell_sections"]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 4);
    let mut clearance = f64::MAX;
    for line in lines {
        let name = line["name"].as_str().unwrap();
        let along_x = line["along"].as_str().unwrap() == "x";
        let at = line["at"].as_f64().unwrap();
        for (z, solid) in line["solid"].as_object().unwrap() {
            let z: f64 = z.parse().unwrap();
            let frame: Vec<[f64; 2]> =
                solid.as_array().unwrap().iter().map(|s| [s[0].as_f64().unwrap(), s[1].as_f64().unwrap()]).collect();
            let ours = section(&m, z, along_x, at);
            assert!(!ours.is_empty(), "{name} z {z}: the bin's feet cross the line");
            for a in &ours {
                for fr in &frame {
                    let gap = (fr[0] - a[1]).max(a[0] - fr[1]);
                    assert!(gap > 0.1, "{name} z {z}: bin {a:?} hits the frame {fr:?}");
                    clearance = clearance.min(gap);
                }
            }
            // A foot stands in the partial cell beyond the last whole cell's line.
            let edge = if along_x { g.grid[2] } else { g.grid[3] };
            let crosses_pad = if along_x { at > g.grid[1] && at < g.grid[3] } else { at > g.grid[0] && at < g.grid[2] };
            if crosses_pad {
                assert!(ours.iter().any(|a| a[0] > edge), "{name} z {z}: no foot in the partial cell: {ours:?}");
            }
        }
    }
    assert!(clearance < 0.5, "the feet sit close to the frame, as whole-cell feet do: {clearance}");
}

#[test]
fn extended_bins_build_their_insides_across_the_extension() {
    let ext = [0.0, 0.0, 9.0, 26.0];
    // Span 51 × 68 mm: a wall front to back at 42 mm (the whole cell's edge) and one across at
    // 42 mm, both reaching the walls of the extension; a label tab and a scoop.
    let span = &Footprint::rect([51.0, 68.0]);
    let mut inside = Inside::default().with_classic(span, true, true);
    inside.add(span, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 68.0 }).unwrap();
    inside.add(span, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: 51.0 }).unwrap();
    let m = bin_ext_with(1, 1, 4, ext, &inside);
    let c = assert_watertight("extended bin with insides", &m);
    // The tab and the wall under it close a loop, so no euler check (as for plain bins with a tab).
    assert_eq!(m.size(), bin_ext(1, 1, 4, ext).size(), "insides stay inside the outline");
    let plain = check(&bin_ext(1, 1, 4, ext));
    assert!(c.volume_mm3 > plain.volume_mm3 + 500.0, "{} vs {}", c.volume_mm3, plain.volume_mm3);
    let (lo, hi) = m.bounds();
    assert!(close(lo[0], -21.0 + 0.25, 1e-6) && close(hi[0], 21.0 + 9.0 - 0.25, 1e-6));
    assert!(close(hi[1], 21.0 + 26.0 - 0.25, 1e-6));
    // Boxes sit where the plan puts them, about the whole cell's centre: x = -21 + 42 = 21.
    let boxes = divider_boxes_ext(1, 1, 4, ext, &inside);
    assert_eq!(boxes.len(), 2);
    let y = boxes.iter().find(|b| b[3] - b[0] < 2.0).unwrap();
    assert!(close((y[0] + y[3]) / 2.0, 21.0, 1e-9) && y[4] > 21.0 + 26.0 - 1.0, "{y:?}");
    let x = boxes.iter().find(|b| b[4] - b[1] < 2.0).unwrap();
    assert!(close((x[1] + x[4]) / 2.0, 21.0, 1e-9) && x[3] > 21.0 + 9.0 - 1.0, "{x:?}");
}

#[test]
fn kits_name_and_describe_extended_bins() {
    let mut plan = Plan::new(Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        have_baseplate: true,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    let a = plan.add(9, 0, 2, 1, 3, 0);
    plan.place(a, 10, 0);
    let b = plan.add(9, 2, 2, 1, 3, 0);
    plan.place(b, 10, 2);
    plan.add(0, 0, 2, 1, 3, 0);
    let c = plan.add(10, 7, 1, 1, 6, 0);
    plan.place(c, 11, 8);
    let k = kit(&plan);
    let names: Vec<&str> = k.files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["parts-list.txt", "bin-1x1x6-r9-b26.stl", "bin-2x1x3.stl", "bin-2x1x3-r9.stl"]);
    let list = k.parts_list();
    assert!(list.contains("2 × bin-2x1x3-r9.stl") && list.contains("extended +9 mm right"), "{list}");
    assert!(list.contains("+9 mm right, +26 mm back"), "{list}");
}

#[test]
fn crc32_matches_the_standard_check_value() {
    assert_eq!(crate::zip::crc(b"123456789"), 0xCBF4_3926);
}

fn line(axis: Axis, at: f64, from: f64, to: f64) -> Divider {
    Divider { axis, at, from, to }
}

/// The footprint of a plain `gx` × `gy` bin.
fn rect(gx: u32, gy: u32) -> Footprint {
    Footprint::rect([gx as f64 * PITCH, gy as f64 * PITCH])
}

/// Bins with every kind of inside: crossing and T-joined dividers on each grid, a label tab and
/// a scoop, alone and together.
fn inside_cases() -> Vec<(&'static str, [u32; 3], Inside)> {
    let quarters =
        Inside { dividers: vec![line(Axis::X, 21.0, 0.0, 42.0), line(Axis::Y, 21.0, 0.0, 42.0)], ..Inside::default() };
    let mixed = Inside {
        dividers: vec![
            line(Axis::Y, 42.0, 0.0, 42.0),
            line(Axis::X, 21.0, 0.0, 42.0),
            line(Axis::Y, 94.5, 0.0, 21.0),
            line(Axis::X, 31.5, 42.0, 126.0),
        ],
        grid: DividerGrid::Quarter,
        ..Inside::default()
    }
    .with_classic(&rect(3, 2), true, true);
    vec![
        ("1x1x3 quarters", [1, 1, 3], quarters.clone()),
        ("1x1x2 tab", [1, 1, 2], Inside::default().with_classic(&rect(1, 1), true, false)),
        ("2x1x3 scoop", [2, 1, 3], Inside::default().with_classic(&rect(2, 1), false, true)),
        ("3x2x6 all", [3, 2, 6], mixed),
        ("2x2x4 tab+scoop+quarters", [2, 2, 4], quarters.with_classic(&rect(2, 2), true, true)),
    ]
}

#[test]
fn bins_with_dividers_tabs_and_scoops_are_watertight() {
    for (name, [gx, gy, u], inside) in inside_cases() {
        let plain = bin(gx, gy, u);
        let m = bin_with(gx, gy, u, &inside);
        let c = assert_watertight(name, &m);
        if inside.tabs.is_empty() {
            assert_eq!(c.euler, 2, "{name}: one solid without handles");
        }
        assert_eq!(m.size(), plain.size(), "{name}: insides stay inside the outline");
        let added = c.volume_mm3 - check(&plain).volume_mm3;
        assert!(added > 50.0, "{name} gained {added} mm³");
        // Each divider adds about its own volume (less where it crosses another or the tab).
        let walls: f64 =
            divider_boxes(gx, gy, u, &inside).iter().map(|b| (b[3] - b[0]) * (b[4] - b[1]) * (b[5] - b[2])).sum();
        // Built with square corners, the dividers add about their own volume; the fillets in
        // their corners and along their feet add a little more.
        let square =
            check(&bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, 0.0)).volume_mm3;
        let square_plain =
            check(&bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &Inside::default(), 0.0))
                .volume_mm3;
        let square_added = square - square_plain;
        if inside.tabs.is_empty() && inside.scoops.is_empty() {
            assert!(
                square_added < walls && square_added > 0.85 * walls,
                "{name}: added {square_added:.0}, walls {walls:.0}"
            );
        }
        if !inside.dividers.is_empty() {
            assert!(
                added > square_added + 10.0 && added < square_added + 0.5 * walls,
                "{name}: filleted {added:.0}, square {square_added:.0}"
            );
        }
    }
    // A 1u bin has no room: it is built plain.
    let tiny = Inside { dividers: vec![line(Axis::X, 21.0, 0.0, 42.0)], ..Inside::default() }.with_classic(
        &rect(1, 1),
        true,
        true,
    );
    assert_eq!(bin_with(1, 1, 1, &tiny), bin(1, 1, 1));
}

#[test]
fn insides_stay_below_the_stacking_lip() {
    for (name, [gx, gy, u], inside) in inside_cases() {
        let plain = bin(gx, gy, u);
        let m = bin_with(gx, gy, u, &inside);
        let top = u as f64 * UNIT;
        assert!(inside_top(u) <= top - 1.0 + 1e-9);
        // From just under the top through the lip the bin is unchanged, so a bin stacked on it
        // seats exactly as on a plain one; lower down the insides are there.
        for z in [top - 0.5, top + 0.3, top + 1.5, top + 3.0, top + 4.2] {
            let (a, b) = (slice_area(&m, z), slice_area(&plain, z));
            assert!((a - b).abs() < 1e-6 * b.max(1.0), "{name} at {z}: {a} vs {b}");
        }
        let z = CAVITY_FLOOR + 1.0;
        assert!(slice_area(&m, z) > slice_area(&plain, z) + 10.0, "{name}: insides at {z}");
    }
}

#[test]
fn kits_name_bins_by_their_insides() {
    let mut plan = Plan::new(Drawer { width: 300.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let ids: Vec<u32> = (0..5).map(|i| plan.add(i, 0, 1, 1, 3, 0)).collect();
    let quarters = |inside: &mut Inside, span: &Footprint| {
        inside.add(span, line(Axis::X, 21.0, 0.0, 42.0)).unwrap();
        inside.add(span, line(Axis::Y, 21.0, 0.0, 42.0)).unwrap();
    };
    plan.edit_inside(ids[1], quarters);
    plan.edit_inside(ids[2], |i, s| {
        quarters(i, s);
        i.grid = DividerGrid::Mm;
    });
    plan.edit_inside(ids[3], |i, s| {
        i.add(s, line(Axis::X, 10.5, 0.0, 42.0)).unwrap();
        i.add(s, line(Axis::X, 31.5, 0.0, 42.0)).unwrap();
        *i = std::mem::take(i).with_classic(s, true, true);
    });
    plan.edit_inside(ids[4], |i, s| {
        i.add(s, line(Axis::Y, 10.5, 0.0, 42.0)).unwrap();
        i.add(s, line(Axis::Y, 31.5, 0.0, 42.0)).unwrap();
        *i = std::mem::take(i).with_classic(s, true, true);
    });
    let k = kit(&plan);
    let names: Vec<&str> = k.files.iter().map(|f| f.0.as_str()).filter(|n| n.starts_with("bin-")).collect();
    assert_eq!(
        names,
        ["bin-1x1x3.stl", "bin-1x1x3-2div.stl", "bin-1x1x3-2div-tab-scoop.stl", "bin-1x1x3-2div-tab-scoop-b.stl"],
        "the snap grid doesn't make a different part"
    );
    assert!(k.parts_list().contains("2 × bin-1x1x3-2div.stl") && k.parts_list().contains("label tab, scoop"));
}

/// The shapes from the brief: an L, a U, a zig-zag (Z), a T, and a staircase.
type Shape = (&'static str, [u32; 3], Vec<[i32; 2]>);

fn shapes() -> Vec<Shape> {
    vec![
        ("L 2x2x3", [2, 2, 3], vec![[1, 1]]),
        ("U 3x2x4", [3, 2, 4], vec![[1, 1]]),
        ("Z 3x2x3", [3, 2, 3], vec![[0, 0], [2, 1]]),
        ("T 3x2x2", [3, 2, 2], vec![[0, 0], [2, 0]]),
        ("stairs 3x3x3", [3, 3, 3], vec![[1, 2], [2, 2], [2, 1]]),
    ]
}

#[test]
fn the_shaped_path_builds_a_rectangle_like_the_plain_one() {
    for (gx, gy, u, ext) in [(1, 1, 3, [0.0; 4]), (3, 2, 6, [0.0; 4]), (2, 1, 3, [0.0, 0.0, 9.0, 26.0])] {
        let plain = bin_ext(gx, gy, u, ext);
        let general = crate::bin::build(
            gx,
            gy,
            u,
            ext,
            &[EdgeProfile::Straight; 4],
            &[],
            &Inside::default(),
            Print::FILLET,
            true,
        );
        let c = assert_watertight("general rectangle", &general);
        assert_eq!(c.euler, 2);
        let (a, b) = (c.volume_mm3, check(&plain).volume_mm3);
        assert!((a - b).abs() < 1e-6 * b, "{gx}x{gy}x{u}: {a} vs {b}");
        assert_eq!(general.bounds(), plain.bounds());
    }
}

#[test]
fn shaped_bins_are_watertight_and_follow_their_cells() {
    for (name, [gx, gy, u], off) in shapes() {
        let m = bin_shape_with(gx, gy, u, [0.0; 4], &off, &Inside::default());
        let c = assert_watertight(name, &m);
        assert_eq!(c.euler, 2, "{name}: one solid with no holes");
        let full = bin(gx, gy, u);
        // Bounded by its box, at the full height.
        let (lo, hi) = m.bounds();
        assert!(close(hi[2], u as f64 * UNIT + LIP, 1e-6) && close(lo[2], 0.0, 1e-9));
        let (flo, fhi) = full.bounds();
        assert!(lo[0] >= flo[0] - 1e-6 && hi[0] <= fhi[0] + 1e-6 && lo[1] >= flo[1] - 1e-6 && hi[1] <= fhi[1] + 1e-6);
        // A standard foot under every cell that is on: 35.6 mm squares (rounded) at the base.
        let cells = (gx * gy) as usize - off.len();
        let foot = slice_area(&bin(1, 1, u), 0.05);
        assert!(close(slice_area(&m, 0.05), cells as f64 * foot, 1e-3 * foot), "{name}: feet");
        // At every height its section is the box's, less the cells that are off: the walls, the
        // cavity and the stacking lip all follow the outline.
        let cell_box = |i: i32, j: i32| {
            let (x0, y0) = (-(gx as f64) * 21.0 + i as f64 * 42.0, -(gy as f64) * 21.0 + j as f64 * 42.0);
            [x0 + 21.0, y0 + 21.0]
        };
        for z in [FOOT_H + 2.0, u as f64 * UNIT - 3.0, u as f64 * UNIT + 1.5, u as f64 * UNIT + 3.5] {
            for j in 0..gy as i32 {
                for i in 0..gx as i32 {
                    let [cx, cy] = cell_box(i, j);
                    let solid = section(&m, z, true, cy);
                    let hit = |x: f64| solid.iter().any(|s| s[0] <= x && x <= s[1]);
                    if off.contains(&[i, j]) {
                        assert!(!hit(cx), "{name}: material in the off cell {i},{j} at z {z}");
                    } else {
                        assert!(!hit(cx), "{name}: cell {i},{j} is hollow at z {z}");
                    }
                }
            }
        }
        // A wall along every side of a cell that meets an off cell: in the L the notch's two
        // inner walls stand where the cells meet.
        if name.starts_with('L') {
            let z = u as f64 * UNIT - 3.0;
            let along_back_row = section(&m, z, true, 21.0);
            assert!(
                along_back_row.iter().any(|s| s[0] < -0.25 - 1.0 && close(s[1], -0.25, 1e-6)),
                "{along_back_row:?}"
            );
            assert!(along_back_row.iter().all(|s| s[1] <= -0.25 + 1e-6), "nothing right of the notch's wall");
            let up_right_column = section(&m, z, false, 21.0);
            assert!(up_right_column.iter().any(|s| close(s[1], -0.25, 1e-6)), "{up_right_column:?}");
        }
        // Compared with the full box it lost about the off cells' share.
        let share = check(&m).volume_mm3 / check(&full).volume_mm3;
        let cells_share = cells as f64 / (gx * gy) as f64;
        assert!(share > cells_share * 0.9 && share < cells_share * 1.15, "{name}: {share} of the box's volume");
    }
}

#[test]
fn a_shaped_bin_stacks_on_its_twin() {
    use boolmesh::prelude::{OpType, compute_boolean};
    let meet = |lower: &Mesh, upper: &Mesh| {
        let both = compute_boolean(&crate::shape::solid(lower), &crate::shape::solid(upper), OpType::Intersect)
            .expect("intersect");
        check(&crate::shape::mesh(&both)).volume_mm3
    };
    let per_side = meet(&bin(1, 1, 3), &bin(1, 1, 2).translate([0.0, 0.0, 21.0])) / 4.0;
    for (name, [gx, gy, u], off) in shapes() {
        let lower = bin_shape_with(gx, gy, u, [0.0; 4], &off, &Inside::default());
        let upper =
            bin_shape_with(gx, gy, 2, [0.0; 4], &off, &Inside::default()).translate([0.0, 0.0, u as f64 * UNIT]);
        let overlap = meet(&lower, &upper);
        // Stacked at the nominal level, a foot's lowest chamfer meets the lip's slope along each
        // outer side of its cell, as on a plain bin: the same amount per outer cell side, so
        // nothing more (at the inside corners) than a plain bin's.
        let on = |i: i32, j: i32| (0..gx as i32).contains(&i) && (0..gy as i32).contains(&j) && !off.contains(&[i, j]);
        let sides: usize = (0..gy as i32)
            .flat_map(|j| (0..gx as i32).map(move |i| (i, j)))
            .filter(|&(i, j)| on(i, j))
            .map(|(i, j)| [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)].iter().filter(|&&(a, b)| !on(a, b)).count())
            .sum();
        assert!(overlap < per_side * sides as f64 * 1.03, "{name}: the upper bin's feet hit the lip by {overlap} mm³");
        // And its feet sit in the lip, not on top of it: the feet go down past the lip's top.
        assert!(slice_area(&upper, u as f64 * UNIT + 1.0) > 100.0, "{name}");
    }
}

#[test]
fn shaped_bins_put_tab_and_scoop_on_straight_walls_and_clip_dividers() {
    // The U, 3 × 2 open at the back middle, with a wall down its left arm.
    let off = [[1, 1]];
    let mut plan = Plan::new(Drawer { width: 300.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = plan.add_shaped(0, 0, 3, 2, &off, 4, 0);
    plan.edit_inside(id, |i, fp| {
        *i = std::mem::take(i).with_classic(fp, true, true);
        i.add(fp, line(Axis::X, 63.0, 0.0, 126.0)).unwrap();
        i.add(fp, line(Axis::Y, 105.0, 0.0, 84.0)).unwrap();
    });
    let inside = plan.bin(id).unwrap().inside.clone();
    assert_eq!(inside.dividers.len(), 3, "the X wall splits round the notch: {:?}", inside.dividers);
    let m = bin_shape_with(3, 2, 4, [0.0; 4], &off, &inside);
    let c = assert_watertight("U with insides", &m);
    let plain = bin_shape_with(3, 2, 4, [0.0; 4], &off, &Inside::default());
    assert!(c.volume_mm3 > check(&plain).volume_mm3 + 500.0);
    assert_eq!(m.bounds(), plain.bounds(), "insides stay inside the outline");
    // The tab is on the left arm's back wall (the longest back wall, farthest back), the scoop
    // along the whole front wall.
    let z = inside_top(4) - 0.5;
    let left_arm = section(&m, z, false, -42.0);
    assert!(left_arm.iter().any(|s| s[1] - s[0] > 12.0 && close(s[1], 41.75, 1e-6)), "tab: {left_arm:?}");
    let right_arm = section(&m, z, false, 35.0);
    assert!(right_arm.iter().all(|s| s[1] - s[0] < 3.0), "no tab on the right arm: {right_arm:?}");
    let front = section(&m, CAVITY_FLOOR + 2.0, true, -41.75 + 1.2 + 1.0);
    assert!(front.iter().any(|s| s[1] - s[0] > 100.0), "scoop spans the front: {front:?}");
    // Nothing pokes into the notch.
    for z in [CAVITY_FLOOR + 1.0, z] {
        let notch = section(&m, z, true, 21.0);
        assert!(notch.iter().all(|s| s[1] < -21.0 + 0.1 || s[0] > 21.0 - 0.1), "{z}: {notch:?}");
    }
    // Stacking is unaffected from just under the top up through the lip.
    let top = 4.0 * UNIT;
    for z in [top - 0.5, top + 1.5, top + 4.2] {
        let (a, b) = (slice_area(&m, z), slice_area(&plain, z));
        assert!((a - b).abs() < 1e-6 * b, "{z}: {a} vs {b}");
    }
}

#[test]
fn shaped_bins_extend_and_export_with_their_shape_in_the_name() {
    let mut plan =
        Plan::new(Drawer { width: 472.0, depth: 363.0, height: 100.0, pad: [Pad::End, Pad::End], ..Drawer::default() });
    let l = plan.add_shaped(0, 0, 2, 2, &[[1, 1]], 3, 0);
    plan.add_shaped(3, 0, 2, 2, &[[1, 1]], 3, 1);
    plan.add_shaped(6, 0, 3, 2, &[[1, 1]], 4, 2);
    let z = plan.add_shaped(8, 6, 3, 2, &[[0, 0], [2, 1]], 3, 3);
    plan.place(z, 9, 7);
    let _ = l;
    let zb = plan.bin(z).unwrap().clone();
    assert_eq!(zb.ext, [false, false, true, true]);
    let ext = plan.ext_mm(&zb);
    let m = bin_shape_with(3, 2, 3, ext, &zb.off, &Inside::default());
    assert_watertight("extended Z", &m);
    let (lo, hi) = m.bounds();
    assert!(close(hi[0], 63.0 + 9.0 - 0.25, 1e-6) && close(hi[1], 42.0 + 26.0 - 0.25, 1e-6), "{lo:?} {hi:?}");

    let k = kit(&plan);
    let names: Vec<&str> = k.files.iter().map(|f| f.0.as_str()).filter(|n| n.starts_with("bin-")).collect();
    assert_eq!(names, ["bin-2x2x3-L.stl", "bin-3x2x3-r9-b26-Z.stl", "bin-3x2x4-U.stl"]);
    let list = k.parts_list();
    assert!(list.contains("2 × bin-2x2x3-L.stl") && list.contains("L-shaped, 3 of 4 cells"), "{list}");
    assert!(list.contains("■■·\n      ·■■"), "{list}");
}

#[test]
fn extended_bins_keep_every_wall() {
    // The cavity sits inside the extended outline: 1.2 mm walls all round, whichever sides extend.
    for ext in [[0.0, 0.0, 9.0, 0.0], [0.0, 0.0, 9.0, 26.0], [26.0, 4.5, 0.0, 0.0]] {
        let m = bin_ext(1, 1, 3, ext);
        let z = 12.0;
        let (cx, cy) = ((ext[2] - ext[0]) / 2.0, (ext[3] - ext[1]) / 2.0);
        for (along_x, at, lo, hi) in
            [(true, cy, -21.0 - ext[0], 21.0 + ext[2]), (false, cx, -21.0 - ext[1], 21.0 + ext[3])]
        {
            let s = section(&m, z, along_x, at);
            assert_eq!(s.len(), 2, "{ext:?}: two walls across, not {s:?}");
            assert!(close(s[0][0], lo + 0.25, 1e-6) && close(s[0][1] - s[0][0], 1.2, 1e-6), "{ext:?}: {s:?}");
            assert!(close(s[1][1], hi - 0.25, 1e-6) && close(s[1][1] - s[1][0], 1.2, 1e-6), "{ext:?}: {s:?}");
        }
    }
}

/// Reads a stored zip through its central directory, as unzip and slicers do: (name, data).
fn unzip(z: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16_at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes(z[i..i + 4].try_into().unwrap()) as usize;
    let eocd = z.len() - 22;
    assert_eq!(&z[eocd..eocd + 4], b"PK\x05\x06");
    let (n, mut at) = (u16_at(eocd + 10), u32_at(eocd + 16));
    let mut out = Vec::new();
    for _ in 0..n {
        assert_eq!(&z[at..at + 4], b"PK\x01\x02", "central header {}", out.len());
        let (size, name_len, extra, comment) = (u32_at(at + 20), u16_at(at + 28), u16_at(at + 30), u16_at(at + 32));
        let name = String::from_utf8(z[at + 46..at + 46 + name_len].to_vec()).unwrap();
        let local = u32_at(at + 42);
        assert_eq!(&z[local..local + 4], b"PK\x03\x04", "{name}");
        let data = local + 30 + u16_at(local + 26) + u16_at(local + 28);
        assert_eq!(crate::zip::crc(&z[data..data + size]) as usize, u32_at(at + 16), "{name}");
        out.push((name, z[data..data + size].to_vec()));
        at += 46 + name_len + extra + comment;
    }
    out
}

#[test]
fn zips_read_back_through_their_central_directory() {
    let files = vec![("a.txt".to_string(), b"hello".to_vec()), ("dir/b.bin".to_string(), vec![0u8, 1, 2, 3])];
    assert_eq!(unzip(&zip(&files)), files);
}

/// Paul's 472 × 363 drawer with a few bins, as the kit example builds it.
fn sample_kit_plan(printer: Printer) -> Plan {
    let mut p = Plan::new(Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        printer,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    for x in 0..4 {
        p.add(x, 0, 1, 1, 3, 0);
    }
    p.add(0, 1, 2, 1, 3, 1);
    p.add(5, 3, 2, 2, 6, 3);
    p
}

fn overlaps(a: [f64; 4], b: [f64; 4], gap: f64) -> bool {
    a[0] < b[2] + gap && b[0] < a[2] + gap && a[1] < b[3] + gap && b[1] < a[3] + gap
}

#[test]
fn every_part_is_packed_once_on_the_bed_with_gaps_and_clear_of_the_exclusion_zone() {
    let k = kit(&sample_kit_plan(Printer::BambuLarge));
    let s = &k.summary;
    let bed = Printer::BambuLarge.bed();
    let mut seen = std::collections::HashSet::new();
    for plate in &s.plates {
        let boxes: Vec<[f64; 4]> = plate.items.iter().map(|i| footprint(i, &s.stats[i.part])).collect();
        for (i, b) in boxes.iter().enumerate() {
            assert!(seen.insert((plate.items[i].part, plate.items[i].copy)), "placed twice");
            let e = PLATE_EDGE - 1e-6;
            assert!(
                b[0] >= e && b[1] >= e && b[2] <= bed[0] - e && b[3] <= bed[1] - e,
                "{} off the bed: {b:?}",
                plate.name
            );
            for c in &boxes[i + 1..] {
                assert!(!overlaps(*b, *c, PART_GAP - 1e-6), "{}: {b:?} and {c:?} closer than the gap", plate.name);
            }
            if !plate.in_exclusion {
                assert!(!overlaps(*b, [0.0, 0.0, 18.0, 28.0], 0.0), "{} in the exclusion zone: {b:?}", plate.name);
            }
        }
    }
    assert_eq!(seen.len(), s.part_count());
    assert_eq!(s.part_count(), 4 + 1 + 6, "4 pieces, the pin test and 6 bins");
    // Only the full 252 × 252 piece can't clear the P1/X1 exclusion zone.
    let blocked: Vec<&str> = s.plates.iter().filter(|p| p.in_exclusion).map(|p| p.name.as_str()).collect();
    assert_eq!(blocked, ["Baseplate 1/2"]);
    // Two 252 × 110 and 219 × 110 pieces share a plate; the pin test comes first.
    assert_eq!(s.plates.len(), 4, "{:?}", s.plates.iter().map(|p| &p.name).collect::<Vec<_>>());
    assert!(s.plates[0].name.contains("pin-fit test"), "{}", s.plates[0].name);
    assert_eq!(s.pins, 15);
}

/// On the Creator 5 Pro (no excluded area) every part, the 252 × 252 piece included, packs clear
/// of the bed edge with nothing flagged, and plates get a time.
#[test]
fn creator_5_pro_takes_the_full_krissgrab_pieces_with_nothing_flagged() {
    let printer = Printer::FlashForgeCreator5Pro;
    assert_eq!(crate::plates::exclusion(&printer), None);
    let k = kit(&sample_kit_plan(printer));
    let s = &k.summary;
    let bed = printer.bed();
    let pieces: Vec<[f64; 3]> =
        s.parts.iter().zip(&s.stats).filter(|(p, _)| p.kind == PartKind::Baseplate).map(|(_, st)| st.size).collect();
    assert!(pieces.iter().any(|p| close(p[0], 252.0, 1e-6) && close(p[1], 252.0, 1e-6)), "{pieces:?}");
    for plate in &s.plates {
        assert!(!plate.oversize && !plate.in_exclusion, "{} flagged", plate.name);
        assert!(plate.minutes.is_some_and(|m| m > 0.0), "{} has no time", plate.name);
        for i in &plate.items {
            let b = footprint(i, &s.stats[i.part]);
            let e = PLATE_EDGE - 1e-6;
            assert!(
                b[0] >= e && b[1] >= e && b[2] <= bed[0] - e && b[3] <= bed[1] - e,
                "{} off the bed: {b:?}",
                plate.name
            );
        }
    }
    assert_eq!(s.part_count(), 4 + 1 + 6);
    assert!(k.parts_list().contains("FlashForge Creator 5 Pro (256 × 256 mm bed)"));
}

#[test]
fn packing_uses_fewest_plates_and_turns_parts_to_fit() {
    let plan_of = |n: i32, printer: Printer| {
        let mut p =
            Plan::new(Drawer { width: 600.0, depth: 600.0, printer, have_baseplate: true, ..Drawer::default() });
        for i in 0..n {
            p.add(i % 14, i / 14, 1, 1, 3, 0);
        }
        p
    };
    // 41.5 mm bins at 46.5 mm pitch: 5 × 5 fit a 256 mm bed.
    let mut cache = StatsCache::default();
    assert_eq!(summary(&plan_of(25, Printer::BambuLarge), &mut cache).plates.len(), 1);
    assert_eq!(summary(&plan_of(26, Printer::BambuLarge), &mut cache).plates.len(), 2);
    // A 4 × 1 bin (167.5 mm) only fits a 100 × 250 bed turned a quarter.
    let mut p = Plan::new(Drawer {
        width: 600.0,
        depth: 600.0,
        printer: Printer::Custom { width: 100.0, depth: 250.0 },
        have_baseplate: true,
        ..Drawer::default()
    });
    p.add(0, 0, 4, 1, 3, 0);
    let s = summary(&p, &mut cache);
    assert_eq!(s.plates.len(), 1);
    assert!(s.plates[0].items[0].rotated && !s.plates[0].oversize);
    assert_eq!(s.minutes(), None, "no time model for a custom printer");
}

#[test]
fn tall_parts_share_plates() {
    // Eight 2 × 2 bins, four 9u and four 2u, alternating: four fit a plate, and grouping puts the
    // tall ones together so the other plate prints quickly.
    let mut p = Plan::new(Drawer { width: 600.0, depth: 600.0, have_baseplate: true, ..Drawer::default() });
    for i in 0..8 {
        p.add((i % 4) * 2, (i / 4) * 2, 2, 2, if i % 2 == 0 { 9 } else { 2 }, 0);
    }
    let s = summary(&p, &mut StatsCache::default());
    assert_eq!(s.plates.len(), 2);
    let tall: Vec<bool> =
        s.plates.iter().map(|pl| pl.items.iter().all(|i| s.parts[i.part].units() == Some(9))).collect();
    assert!(tall.contains(&true), "{:?}", s.plates.iter().map(|p| &p.name).collect::<Vec<_>>());
}

/// The filament estimate against OrcaSlicer 2.4.2's sliced weights (Bambu A1, 0.20 mm Standard,
/// PLA, 15% infill, 2 walls) for single parts.
#[test]
fn filament_estimates_track_orcaslicer() {
    let print = Print::default();
    let grams = |m: &Mesh| filament_weight(PartStats::of(m).filament(&print), &print).0;
    for (name, m, orca) in [
        ("bin-2x1x3", bin(2, 1, 3), 18.23),
        ("bin-2x2x6", bin(2, 2, 6), 40.73),
        ("bin-3x1x2", bin(3, 1, 2), 23.13),
        ("bin-1x1x6", bin(1, 1, 6), 14.69),
    ] {
        let g = grams(&m);
        assert!((g / orca - 1.0).abs() < 0.08, "{name}: {g:.2} g vs Orca's {orca} g");
    }
    // More infill and more walls cost more.
    let st = PartStats::of(&bin(2, 2, 6));
    let more = Print { infill: 0.4, walls: 4, ..print };
    assert!(st.filament(&more) > st.filament(&print));
    // The layers add up to the mesh's volume.
    let layered: f64 = st.layers.iter().map(|l| l.area * Print::LAYER).sum();
    assert!((layered / st.volume - 1.0).abs() < 0.02, "{layered} vs {}", st.volume);
}

#[test]
fn three_mf_puts_named_objects_on_named_plates() {
    let k = kit(&sample_kit_plan(Printer::BambuLarge));
    let files = unzip(&k.three_mf());
    let text = |name: &str| {
        String::from_utf8(files.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("no {name}")).1.clone()).unwrap()
    };
    let settings = text("Metadata/model_settings.config");
    let model = text("3D/3dmodel.model");
    let s = &k.summary;
    assert_eq!(settings.matches("<plate>").count(), s.plates.len());
    for plate in &s.plates {
        assert!(settings.contains(&format!("key=\"plater_name\" value=\"{}\"", plate.name)), "{}", plate.name);
    }
    // Every object is named as in the parts list, and has one build item per copy.
    for (i, p) in s.parts.iter().enumerate() {
        assert!(settings.contains(&format!("key=\"name\" value=\"{}\"", p.name)));
        assert!(k.parts_list().contains(&p.name), "{} missing from the parts list", p.name);
        let id = 2 * i + 2;
        assert_eq!(model.matches(&format!("<item objectid=\"{id}\" ")).count(), p.count, "{}", p.name);
        assert_eq!(settings.matches(&format!("key=\"object_id\" value=\"{id}\"")).count(), p.count);
        let mesh = text(&format!("3D/Objects/object_{}.model", i + 1));
        assert_eq!(mesh.matches("<triangle ").count(), k.meshes[i].tri.len());
    }
    assert_eq!(model.matches("<item ").count(), s.part_count());
    // Plates sit where Bambu Studio puts them: 4 plates in 2 columns, 20% apart.
    assert_eq!(plate_origin(1, 4, [256.0, 256.0]), [307.2, 0.0]);
    assert_eq!(plate_origin(2, 4, [256.0, 256.0]), [0.0, -307.2]);
    // The project rides along in the combined zip.
    let both = unzip(&k.zip_with_project());
    assert_eq!(both.len(), k.files.len() + 1);
    assert!(both.iter().any(|f| f.0 == PROJECT_NAME));
}

#[test]
fn parts_list_reports_plates_and_totals() {
    let k = kit(&sample_kit_plan(Printer::BambuLarge));
    let list = k.parts_list();
    assert!(list.contains("Plates: 4 plates of 256 × 256 mm"), "{list}");
    assert!(list.contains("Parts: 11 printed (4 baseplate pieces, 6 bins, the pin-fit test), plus 15 pins"), "{list}");
    assert!(list.contains("Filament: about ") && list.contains("Print time: roughly"), "{list}");
    assert!(list.contains("Assumes PLA at 1.24 g/cm³, 15% infill, 2 walls"), "{list}");
    let (g, m) = k.summary.weight();
    assert!(g > 100.0 && g < 400.0 && m > 30.0, "{g} g, {m} m");
    let t = k.summary.minutes().unwrap();
    assert!(t > 4.0 * 60.0 && t < 12.0 * 60.0, "{t} min");
}

/// A floating-edge variant: name, [gx, gy, units], ext, edges.
type FloatingCase = (&'static str, [u32; 3], [f64; 4], [EdgeProfile; 4]);

fn floating_cases() -> Vec<FloatingCase> {
    use EdgeProfile::*;
    let c45 = Chamfer { angle: 45.0 };
    vec![
        ("right chamfer", [1, 1, 5], [0.0, 0.0, 9.0, 0.0], [Straight, Straight, c45, Straight]),
        ("back chamfer, right straight", [1, 2, 5], [0.0, 0.0, 9.0, 26.0], [Straight, Straight, Straight, c45]),
        ("both chamfer", [2, 2, 6], [0.0, 0.0, 9.0, 26.0], [Straight, Straight, c45, c45]),
        ("cove back", [1, 1, 6], [0.0, 0.0, 0.0, 26.0], [Straight, Straight, Straight, Cove { radius: 10.0 }]),
        ("cove left 60", [2, 1, 4], [12.0, 0.0, 0.0, 0.0], [Cove { radius: 30.0 }, Straight, Straight, Straight]),
        ("steep front", [1, 1, 4], [0.0, 14.0, 0.0, 0.0], [Straight, Chamfer { angle: 60.0 }, Straight, Straight]),
        ("step right", [1, 1, 3], [0.0, 0.0, 9.0, 0.0], [Straight, Straight, Step { height: 4.0 }, Straight]),
        ("step 0", [1, 1, 3], [0.0, 0.0, 9.0, 0.0], [Straight, Straight, Step { height: 0.0 }, Straight]),
        ("capped back", [1, 1, 3], [0.0, 0.0, 9.0, 26.0], [Straight, Straight, c45, c45]),
        ("1u", [1, 1, 1], [0.0, 0.0, 9.0, 0.0], [Straight, Straight, c45, Straight]),
    ]
}

/// A tab on the back wall and a scoop on the front, as a `gx` × `gy` bin extended by `ext` had
/// them before they could go anywhere, and two dividers.
fn floating_inside(gx: u32, gy: u32, ext: [f64; 4]) -> Inside {
    let fp = Footprint::new(gx as i32, gy as i32, ext, &[]);
    let mut inside = Inside::default().with_classic(&fp, true, true);
    // One wall across the bin running out over the right edge, one along the back extension.
    inside.dividers.push(line(Axis::X, 20.0, 0.0, 51.0));
    inside.dividers.push(line(Axis::Y, 25.0, 0.0, 68.0));
    inside
}

#[test]
fn floating_edges_are_watertight_with_and_without_insides() {
    for (name, [gx, gy, u], ext, edges) in floating_cases() {
        let m = bin_edges_with(gx, gy, u, ext, &edges, &[], &Inside::default());
        let c = assert_watertight(name, &m);
        assert_eq!(c.euler, 2, "{name}: one solid without holes");
        // The outline is the extended one.
        let (lo, hi) = m.bounds();
        let (hw, hd) = (gx as f64 * 21.0, gy as f64 * 21.0);
        assert!(close(hi[0], hw + ext[2] - 0.25, 1e-6) && close(lo[0], -hw - ext[0] + 0.25, 1e-6), "{name}");
        assert!(close(hi[1], hd + ext[3] - 0.25, 1e-6) && close(lo[1], -hd - ext[1] + 0.25, 1e-6), "{name}");
        assert!(close(hi[2], u as f64 * 7.0 + LIP, 1e-6), "{name}");
        // Less material than the straight bin, never more.
        let straight = check(&bin_ext(gx, gy, u, ext)).volume_mm3;
        assert!(c.volume_mm3 < straight + 1e-6, "{name}: {} vs {straight}", c.volume_mm3);
        let inner = bin_edges_with(gx, gy, u, ext, &edges, &[], &floating_inside(gx, gy, ext));
        assert_watertight(&format!("{name} with insides"), &inner);
        assert_eq!(check(&inner).euler, 2, "{name} with insides");
    }
    // Straight edges build exactly the bin they always did.
    let ext = [0.0, 0.0, 9.0, 26.0];
    assert_eq!(
        bin_edges_with(1, 2, 3, ext, &[EdgeProfile::Straight; 4], &[], &Inside::default()),
        bin_ext(1, 2, 3, ext)
    );
    // A profile on a side that isn't extended does nothing.
    let unused =
        [EdgeProfile::Chamfer { angle: 45.0 }, EdgeProfile::Straight, EdgeProfile::Straight, EdgeProfile::Straight];
    assert_eq!(bin_edges_with(1, 1, 3, [0.0; 4], &unused, &[], &Inside::default()), bin(1, 1, 3));
}

/// The underside's u (mm out from the grid line) where it reaches `rise` above the body's bottom.
fn reach_at(p: &EdgeProfile, width: f64, units: u32, rise: f64) -> f64 {
    let pts = p.underside(width, edge_cap(units));
    for s in pts.windows(2) {
        if rise >= s[0][1] - 1e-12 && rise <= s[1][1] + 1e-12 && s[1][1] > s[0][1] {
            return s[0][0] + (rise - s[0][1]) / (s[1][1] - s[0][1]) * (s[1][0] - s[0][0]);
        }
    }
    width
}

/// How far past its profile a step's rounded inside corner comes, `rise` above the body's bottom.
fn step_round(p: &EdgeProfile, rise: f64, fillet: f64) -> f64 {
    let EdgeProfile::Step { height } = *p else { return 0.0 };
    let r = if fillet > 0.0 { (fillet - 1.2).max(0.3) } else { 0.0 };
    let up = rise - (height - r);
    if up <= 0.0 || up > r { 0.0 } else { r - (r * r - up * up).sqrt() }
}

#[test]
fn floating_edges_follow_their_profile_in_section() {
    // Sliced across each floating side through the middle of the bin: below the body's bottom
    // only the whole cells' feet stand; above it the material ends exactly on the underside;
    // over the ramp the floor is 1.2 mm thick square to it; above the ramp the outer wall is 1.2 mm
    // thick at the outer face.
    for (name, [gx, gy, u], ext, edges) in floating_cases() {
        let m = bin_edges_with(gx, gy, u, ext, &edges, &[], &Inside::default());
        let (hw, hd) = (gx as f64 * 21.0, gy as f64 * 21.0);
        for k in 0..4 {
            let p = edges[k];
            if ext[k] <= 0.0 || !p.is_floating() {
                continue;
            }
            // Coordinates along the slice: x for left/right, y for front/back, signed outward.
            let along_x = k.is_multiple_of(2);
            let sign = if k < 2 { -1.0 } else { 1.0 };
            let line = if along_x { hw } else { hd };
            let at = if along_x { (ext[3] - ext[1]) / 4.0 } else { (ext[2] - ext[0]) / 4.0 };
            let outer = |z: f64| {
                let s = section(&m, z, along_x, at);
                // The outermost material on this side, as u from the grid line.
                s.iter().map(|iv| if sign > 0.0 { iv[1] - line } else { -iv[0] - line }).fold(f64::MIN, f64::max)
            };
            // No foot under the floating side.
            for z in [0.5, 2.0, 4.0] {
                assert!(outer(z) < -0.25 + 1e-6, "{name} side {k} z {z}: material past the grid line: {}", outer(z));
            }
            let cap = edge_cap(u);
            let top_rise = p.underside(ext[k], cap).last().unwrap()[1];
            let n = 8;
            for i in 1..n {
                let rise = top_rise * i as f64 / n as f64;
                if rise < 0.05 {
                    continue;
                }
                let z = EDGE_BASE + rise;
                let want = reach_at(&p, ext[k], u, rise);
                let got = outer(z);
                assert!(
                    close(got, want, 0.02),
                    "{name} side {k} z {z:.2}: material ends at u {got:.3}, profile {want:.3}"
                );
            }
            // Above the underside's end: the outer wall at the outer face.
            let z_wall = EDGE_BASE + top_rise + 3.0;
            if z_wall < u as f64 * 7.0 - 2.0 {
                let s = section(&m, z_wall, along_x, at);
                let iv = if sign > 0.0 { *s.last().unwrap() } else { s[0] };
                let (a, b) = if sign > 0.0 { (iv[0] - line, iv[1] - line) } else { (-iv[1] - line, -iv[0] - line) };
                assert!(close(b, ext[k] - 0.25, 1e-3), "{name} side {k}: outer face at {b}");
                assert!(close(b - a, 1.2, 1e-3), "{name} side {k}: outer wall {a}..{b}");
            }
            // Over a 45° chamfer the ramp's floor is 1.2 mm thick square to it: 1.2√2 across.
            if p == (EdgeProfile::Chamfer { angle: 45.0 }) && top_rise > 6.0 {
                let z = EDGE_BASE + 4.0;
                let s = section(&m, z, along_x, at);
                let iv = if sign > 0.0 { *s.last().unwrap() } else { s[0] };
                assert!(close(iv[1] - iv[0], 1.2 * 2f64.sqrt(), 0.01), "{name} side {k}: ramp {iv:?}");
            }
        }
    }
}

#[test]
fn printable_floating_edges_have_no_overhang_under_45_degrees() {
    // Every downward-facing triangle out over a floating side (past its grid line, above the
    // feet) is at least 45° from horizontal, unless the profile says it needs supports.
    for (name, [gx, gy, u], ext, edges) in floating_cases() {
        // Capping may leave up to FLAT_OK mm flat, which prints; this checks the profiles themselves.
        let printable = (0..4).all(|k| {
            let c = edges[k].check(ext[k], u);
            ext[k] <= 0.0 || (c.printable() && c.flat_mm < 1e-9)
        });
        let m = bin_edges_with(gx, gy, u, ext, &edges, &[], &floating_inside(gx, gy, ext));
        let (hw, hd) = (gx as f64 * 21.0, gy as f64 * 21.0);
        let mut worst: f64 = 0.0;
        for t in &m.tri {
            let [a, b, c] = t.map(|i| m.pos[i]);
            let cen = [0, 1, 2].map(|j| (a[j] + b[j] + c[j]) / 3.0);
            let over = (0..4).any(|k| {
                ext[k] > 0.0
                    && edges[k].is_floating()
                    && match k {
                        0 => cen[0] < -hw - 0.3,
                        1 => cen[1] < -hd - 0.3,
                        2 => cen[0] > hw + 0.3,
                        _ => cen[1] > hd + 0.3,
                    }
            });
            if !over || cen[2] < EDGE_BASE - 1e-6 {
                continue;
            }
            let u1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v1 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u1[1] * v1[2] - u1[2] * v1[1], u1[2] * v1[0] - u1[0] * v1[2], u1[0] * v1[1] - u1[1] * v1[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l < 1e-9 {
                continue;
            }
            worst = worst.min(n[2] / l);
        }
        if printable {
            assert!(worst >= -(0.5f64.sqrt()) - 1e-3, "{name}: an overhang flatter than 45° (normal z {worst:.3})");
        } else if !name.starts_with("1u") && name != "step 0" && name != "cove left 60" {
            assert!(worst < -0.99, "{name} needs supports and has a flat underside: {worst}");
        }
    }
}

#[test]
fn floating_dividers_in_the_preview_stay_above_the_underside() {
    let ext = [0.0, 0.0, 9.0, 26.0];
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    let edges = [EdgeProfile::Straight, EdgeProfile::Straight, c45, c45];
    let inside = floating_inside(1, 1, ext);
    let plain = divider_boxes_ext(1, 1, 6, ext, &inside);
    let boxes = divider_boxes_edges(1, 1, 6, ext, &edges, &[], &inside);
    assert!(boxes.len() > plain.len(), "the walls running out over the edges are sliced");
    for b in &boxes {
        for (k, line) in [(0usize, 21.0), (1, 21.0)] {
            let u = b[k + 3] - line;
            if u > 0.0 {
                assert!(b[2] >= EDGE_BASE + c45.rise(9.0f64.min(u)).min(edge_cap(6)) - 1e-6 || k == 1, "{b:?}");
            }
        }
        assert!(b[2] < b[5]);
    }
    // With straight edges nothing changes.
    assert_eq!(divider_boxes_edges(1, 1, 6, ext, &[EdgeProfile::Straight; 4], &[], &inside), plain);
}

/// A floating back edge in the back-right corner of Paul's frame: the 1 × 2 bin of
/// `extended_bins_seat_in_pauls_frame_partial_cells`, 5u, its right side straight (feet in the
/// open 9 mm padding) and its back chamfered at 45° over the rimmed 26 mm padding. At every
/// fixture height it stays clear of the frame; its right feet still reach into the partial cells,
/// and nothing of it comes down into the back padding or the corner.
#[test]
fn a_floating_back_edge_seats_in_pauls_frame_corner() {
    let fx: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/krissgrab-472x363.json")).unwrap();
    let mut plan = Plan::new(Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        wall_gap: 0.5,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    let id = plan.add(10, 6, 1, 2, 5, 0);
    plan.place(id, 11, 7);
    plan.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 });
    let b = plan.bin(id).unwrap().clone();
    let ext = plan.ext_mm(&b);
    assert_eq!(ext, [0.0, 0.0, 9.0, 26.0]);
    assert!(plan.edge_notes(&b).is_empty(), "prints without supports at 5u");
    let g = plan.grid();
    let o = g.cell_origin(b.x, b.y);
    let centre = [o[0] + b.w as f64 * PITCH / 2.0, o[1] + b.d as f64 * PITCH / 2.0];
    let m = bin_edges_with(b.w as u32, b.d as u32, b.h, ext, &b.edges, &[], &Inside::default())
        .translate([centre[0], centre[1], BIN_REST_Z]);
    assert_watertight("Paul's corner bin", &m);
    let back = g.grid[3];
    for line in fx["partial_cell_sections"]["lines"].as_array().unwrap() {
        let name = line["name"].as_str().unwrap();
        let along_x = line["along"].as_str().unwrap() == "x";
        let at = line["at"].as_f64().unwrap();
        for (z, solid) in line["solid"].as_object().unwrap() {
            let z: f64 = z.parse().unwrap();
            let frame: Vec<[f64; 2]> =
                solid.as_array().unwrap().iter().map(|s| [s[0].as_f64().unwrap(), s[1].as_f64().unwrap()]).collect();
            let ours = section(&m, z, along_x, at);
            for a in &ours {
                for fr in &frame {
                    assert!((fr[0] - a[1]).max(a[0] - fr[1]) > 0.1, "{name} z {z}: bin {a:?} hits the frame {fr:?}");
                }
                // Nothing reaches into the back padding below the body.
                let reach_y = if along_x { at } else { a[1] };
                assert!(reach_y < back, "{name} z {z}: material in the back padding: {a:?}");
            }
            if name.starts_with("right_pad") {
                assert!(
                    ours.iter().any(|a| a[0] > g.grid[2]),
                    "{name} z {z}: a right foot in the partial cell: {ours:?}"
                );
            }
        }
    }
    // Above the frame the body reaches over the back padding, rising at 45°.
    let s = section(&m, EDGE_BASE + 10.0, false, centre[0]);
    let end = s.last().unwrap()[1];
    assert!(close(end, back + 10.0, 0.02), "underside 10 mm up is 10 mm out: {end} vs {}", back + 10.0);
    // And the kit names it.
    let k = kit(&plan);
    assert!(
        k.files.iter().any(|(n, _)| n == "bin-1x2x5-r9-b26c45.stl"),
        "{:?}",
        k.files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    assert!(k.parts_list().contains("+26 mm back (floating, chamfer 45°)"), "{}", k.parts_list());
}

/// The interval of `solid` holding `x`, if any.
fn around(solid: &[[f64; 2]], x: f64) -> Option<[f64; 2]> {
    solid.iter().copied().find(|s| s[0] - 1e-9 <= x && x <= s[1] + 1e-9)
}

/// A 2 × 2 bin with a crossing (+), a T and walls meeting the outer walls: X at 42 and Y at 42
/// right across it, and a Y at 21 from the back wall to the X wall.
fn junctions() -> Inside {
    Inside {
        dividers: vec![line(Axis::X, 42.0, 0.0, 84.0), line(Axis::Y, 42.0, 0.0, 84.0), line(Axis::Y, 21.0, 42.0, 84.0)],
        ..Inside::default()
    }
}

#[test]
fn filleted_bins_are_watertight_at_every_radius() {
    let narrow =
        Inside { dividers: vec![line(Axis::Y, 19.0, 0.0, 42.0), line(Axis::Y, 23.0, 0.0, 42.0)], ..Inside::default() };
    for f in Print::FILLETS.into_iter().chain([3.0]) {
        for (name, [gx, gy, u], inside) in inside_cases()
            .into_iter()
            .chain([("2x2x4 junctions", [2, 2, 4], junctions()), ("1x1x3 narrow", [1, 1, 3], narrow.clone())])
        {
            let m = bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, f);
            let c = assert_watertight(&format!("{name} fillet {f}"), &m);
            if inside.tabs.is_empty() {
                assert_eq!(c.euler, 2, "{name} fillet {f}: one solid without handles");
            }
            assert_eq!(m.bounds(), bin(gx, gy, u).bounds(), "{name} fillet {f}: same outside");
        }
        for (name, [gx, gy, u], off) in shapes() {
            let m = bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &off, &Inside::default(), f);
            let c = assert_watertight(&format!("{name} fillet {f}"), &m);
            assert_eq!(c.euler, 2, "{name} fillet {f}");
        }
    }
}

#[test]
fn fillets_round_divider_junctions_and_keep_walls_their_thickness() {
    let (gx, gy, u) = (2, 2, 4);
    let m = bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &junctions(), 1.5);
    let square = bin_filleted(gx, gy, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &junctions(), 0.0);
    // The bin's centre is the crossing; the X wall is at y = 0, the Y walls at x = 0 and -21.
    let t = DIVIDER_T / 2.0;
    let inner = 42.0 - 0.25 - 1.2; // the outer walls' inner faces
    // A fillet of radius r seen d from the wall it runs along reaches r - sqrt(r² - (r - d)²)
    // out from the other (polygonal arcs bulge a touch further).
    let reach = |r: f64, d: f64| r - (r * r - (r - d) * (r - d)).sqrt();
    // (The outer walls thicken into the lip's support from 1.9 mm under the top.)
    for z in [CAVITY_FLOOR + 2.0, 0.5 * (CAVITY_FLOOR + inside_top(u)), u as f64 * UNIT - 2.5] {
        // 0.3 mm beside the X wall, on its back side: the crossing at x = 0 and the T at x = -21
        // are both widened by a fillet either side, and the X wall's ends at the outer walls too.
        let beside = section(&m, z, true, t + 0.3);
        let w = reach(1.5, 0.3);
        for x in [0.0, -21.0] {
            let s = around(&beside, x).expect("a wall");
            assert!(close(s[1] - s[0], 2.0 * (t + w), 0.1), "z {z}: junction at {x} is {s:?}, want {}", 2.0 * (t + w));
            let q = around(&section(&square, z, true, t + 0.3), x).unwrap();
            assert!(close(q[1] - q[0], DIVIDER_T, 1e-6), "square: {q:?}");
        }
        let left = around(&beside, -inner - 0.6).expect("the left wall");
        assert!(close(left[1], -inner + w, 0.1) && close(left[0], -41.75, 1e-6), "z {z}: left wall {left:?}");
        // On the front side the T's Y wall doesn't reach, so only the crossing is widened there.
        let front = section(&m, z, true, -t - 0.3);
        assert!(around(&front, -21.0).is_none(), "z {z}: {front:?}");
        let s = around(&front, 0.0).unwrap();
        assert!(close(s[1] - s[0], 2.0 * (t + w), 0.1), "z {z}: {s:?}");
        // Midway along each compartment the walls and dividers keep their thickness.
        let mid = section(&m, z, true, -21.0);
        let walls: Vec<f64> = mid.iter().map(|s| s[1] - s[0]).collect();
        assert_eq!(mid.len(), 3, "z {z}: {mid:?}");
        assert!(walls.iter().all(|w| close(*w, 1.2, 1e-6)), "z {z}: {mid:?}");
        let mid = section(&m, z, false, 31.5);
        assert!(mid.iter().all(|s| close(s[1] - s[0], 1.2, 1e-6)), "z {z}: {mid:?}");
    }
    // Along the floor the walls and dividers flare out into it.
    let z = CAVITY_FLOOR + 0.3;
    let mid = section(&m, z, true, -21.0);
    let flare = reach(1.5, 0.3);
    assert!(close(mid[0][1] - mid[0][0], 1.2 + flare, 0.1), "outer wall at the floor: {mid:?}");
    assert!(close(mid[1][1] - mid[1][0], 1.2 + 2.0 * flare, 0.1), "divider at the floor: {mid:?}");
    let q = section(&square, z, true, -21.0);
    assert!(q.iter().all(|s| close(s[1] - s[0], 1.2, 1e-6)), "square: {q:?}");
    // Above the dividers it's the plain bin, lip and all.
    let plain = bin(gx, gy, u);
    for z in [inside_top(u) + 0.5, u as f64 * UNIT + 1.5, u as f64 * UNIT + 4.2] {
        let (a, b) = (slice_area(&m, z), slice_area(&plain, z));
        assert!((a - b).abs() < 1e-6 * b, "{z}: {a} vs {b}");
    }
}

#[test]
fn fillets_shrink_to_fit_narrow_compartments() {
    // Two walls 4 mm apart (2.8 mm between their faces) from the front wall to the back.
    let inside =
        Inside { dividers: vec![line(Axis::Y, 19.0, 0.0, 42.0), line(Axis::Y, 23.0, 0.0, 42.0)], ..Inside::default() };
    for f in [1.5, 2.5, 3.0] {
        let m = bin_filleted(1, 1, 3, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, f);
        assert_watertight("narrow", &m);
        // The slot stays open down its middle at every height, the floor included.
        for z in [CAVITY_FLOOR + 0.05, CAVITY_FLOOR + 1.0, 3.0 * UNIT - 2.5] {
            // Near the front wall its own floor fillet crosses the slot's foot.
            let ys: &[f64] = if z < CAVITY_FLOOR + f { &[0.0] } else { &[-21.0 + 1.45 + 0.1, 0.0] };
            for &y in ys {
                let s = section(&m, z, true, y);
                assert!(around(&s, 0.0).is_none(), "fillet {f}, z {z}, y {y}: the slot is filled {s:?}");
            }
        }
    }
    // The wide compartments either side keep the full radius at their corners.
    let m = bin_filleted(1, 1, 3, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, 1.5);
    let s = section(&m, CAVITY_FLOOR + 3.0, true, -21.0 + 1.45 + 0.3);
    let left = around(&s, -2.0 - 0.6).unwrap();
    assert!(left[0] < -2.6 - 0.5, "{s:?}");
}

#[test]
fn shaped_bins_round_their_inside_corners_keeping_the_wall() {
    // The L's notch is the back-right cell; its inside corner is at (-0.25, -0.25) outside and
    // (-1.45, -1.45) in the cavity.
    let off = [[1, 1]];
    let z = 3.0 * UNIT - 3.0;
    let sharp = bin_filleted(2, 2, 3, [0.0; 4], &[EdgeProfile::Straight; 4], &off, &Inside::default(), 0.0);
    let round = bin_filleted(2, 2, 3, [0.0; 4], &[EdgeProfile::Straight; 4], &off, &Inside::default(), 1.5);
    // 0.5 mm in front of the notch: the cavity's corner is rounded with radius 1.5 about
    // (0.05, 0.05), where the square one turns sharp at x = -1.45.
    let edge = |m: &Mesh| section(m, z, true, -0.5).iter().map(|s| s[0]).find(|x| *x > -10.0).unwrap();
    assert!(close(edge(&sharp), -1.45, 1e-6), "{}", edge(&sharp));
    let want = 0.05 - (1.5f64.powi(2) - 0.55f64.powi(2)).sqrt();
    assert!(close(edge(&round), want, 0.05), "{} vs {want}", edge(&round));
    // Outside, the notch gets a 0.3 mm fillet (so the wall stays 1.2 mm thick round the corner);
    // past it the outline is unchanged.
    for y in [0.4, 10.0] {
        let (a, b) = (section(&sharp, z, true, y), section(&round, z, true, y));
        assert!(close(a.last().unwrap()[1], -0.25, 1e-6) && close(b.last().unwrap()[1], -0.25, 1e-6), "{a:?} {b:?}");
    }
    let near = section(&round, z, true, -0.15);
    assert!(near.last().unwrap()[1] > -0.25 + 1e-3, "{near:?}");
    // Stacking still works as before: the twin's feet only meet the lip where a plain bin's do.
    let upper = bin_filleted(2, 2, 2, [0.0; 4], &[EdgeProfile::Straight; 4], &off, &Inside::default(), 1.5)
        .translate([0.0, 0.0, 3.0 * UNIT]);
    assert!(slice_area(&upper, 3.0 * UNIT + 1.0) > 100.0);
}

#[test]
fn kits_build_bins_with_the_plans_fillet() {
    let mut plan = Plan::new(Drawer { width: 300.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = plan.add(0, 0, 2, 2, 4, 0);
    plan.edit_inside(id, |i, s| {
        for d in junctions().dividers {
            i.add(s, d).unwrap();
        }
    });
    let k = kit(&plan);
    let stl = |k: &Kit| k.files.iter().find(|f| f.0.starts_with("bin-")).unwrap().1.clone();
    let inside = plan.bin(id).unwrap().inside.clone();
    assert_eq!(
        stl(&k),
        bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, Print::FILLET)
            .stl("bin bin-2x2x4-3div")
    );
    assert!(k.parts_list().contains("Inside corners filleted 1.5 mm"), "{}", k.parts_list());
    assert!(k.parts_list().contains("1 × bin-2x2x4-3div.stl"), "{}", k.parts_list());
    plan.print.fillet = 0.0;
    let k = kit(&plan);
    assert_eq!(
        stl(&k),
        bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, 0.0).stl("bin bin-2x2x4-3div")
    );
    assert!(k.parts_list().contains("Inside corners left square"));
}

#[test]
fn fillets_stay_above_floating_undersides() {
    // With dividers running out over the floating sides, at every radius: watertight, nothing
    // under the underside (material ends exactly on the profile, as without insides), and no
    // foot under the side.
    for f in [0.0, Print::FILLET, 2.5] {
        for (name, [gx, gy, u], ext, edges) in floating_cases() {
            let m = bin_filleted(gx, gy, u, ext, &edges, &[], &floating_inside(gx, gy, ext), f);
            let c = assert_watertight(&format!("{name} fillet {f}"), &m);
            assert_eq!(c.euler, 2, "{name} fillet {f}");
            let (hw, hd) = (gx as f64 * 21.0, gy as f64 * 21.0);
            for k in 0..4 {
                let p = edges[k];
                if ext[k] <= 0.0 || !p.is_floating() {
                    continue;
                }
                let along_x = k.is_multiple_of(2);
                let sign = if k < 2 { -1.0 } else { 1.0 };
                let line = if along_x { hw } else { hd };
                // Through the divider that runs out over the edge, and beside it in its fillets.
                let wall = if along_x { 20.0 - hd - ext[1] } else { 25.0 - hw - ext[0] };
                for at in [wall, wall + 0.6 + 0.3, wall - 0.6 - 0.3] {
                    let outer = |z: f64| {
                        section(&m, z, along_x, at)
                            .iter()
                            .map(|iv| if sign > 0.0 { iv[1] - line } else { -iv[0] - line })
                            .fold(f64::MIN, f64::max)
                    };
                    for z in [0.5, 2.0, 4.0] {
                        assert!(
                            outer(z) < -0.25 + 1e-6,
                            "{name} fillet {f} side {k}: material past the grid line at {z}"
                        );
                    }
                    let top_rise = p.underside(ext[k], edge_cap(u)).last().unwrap()[1];
                    for i in 1..8 {
                        let rise = top_rise * i as f64 / 8.0;
                        if rise < 0.05 {
                            continue;
                        }
                        let (got, want) = (outer(EDGE_BASE + rise), reach_at(&p, ext[k], u, rise));
                        assert!(
                            got <= want + step_round(&p, rise, f) + 0.02,
                            "{name} fillet {f} side {k} at {at:.1}, rise {rise:.2}: material at u {got:.3} under the profile ({want:.3})"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn divider_fillets_in_the_preview_stay_above_floating_undersides() {
    let ext = [0.0, 0.0, 9.0, 26.0];
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    let edges = [EdgeProfile::Straight, EdgeProfile::Straight, c45, c45];
    let mut inside = floating_inside(1, 1, ext);
    inside.dividers.push(line(Axis::X, 55.0, 0.0, 51.0));
    let m = divider_fillets_preview(1, 1, 6, ext, &edges, &[], &inside, Print::FILLET);
    assert!(!m.tri.is_empty());
    for p in &m.pos {
        for (k, l) in [(0usize, 21.0), (1, 21.0)] {
            let u = p[k] - l;
            if u > 0.0 {
                assert!(p[2] >= EDGE_BASE + c45.rise(ext[2 + k].min(u)).min(edge_cap(6)) - 1e-6, "{p:?}");
            }
        }
    }
    // With straight edges every fillet reaches the floor.
    let flat = divider_fillets_preview(1, 1, 6, ext, &[EdgeProfile::Straight; 4], &[], &inside, Print::FILLET);
    assert!(flat.tri.len() >= m.tri.len());
    assert!(flat.pos.iter().any(|p| p[0] > 21.0 + 3.0 && p[2] < CAVITY_FLOOR));
}

/// Solid runs of a section that hold `x` (within `tol`).
fn run_at(runs: &[[f64; 2]], x: f64) -> Option<[f64; 2]> {
    runs.iter().copied().find(|s| s[0] - 1e-6 <= x && x <= s[1] + 1e-6)
}

#[test]
fn tabs_and_scoops_stand_where_they_are_placed() {
    // A 2 × 2 × 4 with a wall down the middle (x = 0 about the centre): a tab in each back
    // compartment (the right one stopping free at 28), one on the wall's right face from y -32
    // to 8, a scoop on the front left and one on the right wall from y -22 to 18.
    let fp = rect(2, 2);
    let mut inside = Inside::default();
    inside.add(&fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Front, 84.0, 0.0, 42.0)).unwrap();
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Front, 84.0, 42.0, 70.0)).unwrap();
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Right, 42.0, 10.0, 50.0)).unwrap();
    inside.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 42.0)).unwrap();
    inside.add_item(&fp, ItemKind::Scoop, it(Facing::Left, 84.0, 20.0, 60.0)).unwrap();
    let m = bin_with(2, 2, 4, &inside);
    assert_watertight("tabs and scoops anywhere", &m);
    let plain = bin_with(2, 2, 4, &Inside { dividers: inside.dividers.clone(), ..Inside::default() });
    assert_eq!(m.bounds(), plain.bounds(), "insides stay inside the outline");
    let top = inside_top(4) - 0.5;
    let face = 42.0 - 0.25 - 1.2;

    // The back tabs: across the left compartment into the divider, then the right one to 28.
    let back = section(&m, top, true, face - 7.0);
    let tabs = run_at(&back, -20.0).unwrap_or_else(|| panic!("back tabs: {back:?}"));
    assert!(tabs[0] < -40.0 && close(tabs[1], 28.0, 0.01), "{back:?}");
    assert!(run_at(&back, 35.0).is_none(), "nothing past the right tab's end: {back:?}");
    // Their 45° undersides: 5 mm below the front edge's bottom, 9 mm out from the wall.
    let under = section(&m, inside_top(4) - 1.2 - 5.0, false, -20.0);
    let s = run_at(&under, face).unwrap();
    assert!(close(s[0], face - 9.0, 0.05), "45° underside: {under:?}");

    // The tab on the divider's right face, 14 mm out from its 0.6 mm face, from y -32 to 8.
    let on_wall = section(&m, top, true, -10.0);
    let s = run_at(&on_wall, 0.0).unwrap();
    assert!(close(s[0], -0.6, 0.01) && close(s[1], 14.6, 0.01), "{on_wall:?}");
    let past = section(&m, top, true, 20.0);
    assert!(run_at(&past, 0.0).is_some_and(|s| s[1] < 0.7), "the divider alone past the tab: {past:?}");
    let along = section(&m, top, false, 7.0);
    let s = run_at(&along, -10.0).unwrap();
    assert!(close(s[0], -32.0, 0.01) && close(s[1], 8.0, 0.01), "{along:?}");

    // Scoops: 1 mm above the floor a 12 mm fillet reaches 12 - √(12² - 11²) ≈ 7.2 mm out.
    let z = CAVITY_FLOOR + 1.0;
    let fillet = 12.0 - (12.0f64 * 12.0 - 11.0 * 11.0).sqrt();
    let right = section(&m, z, true, 0.0);
    assert!(run_at(&right, 41.0).is_some_and(|s| close(s[0], face - fillet, 0.1)), "right scoop: {right:?}");
    let right_clear = section(&m, z, true, -30.0);
    let wall = |x: bool, at: f64, v: f64| run_at(&section(&plain, z, x, at), v).unwrap();
    let same_wall =
        |a: Option<[f64; 2]>, b: [f64; 2]| a.is_some_and(|a| close(a[0], b[0], 0.02) && close(a[1], b[1], 0.02));
    assert!(same_wall(run_at(&right_clear, 41.0), wall(true, -30.0, 41.0)), "no scoop there: {right_clear:?}");
    let front = section(&m, z, false, -20.0);
    assert!(run_at(&front, -41.0).is_some_and(|s| close(s[1], -face + fillet, 0.1)), "front scoop: {front:?}");
    let front_clear = section(&m, z, false, 20.0);
    assert!(same_wall(run_at(&front_clear, -41.0), wall(false, 20.0, -41.0)), "{front_clear:?}");

    // From just under the top through the lip it is a plain bin, so stacking is unchanged.
    for z in [4.0 * UNIT - 0.5, 4.0 * UNIT + 1.5, 4.0 * UNIT + 4.2] {
        let (a, b) = (slice_area(&m, z), slice_area(&plain, z));
        assert!((a - b).abs() < 1e-6 * b, "{z}: {a} vs {b}");
    }
}

#[test]
fn shaped_bins_take_tabs_and_scoops_on_any_outer_wall() {
    // The L (2 × 2 without its back-right cell, centred on the box): a tab on the right arm's
    // back wall, which ends open where the left arm's wall goes on up; a scoop up the left wall
    // from y -22 and one on the right arm's right wall up to y -22.
    let off = [[1, 1]];
    let fp = Footprint::new(2, 2, [0.0; 4], &off);
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    let mut inside = Inside::default();
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Front, 42.0, 42.0, 84.0)).unwrap();
    inside.add_item(&fp, ItemKind::Scoop, it(Facing::Right, 0.0, 20.0, 84.0)).unwrap();
    inside.add_item(&fp, ItemKind::Scoop, it(Facing::Left, 84.0, 0.0, 20.0)).unwrap();
    let m = bin_shape_with(2, 2, 3, [0.0; 4], &off, &inside);
    assert_watertight("L with tabs and scoops", &m);
    let plain = bin_shape_with(2, 2, 3, [0.0; 4], &off, &Inside::default());
    assert_eq!(m.bounds(), plain.bounds());
    let face = 0.25 + 1.2;
    let top = inside_top(3) - 0.5;
    // The tab runs from the left arm's inner wall face to the right wall.
    let tab = section(&m, top, true, -face - 7.0);
    let s = run_at(&tab, 20.0).unwrap_or_else(|| panic!("{tab:?}"));
    assert!(close(s[0], -face, 0.01) && close(s[1], 41.75, 0.01), "{tab:?}");
    assert!(run_at(&tab, -20.0).is_none(), "open in front of the left arm: {tab:?}");
    let z = CAVITY_FLOOR + 1.0;
    let r = 12.0f64.min(0.75 * (inside_top(3) - CAVITY_FLOOR));
    let fillet = r - (r * r - (r - 1.0) * (r - 1.0)).sqrt();
    let left = section(&m, z, true, 10.0);
    assert!(run_at(&left, -41.0).is_some_and(|s| close(s[1], -42.0 + face + fillet, 0.1)), "left scoop: {left:?}");
    let right = section(&m, z, true, -30.0);
    assert!(run_at(&right, 41.0).is_some_and(|s| close(s[0], 42.0 - face - fillet, 0.1)), "right scoop: {right:?}");
    // Nothing stands in the notch.
    for z in [CAVITY_FLOOR + 1.0, top] {
        let notch = section(&m, z, true, 21.0);
        assert!(notch.iter().all(|s| s[1] < 0.1), "{z}: {notch:?}");
    }
}

#[test]
fn kits_count_and_place_tabs_and_scoops_in_names() {
    let mut plan = Plan::new(Drawer { width: 300.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    let a = plan.add(0, 0, 2, 1, 3, 0);
    let b = plan.add(2, 0, 2, 1, 3, 0);
    let c = plan.add(4, 0, 2, 1, 3, 0);
    plan.edit_inside(a, |i, fp| {
        i.add_item(fp, ItemKind::Tab, it(Facing::Front, 42.0, 0.0, 40.0)).unwrap();
        i.add_item(fp, ItemKind::Tab, it(Facing::Front, 42.0, 44.0, 84.0)).unwrap();
    });
    plan.edit_inside(b, |i, fp| {
        i.add_item(fp, ItemKind::Tab, it(Facing::Right, 0.0, 0.0, 42.0)).unwrap();
    });
    plan.edit_inside(c, |i, fp| {
        i.add_anywhere(fp, ItemKind::Scoop).unwrap();
    });
    let k = kit(&plan);
    let names: Vec<&str> = k.files.iter().map(|f| f.0.as_str()).filter(|n| n.starts_with("bin-")).collect();
    assert_eq!(names, ["bin-2x1x3-2tab.stl", "bin-2x1x3-tab.stl", "bin-2x1x3-scoop.stl"]);
    let list = k.parts_list();
    assert!(list.contains("2 label tabs") && list.contains("label tab on the left wall"), "{list}");
    assert!(list.contains("units (21 mm + 4.4 mm lip), scoop"), "{list}");
}

/// Asserts nothing of `m` reaches under floating side `k`'s underside along the section across
/// it at `at` (centred mm along the side).
#[allow(clippy::too_many_arguments)]
fn assert_above_underside(
    name: &str,
    m: &Mesh,
    gx: u32,
    gy: u32,
    u: u32,
    ext: [f64; 4],
    p: EdgeProfile,
    k: usize,
    at: f64,
    fillet: f64,
) {
    let along_x = k.is_multiple_of(2);
    let sign = if k < 2 { -1.0 } else { 1.0 };
    let line = if along_x { gx as f64 * 21.0 } else { gy as f64 * 21.0 };
    let outer = |z: f64| {
        section(m, z, along_x, at)
            .iter()
            .map(|iv| if sign > 0.0 { iv[1] - line } else { -iv[0] - line })
            .fold(f64::MIN, f64::max)
    };
    for z in [0.5, 2.0, 4.0] {
        assert!(outer(z) < -0.25 + 1e-6, "{name} side {k} at {at:.1}: material past the grid line at {z}");
    }
    let top_rise = p.underside(ext[k], edge_cap(u)).last().unwrap()[1];
    for i in 1..8 {
        let rise = top_rise * i as f64 / 8.0;
        if rise < 0.05 {
            continue;
        }
        let (got, want) = (outer(EDGE_BASE + rise), reach_at(&p, ext[k], u, rise));
        assert!(
            got <= want + step_round(&p, rise, fillet) + 0.02,
            "{name} side {k} at {at:.1}, rise {rise:.2}: material at u {got:.3} under the profile ({want:.3})"
        );
    }
}

#[test]
fn tabs_and_scoops_on_floating_sides_are_trimmed_by_the_underside() {
    // Every compartment of each floating side's wall takes a tab or a scoop in turn, with the
    // dividers running out over the sides, at every fillet radius: watertight, more material
    // than without them, and none of it under the underside.
    for f in [0.0, Print::FILLET, 2.5] {
        for (name, [gx, gy, u], ext, edges) in floating_cases() {
            if u < INSIDE_MIN_UNITS {
                continue;
            }
            let fp = Footprint::new(gx as i32, gy as i32, ext, &[]);
            let mut inside = Inside::default();
            inside.dividers.push(line(Axis::X, 20.0, 0.0, fp.span[0]));
            inside.dividers.push(line(Axis::Y, 25.0, 0.0, fp.span[1]));
            let plain = inside.clone();
            let mut spots = Vec::new();
            for k in 0..4 {
                if ext[k] <= 0.0 || !edges[k].is_floating() {
                    continue;
                }
                let facing = [Facing::Right, Facing::Back, Facing::Left, Facing::Front][k];
                let run = inside.walls(&fp).into_iter().find(|r| r.outer && r.facing == facing).unwrap();
                let mut from = run.from;
                let mut tab = true;
                while from < run.to - 1e-6 {
                    let [a, b] = run.span_at(from + 1e-3);
                    let kind = if tab { ItemKind::Tab } else { ItemKind::Scoop };
                    // Clear of a corner where a side already done has its items: past their reach
                    // from the wall's line (a tab's, the wall's face and a margin).
                    let done = |n: usize| n < k && ext[n] > 0.0 && edges[n].is_floating();
                    let [before, after] = if k.is_multiple_of(2) { [1, 3] } else { [0, 2] };
                    let clear = ItemKind::Tab.reach() + 4.0;
                    let a0 = if a <= run.from + 1e-6 && done(before) { a + clear } else { a };
                    let b0 = if b >= run.to - 1e-6 && done(after) { b - clear } else { b };
                    if b0 - a0 < 10.0 {
                        from = b;
                        continue;
                    }
                    let it = WallItem { facing, at: run.at, from: a0, to: b0 };
                    inside.add_item(&fp, kind, it).unwrap_or_else(|e| panic!("{name} {kind:?} {it:?}: {e:?}"));
                    let shift =
                        if k.is_multiple_of(2) { -(gy as f64) * 21.0 - ext[1] } else { -(gx as f64) * 21.0 - ext[0] };
                    spots.push((k, (a0 + b0) / 2.0 + shift));
                    (from, tab) = (b, !tab);
                }
            }
            let name = format!("{name} fillet {f}");
            let m = bin_filleted(gx, gy, u, ext, &edges, &[], &inside, f);
            let c = assert_watertight(&name, &m);
            let without = check(&bin_filleted(gx, gy, u, ext, &edges, &[], &plain, f)).volume_mm3;
            assert!(c.volume_mm3 > without + 1.0, "{name}: {} vs {without}", c.volume_mm3);
            for (k, at) in spots {
                assert_above_underside(&name, &m, gx, gy, u, ext, edges[k], k, at, f);
            }
        }
    }
}

/// How far in from the outline's corner, along its edge, the solid starts 0.5 mm in from the
/// other edge: 1.88 mm for the 3.75 mm radius (drawn with 8 segments, 1.91), 0 for a square one.
const ROUND_GAP: f64 = 1.91;

/// The corners of a mesh's section at `z` that come out square: for each of the outline's four
/// extreme corners, how far the solid starts in from it 0.5 mm in from the faces (left front,
/// right front, left back, right back). The outline is measured through `mid` (x, y).
fn corner_gaps(m: &Mesh, z: f64, mid: [f64; 2]) -> [f64; 4] {
    let xs = section(m, z, true, mid[1]);
    let ys = section(m, z, false, mid[0]);
    let (x0, x1) = (xs[0][0], xs[xs.len() - 1][1]);
    let (y0, y1) = (ys[0][0], ys[ys.len() - 1][1]);
    let mut g = [0.0; 4];
    for (i, y) in [y0 + 0.5, y1 - 0.5].into_iter().enumerate() {
        let s = section(m, z, true, y);
        g[2 * i] = s[0][0] - x0;
        g[2 * i + 1] = x1 - s[s.len() - 1][1];
    }
    g
}

#[test]
fn outer_corners_are_rounded_from_the_feet_to_the_lip() {
    // Every outer upright corner: plain, extended (whole and partial cells), shaped, with tabs
    // and scoops in the corners, and dividers, through the body and the stacking lip; the feet
    // keep their own smaller radius (the foot's inset).
    let fp = rect(2, 2);
    let classic = Inside::default().with_classic(&fp, true, true);
    let cases: Vec<(&str, Mesh, [u32; 3])> = vec![
        ("plain 1x1x6", bin(1, 1, 6), [1, 1, 6]),
        ("plain 2x2x3", bin(2, 2, 3), [2, 2, 3]),
        ("extended r9 b26", bin_ext(1, 2, 5, [0.0, 0.0, 9.0, 26.0]), [1, 2, 5]),
        ("extended l4 f12", bin_ext(2, 1, 3, [4.0, 12.0, 0.0, 0.0]), [2, 1, 3]),
        ("tab and scoop", bin_with(2, 2, 4, &classic), [2, 2, 4]),
        ("quarters", bin_with(2, 2, 4, &junctions()), [2, 2, 4]),
        (
            "shaped path rect",
            crate::bin::build(2, 2, 3, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &classic, 1.5, true),
            [2, 2, 3],
        ),
    ];
    for (name, m, [gx, gy, u]) in cases {
        let ([x0, y0, _], [x1, y1, _]) = m.bounds();
        let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let top = u as f64 * UNIT + LIP;
        for z in [FOOT_H + 0.3, CAVITY_FLOOR + 1.0, (CAVITY_FLOOR + top) / 2.0, top - 4.0, top - 2.0, top - 0.3] {
            for (k, g) in corner_gaps(&m, z, mid).into_iter().enumerate() {
                assert!(close(g, ROUND_GAP, 0.03), "{name} z {z:.1}: corner {k} is {g:.2} in, not rounded");
            }
        }
        // The front-left whole cell's foot: its corners are rounded too, smaller as it narrows.
        let (cx, cy) = (-(gx as f64) * 21.0, -(gy as f64) * 21.0);
        let fx = run_at(&section(&m, 0.3, true, cy + 15.0), cx + 15.0).unwrap()[0];
        let fy = run_at(&section(&m, 0.3, false, cx + 15.0), cy + 15.0).unwrap()[0];
        let g = run_at(&section(&m, 0.3, true, fy + 0.5), cx + 15.0).unwrap()[0] - fx;
        assert!(g > 0.1, "{name}: square foot corner {g}");
    }
    // A shaped bin's convex corners, the notch's included, at every height.
    let l = bin_shape_with(2, 2, 3, [0.0; 4], &[[1, 1]], &Inside::default());
    for z in [FOOT_H + 0.3, 10.0, 21.0 + 2.0] {
        // The left arm's back (x from -41.75 to the notch at -0.25) and the front arm's right end.
        let back = section(&l, z, true, 41.75 - 0.5);
        assert!(
            close(back[0][0], -41.75 + ROUND_GAP, 0.03) && close(back[0][1], -0.25 - ROUND_GAP, 0.03),
            "L back {back:?}"
        );
        let right = section(&l, z, false, 41.75 - 0.5);
        assert!(
            close(right[0][0], -41.75 + ROUND_GAP, 0.03) && close(right[0][1], -0.25 - ROUND_GAP, 0.03),
            "L right {right:?}"
        );
    }
}

#[test]
fn floating_sides_round_their_corners_up_the_underside() {
    // Up a floating side's underside, where it comes in past the feet, the corners it makes with
    // the standing sides are rounded like the rest (3.75 mm, moving in with it); a corner between
    // two floating sides rounds the same once both are back out, and below stays a hip no
    // flatter than the profiles (see the overhang test). The cavity keeps its walls 1.2 mm thick
    // round those corners.
    for (name, [gx, gy, u], ext, edges) in floating_cases() {
        let m = bin_edges_with(gx, gy, u, ext, &edges, &[], &Inside::default());
        let floats = |k: usize| ext[k] > 0.0 && edges[k].is_floating();
        let ([x0, y0, _], [x1, y1, _]) = m.bounds();
        let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let cap = edge_cap(u);
        for k in 0..4 {
            if !floats(k) {
                continue;
            }
            let top = edges[k].underside(ext[k], cap).last().unwrap()[1];
            for i in 1..6 {
                let z = EDGE_BASE + top * i as f64 / 6.0;
                if z < EDGE_BASE + 0.5 {
                    continue;
                }
                let g = corner_gaps(&m, z, mid);
                // Corners (lf, rf, lb, rb) on side k, and the side each meets.
                let on: [(usize, usize); 2] = match k {
                    0 => [(0, 1), (2, 3)],
                    1 => [(0, 0), (1, 2)],
                    2 => [(1, 1), (3, 3)],
                    _ => [(2, 0), (3, 2)],
                };
                for (corner, other) in on {
                    if !floats(other) {
                        assert!(
                            close(g[corner], ROUND_GAP, 0.03),
                            "{name} side {k} z {z:.2}: corner {corner} {:.2}",
                            g[corner]
                        );
                    }
                }
            }
            // The wall round the corner, across the cavity's edge: never thinner than a plain
            // bin's corner (1.2 mm, ~1.15 at a segment), on lines 1.4-3.2 mm in from the faces.
            let along_x = k.is_multiple_of(2);
            let out = if k < 2 { -1.0 } else { 1.0 };
            for i in 1..6 {
                let z = EDGE_BASE + top * i as f64 / 6.0;
                if z < CAVITY_FLOOR + 1.0 {
                    continue;
                }
                for d in [1.4, 2.0, 2.6, 3.2] {
                    for edge in [-1.0, 1.0] {
                        // Only the corners with a standing side.
                        let other = match (along_x, edge < 0.0) {
                            (true, true) => 1,
                            (true, false) => 3,
                            (false, true) => 0,
                            (false, false) => 2,
                        };
                        if floats(other) {
                            continue;
                        }
                        let at = if along_x {
                            if edge < 0.0 { y0 + d } else { y1 - d }
                        } else if edge < 0.0 {
                            x0 + d
                        } else {
                            x1 - d
                        };
                        let s = section(&m, z, along_x, at);
                        let iv = if out > 0.0 { s[s.len() - 1] } else { s[0] };
                        assert!(iv[1] - iv[0] > 1.1, "{name} side {k} z {z:.2} {d} in: wall {:.2}", iv[1] - iv[0]);
                    }
                }
            }
        }
    }
}

#[test]
fn divider_bends_and_free_ends_are_rounded() {
    // An L of two walls meeting at the middle of a 2x2 (x and y 42 mm from the front-left, each
    // running to the left or front wall) and a free-standing wall: the bend's inside is the
    // corner's fillet, its outside that plus the wall's 1.2 mm about the same centre, so the wall
    // keeps its thickness; the free end is rounded right across.
    let mut inside = Inside::default();
    inside.dividers.push(line(Axis::X, 42.0, 0.0, 42.0));
    inside.dividers.push(line(Axis::Y, 42.0, 0.0, 42.0));
    inside.dividers.push(line(Axis::X, 21.0, 50.0, 70.0));
    let z = 15.0;
    for fillet in [0.0, 1.0, 1.5, 2.5] {
        let m = bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, fillet);
        assert_watertight(&format!("bend and end, fillet {fillet}"), &m);
        // The bend's centre, about the bin's centre: in the front-left compartment.
        let ri = if fillet >= 0.3 { fillet } else { 0.0 };
        let c = -0.6 - ri;
        let ro = ri + DIVIDER_T;
        for y in [c + 0.3, c + 0.9, c + 1.5, c + 2.1, c + 2.6] {
            if y >= c + ro - 0.05 {
                continue;
            }
            let s = section(&m, z, true, y);
            let iv = run_at(&s, c + 0.01).or_else(|| run_at(&s, c + (ri * ri - (y - c).powi(2)).max(0.0).sqrt() + 0.6));
            let iv = iv.unwrap_or_else(|| panic!("fillet {fillet} y {y}: {s:?}"));
            // On the arcs, drawn in 4 segments whose chords sit up to 2% of the radius inside.
            let dist = |x: f64| (x - c).hypot(y - c);
            let ok = |d: f64, r: f64| d <= r + 0.01 && d >= r * (std::f64::consts::PI / 16.0).cos() - 0.01;
            assert!(
                ok(dist(iv[1]), ro),
                "fillet {fillet} y {y:.2}: outside {:.3} from the centre, not {ro}",
                dist(iv[1])
            );
            if y - c < ri {
                assert!(
                    ok(dist(iv[0]), ri),
                    "fillet {fillet} y {y:.2}: inside {:.3} from the centre, not {ri}",
                    dist(iv[0])
                );
            }
        }
        // Nothing of the old square outside corner is left.
        let corner = section(&m, z, true, 0.5);
        assert!(run_at(&corner, 0.5).is_none(), "fillet {fillet}: the outside corner is square: {corner:?}");
        // The free end, x 50 to 70 from the left (8 to 28 about the centre) on y -21: rounded about
        // a point 0.6 mm back from its end.
        for dy in [0.0, 0.3, 0.5] {
            let s = section(&m, z, true, -21.0 + dy);
            let iv = run_at(&s, 18.0).unwrap();
            let want = 27.4 + (0.36 - dy * dy).sqrt();
            assert!(
                iv[1] <= want + 0.01 && iv[1] >= want - 0.03,
                "fillet {fillet} end at {dy}: {:.3} vs {want:.3}",
                iv[1]
            );
            assert!(iv[0] >= 8.6 - (0.36 - dy * dy).sqrt() - 0.01, "fillet {fillet} start at {dy}: {:.3}", iv[0]);
        }
    }
}

#[test]
fn tabs_stop_where_a_divider_rounds() {
    // A tab on the outside of the L's bend stops where the arc begins, and one running to the free
    // wall's end stops where its round begins, so neither leaves a square corner standing.
    let fp = rect(2, 2);
    let mut inside = Inside::default();
    inside.add(&fp, line(Axis::X, 42.0, 0.0, 42.0)).unwrap();
    inside.add(&fp, line(Axis::Y, 42.0, 0.0, 42.0)).unwrap();
    inside.add(&fp, line(Axis::X, 21.0, 50.0, 70.0)).unwrap();
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Back, 42.0, 10.0, 42.0)).unwrap();
    inside.add_item(&fp, ItemKind::Tab, it(Facing::Back, 21.0, 55.0, 70.0)).unwrap();
    let z = inside_top(4) - 0.5;
    for fillet in [0.0, 1.5] {
        let m = bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, fillet);
        assert_watertight(&format!("tabs on rounded walls, fillet {fillet}"), &m);
        // The bend's tab, 3 mm out from the L's back face (y 0.6 about the centre).
        let s = section(&m, z, true, 3.6);
        let tab = run_at(&s, -20.0).unwrap_or_else(|| panic!("{s:?}"));
        assert!(close(tab[1], -0.6 - fillet, 0.01), "fillet {fillet}: bend tab ends at {:.3}: {s:?}", tab[1]);
        // The free wall's tab, 3 mm out from its back face (y -21 + 0.6).
        let s = section(&m, z, true, -21.0 + 3.6);
        let tab = run_at(&s, 20.0).unwrap_or_else(|| panic!("{s:?}"));
        assert!(close(tab[1], 27.4, 0.01), "fillet {fillet}: free tab ends at {:.3}", tab[1]);
    }
}

#[test]
fn the_preview_draws_dividers_with_their_bends_and_ends_rounded() {
    // The boxes stop where the rounding starts, and the rounded pieces are drawn over them, so
    // the preview matches the part.
    let mut inside = Inside::default();
    inside.dividers.push(line(Axis::X, 42.0, 0.0, 42.0));
    inside.dividers.push(line(Axis::Y, 42.0, 0.0, 42.0));
    inside.dividers.push(line(Axis::X, 21.0, 50.0, 70.0));
    for fillet in [0.0, 1.5] {
        let boxes = divider_boxes_fillet(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, fillet);
        let c = -0.6 - fillet;
        let at = |x: f64, y: f64| boxes.iter().find(|b| b[0] <= x && x <= b[3] && b[1] <= y && y <= b[4]).copied();
        let bend_x = at(-20.0, 0.0).unwrap();
        let bend_y = at(0.0, -20.0).unwrap();
        let free = at(18.0, -21.0).unwrap();
        assert!(close(bend_x[3], c, 1e-6) && close(bend_y[4], c, 1e-6), "fillet {fillet}: {bend_x:?} {bend_y:?}");
        assert!(close(free[0], 8.6, 1e-6) && close(free[3], 27.4, 1e-6), "fillet {fillet}: {free:?}");
        let pieces = divider_fillets_preview(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, fillet);
        let ([lx, ly, _], [hx, hy, _]) = pieces.bounds();
        // From the free end's round (and its flare) to the bend's outside arc.
        assert!(
            hx > 27.95 && hx < 28.01 + fillet && lx < c - 0.2 && ly < -21.5,
            "fillet {fillet}: {:?}",
            pieces.bounds()
        );
        assert!(hy > 0.55 && hy < 0.61 + fillet, "fillet {fillet}: {:?}", pieces.bounds());
    }
}

/// The finger scoop's radius in a bin `u` units tall, and how far out from its wall's face it
/// reaches `h` mm above the cavity floor.
fn scoop_reach(u: u32, h: f64) -> f64 {
    let r = gridplanner_core::SCOOP_R.min(0.75 * (inside_top(u) - CAVITY_FLOOR));
    if h >= r { 0.0 } else { r - (r * r - (r - h) * (r - h)).sqrt() }
}

/// How far out from its wall's face a label tab reaches at height `z` in a bin `u` units tall:
/// 14 mm down to its front edge's bottom, then back along the 45° underside.
fn tab_reach(u: u32, z: f64) -> f64 {
    let under = inside_top(u) - 1.2;
    if z > inside_top(u) {
        0.0
    } else if z >= under {
        gridplanner_core::TAB_DEPTH
    } else {
        (gridplanner_core::TAB_DEPTH - (under - z)).max(0.0)
    }
}

/// The steepest-down normal z of the triangles inside the cavity of a 2 × 2 bin (above the floor,
/// within the walls' faces, below the insides' top); -1 is a flat overhang, -0.707 is 45°.
fn worst_inside_overhang(m: &Mesh, u: u32) -> f64 {
    let face = 42.0 - 0.25 - 1.2 - 0.05;
    let mut worst: f64 = 0.0;
    for t in &m.tri {
        let [a, b, c] = t.map(|i| m.pos[i]);
        let cen = [0, 1, 2].map(|j| (a[j] + b[j] + c[j]) / 3.0);
        if cen[2] < CAVITY_FLOOR + 0.05 || cen[2] > inside_top(u) - 0.01 || cen[0].abs() > face || cen[1].abs() > face {
            continue;
        }
        let p = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let q = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // Slivers from the booleans have no meaningful normal.
        if l < 0.02 {
            continue;
        }
        worst = worst.min(n[2] / l);
    }
    worst
}

#[test]
fn overlapping_scoops_join_on_a_wall_and_run_round_a_corner() {
    // Two scoops overlapping along the front wall build exactly like one across it; one up the
    // left wall meets it in the corner, the two quarter-rounds mitring along the diagonal.
    let fp = rect(2, 2);
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    let face = 42.0 - 0.25 - 1.2;
    let straight = [EdgeProfile::Straight; 4];
    for f in [0.0, Print::FILLET, 2.5] {
        for u in [3, 4, 6] {
            let mut two = Inside::default();
            two.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 50.0)).unwrap();
            two.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 30.0, 84.0)).unwrap();
            let mut one = Inside::default();
            one.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
            let name = format!("2x2x{u} fillet {f}");
            let a = bin_filleted(2, 2, u, [0.0; 4], &straight, &[], &two, f);
            let b = bin_filleted(2, 2, u, [0.0; 4], &straight, &[], &one, f);
            let (ca, cb) = (assert_watertight(&name, &a), check(&b));
            assert!(close(ca.volume_mm3, cb.volume_mm3, 1e-6 * cb.volume_mm3), "{name}: {ca:?} vs {cb:?}");
            assert_eq!(ca.triangles, cb.triangles, "{name}: built as one scoop");

            let mut corner = two.clone();
            corner.add_item(&fp, ItemKind::Scoop, it(Facing::Right, 0.0, 0.0, 84.0)).unwrap();
            let m = bin_filleted(2, 2, u, [0.0; 4], &straight, &[], &corner, f);
            let c = assert_watertight(&format!("{name} corner"), &m);
            assert!(c.volume_mm3 > ca.volume_mm3 + 100.0, "{name}: the left scoop adds material");
            for h in [1.0, 3.0] {
                let (z, reach) = (CAVITY_FLOOR + h, scoop_reach(u, h));
                // Past the front scoop's reach, the left scoop alone: from the left wall to its reach.
                let row = section(&m, z, true, -face + reach + 1.5);
                let s = run_at(&row, -41.0).unwrap_or_else(|| panic!("{name} {h}: {row:?}"));
                assert!(close(s[1], -face + reach, 0.12), "{name} {h}: left scoop {row:?}");
                // Inside the front scoop's reach: solid from wall to wall, through the corner.
                let row = section(&m, z, true, -face + reach - 1.0);
                assert_eq!(row.len(), 1, "{name} {h}: one run through the corner {row:?}");
                // Along the diagonal: material just inside the reach, none just past it but the
                // seam's fillet.
                let d = section(&m, z, true, -face + reach - 0.3);
                assert!(d.len() == 1, "{name} {h}: {d:?}");
                let d = section(&m, z, false, -face + reach + 0.3);
                let s = run_at(&d, -41.0).unwrap();
                let seam = if f > 0.0 { f - (f * f - (f - 0.3) * (f - 0.3)).sqrt() } else { 0.0 };
                assert!(s[1] < -face + reach + seam + 0.12, "{name} {h}: the corner isn't filled past the reach {d:?}");
            }
            assert!(worst_inside_overhang(&m, u) >= -(0.5f64.sqrt()) - 1e-3, "{name}: an overhang in the scoops");
        }
    }
}

#[test]
fn a_label_tab_stands_over_a_scoop_and_prints_without_supports() {
    // A tab on the front wall from 10 to 60 mm over a scoop along the whole wall, and another
    // scoop up the left wall under the tab's corner end: the section through the tab is the
    // tab's or the scoop's, whichever reaches farther, at every height; nothing overhangs more
    // than the tab's 45° underside; the lip is a plain bin's.
    let fp = rect(2, 2);
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    let face = 42.0 - 0.25 - 1.2;
    let straight = [EdgeProfile::Straight; 4];
    for f in [0.0, Print::FILLET, 2.5] {
        for u in [3, 4, 5, 6] {
            let mut inside = Inside::default();
            inside.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
            inside.add_item(&fp, ItemKind::Scoop, it(Facing::Right, 0.0, 0.0, 84.0)).unwrap();
            inside.add_item(&fp, ItemKind::Tab, it(Facing::Back, 0.0, 0.0, 60.0)).unwrap();
            let name = format!("2x2x{u} fillet {f}");
            let m = bin_filleted(2, 2, u, [0.0; 4], &straight, &[], &inside, f);
            assert_watertight(&name, &m);
            let plain = bin_filleted(2, 2, u, [0.0; 4], &straight, &[], &Inside::default(), f);
            let floor = CAVITY_FLOOR;
            let mut zs: Vec<f64> =
                (0..12).map(|i| floor + 1.0 + i as f64 * (inside_top(u) - 1.5 - floor) / 11.0).collect();
            zs.push(inside_top(u) - 0.5);
            for z in zs {
                let want = tab_reach(u, z).max(scoop_reach(u, z - floor));
                // Through the tab, and past its free end at 60 mm (x 18) where only the scoop is.
                for (x, want) in [(-10.0, want), (30.0, scoop_reach(u, z - floor))] {
                    // The plain bin's wall there (thicker under the lip, rounded into the floor).
                    let wall = run_at(&section(&plain, z, false, x), -41.0).unwrap()[1] + face;
                    let want = want.max(wall);
                    let col = section(&m, z, false, x);
                    let s = run_at(&col, -41.0).unwrap_or_else(|| panic!("{name} z {z:.2}: {col:?}"));
                    let got = s[1] + face;
                    // Where the tab's underside and the scoop cross, the fillet fills the seam.
                    let near = x < 0.0 && f > 0.0 && (tab_reach(u, z) - scoop_reach(u, z - floor)).abs() < 2.0 * f;
                    let seam = if near { f / 2.0 } else { 0.0 };
                    assert!(
                        got > want - 0.15 && got < want + seam + 0.15,
                        "{name} x {x} z {z:.2}: reaches {got:.3}, want {want:.3}"
                    );
                }
            }
            let worst = worst_inside_overhang(&m, u);
            assert!(worst >= -(0.5f64.sqrt()) - 1e-3, "{name}: an overhang flatter than 45° ({worst:.3})");
            for z in [u as f64 * UNIT + 1.5, u as f64 * UNIT + 4.2] {
                let (a, b) = (slice_area(&m, z), slice_area(&plain, z));
                assert!((a - b).abs() < 1e-6 * b, "{name} lip at {z}: {a} vs {b}");
            }
        }
    }
}

#[test]
fn scoops_on_a_dividers_faces_in_section() {
    // A wall down the middle (x = 0 about the centre) with a scoop on its right face, then one on
    // each: every slice across it is the wall with a quarter-round out from each scooped face, as
    // far as on an outer wall, and nothing on a bare one.
    let fp = rect(2, 2);
    let it = |facing, from, to| WallItem { facing, at: 42.0, from, to };
    for f in [0.0, Print::FILLET, 2.5] {
        for u in [2, 3, 4, 6] {
            let mut wall = Inside::default();
            wall.add(&fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
            let mut one = wall.clone();
            one.add_item(&fp, ItemKind::Scoop, it(Facing::Right, 0.0, 84.0)).unwrap();
            let mut two = one.clone();
            two.add_item(&fp, ItemKind::Scoop, it(Facing::Left, 20.0, 64.0)).unwrap();
            let build = |i: &Inside| bin_filleted(2, 2, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], i, f);
            let (bare, one, two) = (build(&wall), build(&one), build(&two));
            let name = format!("2x2x{u} fillet {f}");
            let r = scoop_r(u);
            for (m, sides) in [(&one, [false, true]), (&two, [true, true])] {
                assert_watertight(&name, m);
                for h in [0.5, 1.0, 2.0, 4.0, 7.0, 10.0, r + 0.5] {
                    let z = CAVITY_FLOOR + h;
                    if z > inside_top(u) - 1.0 {
                        continue;
                    }
                    // Mid-wall, and off the end of the part scoop.
                    for (y, left) in [(0.0, sides[0]), (30.0, false)] {
                        let got = run_at(&section(m, z, true, y), 0.0).unwrap();
                        let was = run_at(&section(&bare, z, true, y), 0.0).unwrap();
                        let reach = |on: bool, was: f64| if on { (0.6 + scoop_reach(u, h)).max(was) } else { was };
                        let want = [-reach(left, -was[0]), reach(sides[1], was[1])];
                        assert!(
                            close(got[0], want[0], 0.12) && close(got[1], want[1], 0.12),
                            "{name} y {y} at {h}: {got:.3?}, want {want:.3?}"
                        );
                    }
                }
                assert!(worst_inside_overhang(m, u) >= -(0.5f64.sqrt()) - 1e-3, "{name}: an overhang");
                for z in [u as f64 * UNIT - 0.5, u as f64 * UNIT + 1.5, u as f64 * UNIT + 4.2] {
                    let (a, b) = (slice_area(m, z), slice_area(&bare, z));
                    assert!((a - b).abs() < 1e-6 * b, "{name}: plain through the lip at {z}: {a} vs {b}");
                }
            }
        }
    }
}

#[test]
fn divider_scoops_meet_others_in_corners_like_outer_ones() {
    // Two dividers crossing at the middle: in the back-right compartment, a scoop along each of
    // them; in the front-left, one along the divider's left face and one up the front wall. In
    // each corner the two run together, solid from wall to wall, and stop at the dividers.
    let fp = rect(2, 2);
    let it = |facing, at, from, to| WallItem { facing, at, from, to };
    let (u, face) = (4, 42.0 - 0.25 - 1.2);
    for f in [0.0, Print::FILLET, 2.5] {
        let mut inside = Inside::default();
        inside.add(&fp, line(Axis::X, 42.0, 0.0, 84.0)).unwrap();
        inside.add(&fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
        let bare = bin_filleted(2, 2, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, f);
        inside.add_item(&fp, ItemKind::Scoop, it(Facing::Right, 42.0, 42.0, 84.0)).unwrap();
        inside.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 42.0, 42.0, 84.0)).unwrap();
        inside.add_item(&fp, ItemKind::Scoop, it(Facing::Left, 42.0, 0.0, 42.0)).unwrap();
        inside.add_item(&fp, ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 42.0)).unwrap();
        let m = bin_filleted(2, 2, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, f);
        assert_watertight(&format!("fillet {f}"), &m);
        for h in [1.0, 3.0] {
            let (z, reach) = (CAVITY_FLOOR + h, scoop_reach(u, h));
            // Past the other's reach, each alone.
            let mid = |x: bool, at: f64, v: f64| run_at(&section(&m, z, x, at), v).unwrap();
            assert!(close(mid(true, 20.0, 0.0)[1], 0.6 + reach, 0.12), "fillet {f} {h}: right of the wall");
            assert!(close(mid(false, 20.0, 0.0)[1], 0.6 + reach, 0.12), "fillet {f} {h}: behind the wall");
            assert!(close(mid(true, -20.0, 0.0)[0], -0.6 - reach, 0.12), "fillet {f} {h}: left of the wall");
            assert!(close(mid(false, -20.0, -face)[1], -face + reach, 0.12), "fillet {f} {h}: the front wall");
            // Within it, solid through the corner to the far wall.
            assert!(mid(true, 0.6 + reach - 0.5, 0.0)[1] > face, "fillet {f} {h}: the dividers' corner");
            let s = mid(true, -face + reach - 0.5, 0.0);
            assert!(s[0] < -face, "fillet {f} {h}: the front wall's corner: {s:?}");
            // The other two compartments are as they were.
            for (x, at, v) in [(true, 20.0, -0.5), (true, -20.0, 0.5)] {
                let (a, b) = (mid(x, at, 0.0), run_at(&section(&bare, z, x, at), 0.0).unwrap());
                let k = if v < 0.0 { 0 } else { 1 };
                assert!(close(a[k], b[k], 0.02), "fillet {f} {h}: a bare face: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn a_tab_stands_over_a_dividers_scoop() {
    // On the wall's right face a scoop all along and a tab over it from the front: each slice through the
    // tab is whichever reaches further, past it the scoop alone.
    let fp = rect(2, 2);
    let it = |from, to| WallItem { facing: Facing::Right, at: 42.0, from, to };
    for f in [0.0, Print::FILLET] {
        for u in [3, 4, 6] {
            let mut inside = Inside::default();
            inside.add(&fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
            inside.add_item(&fp, ItemKind::Scoop, it(0.0, 84.0)).unwrap();
            inside.add_item(&fp, ItemKind::Tab, it(0.0, 60.0)).unwrap();
            let m = bin_filleted(2, 2, u, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, f);
            let name = format!("2x2x{u} fillet {f}");
            assert_watertight(&name, &m);
            let floor = CAVITY_FLOOR;
            for i in 0..12 {
                let z = floor + 1.0 + i as f64 * (inside_top(u) - 1.8 - floor) / 11.0;
                let (tab, scoop) = (tab_reach(u, z), scoop_reach(u, z - floor));
                for (y, want) in [(0.0, tab.max(scoop)), (30.0, scoop)] {
                    let got = run_at(&section(&m, z, true, y), 0.0).unwrap()[1] - 0.6;
                    let seam = if y == 0.0 && f > 0.0 && (tab - scoop).abs() < 2.0 * f { f / 2.0 } else { 0.0 };
                    assert!(
                        got > want - 0.15 && got < want + seam + 0.15,
                        "{name} y {y} z {z:.2}: reaches {got:.3}, want {want:.3}"
                    );
                }
            }
            assert!(worst_inside_overhang(&m, u) >= -(0.5f64.sqrt()) - 1e-3, "{name}: an overhang");
        }
    }
}

#[test]
fn items_in_a_bend_dont_show_through_it() {
    // An L of dividers standing in one space, with a scoop and a tab along each of its inside
    // faces: outside the bend's round it is just as it is without them.
    let fp = rect(2, 2);
    for f in [0.0, 1.0, Print::FILLET, 2.5] {
        let mut inside = Inside::default();
        inside.add(&fp, line(Axis::X, 42.0, 20.0, 60.0)).unwrap();
        inside.add(&fp, line(Axis::Y, 60.0, 0.0, 42.0)).unwrap();
        let build = |i: &Inside| bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], i, f);
        let bare = build(&inside);
        for kind in ItemKind::ALL {
            let mut i = inside.clone();
            i.add_item(&fp, kind, WallItem { facing: Facing::Front, at: 42.0, from: 30.0, to: 60.0 }).unwrap();
            let m = build(&i);
            assert_watertight(&format!("{kind:?} in a bend, fillet {f}"), &m);
            for z in [CAVITY_FLOOR + 2.0, CAVITY_FLOOR + 6.0, inside_top(4) - 0.7] {
                for y in [0.55, 0.3, 0.0, -0.3, -0.6, -1.0, -2.0] {
                    let end = |m: &Mesh| {
                        section(m, z, true, y).iter().map(|s| s[1]).filter(|x| *x < 30.0).fold(0.0, f64::max)
                    };
                    let (a, b) = (end(&m), end(&bare));
                    assert!(a < b + 0.03, "{kind:?} fillet {f} z {z:.1} y {y}: out to {a:.3}, not {b:.3}");
                }
            }
        }
    }
}

#[test]
fn overlapping_scoops_and_tabs_over_scoops_on_floating_sides() {
    // Each floating side gets a scoop along its whole wall and another over half of it, and the
    // first one a tab over them, with dividers running out over the sides, at every fillet
    // radius: watertight, more material than without them, and none under the underside.
    for f in [0.0, Print::FILLET, 2.5] {
        for (name, [gx, gy, u], ext, edges) in floating_cases() {
            if u < INSIDE_MIN_UNITS {
                continue;
            }
            let fp = Footprint::new(gx as i32, gy as i32, ext, &[]);
            let mut inside = Inside::default();
            inside.dividers.push(line(Axis::X, 20.0, 0.0, fp.span[0]));
            inside.dividers.push(line(Axis::Y, 25.0, 0.0, fp.span[1]));
            let plain = inside.clone();
            let mut spots = Vec::new();
            let mut tab = true;
            for k in 0..4 {
                if ext[k] <= 0.0 || !edges[k].is_floating() {
                    continue;
                }
                let facing = [Facing::Right, Facing::Back, Facing::Left, Facing::Front][k];
                let run = inside.walls(&fp).into_iter().find(|r| r.outer && r.facing == facing).unwrap();
                let whole = WallItem { facing, at: run.at, from: run.from, to: run.to };
                let half = WallItem { to: (run.from + run.to) / 2.0 + 5.0, ..whole };
                for (kind, it) in [(ItemKind::Scoop, whole), (ItemKind::Scoop, half)] {
                    inside.add_item(&fp, kind, it).unwrap_or_else(|e| panic!("{name} {kind:?} {it:?}: {e:?}"));
                }
                if tab {
                    inside.add_item(&fp, ItemKind::Tab, whole).unwrap_or_else(|e| panic!("{name} tab: {e:?}"));
                    tab = false;
                }
                let shift =
                    if k.is_multiple_of(2) { -(gy as f64) * 21.0 - ext[1] } else { -(gx as f64) * 21.0 - ext[0] };
                for t in [0.25, 0.5, 0.75] {
                    spots.push((k, run.from + t * (run.to - run.from) + shift));
                }
            }
            let name = format!("{name} fillet {f}");
            let m = bin_filleted(gx, gy, u, ext, &edges, &[], &inside, f);
            let c = assert_watertight(&name, &m);
            let without = check(&bin_filleted(gx, gy, u, ext, &edges, &[], &plain, f)).volume_mm3;
            assert!(c.volume_mm3 > without + 1.0, "{name}: {} vs {without}", c.volume_mm3);
            for (k, at) in spots {
                assert_above_underside(&name, &m, gx, gy, u, ext, edges[k], k, at, f);
            }
        }
    }
}

/// A 60 × 20 mm tool with a 10 × 6 loop through it, as Tracefinity's tool.svg draws one.
const TOOL_SVG: &str = r#"<svg width="62mm" height="22mm" viewBox="0 0 62 22">
  <polygon fill="black" points="1,1 61,1 61,21 1,21"/><polygon fill="white" points="40,8 50,8 50,14 40,14"/></svg>"#;

/// A 2 × 1 × 4 bin with the tool's pocket in its middle (plan placement: nudged 1.5 mm back so the
/// finger hole on its front clears the wall).
fn pocket_bin(depth: f64) -> (Inside, Mesh) {
    let mut plan = Plan::new(Drawer::default());
    let id = plan.add(0, 0, 2, 1, 4, 0);
    let mut p = Pocket::from_svg("tool", TOOL_SVG, [0.0, 0.0]).unwrap();
    p.depth = depth;
    plan.add_pocket(id, p);
    let inside = plan.bin(id).unwrap().inside.clone();
    let m = bin_filleted(2, 1, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, Print::FILLET);
    (inside, m)
}

fn same(a: &[[f64; 2]], b: &[[f64; 2]], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| close(p[0], q[0], tol) && close(p[1], q[1], tol))
}

#[test]
fn pockets_are_cut_into_a_solid_fill_with_a_deeper_finger_hole_in_section() {
    let (inside, m) = pocket_bin(12.0);
    let c = assert_watertight("pocket bin", &m);
    assert_eq!(c.euler, 2, "one solid, no through holes");
    let p = &inside.pockets[0];
    assert_eq!(p.pos, [42.0, 22.5]);
    let [top, floor, finger] = p.levels(4);
    assert_eq!([top, floor, finger], [27.0, 15.0, 12.0]);
    // In the mesh's terms (centred on the cells) the tool spans x -30..30 and y -8.5..11.5, so its
    // cut with 0.5 mm clearance spans x -30.5..30.5, y -9..12; the loop's island x 9.5..18.5, y
    // -1..4; the finger hole is a 20 mm circle centred on the cut's front edge at (0, -9).
    let (outer_x, outer_y) = (41.75, 20.75);
    let tol = 0.05;

    // In the pocket, through the tool's middle line and the island: fill, cut, island, cut, fill.
    let s = section(&m, 20.0, true, 1.5);
    assert!(same(&s, &[[-outer_x, -30.5], [9.5, 18.5], [30.5, outer_x]], tol), "{s:?}");
    // Across the tool, clear of the finger hole: the cut spans its width and clearance.
    let s = section(&m, 20.0, false, -20.0);
    assert!(same(&s, &[[-outer_y, -9.0], [12.0, outer_y]], tol), "{s:?}");
    // Across the finger hole, in the pocket: the hole reaches 10 mm past the cut's front edge.
    let s = section(&m, 20.0, false, 0.0);
    assert!(same(&s, &[[-outer_y, -19.0], [12.0, outer_y]], tol), "{s:?}");

    // Below the pocket's floor, only the finger hole goes on down, 3 mm further.
    let s = section(&m, (floor + finger) / 2.0, false, 0.0);
    assert!(same(&s, &[[-outer_y, -19.0], [1.0, outer_y]], tol), "{s:?}");
    let s = section(&m, (floor + finger) / 2.0, false, -20.0);
    assert!(same(&s, &[[-outer_y, outer_y]], tol), "under the pocket is solid: {s:?}");
    // Below the finger hole it's all solid.
    let s = section(&m, finger - 0.5, false, 0.0);
    assert!(same(&s, &[[-outer_y, outer_y]], tol), "{s:?}");

    // Above the fill, the bin's own cavity: just the walls (thickening under the lip).
    let s = section(&m, top + 0.5, true, 1.5);
    assert!(s.len() == 2 && s[0][1] < -outer_x + 3.0 && s[1][0] > outer_x - 3.0, "{s:?}");
}

#[test]
fn deep_pockets_and_their_finger_holes_stop_at_the_bins_floor() {
    let (inside, m) = pocket_bin(30.0);
    assert_watertight("deep pocket bin", &m);
    let [_, floor, finger] = inside.pockets[0].levels(4);
    assert!(floor == POCKET_FLOOR && finger == POCKET_FLOOR);
    assert!(close(POCKET_FLOOR, CAVITY_FLOOR, 1e-9), "core and geom agree on the floor");
    // Just above the floor (and its fillet into the walls), the pocket and its finger hole are
    // open…
    let s = section(&m, CAVITY_FLOOR + Print::FILLET + 0.1, false, 0.0);
    assert!(same(&s, &[[-20.75, -19.0], [12.0, 20.75]], 0.05), "{s:?}");
    // …and just below, the floor is whole.
    let s = section(&m, CAVITY_FLOOR - 0.3, false, 0.0);
    assert_eq!(s.len(), 1, "{s:?}");

    // Mid-depth, a finger hole goes FINGER_EXTRA deeper than the pocket only where the floor
    // allows: here 1.55 mm.
    let (inside, m) = pocket_bin(19.5);
    let [_, floor, finger] = inside.pockets[0].levels(4);
    assert!(close(floor - finger, 1.55, 1e-9));
    // (Its edges are in its floor's fillet here, small enough to leave room for its rim's round.)
    let s = section(&m, finger + 0.3, false, 0.0);
    assert!(s.len() == 2 && s[0][1] < -18.5 && s[1][0] > 0.5 && s[1][0] < 1.0 && close(s[1][1], 20.75, 0.05), "{s:?}");
}

#[test]
fn pockets_never_cut_the_walls_or_a_floating_sides_underside() {
    // Pushed against the front wall (not fitting): the wall stays whole.
    let mut plan = Plan::new(Drawer::default());
    let id = plan.add(0, 0, 2, 1, 4, 0);
    plan.add_pocket(id, Pocket::from_svg("tool", TOOL_SVG, [0.0, 0.0]).unwrap());
    let mut inside = plan.bin(id).unwrap().inside.clone();
    inside.pockets[0].pos[1] = 8.0;
    assert!(!inside.pockets[0].fits(&plan.footprint(plan.bin(id).unwrap())));
    let m = bin_filleted(2, 1, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &inside, Print::FILLET);
    assert_watertight("pocket against the wall", &m);
    let s = section(&m, 20.0, false, 0.0);
    assert!(close(s[0][0], -20.75, 0.05) && s[0][1] >= -20.75 + 1.2 - 0.05, "{s:?}");

    // Over a chamfered extension the floor rises; a deep pocket there stops at it.
    let ext = [0.0, 0.0, 20.0, 0.0];
    let edges =
        [EdgeProfile::Straight, EdgeProfile::Straight, EdgeProfile::Chamfer { angle: 45.0 }, EdgeProfile::Straight];
    let mut inside = Inside::default();
    let mut p = Pocket::from_svg("tool", TOOL_SVG, [0.0, 0.0]).unwrap();
    p.depth = 40.0;
    p.pos = [62.0 - 30.0 + 10.0, 22.5];
    inside.pockets.push(p);
    let m = bin_filleted(2, 1, 4, ext, &edges, &[], &inside, Print::FILLET);
    let c = assert_watertight("pocket over a floating side", &m);
    assert_eq!(c.euler, 2);
}

/// A traced combination wrench (curves, a jaw notch, a ring with an island) in the bin the app
/// makes for it, two finger holes: a clean solid that seats like any bin.
#[test]
fn a_traced_wrench_pocket_is_a_clean_solid() {
    let svg = include_str!("../../app/scenes/combination-wrench.svg");
    let mut plan = Plan::new(Drawer::default());
    let p = Pocket::from_svg("wrench", svg, [0.0, 0.0]).unwrap();
    let [w, d, h, turns] = plan.pocket_bin_size(&p);
    assert_eq!([w, d, h, turns], [4, 1, 4, 0]);
    let id = plan.add(0, 0, w as i32, d as i32, h, 0);
    let i = plan.add_pocket(id, p).unwrap();
    plan.edit_inside(id, |inside, _| {
        let q = &mut inside.pockets[i];
        let at = q.fingers[0].at + 0.5;
        q.fingers.push(FingerHole { at, d: FINGER_D });
    });
    let b = plan.bin(id).unwrap();
    assert!(b.inside.pockets[0].fits(&plan.footprint(b)));
    let m = bin_filleted(4, 1, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &b.inside, Print::FILLET);
    let c = assert_watertight("wrench bin", &m);
    assert_eq!(c.euler, 2);
    let [sx, sy, sz] = m.size();
    assert!(close(sx, 4.0 * 42.0 - 0.5, 1e-6) && close(sy, 41.5, 1e-6) && close(sz, 28.0 + LIP, 1e-6));
    // The kit names it for its tool and lists it apart from a plain 4 × 1 × 4.
    plan.add(0, 1, 4, 1, 4, 1);
    let (_, specs) = crate::plates::part_specs(&plan);
    let bins: Vec<(&str, usize)> =
        specs.iter().filter(|p| p.kind == crate::plates::PartKind::Bin).map(|p| (p.name.as_str(), p.count)).collect();
    assert!(bins.contains(&("bin-4x1x4-pocket-wrench", 1)) && bins.contains(&("bin-4x1x4", 1)), "{bins:?}");
    let spec = specs.iter().find(|p| p.name.contains("pocket")).unwrap();
    assert!(spec.detail.contains("pocket for wrench (12 mm deep, 2 finger holes)"), "{}", spec.detail);
    let b = plan.bin(id).unwrap();
    // The island in the ring end stands to the fill's top.
    let ring = b.inside.pockets[0].place([134.0 - 74.5, 0.0]);
    let s = section(&m, 26.0, true, ring[1] - 21.0);
    assert!(s.iter().any(|[a, z]| *a < ring[0] - 84.0 && *z > ring[0] - 84.0), "{s:?}");
}

/// A real Tracefinity export: its tool.svg for the pliers in its own MIT test photo
/// (backend/tests/fixtures/paper-corners/shadowed-pliers.jpg), traced by a self-hosted
/// Tracefinity with its local IS-Net model. One outline about its own origin, and the hole
/// between the handles as a white ring.
#[test]
fn a_real_tracefinity_tool_svg_becomes_a_pocket_where_it_was_placed() {
    let svg = include_str!("../../core/tests/fixtures/tracefinity-pliers.svg");
    let p = Pocket::from_svg("pliers", svg, [0.0, 0.0]).unwrap();
    let [w, h] = p.size();
    assert!(close(w, 60.14, 0.01) && close(h, 196.97, 0.01), "{w} × {h}");
    assert_eq!(p.rings.len(), 2, "outline and the gap between the handles");
    let mut plan = Plan::new(Drawer { width: 400.0, depth: 300.0, ..Drawer::default() });
    let [gw, gd, gh, turns] = plan.pocket_bin_size(&p);
    assert_eq!([gw, gd, gh, turns], [2, 5, 4, 0]);
    let id = plan.add(0, 0, gw as i32, gd as i32, gh, 0);
    plan.add_pocket(id, p);
    let b = plan.bin(id).unwrap();
    let q = &b.inside.pockets[0];
    assert!(q.fits(&plan.footprint(b)));
    let m = bin_filleted(gw, gd, gh, [0.0; 4], &[EdgeProfile::Straight; 4], &[], &b.inside, Print::FILLET);
    let c = assert_watertight("pliers bin", &m);
    assert_eq!(c.euler, 2);
    // Positioned as placed: the bin is centred on its cells, the pocket's middle at q.pos from
    // the front-left grid corner, so a section across its middle is cut from the outline's left
    // edge less the clearance to its right edge plus the clearance.
    let mid = [q.pos[0] - 42.0, q.pos[1] - 105.0];
    let [top, floor, _] = q.levels(gh);
    let s = section(&m, (top + floor) / 2.0, true, mid[1]);
    let gap = s.windows(2).map(|w| [w[0][1], w[1][0]]).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).unwrap();
    // The outline's own extent along this line, grown by the clearance.
    let ring: Vec<[f64; 2]> = q.rings[0].iter().map(|&pt| q.place(pt)).collect();
    let n = ring.len();
    let mut xs: Vec<f64> = (0..n)
        .filter_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let y = mid[1] + 105.0;
            ((a[1] - y) * (b[1] - y) < 0.0).then(|| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) - 42.0)
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    let (x0, x1) = (xs[0] - q.clearance, xs[xs.len() - 1] + q.clearance);
    assert!(close(gap[0], x0, 0.1) && close(gap[1], x1, 0.1), "cut {gap:?}, outline {x0}..{x1}");
    // The floor under the pocket keeps the bin's floor: solid just below it.
    let s = section(&m, CAVITY_FLOOR - 0.3, true, mid[1]);
    assert_eq!(s.len(), 1, "{s:?}");
}
