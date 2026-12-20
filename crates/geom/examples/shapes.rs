//! Writes a few shaped bins as STL for a slicer check: `cargo run --example shapes -- <dir>`.

use gridplanner_core::{Axis, Divider, Inside};
use gridplanner_geom::bin_shape_with;

/// Name, box width and depth, height, extensions, off cells, insides.
type Part = (&'static str, u32, u32, u32, [f64; 4], Vec<[i32; 2]>, Inside);

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    let fancy = Inside { label: true, scoop: true, ..Inside::default() };
    let u_inside =
        Inside { dividers: vec![line(Axis::Y, 21.0, 0.0, 84.0), line(Axis::X, 21.0, 0.0, 126.0)], ..fancy.clone() };
    let parts: [Part; 5] = [
        ("bin-2x2x3-L", 2, 2, 3, [0.0; 4], vec![[1, 1]], Inside::default()),
        ("bin-2x2x4-L-tab-scoop", 2, 2, 4, [0.0; 4], vec![[1, 1]], fancy.clone()),
        ("bin-3x2x4-U-2div-tab-scoop", 3, 2, 4, [0.0; 4], vec![[1, 1]], u_inside),
        ("bin-3x2x3-Z", 3, 2, 3, [0.0; 4], vec![[0, 0], [2, 1]], fancy),
        ("bin-3x2x3-r9-b26-Z", 3, 2, 3, [0.0, 0.0, 9.0, 26.0], vec![[0, 0], [2, 1]], Inside::default()),
    ];
    for (name, w, d, h, ext, off, inside) in parts {
        let m = bin_shape_with(w, d, h, ext, &off, &inside);
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).expect("write");
        println!("{name}: {} triangles", m.tri.len());
    }
}
