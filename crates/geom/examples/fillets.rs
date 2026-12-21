//! Writes bins with filleted inside corners as STL for a slicer check, with each one's triangle
//! count, build time and watertightness against square corners:
//! `cargo run --release --example fillets -- <dir>`.

use std::time::Instant;

use gridplanner_core::{Axis, Divider, EdgeProfile, Footprint, Inside, Print};
use gridplanner_geom::{bin_filleted, check};

/// Name, box width and depth, height, extensions, off cells, insides.
type Part = (&'static str, u32, u32, u32, [f64; 4], [EdgeProfile; 4], Vec<[i32; 2]>, Inside);

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    let grid = Inside {
        dividers: vec![line(Axis::X, 42.0, 0.0, 84.0), line(Axis::Y, 42.0, 0.0, 84.0), line(Axis::Y, 21.0, 42.0, 84.0)],
        ..Inside::default()
    };
    let rows = Inside {
        dividers: (1..6)
            .map(|i| line(Axis::Y, i as f64 * 21.0, 0.0, 42.0))
            .chain([line(Axis::X, 21.0, 0.0, 42.0)])
            .collect(),
        ..Inside::default()
    };
    let l_inside =
        Inside { dividers: vec![line(Axis::Y, 21.0, 0.0, 84.0), line(Axis::X, 21.0, 0.0, 84.0)], ..Inside::default() };
    let u_inside =
        Inside { dividers: vec![line(Axis::Y, 21.0, 0.0, 84.0), line(Axis::X, 21.0, 0.0, 126.0)], ..Inside::default() };
    let st = EdgeProfile::Straight;
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    let floating =
        Inside { dividers: vec![line(Axis::X, 20.0, 0.0, 51.0), line(Axis::Y, 25.0, 0.0, 68.0)], ..Inside::default() };
    let parts: [Part; 7] = [
        ("bin-2x2x6-3div-tab-scoop", 2, 2, 6, [0.0; 4], [st; 4], vec![], grid),
        ("bin-3x1x4-6div", 3, 1, 4, [0.0; 4], [st; 4], vec![], rows),
        ("bin-2x2x3-L", 2, 2, 3, [0.0; 4], [st; 4], vec![[1, 1]], Inside::default()),
        ("bin-2x2x4-L-2div", 2, 2, 4, [0.0; 4], [st; 4], vec![[1, 1]], l_inside),
        ("bin-3x2x4-U-2div-tab-scoop", 3, 2, 4, [0.0; 4], [st; 4], vec![[1, 1]], u_inside),
        ("bin-2x1x3-r9", 2, 1, 3, [0.0, 0.0, 9.0, 0.0], [st; 4], vec![], Inside::default()),
        ("bin-1x1x6-r9c45-b26c45-2div-tab-scoop", 1, 1, 6, [0.0, 0.0, 9.0, 26.0], [st, st, c45, c45], vec![], floating),
    ];
    for (name, w, d, h, ext, edges, off, inside) in parts {
        let classic = name.ends_with("tab-scoop");
        let inside = inside.with_classic(&Footprint::new(w as i32, d as i32, ext, &off), classic, classic);
        let t = Instant::now();
        let square = bin_filleted(w, d, h, ext, &edges, &off, &inside, 0.0);
        let ms0 = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let m = bin_filleted(w, d, h, ext, &edges, &off, &inside, Print::FILLET);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let c = check(&m);
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).expect("write");
        println!(
            "{name}: {} triangles ({} square), {ms:.0} ms ({ms0:.0} ms square), watertight {}, {:.0} mm³",
            m.tri.len(),
            square.tri.len(),
            c.watertight(),
            c.volume_mm3
        );
    }
}
