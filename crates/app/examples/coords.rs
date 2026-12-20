//! Prints where grid points land on screen in the default scene, for writing input scripts.
//! `cargo run -p gridplanner --example coords -- X Y HEIGHT_MM [X Y HEIGHT_MM ...]` (cells, mm).

use gridplanner::State;
use gridplanner_render3d::Vec4;

fn main() {
    let s = State::default();
    // The viewport's rect in the 1280 × 800 window: between the 272 pt side panels, under the toolbar.
    let (vx, vy, vw, vh) = (272.0f32, 48.0f32, 736.0f32, 752.0f32);
    let g = s.plan().grid();
    let vp = s.cam.view_proj(vw / vh);
    let args: Vec<f64> = std::env::args().skip(1).map(|a| a.parse().expect("numbers")).collect();
    for c in args.chunks(3) {
        let (x, y, h) = (c[0], c[1], c.get(2).copied().unwrap_or(0.0));
        let p = vp * Vec4::new((g.grid[0] + x * 42.0) as f32, h as f32, -((g.grid[1] + y * 42.0) as f32), 1.0);
        let n = p.truncate() / p.w;
        println!("cell ({x}, {y}) at {h} mm: {:.0} {:.0}", vx + (n.x + 1.0) / 2.0 * vw, vy + (1.0 - n.y) / 2.0 * vh);
    }
}
