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
fn crc32_matches_the_standard_check_value() {
    assert_eq!(crate::zip::crc(b"123456789"), 0xCBF4_3926);
}

fn line(axis: Axis, at: f64, from: f64, to: f64) -> Divider {
    Divider { axis, at, from, to }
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
        label: true,
        scoop: true,
    };
    vec![
        ("1x1x3 quarters", [1, 1, 3], quarters.clone()),
        ("1x1x2 tab", [1, 1, 2], Inside { label: true, ..Inside::default() }),
        ("2x1x3 scoop", [2, 1, 3], Inside { scoop: true, ..Inside::default() }),
        ("3x2x6 all", [3, 2, 6], mixed),
        ("2x2x4 tab+scoop+quarters", [2, 2, 4], Inside { label: true, scoop: true, ..quarters }),
    ]
}

#[test]
fn bins_with_dividers_tabs_and_scoops_are_watertight() {
    for (name, [gx, gy, u], inside) in inside_cases() {
        let plain = bin(gx, gy, u);
        let m = bin_with(gx, gy, u, &inside);
        let c = assert_watertight(name, &m);
        if !inside.label {
            assert_eq!(c.euler, 2, "{name}: one solid without handles");
        }
        assert_eq!(m.size(), plain.size(), "{name}: insides stay inside the outline");
        let added = c.volume_mm3 - check(&plain).volume_mm3;
        assert!(added > 50.0, "{name} gained {added} mm³");
        // Each divider adds about its own volume (less where it crosses another or the tab).
        let walls: f64 =
            divider_boxes(gx, gy, u, &inside).iter().map(|b| (b[3] - b[0]) * (b[4] - b[1]) * (b[5] - b[2])).sum();
        if !inside.label && !inside.scoop {
            assert!(added < walls && added > 0.85 * walls, "{name}: added {added:.0}, walls {walls:.0}");
        }
    }
    // A 1u bin has no room: it is built plain.
    let tiny = Inside { label: true, scoop: true, dividers: vec![line(Axis::X, 21.0, 0.0, 42.0)], ..Inside::default() };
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
    let quarters = |inside: &mut Inside, span: [f64; 2]| {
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
        i.label = true;
        i.scoop = true;
    });
    plan.edit_inside(ids[4], |i, s| {
        i.add(s, line(Axis::Y, 10.5, 0.0, 42.0)).unwrap();
        i.add(s, line(Axis::Y, 31.5, 0.0, 42.0)).unwrap();
        i.label = true;
        i.scoop = true;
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
