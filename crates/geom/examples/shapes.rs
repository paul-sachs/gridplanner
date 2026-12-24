//! Writes a few shaped bins, and bins with tabs and scoops placed around their walls, as STL for a
//! slicer check: `cargo run --example shapes -- <dir>`.

use gridplanner_core::{Axis, Divider, Facing, Footprint, Inside, ItemKind, WallItem};
use gridplanner_geom::bin_shape_with;

/// Name, box width and depth, height, extensions, off cells, and the insides for its footprint.
type Part = (&'static str, u32, u32, u32, [f64; 4], Vec<[i32; 2]>, fn(&Footprint) -> Inside);

fn line(axis: Axis, at: f64, from: f64, to: f64) -> Divider {
    Divider { axis, at, from, to }
}

fn fancy(fp: &Footprint) -> Inside {
    Inside::default().with_classic(fp, true, true)
}

fn u_inside(fp: &Footprint) -> Inside {
    let i =
        Inside { dividers: vec![line(Axis::Y, 21.0, 0.0, 84.0), line(Axis::X, 21.0, 0.0, 126.0)], ..Inside::default() };
    i.with_classic(fp, true, true)
}

/// A 2 × 2 with a wall down the middle: a tab in each back compartment, one on the wall's right
/// face, a scoop on the front left and one on the right wall.
fn anywhere(fp: &Footprint) -> Inside {
    let mut i = Inside::default();
    i.add(fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    for (k, w) in [
        (ItemKind::Tab, it(Facing::Front, 84.0, 0.0, 42.0)),
        (ItemKind::Tab, it(Facing::Front, 84.0, 42.0, 70.0)),
        (ItemKind::Tab, it(Facing::Right, 42.0, 10.0, 50.0)),
        (ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 42.0)),
        (ItemKind::Scoop, it(Facing::Left, 84.0, 20.0, 60.0)),
    ] {
        i.add_item(fp, k, w).unwrap();
    }
    i
}

/// The L with a tab on the short back wall by the notch, a scoop on its right wall and one on
/// its left wall.
fn l_anywhere(fp: &Footprint) -> Inside {
    let mut i = Inside::default();
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    i.add_item(fp, ItemKind::Tab, it(Facing::Front, 42.0, 42.0, 84.0)).unwrap();
    i.add_item(fp, ItemKind::Scoop, it(Facing::Right, 0.0, 20.0, 84.0)).unwrap();
    i.add_item(fp, ItemKind::Scoop, it(Facing::Left, 84.0, 0.0, 20.0)).unwrap();
    i
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let plain: fn(&Footprint) -> Inside = |_| Inside::default();
    let parts: [Part; 7] = [
        ("bin-2x2x3-L", 2, 2, 3, [0.0; 4], vec![[1, 1]], plain),
        ("bin-2x2x4-L-tab-scoop", 2, 2, 4, [0.0; 4], vec![[1, 1]], fancy),
        ("bin-3x2x4-U-2div-tab-scoop", 3, 2, 4, [0.0; 4], vec![[1, 1]], u_inside),
        ("bin-3x2x3-Z", 3, 2, 3, [0.0; 4], vec![[0, 0], [2, 1]], fancy),
        ("bin-3x2x3-r9-b26-Z", 3, 2, 3, [0.0, 0.0, 9.0, 26.0], vec![[0, 0], [2, 1]], plain),
        ("bin-2x2x4-1div-3tab-2scoop", 2, 2, 4, [0.0; 4], vec![], anywhere),
        ("bin-2x2x3-L-tab-2scoop", 2, 2, 3, [0.0; 4], vec![[1, 1]], l_anywhere),
    ];
    for (name, w, d, h, ext, off, inside) in parts {
        let fp = Footprint::new(w as i32, d as i32, ext, &off);
        let m = bin_shape_with(w, d, h, ext, &off, &inside(&fp));
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).expect("write");
        println!("{name}: {} triangles", m.tri.len());
    }
}
