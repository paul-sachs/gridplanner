//! The compositor: the drawer, its baseplate preview and the bins, drawn in 3D at the viewport.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use gridplanner_core::{
    Axis, BASEPLATE_H, Bin, DIVIDER_MARGIN, Divider, Drawer, Edge, Inside, PITCH, Plan, PlateLayout,
};
use gridplanner_render3d::{Camera, FlatMesh, Scene, Vec3, Vertex, Viewport3d};
use rune::Spring;
use rune::compose::{Compositor, Frame};

use crate::{
    COLORS, Gesture, Handle, SLOT, State, bin_box, bin_origin, cell_boxes, grid_lines, inside_plane, mesh_origin,
    shown_dividers,
};

/// Bins glide to where they snap, and resize, on a snappy spring with a hint of overshoot.
const GLIDE: Spring = Spring::new(0.26, 0.12);
/// Height changes (gravity drops, stacking, lifting) land with a little more bounce.
const DROP: Spring = Spring::new(0.34, 0.22);
/// How far above its spot a bin added with a click starts its drop, in mm.
const DROP_IN: f32 = 70.0;

/// One value following its target on a spring.
#[derive(Clone, Copy, Debug)]
struct Track {
    x: f32,
    v: f32,
}

impl Track {
    fn at(x: f32) -> Track {
        Track { x, v: 0.0 }
    }

    /// Steps toward `target`; returns whether it is still moving.
    fn step(&mut self, spring: Spring, target: f32, dt: f32) -> bool {
        (self.x, self.v) = spring.sample(self.x, self.v, target, dt);
        if (self.x - target).abs() < 0.02 && self.v.abs() < 0.5 {
            *self = Track::at(target);
            return false;
        }
        true
    }
}

/// A bin's drawn box, springing toward the box the plan gives it.
#[derive(Clone, Copy, Debug)]
struct BinAnim {
    lo: [Track; 3],
    hi: [Track; 3],
}

impl BinAnim {
    fn at(lo: Vec3, hi: Vec3) -> BinAnim {
        BinAnim { lo: lo.to_array().map(Track::at), hi: hi.to_array().map(Track::at) }
    }

    fn step(&mut self, lo: Vec3, hi: Vec3, dt: f32) -> bool {
        let mut moving = false;
        for (k, (t, a)) in self.lo.iter_mut().zip(lo.to_array()).enumerate() {
            moving |= t.step(if k == 1 { DROP } else { GLIDE }, a, dt);
        }
        for (k, (t, a)) in self.hi.iter_mut().zip(hi.to_array()).enumerate() {
            moving |= t.step(if k == 1 { DROP } else { GLIDE }, a, dt);
        }
        moving
    }

    fn get(&self) -> (Vec3, Vec3) {
        (Vec3::from_array(self.lo.map(|t| t.x)), Vec3::from_array(self.hi.map(|t| t.x)))
    }
}

/// A bin's mesh cache key: its cells, height, extensions (0.01 mm), shape and, for bins with
/// room, label tab and scoop; dividers are drawn as boxes on top so drawing them stays live.
type MeshKey = (i32, i32, u32, [i64; 4], Vec<[i32; 2]>, bool, bool);

fn drawer_key(d: &Drawer) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in [d.width, d.depth, d.height, d.clearance, d.printer.bed()[0], d.printer.bed()[1], d.wall_gap] {
        v.to_bits().hash(&mut h);
    }
    d.pad.hash(&mut h);
    h.finish()
}

#[derive(Default)]
pub struct View3d {
    viewport: Viewport3d,
    bins: HashMap<MeshKey, FlatMesh>,
    /// Where each bin is drawn, springing toward where the plan puts it.
    shown: HashMap<u32, BinAnim>,
    /// Whether the first frame has been drawn: bins there appear in place; later ones drop in.
    started: bool,
    cam: Option<Camera>,
    fly: Fly,
    /// The ghost amount and its velocity.
    ghost: [f32; 2],
    moving: bool,
}

/// The spring the camera flies on (into and out of the bin editor, to presets) and the drawer
/// fades on.
const FLY: Spring = Spring::smooth(0.6, 0.0);

/// The quicker spring for key presses that pan or zoom, so held keys glide instead of stepping.
const NUDGE: Spring = Spring::smooth(0.22, 0.0);

/// A camera flight: each of yaw, pitch, distance and target follows `FLY` with its own velocity.
#[derive(Default)]
struct Fly {
    seen: u32,
    on: bool,
    quick: bool,
    vel: [f32; 6],
}

impl Fly {
    /// Advances `cam` toward `to` by `dt`; false once it has arrived.
    fn step(&mut self, cam: &mut Camera, to: &Camera, dt: f32) -> bool {
        let tau = std::f32::consts::TAU;
        // Take the short way round in yaw.
        cam.yaw = to.yaw + ((cam.yaw - to.yaw + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI);
        let mut x = [cam.yaw, cam.pitch, cam.dist, cam.target.x, cam.target.y, cam.target.z];
        let goal = [to.yaw, to.pitch, to.dist, to.target.x, to.target.y, to.target.z];
        // Settle within 0.001 rad for angles, 0.05 mm for lengths.
        let eps = [1e-3, 1e-3, 0.05, 0.05, 0.05, 0.05];
        let mut moving = false;
        let spring = if self.quick { NUDGE } else { FLY };
        for k in 0..6 {
            let (p, v) = spring.sample(x[k], self.vel[k], goal[k], dt);
            (x[k], self.vel[k]) = (p, v);
            moving |= (p - goal[k]).abs() > eps[k] || v.abs() > eps[k] * 10.0;
        }
        *cam = if moving {
            Camera { yaw: x[0], pitch: x[1], dist: x[2], target: Vec3::new(x[3], x[4], x[5]) }
        } else {
            self.vel = [0.0; 6];
            *to
        };
        moving
    }
}

/// The drawer, its walls and the baseplate preview: rebuilt only when the drawer changes.
fn fixed(plan: &Plan) -> Vec<Vertex> {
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
        let preview = gridplanner_geom::piece_preview(&g, p, &layout.label(p));
        sc.mesh(&FlatMesh::new(&preview.frame), Vec3::ZERO, shade);
        // The label plate a little lighter, so its cut-through digits read against the floor.
        sc.mesh(&FlatMesh::new(&preview.label), Vec3::new(0.0, 0.02, 0.0), [0.86, 0.87, 0.90, 1.0]);
        // Seams: dark lines along sides shared with another piece.
        let seam = [0.10, 0.16, 0.30, 0.0];
        let [rx0, ry0, rx1, ry1] = p.rect.map(|v| v as f32);
        if p.edges[2] == Edge::Seam {
            sc.cuboid(Vec3::new(rx1 - 0.7, top - 0.2, ry0), Vec3::new(rx1 + 0.7, top + 0.3, ry1), seam);
        }
        if p.edges[3] == Edge::Seam {
            sc.cuboid(Vec3::new(rx0, top - 0.2, ry1 - 0.7), Vec3::new(rx1, top + 0.3, ry1 + 0.7), seam);
        }
    }
    sc.ghostable(0, false);
    sc.into_world()
}

/// A bin's dividers as boxes, with the bin's mesh origin (its whole cells' centre, at its bottom)
/// drawn at `at` and stretched by `scale`, as `Scene::mesh_scaled` draws it.
fn dividers(sc: &mut Scene, plan: &Plan, b: &Bin, inside: &Inside, at: Vec3, scale: Vec3, col: [f32; 4]) {
    let ext = plan.ext_mm(b);
    for [x0, y0, z0, x1, y1, z1] in
        gridplanner_geom::divider_boxes_shape(b.w as u32, b.d as u32, b.h, ext, &b.off, inside)
    {
        let lo = at + Vec3::new(x0 as f32, z0 as f32, y0 as f32) * scale;
        let hi = at + Vec3::new(x1 as f32, z1 as f32, y1 as f32) * scale;
        sc.cuboid(lo, hi, col);
    }
}

/// The snap grid over a bin whose dividers are being drawn: cell lines brighter, sub-cell lines
/// faint, and the margin by the walls left bare. On a shaped bin lines run over its cells only.
fn edit_grid(sc: &mut Scene, plan: &Plan, b: &Bin) {
    let o = bin_origin(plan, b);
    // Just under the divider tops, so walls hide the lines they stand on.
    let y = inside_plane(plan, b) - 0.3;
    let fp = plan.footprint(b);
    let [w, d] = fp.span;
    let line = |sc: &mut Scene, axis: Axis, at: f64, from: f64, to: f64, col: [f32; 4], t: f32| {
        let d = Divider { axis, at, from, to };
        let [p, q] = d.ends();
        let (p, q) = (
            Vec3::new((o[0] + p[0]) as f32, y, (o[1] + p[1]) as f32),
            Vec3::new((o[0] + q[0]) as f32, y, (o[1] + q[1]) as f32),
        );
        sc.cuboid(p.min(q) - Vec3::new(t, 0.05, t), p.max(q) + Vec3::new(t, 0.05, t), col);
    };
    for (axis, across, len) in [(Axis::X, d, w), (Axis::Y, w, d)] {
        for at in grid_lines(b.inside.grid, across) {
            if at < DIVIDER_MARGIN || at > across - DIVIDER_MARGIN {
                continue;
            }
            let cell = (at / PITCH - (at / PITCH).round()).abs() < 1e-9;
            let col = if cell { [0.55, 0.85, 1.0, 0.0] } else { [0.30, 0.50, 0.62, 0.0] };
            for [from, to] in fp.runs(axis == Axis::X, at, 0.01) {
                let from = if from < 1e-9 { 1.5 } else { from + 1.5 };
                let to = if to > len - 1e-9 { len - 1.5 } else { to - 1.5 };
                if to > from {
                    line(sc, axis, at, from, to, col, if cell { 0.3 } else { 0.18 });
                }
            }
        }
    }
}

/// While painting a bin's cells: every cell of its box outlined at the level it rests on, the ones
/// that are off filled faintly so they can be painted back.
fn paint_grid(sc: &mut Scene, plan: &Plan, b: &Bin) {
    let o = bin_origin(plan, b);
    let fp = plan.footprint(b);
    let y = (gridplanner_core::BIN_REST_Z + b.z as f64 * gridplanner_core::UNIT) as f32 + 0.4;
    for j in 0..fp.rows() {
        for i in 0..fp.cols() {
            let lo = Vec3::new((o[0] + fp.xs[i]) as f32 + 0.8, y, (o[1] + fp.ys[j]) as f32 + 0.8);
            let hi = Vec3::new((o[0] + fp.xs[i + 1]) as f32 - 0.8, y + 0.2, (o[1] + fp.ys[j + 1]) as f32 - 0.8);
            if fp.cell(i as i64, j as i64) {
                sc.outline(lo, hi, 0.35, [0.55, 0.85, 1.0, 0.0]);
            } else {
                sc.cuboid(lo, hi, [0.20, 0.32, 0.40, 0.0]);
                sc.outline(lo, hi, 0.35, [0.85, 0.90, 0.95, 0.0]);
            }
        }
    }
}

/// A thin highlight on the side or top of a box that an ⌥-drag resizes.
fn handle_slab(sc: &mut Scene, lo: Vec3, hi: Vec3, h: Handle, col: [f32; 4]) {
    let t = 0.6;
    let (mut a, mut b) = (lo, hi);
    match h {
        Handle::Side(0) => (a.x, b.x) = (lo.x - t, lo.x + t),
        Handle::Side(1) => (a.z, b.z) = (lo.z - t, lo.z + t),
        Handle::Side(2) => (a.x, b.x) = (hi.x - t, hi.x + t),
        Handle::Side(_) => (a.z, b.z) = (hi.z - t, hi.z + t),
        Handle::Top => (a.y, b.y) = (hi.y - t, hi.y + t),
    }
    sc.cuboid(a, b, col);
}

impl View3d {
    fn live(&mut self, s: &State, dt: f32) -> Vec<Vertex> {
        let plan = s.plan();
        let issues = plan.issues();
        let mut sc = Scene::default();
        self.shown.retain(|id, _| plan.bin(*id).is_some());
        let editing = s.editing.and_then(|id| plan.bin(id));
        let resizing = match s.gesture {
            Gesture::Resize { id, handle, .. } => Some((id, handle)),
            _ => None,
        };
        for b in &plan.bins {
            // In the bin editor everything but the edited bin fades out: the baseplate to a ghost.
            let from = sc.verts.len();
            let ghost = editing.is_some_and(|e| e.id != b.id);
            if let Some(e) = editing
                && b.z >= e.top()
                && b.meets(e)
            {
                // Bins stacked over the one being edited would hide it: outline them.
                let (lo, hi) = bin_box(plan, b);
                sc.outline(lo, hi, 0.3, [0.55, 0.58, 0.65, 0.0]);
                sc.ghostable(from, true);
                continue;
            }
            let held = s.held == Some(b.id);
            let selected = s.selected == Some(b.id);
            let (lo, hi) = bin_box(plan, b);
            let lift = Vec3::Y * if held { 10.0 } else { 0.0 };
            let (tlo, thi) = (lo + lift, hi + lift);
            let started = self.started;
            let anim = self.shown.entry(b.id).or_insert_with(|| {
                if !started || held {
                    BinAnim::at(tlo, thi)
                } else {
                    BinAnim::at(tlo + Vec3::Y * DROP_IN, thi + Vec3::Y * DROP_IN)
                }
            });
            self.moving |= anim.step(tlo, thi, dt);
            let (alo, ahi) = anim.get();
            let bad = issues.iter().any(|i| i.id() == b.id);
            let base = if bad { [0.92, 0.18, 0.16] } else { COLORS[b.color as usize % COLORS.len()] };
            let k = if held || selected { 1.18 } else { 1.0 };
            let col = [base[0] * k, base[1] * k, base[2] * k, 1.0];
            if held {
                // Where it will land: each of its cells.
                let y = lo.y + 0.3;
                for (clo, chi) in cell_boxes(plan, b) {
                    let (a, c) = (clo + Vec3::new(1.0, 0.0, 1.0), chi - Vec3::new(1.0, 0.0, 1.0));
                    sc.quad(
                        [
                            Vec3::new(a.x, y, a.z),
                            Vec3::new(a.x, y, c.z),
                            Vec3::new(c.x, y, c.z),
                            Vec3::new(c.x, y, a.z),
                        ],
                        Vec3::Y,
                        [0.15, 0.85, 0.95, 0.0],
                    );
                }
            }
            let room = b.has_room_inside();
            let ext = plan.ext_mm(b);
            let key = (
                b.w,
                b.d,
                b.h,
                ext.map(|e| (e * 100.0).round() as i64),
                b.off.clone(),
                room && b.inside.label,
                room && b.inside.scoop,
            );
            let mesh = self.bins.entry(key.clone()).or_insert_with(|| {
                let shell = Inside { label: key.5, scoop: key.6, ..Inside::default() };
                FlatMesh::new(&gridplanner_geom::bin_shape_with(b.w as u32, b.d as u32, b.h, ext, &b.off, &shell))
            });
            // The mesh fits the target box; stretch it onto the box drawn this frame.
            let scale = (ahi - alo) / (hi - lo).max(Vec3::splat(1e-3));
            let at = alo + (mesh_origin(plan, b) - lo) * scale;
            sc.mesh_scaled(mesh, at, scale, col);
            let (inside, live) = shown_dividers(s, b);
            // Divider tops are level with each other and lit alike: draw them a shade darker so the
            // compartments read from above.
            let k = if s.editing == Some(b.id) { 0.62 } else { 0.86 };
            dividers(&mut sc, plan, b, &inside, at, scale, [col[0] * k, col[1] * k, col[2] * k, 1.0]);
            if let Some(d) = live {
                let one = Inside { dividers: vec![d], ..Inside::default() };
                dividers(&mut sc, plan, b, &one, at, scale, [0.20, 0.90, 1.0, 1.0]);
            }
            if s.editing == Some(b.id) && s.paint {
                paint_grid(&mut sc, plan, b);
            } else if s.editing == Some(b.id) && room {
                edit_grid(&mut sc, plan, b);
            }
            if selected && !held && editing.is_none() {
                let c = if bad { [1.0, 0.45, 0.4, 0.0] } else { [0.95, 0.95, 1.0, 0.0] };
                sc.outline(alo - Vec3::splat(0.6), ahi + Vec3::splat(0.6), 0.45, c);
            }
            let handle = match (resizing, s.hover) {
                (Some((id, h)), _) if id == b.id => Some((h, true)),
                (None, Some((id, h))) if id == b.id => Some((h, false)),
                _ => None,
            };
            if let Some((h, active)) = handle {
                let c = if active { [0.30, 0.95, 1.0, 0.0] } else { [0.20, 0.75, 0.95, 0.0] };
                handle_slab(&mut sc, alo, ahi, h, c);
            }
            // Other bins fade and then leave, so none stands in front of the bin being edited.
            if ghost {
                sc.ghostable(from, true);
            }
        }
        self.started = true;
        sc.into_world()
    }
}

impl Compositor<State> for View3d {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        let dt = (f.dt as f32).clamp(0.0, 0.1);
        self.moving = false;
        let st = &f.rt.state;
        let target = st.cam;
        let cam = self.cam.get_or_insert(target);
        if st.fly != self.fly.seen {
            self.fly.seen = st.fly;
            self.fly.on = true;
            self.fly.quick = st.fly_quick;
        }
        let moving =
            if self.fly.on { self.fly.step(cam, &target, dt) } else { cam.ease(&target, 1.0 - (-dt * 14.0).exp()) };
        self.fly.on &= moving;
        let cam = *cam;
        // The rest of the drawer fades out while a bin is being edited, and back in after.
        let goal = if st.editing.is_some() { 1.0 } else { 0.0 };
        let (g, v) = FLY.sample(self.ghost[0], self.ghost[1], goal, dt);
        self.ghost = if (g - goal).abs() < 1e-3 && v.abs() < 1e-2 { [goal, 0.0] } else { [g, v] };
        self.viewport.ghost = self.ghost[0];
        self.moving |= moving || self.ghost[0] != goal;
        let live = self.live(&f.rt.state, dt);
        let plan = f.rt.state.ed.plan.clone();
        let key = drawer_key(&plan.drawer);
        self.viewport.render(f, SLOT, |aspect| cam.view_proj(aspect), key, || fixed(&plan), &live);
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
