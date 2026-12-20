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
    let (_, l) = layout(200.0, 150.0, Printer::BambuLarge);
    assert_eq!(l.pieces.len(), 1);
    let m = piece(&l.grid, &l.pieces[0]);
    let c = assert_watertight("plate", &m);
    let [w, d, h] = m.size();
    assert!(close(w, 199.5, 1e-6) && close(d, 149.5, 1e-6), "{w} × {d}");
    assert!(close(h, BASEPLATE_H, 1e-6));
    // 4 × 3 openings are holes through one body (the padding trough is a pocket): genus 12.
    assert_eq!(c.euler, 2 - 2 * 12, "{c:?}");
}

#[test]
fn split_pieces_are_watertight_and_interlock() {
    let (_, l) = layout(400.0, 300.0, Printer::A1Mini);
    assert!(l.pieces.len() >= 4, "{}", l.pieces.len());
    let meshes: Vec<Mesh> = l.pieces.iter().map(|p| piece(&l.grid, p)).collect();
    for (p, m) in l.pieces.iter().zip(&meshes) {
        assert_watertight(&p.name(), m);
        let (lo, hi) = m.bounds();
        let [px, py] = p.print_size();
        assert!(
            close(hi[0] - lo[0], px, 1e-6) && close(hi[1] - lo[1], py, 1e-6),
            "{} {:?} vs {:?}",
            p.name(),
            (lo, hi),
            p.print_size()
        );
        assert!(close(lo[2], 0.0, 1e-9) && close(hi[2], BASEPLATE_H, 1e-6));
    }
    // Knobs of one piece don't collide with its neighbour: their volumes add up to the union's.
    let a = &l.pieces[0];
    let b_idx = l.pieces.iter().position(|p| p.index == [1, 0]).unwrap();
    let joined = boolmesh::prelude::compute_boolean(
        &crate::shape::solid(&meshes[0]),
        &crate::shape::solid(&meshes[b_idx]),
        boolmesh::prelude::OpType::Intersect,
    );
    let overlap = match joined {
        Ok(m) => check(&crate::shape::mesh(&m)).volume_mm3,
        Err(e) if e.contains("empty") => 0.0,
        Err(e) => panic!("{e}"),
    };
    assert!(overlap.abs() < 1e-3, "pieces overlap by {overlap} mm³");
    // The knob sits in the socket: the male piece reaches 10 mm past the seam into the female.
    assert_eq!(a.edges[2], Edge::Seam(Seam::Male));
    let (_, hi) = meshes[0].bounds();
    assert!(close(hi[0], a.rect[2] + KNOB_REACH, 1e-6));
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
    assert_eq!(names.iter().filter(|n| n.starts_with("baseplate-")).count(), k.layout.pieces.len());
    let list = k.parts_list();
    assert!(list.contains("2 × bin-2x1x3.stl"), "{list}");
    assert!(list.contains("Warnings"), "the 1x1x6 overhangs a 2x1 bin: {list}");
    // STL headers count their triangles.
    for (name, bytes) in &k.files[1..] {
        let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        assert_eq!(bytes.len(), 84 + 50 * n, "{name}");
    }
    let z = k.zip();
    assert_eq!(&z[..4], b"PK\x03\x04");
    let eocd = &z[z.len() - 22..];
    assert_eq!(&eocd[..4], b"PK\x05\x06");
    assert_eq!(u16::from_le_bytes([eocd[10], eocd[11]]) as usize, k.files.len());
}

#[test]
fn crc32_matches_the_standard_check_value() {
    assert_eq!(crate::zip::crc(b"123456789"), 0xCBF4_3926);
}
