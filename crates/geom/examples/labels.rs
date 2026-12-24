//! Writes bins with text on their label tabs as STLs, and prints how they came out:
//! `cargo run --release -p gridplanner-geom --example labels -- <dir>`

use std::time::Instant;

use gridplanner_core::{
    Axis, Divider, EdgeProfile, Facing, Footprint, Inside, ItemKind, LabelText, Print, Turn, WallItem,
};
use gridplanner_geom::{bin_filleted, check, label_size};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let it = |facing, at, from, to, text: &str| WallItem {
        text: LabelText::new(text),
        ..WallItem::new(facing, at, from, to)
    };
    let fp = Footprint::new(2, 2, [0.0; 4], &[]);
    let mut walls = Inside::default();
    walls.add(&fp, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    let mut faces = walls.clone();
    for t in [it(Facing::Front, 84.0, 0.0, 84.0, "Screwdriver bits"), it(Facing::Front, 42.0, 0.0, 84.0, "Hex M3 × 10")]
    {
        walls.add_item(&fp, ItemKind::Tab, t).unwrap();
    }
    for t in [it(Facing::Front, 42.0, 0.0, 42.0, "Front"), it(Facing::Back, 42.0, 42.0, 84.0, "Back")] {
        faces.add_item(&fp, ItemKind::Tab, t).unwrap();
    }
    let mut round = Inside::default();
    for t in [
        it(Facing::Front, 84.0, 20.0, 64.0, "Front"),
        it(Facing::Back, 0.0, 20.0, 64.0, "Back"),
        it(Facing::Left, 84.0, 20.0, 64.0, "Left"),
        it(Facing::Right, 0.0, 20.0, 64.0, "Right"),
    ] {
        round.add_item(&fp, ItemKind::Tab, t).unwrap();
    }
    let mut small = Inside::default();
    small.add_item(&fp, ItemKind::Tab, it(Facing::Front, 84.0, 0.0, 84.0, "M2.5 & 8% screws @ 3.5 mm: #64")).unwrap();
    // Text at each turn, on outer walls and on both faces of a divider.
    let mut turned = round.clone();
    for (t, (text, turn)) in turned.tabs.iter_mut().zip([("Bits", 1), ("Åse 180", 2), ("Pens", 3), ("Up", 0)]) {
        (t.text, t.turn) = (LabelText::new(text), Turn::ALL[turn]);
    }
    let mut turned_faces = faces.clone();
    for (t, (text, turn)) in turned_faces.tabs.iter_mut().zip([("Tools", 1), ("Bolts", 3)]) {
        (t.text, t.turn) = (LabelText::new(text), Turn::ALL[turn]);
    }
    for (name, inside) in [
        ("walls", walls),
        ("faces", faces),
        ("round", round),
        ("small", small),
        ("turned", turned),
        ("turned-faces", turned_faces),
    ] {
        let build = |i: &Inside| bin_filleted(2, 2, 4, [0.0; 4], &[EdgeProfile::Straight; 4], &[], i, Print::FILLET);
        let time = |i: &Inside| {
            let runs = (0..7).map(|_| {
                let t = Instant::now();
                std::hint::black_box(build(i));
                t.elapsed().as_secs_f64() * 1e3
            });
            let mut runs: Vec<f64> = runs.collect();
            runs.sort_by(f64::total_cmp);
            runs[3]
        };
        let mut plain = inside.clone();
        plain.tabs.iter_mut().for_each(|t| t.text = LabelText::default());
        let sizes: Vec<_> = inside.tabs.iter().map(|t| label_size(&fp, &inside, t)).collect();
        let (m, p) = (build(&inside), build(&plain));
        let (c, q) = (check(&m), check(&p));
        println!(
            "{name}: {sizes:?} watertight {}, {} triangles ({} plain), {:.1} ms ({:.1} plain), {:.2} mm³ cut",
            c.watertight(),
            c.triangles,
            q.triangles,
            time(&inside),
            time(&plain),
            q.volume_mm3 - c.volume_mm3
        );
        std::fs::write(format!("{dir}/{name}.stl"), m.stl(name)).unwrap();
    }
}
