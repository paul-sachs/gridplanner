//! Writes a kit of bins in several filaments: its 3MF project, its plan and its parts list.
//! `cargo run --release -p gridplanner-geom --example colours -- <dir>`

use gridplanner_core::{Colours, Drawer, Lining, Plan, Pocket, Printer, Rim, to_json};

const PLIERS: &str = include_str!("../../../crates/core/tests/fixtures/tracefinity-pliers.svg");

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let mut plan = Plan::new(Drawer {
        width: 340.0,
        depth: 255.0,
        height: 90.0,
        have_baseplate: true,
        printer: Printer::FlashForgeCreator5Pro,
        ..Drawer::default()
    });
    let rim = |filament, height| Some(Rim { filament, height });
    // Tops of different heights and filaments, on bins of different heights.
    let low = plan.add(0, 0, 1, 1, 3, 0);
    let tall = plan.add(1, 0, 2, 1, 6, 1);
    // A tool in a pocket lined all over, and one with just its floor lined.
    let walls = plan.add(0, 1, 3, 5, 4, 2);
    let floor = plan.add(3, 1, 3, 5, 4, 3);
    for (id, colours) in [
        (low, Colours { rim: rim(2, 1.0), pocket: None }),
        (tall, Colours { rim: rim(4, 4.4), pocket: None }),
        (walls, Colours { rim: rim(2, 2.0), pocket: Some(Lining { filament: 3, walls: true }) }),
        (floor, Colours { rim: None, pocket: Some(Lining { filament: 3, walls: false }) }),
    ] {
        let bin = plan.bins.iter_mut().find(|b| b.id == id).expect("the bin was added");
        bin.colours = colours;
        if colours.pocket.is_some() {
            plan.add_pocket(id, Pocket::from_svg("pliers", PLIERS, [0.0; 2]).expect("the fixture is an outline"));
        }
    }
    let kit = gridplanner_geom::kit(&plan);
    std::fs::write(dir.join("colours.3mf"), kit.three_mf()).expect("write 3mf");
    std::fs::write(dir.join("colours.gridplan.json"), to_json(&plan)).expect("write plan");
    println!("{}", kit.parts_list());
    for (p, bodies) in kit.summary.parts.iter().zip(&kit.bodies) {
        for b in bodies {
            let v = gridplanner_geom::check(&b.mesh).volume_mm3;
            println!("{}: {} in filament {}, {v:.0} mm³", p.name, b.name, b.filament);
        }
    }
}
