//! Lists the hard edges left on a set of bins: `cargo run --release --example edges -- [dir]`
//! (writes their STLs to `dir` too).

use std::time::Instant;

use gridplanner_core::{EdgeProfile, Facing, Inside, LIP, UNIT, WallItem};
use gridplanner_geom::{bin_edges_with, check, sharp_edges};

fn main() {
    let dir = std::env::args().nth(1);
    let st = EdgeProfile::Straight;
    let step = EdgeProfile::Step { height: 7.0 };
    let scoop = WallItem { facing: Facing::Right, at: 0.0, from: 0.0, to: 84.0 };
    let paul = Inside { scoops: vec![scoop], ..Inside::default() };
    let ext = [0.0, 0.0, 26.0, 0.0];
    let t = Instant::now();
    let m = bin_edges_with(4, 2, 6, ext, &[st, st, step, st], &[], &paul);
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let c = check(&m);
    println!("paul: {} tris {ms:.1} ms watertight {} {:.0} mm³", m.tri.len(), c.watertight(), c.volume_mm3);
    if let Some(d) = &dir {
        std::fs::write(format!("{d}/paul-bin.stl"), m.stl("paul-bin")).expect("write");
    }
    let top = 6.0 * UNIT;
    for e in sharp_edges(&m, 35.0) {
        let p = e.mid();
        if p[2] < 4.8 || (p[2] > top - 2.0 && p[2] <= top + LIP) {
            continue;
        }
        println!(
            "{} {:5.1}° {:6.2} mm  {:.2?} – {:.2?}",
            if e.convex { "convex " } else { "concave" },
            e.deg,
            e.len(),
            e.a,
            e.b
        );
    }
}
