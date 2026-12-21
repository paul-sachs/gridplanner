//! Writes the kit for a plan file (or a sample drawer) as a zip and loose STLs.
//! `cargo run --release -p gridplanner-geom --example kit -- [plan.json] [out-dir]`

use gridplanner_core::{Axis, Divider, DividerGrid, Drawer, ItemKind, Pad, Plan, Printer, from_json};

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let plan = match args.next_if(|a| a.ends_with(".json")) {
        Some(path) => from_json(&std::fs::read_to_string(&path).expect("read plan")).expect("parse plan"),
        None => {
            let mut p = Plan::new(Drawer {
                width: 472.0,
                depth: 363.0,
                height: 100.0,
                printer: Printer::BambuLarge,
                pad: [Pad::End, Pad::End],
                ..Drawer::default()
            });
            p.add(0, 0, 2, 1, 3, 0);
            p.add(2, 0, 1, 1, 3, 1);
            p.add(0, 0, 3, 1, 2, 2);
            let tall = p.add(5, 3, 2, 2, 6, 3);
            let screws = p.add(8, 0, 1, 1, 3, 4);
            let line = |axis, at, from, to| Divider { axis, at, from, to };
            p.edit_inside(tall, |i, s| {
                *i = std::mem::take(i).with_classic(s, true, true);
                i.add(s, line(Axis::X, 42.0, 0.0, 84.0)).unwrap();
                i.add(s, line(Axis::Y, 31.5, 0.0, 42.0)).unwrap();
                i.add(s, line(Axis::Y, 63.0, 42.0, 84.0)).unwrap();
            });
            p.edit_inside(screws, |i, s| {
                i.grid = DividerGrid::Quarter;
                i.add(s, line(Axis::X, 21.0, 0.0, 42.0)).unwrap();
                i.add(s, line(Axis::Y, 21.0, 0.0, 42.0)).unwrap();
                i.add_anywhere(s, ItemKind::Scoop).unwrap();
            });
            p
        }
    };
    let out = std::path::PathBuf::from(args.next().unwrap_or_else(|| "out/kit".into()));
    std::fs::create_dir_all(&out).expect("out dir");
    let t = std::time::Instant::now();
    let kit = gridplanner_geom::kit(&plan);
    let ms = t.elapsed().as_secs_f64() * 1e3;
    for (name, bytes) in &kit.files {
        std::fs::write(out.join(name), bytes).expect("write part");
    }
    std::fs::write(out.with_extension("zip"), kit.zip()).expect("write zip");
    std::fs::write(out.with_extension("3mf"), kit.three_mf()).expect("write 3mf");
    println!("{}", kit.parts_list());
    println!("built {} files in {ms:.0} ms -> {}", kit.files.len(), out.display());
}
