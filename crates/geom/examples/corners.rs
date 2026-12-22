//! Writes bins whose outer corners and divider bends and ends are rounded as STL for a slicer
//! check, with each one's triangle count and watertightness:
//! `cargo run --release --example corners -- <dir>`.

use gridplanner_core::{Axis, Divider, EdgeProfile, Footprint, Inside, Print};
use gridplanner_geom::{bin_filleted, check};

/// Name, box width and depth, height, extensions, edges, off cells, insides, fillet.
type Part = (&'static str, u32, u32, u32, [f64; 4], [EdgeProfile; 4], Vec<[i32; 2]>, Inside, f64);

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    // An L in the front-left compartment, a T off it to the back, and a wall standing free.
    let walls = Inside {
        dividers: vec![
            line(Axis::X, 42.0, 0.0, 42.0),
            line(Axis::Y, 42.0, 0.0, 42.0),
            line(Axis::Y, 21.0, 42.0, 84.0),
            line(Axis::X, 21.0, 52.0, 74.0),
        ],
        ..Inside::default()
    };
    let floating =
        Inside { dividers: vec![line(Axis::X, 20.0, 0.0, 51.0), line(Axis::Y, 25.0, 0.0, 68.0)], ..Inside::default() };
    let st = EdgeProfile::Straight;
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    let f = Print::FILLET;
    let parts: [Part; 8] = [
        ("bin-2x2x3", 2, 2, 3, [0.0; 4], [st; 4], vec![], Inside::default(), f),
        ("bin-2x2x5-4div-tab-scoop", 2, 2, 5, [0.0; 4], [st; 4], vec![], walls.clone(), f),
        ("bin-2x2x5-4div-square", 2, 2, 5, [0.0; 4], [st; 4], vec![], walls, 0.0),
        ("bin-2x1x3-r9c45", 2, 1, 3, [0.0, 0.0, 9.0, 0.0], [st, st, c45, st], vec![], Inside::default(), f),
        ("bin-1x2x5-r9-b26c45", 1, 2, 5, [0.0, 0.0, 9.0, 26.0], [st, st, st, c45], vec![], Inside::default(), f),
        (
            "bin-1x1x6-r9c45-b26c45-2div-tab-scoop",
            1,
            1,
            6,
            [0.0, 0.0, 9.0, 26.0],
            [st, st, c45, c45],
            vec![],
            floating,
            f,
        ),
        (
            "bin-1x1x6-b26v10",
            1,
            1,
            6,
            [0.0, 0.0, 0.0, 26.0],
            [st, st, st, EdgeProfile::Cove { radius: 10.0 }],
            vec![],
            Inside::default(),
            f,
        ),
        ("bin-2x2x4-L-r9c45", 2, 2, 4, [0.0, 0.0, 9.0, 0.0], [st, st, c45, st], vec![[1, 1]], Inside::default(), f),
    ];
    for (name, w, d, h, ext, edges, off, inside, fillet) in parts {
        let classic = name.ends_with("tab-scoop");
        let inside = inside.with_classic(&Footprint::new(w as i32, d as i32, ext, &off), classic, classic);
        let m = bin_filleted(w, d, h, ext, &edges, &off, &inside, fillet);
        let c = check(&m);
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).expect("write");
        let s = m.size();
        println!(
            "{name}: {} triangles, watertight {}, {:.0} mm³, {:.2} × {:.2} × {:.2} mm",
            m.tri.len(),
            c.watertight(),
            c.volume_mm3,
            s[0],
            s[1],
            s[2]
        );
    }
}
