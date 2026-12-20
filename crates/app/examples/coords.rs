//! Prints where points land on screen, for writing input scripts.
//! `cargo run -p gridplanner --example coords -- X Y HEIGHT_MM [X Y HEIGHT_MM ...]`: grid points
//! (cells, mm up) in the default scene.
//! `cargo run -p gridplanner --example coords -- --bin X Y W D H  U V [U V ...]`: with a W × D × H
//! bin added at cell (X, Y) open in the bin editor (top-down), points U V in the bin's mm.
//! `--edit ID U V ...` does the same for a bin of the sample drawer.
//! `--shaped U V ...`: after the shaped-bins script's setup (the L preset added and turned twice,
//! the U preset added, its editor opened), points U V in the U's mm.

use gridplanner::{State, bin_origin, inside_plane};
use gridplanner_render3d::{Mat4, Vec4};

// The viewport's rect in the 1280 × 800 window: between the 272 pt side panels, under the toolbar.
const VIEW: (f32, f32, f32, f32) = (272.0, 48.0, 736.0, 752.0);

fn screen(vp: Mat4, x: f64, height: f64, depth: f64) -> (f32, f32) {
    let (vx, vy, vw, vh) = VIEW;
    let p = vp * Vec4::new(x as f32, height as f32, -depth as f32, 1.0);
    let n = p.truncate() / p.w;
    (vx + (n.x + 1.0) / 2.0 * vw, vy + (1.0 - n.y) / 2.0 * vh)
}

fn main() {
    let mut s = State::default();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let num = |a: &String| a.parse::<f64>().expect("numbers");
    if args.first().is_some_and(|a| a == "--bin" || a == "--edit" || a == "--shaped") {
        let (id, used) = if args[0] == "--shaped" {
            s.add_preset(gridplanner::PRESETS[8]);
            s.rotate_selected();
            s.rotate_selected();
            s.add_preset(gridplanner::PRESETS[9]);
            (s.selected.unwrap(), 1)
        } else if args[0] == "--edit" {
            (num(&args[1]) as u32, 2)
        } else {
            let b: Vec<f64> = args[1..6].iter().map(num).collect();
            (s.ed.plan.add(b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32, b[4] as u32, 0), 6)
        };
        s.edit_bin(id);
        let bin = s.plan().bin(id).cloned().unwrap();
        let o = bin_origin(s.plan(), &bin);
        let y = inside_plane(s.plan(), &bin) as f64;
        let vp = s.cam.view_proj(VIEW.2 / VIEW.3);
        for c in args.split_off(used).chunks(2) {
            let (u, v) = (num(&c[0]), num(&c[1]));
            let (x, yy) = screen(vp, o[0] + u, y, o[1] + v);
            println!("bin {id} ({u}, {v}) mm: {x:.0} {yy:.0}");
        }
        return;
    }
    let g = s.plan().grid();
    let vp = s.cam.view_proj(VIEW.2 / VIEW.3);
    for c in args.chunks(3) {
        let (x, y, h) = (num(&c[0]), num(&c[1]), c.get(2).map(num).unwrap_or(0.0));
        let (sx, sy) = screen(vp, g.grid[0] + x * 42.0, h, g.grid[1] + y * 42.0);
        println!("cell ({x}, {y}) at {h} mm: {sx:.0} {sy:.0}");
    }
}
