//! Measures how forgiving placing a label tab or scoop is: a scripted pointer run in the bin
//! editor that hovers at several screen distances from each wall and counts how often the hover
//! shows a placeable ghost on that wall (or lands on a tab or scoop of the tool's kind there, which
//! a click grabs). Points behind a divider's face belong to its other face, so they're skipped.
//! `cargo run -p gridplanner --example hover_reach`

use gridplanner::{State, Tool, bin_origin, inside_plane};
use gridplanner_core::{Axis, Divider, ItemKind, WallItem};
use gridplanner_render3d::{Mat4, Vec4};

const VIEW: (f32, f32) = (1280.0, 800.0);
/// Screen distances from the wall's inner face, px: negative is outside it (over the rim).
const DISTS: [f32; 11] = [-30.0, -20.0, -12.0, -6.0, 0.0, 6.0, 12.0, 24.0, 40.0, 60.0, 90.0];

fn screen(vp: Mat4, x: f64, h: f64, d: f64) -> [f32; 2] {
    let p = vp * Vec4::new(x as f32, h as f32, -d as f32, 1.0);
    let n = p.truncate() / p.w;
    [(n.x + 1.0) / 2.0 * VIEW.0, (1.0 - n.y) / 2.0 * VIEW.1]
}

/// What a click at screen point (x, y) does with the Label or Scoop tool.
enum Outcome {
    /// Adds this item (whether it can go there).
    Place(WallItem, bool),
    /// Grabs this existing tab or scoop.
    Grab(ItemKind, usize),
}

fn hover(s: &State, id: u32, kind: ItemKind, x: f32, y: f32) -> Option<Outcome> {
    let b = s.plan().bin(id)?;
    let p = gridplanner::bin_point(s, b, x, y, VIEW.0, VIEW.1)?;
    if let Some((k, i)) = b.inside.item_near_of(&[kind], p) {
        return Some(Outcome::Grab(k, i));
    }
    gridplanner::placement_at(s, id, kind, x, y, VIEW.0, VIEW.1).map(|p| Outcome::Place(p.item, p.result.is_ok()))
}

fn main() {
    let mut total = Vec::new();
    for (name, top, scoop_front) in
        [("top", true, false), ("3d", false, false), ("top+scoop", true, true), ("3d+scoop", false, true)]
    {
        let mut s = State::default();
        let id = s.ed.plan.add(0, 6, 2, 2, 6, 0);
        s.ed.plan.edit_inside(id, |i, fp| {
            let _ = i.add(fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 });
            if scoop_front {
                *i = std::mem::take(i).with_classic(fp, false, true);
            }
        });
        s.edit_bin(id);
        s.bin_view(top);
        let b = s.plan().bin(id).cloned().unwrap();
        let fp = s.plan().footprint(&b);
        let o = bin_origin(s.plan(), &b);
        let y = inside_plane(s.plan(), &b) as f64;
        let vp = s.cam.view_proj(VIEW.0 / VIEW.1);
        for kind in ItemKind::ALL {
            s.set_tool(if kind == ItemKind::Tab { Tool::Tab } else { Tool::Scoop });
            let mut hits = vec![0u32; DISTS.len()];
            let mut tries = vec![0u32; DISTS.len()];
            let mut n = 0;
            for r in b.inside.walls_for(&fp, kind) {
                let face = if r.outer { 1.45 } else { 0.6 };
                for t in [0.2, 0.5, 0.8] {
                    let u = r.from + t * (r.to - r.from);
                    let w = WallItem { facing: r.facing, at: r.at, from: u, to: u };
                    let p = w.point(u, face);
                    let q = w.point(u, face + 1.0);
                    let a = screen(vp, o[0] + p[0], y, o[1] + p[1]);
                    let c = screen(vp, o[0] + q[0], y, o[1] + q[1]);
                    let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
                    let len = (dx * dx + dy * dy).sqrt();
                    let (nx, ny) = (dx / len, dy / len);
                    n += 1;
                    for (k, d) in DISTS.iter().enumerate() {
                        let (x, yy) = (a[0] + nx * d, a[1] + ny * d);
                        if *d < 0.0 && !r.outer {
                            // Behind a divider's face is the other face's side.
                            continue;
                        }
                        let on_wall = |it: &WallItem| it.facing == r.facing && (it.at - r.at).abs() < 1e-6;
                        let hit = match hover(&s, id, kind, x, yy) {
                            Some(Outcome::Place(it, ok)) => ok && on_wall(&it),
                            Some(Outcome::Grab(k2, i)) => k2 == kind && on_wall(&b.inside.items(k2)[i]),
                            None => false,
                        };
                        if hit {
                            hits[k] += 1;
                        }
                        tries[k] += 1;
                    }
                }
            }
            let row: Vec<String> =
                hits.iter().zip(&tries).map(|(h, t)| format!("{:>4.0}%", 100.0 * *h as f64 / *t as f64)).collect();
            println!(
                "{name:<10} {:<6} n={n:<3} {}",
                if kind == ItemKind::Tab { "tab" } else { "scoop" },
                row.join(" ")
            );
            total.push(hits.iter().sum::<u32>() as f64 / tries.iter().sum::<u32>() as f64);
        }
    }
    let px: Vec<String> = DISTS.iter().map(|d| format!("{d:>4}px")).collect();
    println!("distance from the wall's face (negative = outside): {}", px.join(" "));
    println!("mean placeable on the intended wall: {:.0}%", 100.0 * total.iter().sum::<f64>() / total.len() as f64);
}
