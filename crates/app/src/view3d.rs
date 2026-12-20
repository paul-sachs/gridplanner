//! The compositor: the drawer, its baseplate preview and the bins, drawn in 3D at the viewport.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use gridplanner_core::{BASEPLATE_H, Drawer, Edge, PITCH, Plan, PlateLayout};
use gridplanner_render3d::{Camera, FlatMesh, Scene, Vec3, Vertex, Viewport3d};
use rune::compose::{Compositor, Frame};

use crate::{COLORS, SLOT, State, bin_box};

fn drawer_key(d: &Drawer) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in [d.width, d.depth, d.height, d.clearance, d.printer.bed()[0], d.printer.bed()[1]] {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

#[derive(Default)]
pub struct View3d {
    viewport: Viewport3d,
    bins: HashMap<(i32, i32, u32), FlatMesh>,
    pocket: Option<FlatMesh>,
    /// Where each bin is drawn, easing toward where the plan puts it.
    shown: HashMap<u32, Vec3>,
    cam: Option<Camera>,
    moving: bool,
}

/// The drawer, its walls and the baseplate preview: rebuilt only when the drawer changes.
fn fixed(plan: &Plan, pocket: &FlatMesh) -> Vec<Vertex> {
    let mut sc = Scene::default();
    let d = plan.drawer;
    let (w, dd, h) = (d.width as f32, d.depth as f32, d.height as f32);
    sc.quad(
        [
            Vec3::new(-30.0, -1.0, -30.0),
            Vec3::new(-30.0, -1.0, dd + 30.0),
            Vec3::new(w + 30.0, -1.0, dd + 30.0),
            Vec3::new(w + 30.0, -1.0, -30.0),
        ],
        Vec3::Y,
        [0.05, 0.055, 0.065, 0.0],
    );
    sc.quad(
        [Vec3::new(0.0, -0.2, 0.0), Vec3::new(0.0, -0.2, dd), Vec3::new(w, -0.2, dd), Vec3::new(w, -0.2, 0.0)],
        Vec3::Y,
        [0.10, 0.11, 0.13, 0.0],
    );
    // The drawer's walls: a rim at its full height, and a thinner red line at the usable height.
    let rim = [0.85, 0.62, 0.20, 0.0];
    let t = 0.9;
    for (x, z) in [(0.0, 0.0), (w, 0.0), (0.0, dd), (w, dd)] {
        sc.cuboid(Vec3::new(x - t, 0.0, z - t), Vec3::new(x + t, h, z + t), rim);
    }
    let ring = |sc: &mut Scene, y: f32, t: f32, col: [f32; 4]| {
        for (a, b) in [((0.0, 0.0), (w, 0.0)), ((0.0, dd), (w, dd)), ((0.0, 0.0), (0.0, dd)), ((w, 0.0), (w, dd))] {
            sc.cuboid(Vec3::new(a.0 - t, y - t, a.1 - t), Vec3::new(b.0 + t, y + t, b.1 + t), col);
        }
    };
    ring(&mut sc, h, t, rim);
    ring(&mut sc, 0.0, t, rim);
    if d.clearance > 0.3 {
        ring(&mut sc, d.usable_height() as f32, 0.35, [0.75, 0.25, 0.22, 0.0]);
    }

    let layout = PlateLayout::new(&d);
    let g = layout.grid;
    let top = BASEPLATE_H as f32;
    for p in &layout.pieces {
        let shade = if (p.index[0] + p.index[1]) % 2 == 0 { [0.60, 0.62, 0.66, 1.0] } else { [0.44, 0.50, 0.60, 1.0] };
        let gap = 0.4;
        let [x0, y0, x1, y1] = p.rect.map(|v| v as f32);
        let (x0, y0, x1, y1) = (x0 + gap, y0 + gap, x1 - gap, y1 - gap);
        // Outer faces.
        sc.quad(
            [Vec3::new(x0, 0.0, y0), Vec3::new(x1, 0.0, y0), Vec3::new(x1, top, y0), Vec3::new(x0, top, y0)],
            -Vec3::Z,
            shade,
        );
        sc.quad(
            [Vec3::new(x0, 0.0, y1), Vec3::new(x0, top, y1), Vec3::new(x1, top, y1), Vec3::new(x1, 0.0, y1)],
            Vec3::Z,
            shade,
        );
        sc.quad(
            [Vec3::new(x0, 0.0, y0), Vec3::new(x0, top, y0), Vec3::new(x0, top, y1), Vec3::new(x0, 0.0, y1)],
            -Vec3::X,
            shade,
        );
        sc.quad(
            [Vec3::new(x1, 0.0, y0), Vec3::new(x1, 0.0, y1), Vec3::new(x1, top, y1), Vec3::new(x1, top, y0)],
            Vec3::X,
            shade,
        );
        // The top face outside the grid (padding), as up to four strips.
        let o0 = g.cell_origin(p.cols[0], p.rows[0]).map(|v| v as f32);
        let o1 = g.cell_origin(p.cols[1], p.rows[1]).map(|v| v as f32);
        let (gx0, gy0, gx1, gy1) = (o0[0].max(x0), o0[1].max(y0), o1[0].min(x1), o1[1].min(y1));
        let mut strip = |a: f32, b: f32, c: f32, e: f32| {
            if c - a > 0.05 && e - b > 0.05 {
                sc.quad(
                    [Vec3::new(a, top, b), Vec3::new(a, top, e), Vec3::new(c, top, e), Vec3::new(c, top, b)],
                    Vec3::Y,
                    shade,
                );
            }
        };
        strip(x0, y0, gx0, y1);
        strip(gx1, y0, x1, y1);
        strip(gx0, y0, gx1, gy0);
        strip(gx0, gy1, gx1, y1);
        for cx in p.cols[0]..p.cols[1] {
            for cy in p.rows[0]..p.rows[1] {
                let o = g.cell_origin(cx, cy);
                sc.mesh(pocket, Vec3::new((o[0] + PITCH / 2.0) as f32, 0.0, (o[1] + PITCH / 2.0) as f32), shade);
            }
        }
        // Seams: dark lines along sides shared with another piece.
        let seam = [0.10, 0.16, 0.30, 0.0];
        let [rx0, ry0, rx1, ry1] = p.rect.map(|v| v as f32);
        if matches!(p.edges[2], Edge::Seam(_)) {
            sc.cuboid(Vec3::new(rx1 - 0.7, top - 0.2, ry0), Vec3::new(rx1 + 0.7, top + 0.3, ry1), seam);
        }
        if matches!(p.edges[3], Edge::Seam(_)) {
            sc.cuboid(Vec3::new(rx0, top - 0.2, ry1 - 0.7), Vec3::new(rx1, top + 0.3, ry1 + 0.7), seam);
        }
    }
    sc.into_world()
}

impl View3d {
    fn live(&mut self, s: &State, dt: f32) -> Vec<Vertex> {
        let plan = s.plan();
        let g = plan.grid();
        let issues = plan.issues();
        let mut sc = Scene::default();
        let k = 1.0 - (-dt * 20.0).exp();
        self.shown.retain(|id, _| plan.bin(*id).is_some());
        for b in &plan.bins {
            let held = s.held == Some(b.id);
            let selected = s.selected == Some(b.id);
            let (lo, hi) = bin_box(plan, b);
            let centre = Vec3::new(
                (g.grid[0] + (b.x as f64 + b.w as f64 / 2.0) * PITCH) as f32,
                lo.y,
                (g.grid[1] + (b.y as f64 + b.d as f64 / 2.0) * PITCH) as f32,
            );
            let target = centre + Vec3::Y * if held { 10.0 } else { 0.0 };
            let p = self.shown.entry(b.id).or_insert(target);
            *p += (target - *p) * k;
            if (target - *p).length() > 0.05 {
                self.moving = true
            } else {
                *p = target
            }
            let at = *p;
            let bad = issues.iter().any(|i| i.id() == b.id);
            let base = if bad { [0.92, 0.18, 0.16] } else { COLORS[b.color as usize % COLORS.len()] };
            let lift = if held || selected { 1.18 } else { 1.0 };
            let col = [base[0] * lift, base[1] * lift, base[2] * lift, 1.0];
            if held {
                // Where it will land.
                let y = lo.y + 0.3;
                let (a, c) = (lo + Vec3::new(1.0, 0.0, 1.0), hi - Vec3::new(1.0, 0.0, 1.0));
                sc.quad(
                    [Vec3::new(a.x, y, a.z), Vec3::new(a.x, y, c.z), Vec3::new(c.x, y, c.z), Vec3::new(c.x, y, a.z)],
                    Vec3::Y,
                    [0.15, 0.85, 0.95, 0.0],
                );
            }
            let mesh = self
                .bins
                .entry((b.w, b.d, b.h))
                .or_insert_with(|| FlatMesh::new(&gridplanner_geom::bin(b.w as u32, b.d as u32, b.h)));
            sc.mesh(mesh, at, col);
            if selected && !held {
                let off = at - centre;
                let c = if bad { [1.0, 0.45, 0.4, 0.0] } else { [0.95, 0.95, 1.0, 0.0] };
                sc.outline(lo + off - Vec3::splat(0.6), hi + off + Vec3::splat(0.6), 0.45, c);
            }
        }
        sc.into_world()
    }
}

impl Compositor<State> for View3d {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        let dt = (f.dt as f32).clamp(0.0, 0.1);
        self.moving = false;
        let target = f.rt.state.cam;
        let cam = self.cam.get_or_insert(target);
        if cam.ease(&target, 1.0 - (-dt * 14.0).exp()) {
            self.moving = true;
        }
        let cam = *cam;
        let live = self.live(&f.rt.state, dt);
        let pocket = self.pocket.get_or_insert_with(|| FlatMesh::new(&gridplanner_geom::pocket_walls([0.0, 0.0])));
        let plan = f.rt.state.ed.plan.clone();
        let key = drawer_key(&plan.drawer);
        self.viewport.render(f, SLOT, |aspect| cam.view_proj(aspect), key, || fixed(&plan, pocket), &live);
        if self.viewport.take_resized() {
            self.moving = true;
        }
    }

    fn release_gpu(&mut self) {
        self.viewport.release_gpu();
    }

    fn animating(&self) -> bool {
        self.moving
    }
}
