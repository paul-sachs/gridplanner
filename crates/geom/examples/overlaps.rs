//! Writes bins with overlapping scoops and label tabs over scoops as STL for a slicer check:
//! `cargo run --release --example overlaps -- <dir>`.

use gridplanner_core::{EdgeProfile, Facing, Footprint, Inside, ItemKind, Print, WallItem};
use gridplanner_geom::{bin_filleted, check};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    let st = EdgeProfile::Straight;
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    // (name, w, d, h, ext, edges, items)
    type Items = Vec<(ItemKind, WallItem)>;
    let corner: Items = vec![
        (ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 50.0)),
        (ItemKind::Scoop, it(Facing::Back, 0.0, 30.0, 84.0)),
        (ItemKind::Scoop, it(Facing::Right, 0.0, 0.0, 84.0)),
        (ItemKind::Tab, it(Facing::Back, 0.0, 10.0, 60.0)),
        (ItemKind::Tab, it(Facing::Front, 84.0, 0.0, 84.0)),
    ];
    let short: Items =
        vec![(ItemKind::Scoop, it(Facing::Back, 0.0, 0.0, 42.0)), (ItemKind::Tab, it(Facing::Back, 0.0, 0.0, 42.0))];
    let floating: Items = vec![
        (ItemKind::Scoop, it(Facing::Left, 51.0, 0.0, 68.0)),
        (ItemKind::Scoop, it(Facing::Front, 68.0, 0.0, 51.0)),
        (ItemKind::Scoop, it(Facing::Front, 68.0, 10.0, 40.0)),
        (ItemKind::Tab, it(Facing::Left, 51.0, 0.0, 68.0)),
    ];
    let parts = [
        ("bin-2x2x6-corner-scoops-tab-over", 2, 2, 6, [0.0; 4], [st; 4], corner.clone()),
        ("bin-2x2x4-corner-scoops-tab-over", 2, 2, 4, [0.0; 4], [st; 4], corner),
        ("bin-1x1x3-tab-over-scoop", 1, 1, 3, [0.0; 4], [st; 4], short),
        ("bin-1x1x6-r9c45-b26c45-scoops-tab-over", 1, 1, 6, [0.0, 0.0, 9.0, 26.0], [st, st, c45, c45], floating),
    ];
    for (name, w, d, h, ext, edges, items) in parts {
        let fp = Footprint::new(w as i32, d as i32, ext, &[]);
        let mut inside = Inside::default();
        for (kind, item) in items {
            inside.add_item(&fp, kind, item).unwrap_or_else(|e| panic!("{name} {kind:?} {item:?}: {e:?}"));
        }
        let m = bin_filleted(w, d, h, ext, &edges, &[], &inside, Print::FILLET);
        let c = check(&m);
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).expect("write");
        println!("{name}: {} triangles, watertight {}, {:.0} mm³", m.tri.len(), c.watertight(), c.volume_mm3);
    }
}
