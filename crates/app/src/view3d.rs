//! The compositor: the drawer, its baseplate preview and the bins, drawn in 3D at the viewport as
//! a technical drawing (see `theme`).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};

use gridplanner_core::{
    Axis, BASEPLATE_H, Bin, Colours, DIVIDER_MARGIN, Divider, DividerGrid, Drawer, Edge, EdgeProfile, Inside, ItemKind,
    LIP, LabelText, PITCH, Plan, PlateLayout, UNIT, WallItem,
};
use gridplanner_render3d::{
    Camera, FlatMesh, Glow, Ground, Scene, SceneData, SceneStyle, Stroke, Vec2, Vec3, View, Viewport3d, feature_edges,
};
use rune::Spring;
use rune::compose::{Compositor, Frame};

use crate::{
    Gesture, Handle, SLOT, State, bin_box, bin_origin, cell_boxes, fmt_dim, grid_lines, inside_plane, mesh_origin,
    shown_dividers, shown_items,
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
/// room, its tabs, scoops and dividers, the edge profiles of its extended sides, and the corner
/// fillet (its bits); a divider being drawn or moved isn't in it but a box on top, with its
/// fillets, so that stays live. Last, a hash of its tool pockets, what its tabs say and where it is
/// coloured (in which filament isn't in it).
type MeshKey = (i32, i32, u32, [i64; 4], Vec<[i32; 2]>, Vec<[i64; 5]>, Vec<[i64; 4]>, [String; 4], u64, u64);

/// A hash of a bin's pockets, everything that shapes their cut, of the text cut in its tabs and how
/// it is turned, and of where it is coloured.
fn cuts_key(pockets: &[gridplanner_core::Pocket], tabs: &[WallItem], colours: &Colours) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for q in pockets {
        for v in q.rings.iter().flatten().flatten().chain(&q.pos).chain([&q.angle, &q.depth, &q.clearance]) {
            v.to_bits().hash(&mut h);
        }
        for f in &q.fingers {
            (f.at.to_bits(), f.d.to_bits()).hash(&mut h);
        }
    }
    for t in tabs {
        (t.text, (!t.text.is_empty()).then_some(t.turn)).hash(&mut h);
    }
    (colours.rim.map(|r| r.height.to_bits()), colours.pocket.map(|l| l.walls), colours.text.is_some()).hash(&mut h);
    h.finish()
}

/// In the bin editor, the pockets' outlines on the fill's top: red where one runs into the walls,
/// and one being dragged where it would go. The picked one and the one under the pointer are lit
/// up instead, `mesh` being the bin's, drawn at `place` (where, and how stretched).
fn pocket_marks(
    sc: &mut Scene,
    s: &State,
    plan: &Plan,
    b: &Bin,
    st: &SceneStyle,
    mesh: Option<&BinMesh>,
    place: (Vec3, Vec3),
) {
    let o = bin_origin(plan, b);
    let fp = plan.footprint(b);
    let y = inside_plane(plan, b) + 0.3;
    let w = |p: &[f64; 2]| Vec3::new((o[0] + p[0]) as f32, y, (o[1] + p[1]) as f32);
    let under = |s: Stroke| st.highlight_edge.with_width(s.width + 2.0 * st.highlight_edge.width);
    for (i, q) in b.inside.pockets.iter().enumerate() {
        let mut q = q.clone();
        let mut dragged = false;
        match s.gesture {
            Gesture::PocketMove { id, index, pos, moved, .. } if id == b.id && index == i => {
                (q.pos, dragged) = (pos, moved);
            }
            Gesture::FingerDrag { id, index, finger, at, moved } if id == b.id && index == i => {
                if let Some(f) = q.fingers.get_mut(finger) {
                    f.at = at;
                }
                dragged = moved;
            }
            _ => {}
        }
        let picked = s.pocket == Some(i);
        let bad = b.inside.pocket_problem(&fp, Some(i), &q).is_some();
        let glow = match (picked, bad) {
            (true, true) => Some(Glow::Invalid),
            (true, false) => Some(Glow::Selected),
            (false, _) => (s.over_pocket == Some(i)).then_some(Glow::Hovered),
        };
        let look = if bad { st.invalid.line } else { st.selected.line };
        let part = mesh.and_then(|m| m.pockets.get(i)).filter(|_| !dragged);
        let strokes = match (glow, part) {
            (Some(glow), Some(part)) => {
                sc.highlight_mesh(part, place.0, place.1, glow);
                vec![]
            }
            _ if picked => vec![under(look), look],
            _ if bad => vec![st.invalid.line.with_width(2.0)],
            _ => vec![Stroke::solid(st.resize_hint, 1.2)],
        };
        for r in q.top_cut().iter().flatten() {
            for stroke in &strokes {
                for k in 0..r.len() {
                    sc.line(w(&r[k]), w(&r[(k + 1) % r.len()]), *stroke);
                }
            }
        }
        // The picked finger hole's centre, so it reads as the one the size applies to.
        if picked && let Some(f) = q.fingers.get(s.finger) {
            let c = q.finger_centre(f);
            let r = gridplanner_core::circle(c, 3.0);
            for stroke in [under(look), look] {
                for k in 0..r.len() {
                    sc.line(w(&r[k]), w(&r[(k + 1) % r.len()]), stroke);
                }
            }
        }
    }
}

fn mm(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// Draws a tab or scoop there is no mesh with yet, in its own shape: solid in `col`, lit up as
/// `glow`. Returns its middle.
#[allow(clippy::too_many_arguments)]
fn draw_item(sc: &mut Scene, plan: &Plan, b: &Bin, kind: ItemKind, it: &WallItem, col: [f32; 4], glow: Glow) -> Vec3 {
    let m = gridplanner_geom::item_shape(&plan.footprint(b), plan.ext_mm(b), &b.inside, b.h, kind, it);
    let from = sc.mark();
    sc.mesh(&FlatMesh::new(&m), mesh_origin(plan, b), lit(col));
    sc.highlight(from, glow, false);
    let l = sc.lit.last().expect("a shape is not empty");
    (Vec3::from(l.lo) + Vec3::from(l.hi)) / 2.0
}

/// With the Label or Scoop tool: each stretch of wall it can use as a line along the wall's
/// face, and a ghost of the tab or scoop a click would add near the pointer (see `crate::aim`),
/// mustard when it can go there and red when it
/// can't, with a chip giving its width (the hint line says why one can't go).
#[allow(clippy::too_many_arguments)]
fn item_hints(
    sc: &mut Scene,
    s: &State,
    plan: &Plan,
    b: &Bin,
    kind: ItemKind,
    st: &SceneStyle,
    project: &dyn Fn(Vec3) -> Option<Vec2>,
) {
    let o = bin_origin(plan, b);
    let fp = plan.footprint(b);
    let y = inside_plane(plan, b) + 0.3;
    let line = Stroke::solid(st.resize_hint, 2.0);
    let under = st.wall_under.with_width(4.0);
    for r in b.inside.walls(&fp) {
        // Clear of the stacking lip's overhang on outer walls, which hides the wall's face from
        // above.
        let face = if r.outer { 3.6 } else { 1.0 };
        let it = WallItem::new(r.facing, r.at, r.from + 1.5, r.to - 1.5);
        let [p, q] = [it.point(it.from, face), it.point(it.to, face)];
        let w = |p: [f64; 2]| Vec3::new((o[0] + p[0]) as f32, y, (o[1] + p[1]) as f32);
        sc.line(w(p), w(q), under);
        sc.line(w(p), w(q), line);
    }
    let Some(place) = s.ghost else { return };
    let ok = place.result.is_ok();
    let (fill, glow) = if ok { (st.wall, Glow::Hovered) } else { (st.bad, Glow::Invalid) };
    let mid = draw_item(sc, plan, b, kind, &place.item, fill, glow);
    // The scene's lettering has digits only: the reason goes on the hint line.
    let text = if ok { format!("{} mm", fmt_dim(place.item.width())) } else { "×".to_string() };
    if let Some(c) = project(mid) {
        chip(sc, c, &text, st, !ok);
    }
}

/// A readout chip beside screen point `c`: mustard, or red for a reason something can't go.
fn chip(sc: &mut Scene, c: Vec2, text: &str, st: &SceneStyle, bad: bool) {
    let tw = gridplanner_render3d::text_width(text) * 9.0;
    let at = c + Vec2::new(tw / 2.0 + 22.0, 0.0);
    let half = Vec2::new(tw / 2.0 + 7.0, 9.0);
    sc.screen_rect(at - half - 1.0, at + half + 1.0, st.readout_border);
    sc.screen_rect(at - half, at + half, if bad { st.bad } else { st.readout });
    sc.screen_text(at, 9.0, text, Stroke::solid(if bad { st.readout_border } else { st.readout_text }, 1.3));
}

/// A bin's mesh and the edges its line work draws.
#[derive(Default)]
struct BinMesh {
    mesh: FlatMesh,
    /// How many of its vertices, the first ones, are its floor's, and how far over that is clear of
    /// lines (see `floor_first`).
    floor: (usize, f32),
    /// The floors of the letters cut in its tabs, drawn darker so they read from afar; or their tops
    /// where another filament fills them.
    letters: FlatMesh,
    /// Its coloured top, and its pockets' coloured surface with its floors first, as `floor`.
    rim: FlatMesh,
    lining: FlatMesh,
    lining_floor: (usize, f32),
    edges: Vec<gridplanner_render3d::Edge>,
    /// What of it is each of its tabs' and scoops', and each of its pockets', to light up.
    items: Vec<(ItemKind, WallItem, FlatMesh)>,
    pockets: Vec<FlatMesh>,
    /// The size of the box it was built for, and where its origin is in that.
    size: Vec3,
    origin: Vec3,
}

impl BinMesh {
    /// The surface of the bin's tab or scoop `index`, which is `it`: while its next mesh is being
    /// built, the one it has in this one.
    fn item(&self, kind: ItemKind, index: usize, it: &WallItem) -> Option<&FlatMesh> {
        let own = || self.items.iter().filter(|i| i.0 == kind);
        own().find(|i| i.1 == *it).or_else(|| own().nth(index)).map(|i| &i.2)
    }
}

/// The bins' meshes, by what shapes them. Rounding every edge takes longer than a frame, so they
/// are built on threads of their own; until a bin's new one is there its last one is drawn,
/// stretched to fit.
struct Meshes {
    made: HashMap<MeshKey, BinMesh>,
    /// The one each bin was last drawn with.
    last: HashMap<u32, MeshKey>,
    building: HashSet<MeshKey>,
    done: (Sender<Built>, Receiver<Built>),
}

/// A bin, and its mesh built for a key.
type Built = Box<(u32, MeshKey, BinMesh)>;

/// What is being dragged in a bin.
type Dragged = (Option<Divider>, Option<(ItemKind, WallItem)>);

impl Default for Meshes {
    fn default() -> Meshes {
        Meshes { made: HashMap::new(), last: HashMap::new(), building: HashSet::new(), done: channel() }
    }
}

impl Meshes {
    /// Built at once: the most at a time.
    const THREADS: usize = 6;
    /// Kept: the most, besides those in use. Every place a wall is put makes a new one.
    const KEPT: usize = 256;

    /// Takes the meshes that are ready, and drops what `plan` has no more use for.
    fn tidy(&mut self, plan: &Plan) {
        for (id, k, m) in self.done.1.try_iter().map(|b| *b) {
            self.building.remove(&k);
            self.last.insert(id, k.clone());
            self.made.insert(k, m);
        }
        self.last.retain(|id, _| plan.bin(*id).is_some());
        if self.made.len() > Meshes::KEPT {
            let used: HashSet<&MeshKey> = self.last.values().collect();
            self.made.retain(|k, _| used.contains(k));
        }
    }

    /// The mesh to draw bin `id` with, and whether it is the one for `key` or its last, while
    /// `build` is at work. `wait` puts building off (where there are no threads, during a drag).
    fn get(
        &mut self,
        id: u32,
        key: MeshKey,
        wait: bool,
        build: impl FnOnce() -> BinMesh + Send + 'static,
    ) -> (Option<&BinMesh>, bool) {
        if !self.made.contains_key(&key) {
            if cfg!(target_arch = "wasm32") || rune::is_headless() {
                if !wait || !self.last.contains_key(&id) {
                    self.made.insert(key.clone(), build());
                }
            } else if self.building.len() < Meshes::THREADS && self.building.insert(key.clone()) {
                let (key, done) = (key.clone(), self.done.0.clone());
                std::thread::spawn(move || {
                    // (One that fails draws nothing, rather than being waited for.)
                    let m = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)).unwrap_or_default();
                    done.send(Box::new((id, key, m)))
                });
            }
        }
        let ready = self.made.contains_key(&key);
        if ready {
            self.last.insert(id, key);
        }
        (self.last.get(&id).and_then(|k| self.made.get(k)), ready)
    }
}

/// Takes the floors of the letters in the tabs of a bin `units` tall out of its mesh.
fn split_letters(m: gridplanner_geom::Mesh, units: u32) -> (gridplanner_geom::Mesh, gridplanner_geom::Mesh) {
    let z = gridplanner_geom::inside_top(units) - gridplanner_geom::LABEL_DEPTH;
    let (floors, rest) = m.tri.iter().partition(|t| t.iter().all(|&i| (m.pos[i][2] - z).abs() < 1e-6));
    (gridplanner_geom::Mesh { pos: m.pos.clone(), tri: rest }, gridplanner_geom::Mesh { pos: m.pos, tri: floors })
}

/// How much darker than its bin the bottom of a letter is drawn.
const LETTERS: f32 = 0.55;

/// A bin's lines less those round its letters, given the letters' `floors`: small as they are,
/// from afar they would fill with ink.
fn unlettered(
    mut lines: Vec<gridplanner_render3d::Edge>,
    floors: &gridplanner_geom::Mesh,
) -> Vec<gridplanner_render3d::Edge> {
    let at = |x: f32, y: f32| [x, y].map(|v| (v * 1e3).round() as i64);
    let corners: HashSet<[i64; 2]> =
        floors.tri.iter().flatten().map(|&i| at(floors.pos[i][0] as f32, floors.pos[i][1] as f32)).collect();
    let z = floors.tri.first().map_or(f32::MAX, |t| floors.pos[t[0]][2] as f32) - 0.01;
    // (The lines are in drawer space, Y up.)
    let on = |p: [f32; 3]| p[1] > z && corners.contains(&at(p[0], p[2]));
    lines.retain(|e| !on(e.a) && !on(e.b));
    lines
}

/// Splits a mesh at the height `y`: what is under it, and what is over it.
fn split_at(m: &FlatMesh, y: f32) -> [FlatMesh; 2] {
    let mut out = [FlatMesh::default(), FlatMesh::default()];
    for t in m.0.as_chunks::<3>().0 {
        for (k, side) in out.iter_mut().enumerate() {
            let over = |v: &([f32; 3], [f32; 3])| if k == 0 { y - v.0[1] } else { v.0[1] - y };
            // (What lies right in the plane is under it.)
            if !t.iter().any(|v| over(v) > 0.0) && (k == 1 || t.iter().any(|v| over(v) < 0.0)) {
                continue;
            }
            let mut left = Vec::with_capacity(4);
            for (i, a) in t.iter().enumerate() {
                let b = &t[(i + 1) % 3];
                let (p, q) = (over(a), over(b));
                if p >= 0.0 {
                    left.push(*a);
                }
                if p * q < 0.0 {
                    let mid = |a: [f32; 3], b: [f32; 3]| Vec3::from(a).lerp(b.into(), p / (p - q)).to_array();
                    left.push((mid(a.0, b.0), mid(a.1, b.1)));
                }
            }
            side.0.extend((2..left.len()).flat_map(|i| [left[0], left[i - 1], left[i]]));
        }
    }
    out
}

/// Takes the coloured areas out of a bin's `mesh`: its top from the height `rim` up, and what is
/// the surface of its `pockets`, each up to a height. (A slicer gets them as solids: see
/// `gridplanner_geom::colour_bodies`.)
fn split_colours(mesh: &mut FlatMesh, rim: Option<f32>, pockets: &[(&FlatMesh, f32)]) -> (FlatMesh, FlatMesh) {
    let mut lining = FlatMesh::default();
    if !pockets.is_empty() {
        let at = |t: &[([f32; 3], [f32; 3]); 3]| t.map(|v| v.0.map(f32::to_bits));
        let of: HashMap<_, f32> =
            pockets.iter().flat_map(|(m, to)| m.0.as_chunks::<3>().0.iter().map(move |t| (at(t), *to))).collect();
        let mut rest = Vec::with_capacity(mesh.0.len());
        for t in mesh.0.as_chunks::<3>().0 {
            match of.get(&at(t)) {
                Some(to) => {
                    let [under, over] = split_at(&FlatMesh(t.to_vec()), *to);
                    lining.0.extend(under.0);
                    rest.extend(over.0);
                }
                None => rest.extend(t),
            }
        }
        mesh.0 = rest;
    }
    let mut top = FlatMesh::default();
    if let Some(y) = rim {
        [*mesh, top] = split_at(mesh, y);
    }
    (top, lining)
}

/// Puts the triangles first that make the floor inside a bin `units` tall: what faces up in the
/// lower half of its inside, where it has no lines (see `bin_lines`). Its feet's lines are close
/// under them. Returns how many vertices they are, and how far over them they may hide lines, mm: the
/// rest of the height, or up into the lip of a bin with no room inside.
fn floor_first(m: &mut FlatMesh, units: u32) -> (usize, f32) {
    let floor = gridplanner_geom::CAVITY_FLOOR as f32;
    let room = (gridplanner_geom::inside_top(units) as f32 - floor) / 2.0;
    let is = |t: &[([f32; 3], [f32; 3]); 3]| {
        let [a, b, c] = t.map(|v| Vec3::from(v.0));
        let n = t.iter().map(|v| Vec3::from(v.1).normalize_or_zero().y).fold(f32::INFINITY, f32::min);
        n > 0.2 && a.y.max(b.y).max(c.y) < floor + room.max(0.01)
    };
    let (on, off): (Vec<_>, Vec<_>) = m.0.as_chunks::<3>().0.iter().copied().partition(is);
    let count = on.len() * 3;
    m.0 = on.into_iter().chain(off).flatten().collect();
    (count, room.max(LIP as f32 * 0.6))
}

/// The lines drawn on a bin `units` tall: its creases, which are its lip's and its feet's, and its
/// outline. Its insides' rounded edges get none, only their shading.
fn bin_lines(m: &gridplanner_geom::Mesh, units: u32) -> Vec<gridplanner_render3d::Edge> {
    let top = gridplanner_geom::inside_top(units) as f32 + 0.01;
    let mut edges = feature_edges(m);
    edges.retain(|e| !(e.silhouette_only && e.a[1].max(e.b[1]) < top && e.na[1] + e.nb[1] > 0.02));
    // Where rounds meet in a tight spot, a facet or two may turn as hard as a crease.
    let at = |p: [f32; 3]| p.map(|v| (v * 1e3).round() as i64);
    let mut ends: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate().filter(|(_, e)| !e.silhouette_only) {
        for p in [e.a, e.b] {
            ends.entry(at(p)).or_default().push(i);
        }
    }
    let mut keep = vec![true; edges.len()];
    let mut seen: Vec<bool> = edges.iter().map(|e| e.silhouette_only).collect();
    for i in 0..edges.len() {
        let (mut run, mut todo, mut long) = (Vec::new(), vec![i], 0.0);
        while let Some(j) = todo.pop() {
            if std::mem::replace(&mut seen[j], true) {
                continue;
            }
            run.push(j);
            long += Vec3::from(edges[j].a).distance(edges[j].b.into());
            todo.extend([edges[j].a, edges[j].b].iter().flat_map(|p| &ends[&at(*p)]));
        }
        if long < SHORT_CREASE {
            run.into_iter().for_each(|j| keep[j] = false);
        }
    }
    let mut keep = keep.into_iter();
    edges.retain(|_| keep.next() == Some(true));
    edges
}

/// Creases shorter than this in all, mm, aren't drawn on a bin.
const SHORT_CREASE: f32 = 3.0;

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
    bins: Meshes,
    /// The divider, tab or scoop last drawn being dragged in a bin: it stays till the bin's mesh has it.
    dropped: HashMap<u32, Dragged>,
    /// Divider fillet meshes, by bin size, shape, dividers and radius.
    fillets: HashMap<String, FlatMesh>,
    /// Where each bin is drawn, springing toward where the plan puts it.
    shown: HashMap<u32, BinAnim>,
    /// Whether the first frame has been drawn: bins there appear in place; later ones drop in.
    started: bool,
    cam: Option<Camera>,
    fly: Fly,
    /// The ghost amount and its velocity.
    ghost: [f32; 2],
    /// What the tabs of the bin being edited say, and how long since that last changed, in seconds.
    typed: (Vec<LabelText>, f32),
    moving: bool,
}

/// Where there are no threads to build a bin on, one whose label is being typed waits until this
/// long after the last letter, in seconds.
const TYPED: f32 = 0.3;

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

/// Unlit colour (alpha 0 in the scene's vertex colours).
fn flat(c: [f32; 4]) -> [f32; 4] {
    [c[0], c[1], c[2], 0.0]
}

/// Lit colour (alpha 1).
fn lit(c: [f32; 4]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

/// The drafting grid on the floor: major lines continue the baseplate's cells past the drawer,
/// minor lines halve them, or in the bin editor mark the divider snap in use from the bin's corner.
fn ground(s: &State) -> Ground {
    let plan = s.plan();
    let d = plan.drawer;
    let g = plan.grid();
    let origin = [g.grid[0] as f32, g.grid[1] as f32];
    let (minor_origin, minor) = match s.editing.and_then(|id| plan.bin(id)) {
        Some(b) => {
            let f = plan.footprint_mm(b);
            let step = if b.inside.grid == DividerGrid::Mm { PITCH / 8.0 } else { b.inside.grid.step() };
            ([f[0] as f32, f[1] as f32], step as f32)
        }
        None => (origin, (PITCH / 2.0) as f32),
    };
    let (w, dd) = (d.width as f32, d.depth as f32);
    Ground {
        origin,
        minor_origin,
        major: PITCH as f32,
        minor,
        y: 0.0,
        center: [w / 2.0, dd / 2.0],
        radius: 0.75 * w.max(dd),
    }
}

/// The drawer, its walls and the baseplate preview: rebuilt only when the drawer changes. Drawn
/// as line work over flat fills a shade off the sheet.
fn fixed(plan: &Plan, st: &SceneStyle) -> SceneData {
    let mut sc = Scene::default();
    let d = plan.drawer;
    let (w, dd, h) = (d.width as f32, d.depth as f32, d.height as f32);
    sc.quad(
        [Vec3::new(0.0, -0.2, 0.0), Vec3::new(0.0, -0.2, dd), Vec3::new(w, -0.2, dd), Vec3::new(w, -0.2, 0.0)],
        Vec3::Y,
        flat(st.floor),
    );
    // The drawer: a dashed wireframe of its walls, and a red dashed line at the usable height.
    let ring = |sc: &mut Scene, y: f32, s: Stroke| {
        for (a, b) in [((0.0, 0.0), (w, 0.0)), ((w, 0.0), (w, dd)), ((w, dd), (0.0, dd)), ((0.0, dd), (0.0, 0.0))] {
            sc.line(Vec3::new(a.0, y, a.1), Vec3::new(b.0, y, b.1), s);
        }
    };
    for (x, z) in [(0.0, 0.0), (w, 0.0), (0.0, dd), (w, dd)] {
        sc.line(Vec3::new(x, 0.0, z), Vec3::new(x, h, z), st.drawer);
    }
    ring(&mut sc, h, st.drawer);
    ring(&mut sc, 0.0, st.drawer);
    if d.clearance > 0.3 {
        ring(&mut sc, d.usable_height() as f32, st.lid);
    }

    let layout = PlateLayout::new(&d);
    let g = layout.grid;
    let top = BASEPLATE_H as f32;
    for p in &layout.pieces {
        let preview = gridplanner_geom::piece_preview(&g, p, &layout.label(p));
        let fill = |n: Vec3| flat(if n.y.abs() > 0.7 { st.plate_top } else { st.plate_side });
        sc.mesh_by_normal(&FlatMesh::new(&preview.frame), Vec3::ZERO, fill);
        let edges = feature_edges(&preview.frame);
        sc.edges(&edges, Vec3::ZERO, Vec3::ONE, st.plate_edge);
        // The label plate a little lighter, so its cut-through digits read against the floor.
        let at = Vec3::new(0.0, 0.02, 0.0);
        sc.mesh_by_normal(&FlatMesh::new(&preview.label), at, |_| flat(st.label_plate));
        sc.edges(&feature_edges(&preview.label), at, Vec3::ONE, st.plate_edge);
        // Seams: dashed lines along sides shared with another piece, a pin wherever a grid line
        // crosses one.
        let [rx0, ry0, rx1, ry1] = p.rect.map(|v| v as f32);
        let y = top + 0.05;
        let pin = |sc: &mut Scene, x: f32, z: f32| {
            let c = Vec3::new(x, y, z);
            sc.line(c, c, Stroke::solid(st.pin, st.pin_size));
        };
        let lines = |from: f64, to: f64, origin: f64| {
            let k0 = ((from - origin) / PITCH).floor() as i32 + 1;
            let k1 = ((to - origin) / PITCH).ceil() as i32 - 1;
            (k0..=k1).map(move |k| origin + k as f64 * PITCH).filter(move |v| *v > from + 1.0 && *v < to - 1.0)
        };
        if p.edges[2] == Edge::Seam {
            sc.line(Vec3::new(rx1, y, ry0), Vec3::new(rx1, y, ry1), st.seam);
            for z in lines(p.rect[1], p.rect[3], g.grid[1]) {
                pin(&mut sc, rx1, z as f32);
            }
        }
        if p.edges[3] == Edge::Seam {
            sc.line(Vec3::new(rx0, y, ry1), Vec3::new(rx1, y, ry1), st.seam);
            for x in lines(p.rect[0], p.rect[2], g.grid[0]) {
                pin(&mut sc, x as f32, ry1);
            }
        }
    }
    let all = Scene::default().mark();
    sc.ghostable(all, false);
    sc.into_world()
}

/// A bin's dividers as boxes with their edges and their fillets (meshes kept in `cache`), with the
/// bin's mesh origin (its whole cells' centre, at its bottom) drawn at `at` and stretched by
/// `scale`, as `Scene::mesh_scaled` draws it.
#[allow(clippy::too_many_arguments)]
fn dividers(
    sc: &mut Scene,
    cache: &mut HashMap<String, FlatMesh>,
    plan: &Plan,
    b: &Bin,
    inside: &Inside,
    at: Vec3,
    scale: Vec3,
    col: [f32; 4],
    edge: Stroke,
) {
    let ext = plan.ext_mm(b);
    let f = plan.print.fillet;
    for [x0, y0, z0, x1, y1, z1] in
        gridplanner_geom::divider_boxes_fillet(b.w as u32, b.d as u32, b.h, ext, &b.edges, &b.off, inside, f)
    {
        let lo = at + Vec3::new(x0 as f32, z0 as f32, y0 as f32) * scale;
        let hi = at + Vec3::new(x1 as f32, z1 as f32, y1 as f32) * scale;
        sc.cuboid(lo, hi, col);
        sc.box_edges(lo, hi, edge);
    }
    if inside.dividers.is_empty() {
        return;
    }
    let key = format!(
        "{} {} {} {:?} {:?} {:?} {:?} {f}",
        b.w,
        b.d,
        b.h,
        ext.map(f64::to_bits),
        b.edges,
        b.off,
        inside.dividers
    );
    if !cache.contains_key(&key) {
        // Drawing a wall makes a new key each frame: keep the cache small.
        if cache.len() > 256 {
            cache.clear();
        }
        let m =
            gridplanner_geom::divider_fillets_preview(b.w as u32, b.d as u32, b.h, ext, &b.edges, &b.off, inside, f);
        cache.insert(key.clone(), FlatMesh::new(&m));
    }
    sc.mesh_scaled(&cache[&key], at, scale, col);
}

/// The snap grid over a bin whose dividers are being drawn: cell lines brighter, sub-cell lines
/// faint, and the margin by the walls left bare. On a shaped bin lines run over its cells only.
fn edit_grid(sc: &mut Scene, plan: &Plan, b: &Bin, st: &SceneStyle) {
    let o = bin_origin(plan, b);
    // Just under the divider tops, so walls hide the lines they stand on.
    let y = inside_plane(plan, b) - 0.3;
    let fp = plan.footprint(b);
    let [w, d] = fp.span;
    for (axis, across, len) in [(Axis::X, d, w), (Axis::Y, w, d)] {
        for at in grid_lines(b.inside.grid, across) {
            if at < DIVIDER_MARGIN || at > across - DIVIDER_MARGIN {
                continue;
            }
            let cell = (at / PITCH - (at / PITCH).round()).abs() < 1e-9;
            for [from, to] in fp.runs(axis == Axis::X, at, 0.01) {
                let from = if from < 1e-9 { 1.5 } else { from + 1.5 };
                let to = if to > len - 1e-9 { len - 1.5 } else { to - 1.5 };
                if to > from {
                    let [p, q] = Divider { axis, at, from, to }.ends();
                    let p = Vec3::new((o[0] + p[0]) as f32, y, (o[1] + p[1]) as f32);
                    let q = Vec3::new((o[0] + q[0]) as f32, y, (o[1] + q[1]) as f32);
                    sc.line(p, q, if cell { st.snap_cell } else { st.snap_fine });
                }
            }
        }
    }
}

/// While painting a bin's cells: every cell of its box outlined at the level it rests on, the ones
/// that are off filled faintly and dashed so they can be painted back.
fn paint_grid(sc: &mut Scene, plan: &Plan, b: &Bin, st: &SceneStyle) {
    let o = bin_origin(plan, b);
    let fp = plan.footprint(b);
    let y = (gridplanner_core::BIN_REST_Z + b.z as f64 * gridplanner_core::UNIT) as f32 + 0.4;
    for j in 0..fp.rows() {
        for i in 0..fp.cols() {
            let lo = Vec2::new((o[0] + fp.xs[i]) as f32 + 1.5, (o[1] + fp.ys[j]) as f32 + 1.5);
            let hi = Vec2::new((o[0] + fp.xs[i + 1]) as f32 - 1.5, (o[1] + fp.ys[j + 1]) as f32 - 1.5);
            let on = fp.cell(i as i64, j as i64);
            if !on {
                sc.soft_rect(lo, hi, y, 0.3, st.paint_off_fill);
            }
            let s = if on { st.paint_on } else { st.paint_off };
            let c = |x: f32, z: f32| Vec3::new(x, y + 0.2, z);
            sc.line(c(lo.x, lo.y), c(hi.x, lo.y), s);
            sc.line(c(hi.x, lo.y), c(hi.x, hi.y), s);
            sc.line(c(hi.x, hi.y), c(lo.x, hi.y), s);
            sc.line(c(lo.x, hi.y), c(lo.x, lo.y), s);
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
    sc.cuboid(a, b, flat(col));
}

/// The view's camera as the drawing sees it: drawer space has z toward the back, the world z
/// toward the viewer.
fn to_world(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z)
}

impl View3d {
    fn live(&mut self, s: &State, dt: f32, cam: &Camera, window: [f32; 2]) -> SceneData {
        let st = crate::theme::current().scene;
        let plan = s.plan();
        let issues = plan.issues();
        let mut sc = Scene::default();
        let size = Some(self.viewport.size_pt().unwrap_or(window));
        let project = |p: Vec3| size.and_then(|[w, h]| cam.project(to_world(p), w, h));
        // A dimension with its length lettered along it, upright on screen.
        let dim = |sc: &mut Scene, a: Vec3, b: Vec3, out: Vec3, off: f32, label: &str, size: f32, stroke: Stroke| {
            let (at, along) = sc.dimension(a, b, out, off, 0.0, stroke);
            let (Some(p), Some(q)) = (project(at), project(at + along)) else { return };
            let dir = q - p;
            // Off the line, on its outer side.
            let n = Vec2::new(-dir.y, dir.x).normalize_or_zero();
            let outer = project(at + out).map_or(n, |o| if (o - p).dot(n) < 0.0 { -n } else { n });
            sc.screen_text_along(p + outer * (size * 0.5 + 4.0), dir, size, label, stroke.with_width(1.1));
        };
        self.shown.retain(|id, _| plan.bin(*id).is_some());
        self.dropped.retain(|id, _| plan.bin(*id).is_some());
        self.bins.tidy(plan);
        let editing = s.editing.and_then(|id| plan.bin(id));
        let resizing = match s.gesture {
            Gesture::Resize { id, handle, .. } => Some((id, handle)),
            _ => None,
        };
        // The drawer's dimensions along its front and right side, on the floor (not in the editor).
        if editing.is_none() {
            let d = plan.drawer;
            let (w, dd) = (d.width as f32, d.depth as f32);
            let from = sc.mark();
            let label = |mm: f64| fmt_dim(d.units.from_mm(mm));
            dim(&mut sc, Vec3::ZERO, Vec3::new(w, 0.0, 0.0), -Vec3::Z, 24.0, &label(d.width), 10.0, st.dims);
            dim(&mut sc, Vec3::new(w, 0.0, 0.0), Vec3::new(w, 0.0, dd), Vec3::X, 24.0, &label(d.depth), 10.0, st.dims);
            sc.ghostable(from, true);
        }
        for b in &plan.bins {
            // In the bin editor everything but the edited bin fades out: the baseplate to a ghost.
            let from = sc.mark();
            let ghost = editing.is_some_and(|e| e.id != b.id);
            if let Some(e) = editing
                && b.z >= e.top()
                && b.meets(e)
            {
                // Bins stacked over the one being edited would hide it: outline them.
                let (lo, hi) = bin_box(plan, b);
                sc.box_edges(lo, hi, st.over_edited);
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
            let mut base = st.bins[b.color as usize % st.bins.len()];
            if bad {
                base = mix(base, st.bad, st.bad_mix);
            }
            if held {
                base = mix(base, [1.0; 4], 0.12);
            }
            let scale = (ahi - alo) / (hi - lo).max(Vec3::splat(1e-3));
            // A soft shadow where it rests, a little wider than the bin.
            if !held {
                for (clo, chi) in cell_boxes(plan, b) {
                    let (clo, chi) = (alo + (clo - lo) * scale, alo + (chi - lo) * scale);
                    sc.soft_rect(
                        Vec2::new(clo.x, clo.z),
                        Vec2::new(chi.x, chi.z),
                        lo.y + 0.15,
                        st.contact_spread,
                        st.contact,
                    );
                }
            } else {
                // Where it will land: each of its cells.
                for (clo, chi) in cell_boxes(plan, b) {
                    sc.soft_rect(
                        Vec2::new(clo.x, clo.z) + 1.0,
                        Vec2::new(chi.x, chi.z) - 1.0,
                        lo.y + 0.3,
                        0.5,
                        st.landing,
                    );
                }
            }
            let room = b.has_room_inside();
            let ext = plan.ext_mm(b);
            let (items, live_item) = shown_items(s, b);
            let (inside, live) = shown_dividers(s, b);
            let shell = if room {
                Inside {
                    dividers: inside.dividers,
                    tabs: items.tabs,
                    scoops: items.scoops,
                    pockets: b.inside.pockets.clone(),
                    ..Inside::default()
                }
            } else {
                Inside::default()
            };
            let item_keys = ItemKind::ALL
                .into_iter()
                .flat_map(|k| shell.items(k).iter().map(move |it| (k, it)))
                .map(|(k, it)| [k as i64 * 4 + it.facing as i64, mm(it.at), mm(it.from), mm(it.to), 0])
                .collect();
            let divider_keys = shell.dividers.iter().map(|d| [d.axis as i64, mm(d.at), mm(d.from), mm(d.to)]).collect();
            let codes = std::array::from_fn(|k| if ext[k] > 0.0 { b.edges[k].code() } else { String::new() });
            let fillet = plan.print.fillet;
            let texts: Vec<LabelText> = shell.tabs.iter().map(|t| t.text).collect();
            let colours = b.colours_built();
            let cuts = cuts_key(&shell.pockets, &shell.tabs, &colours);
            if s.editing == Some(b.id) {
                self.typed.1 += dt;
                if self.typed.0 != texts {
                    self.typed = (texts.clone(), 0.0);
                }
            }
            let key =
                (b.w, b.d, b.h, ext.map(mm), b.off.clone(), item_keys, divider_keys, codes, fillet.to_bits(), cuts);
            let edges = std::array::from_fn(|k| if ext[k] > 0.0 { b.edges[k] } else { EdgeProfile::Straight });
            let (size, origin) = (hi - lo, mesh_origin(plan, b) - lo);
            let (w, d, h, off) = (b.w as u32, b.d as u32, b.h, b.off.clone());
            let fp = plan.footprint(b);
            let build = move || {
                let m = gridplanner_geom::bin_filleted(w, d, h, ext, &edges, &off, &shell, fillet);
                let of = |k: ItemKind, it: &WallItem| gridplanner_geom::item_surface(&m, &fp, ext, &shell, h, k, it);
                let items = ItemKind::ALL.into_iter().flat_map(|k| shell.items(k).iter().map(move |it| (k, *it)));
                let items = items.map(|(k, it)| (k, it, FlatMesh::new(&of(k, &it)))).collect();
                let pocket = |i| FlatMesh::new(&gridplanner_geom::pocket_surface(&m, &fp, ext, &shell, h, i));
                let pockets: Vec<FlatMesh> = (0..shell.pockets.len()).map(pocket).collect();
                let lines = bin_lines(&m, h);
                let (m, floors) = split_letters(m, h);
                let edges = unlettered(lines, &floors);
                let mut mesh = FlatMesh::soft(&m);
                let lined: Vec<(&FlatMesh, f32)> = (pockets.iter().zip(&shell.pockets))
                    .filter_map(|(m, q)| Some((m, gridplanner_geom::lined_to(q, h, fillet, colours.pocket?) as f32)))
                    .collect();
                let rim = colours.rim.map(|r| (h as f64 * UNIT + LIP - r.height) as f32);
                let (rim, mut lining) = split_colours(&mut mesh, rim, &lined);
                let floor = floor_first(&mut mesh, h);
                let lining_floor = floor_first(&mut lining, h);
                let raise = if colours.text.is_some() { gridplanner_geom::LABEL_DEPTH } else { 0.0 };
                let letters = FlatMesh::new(&floors.translate([0.0, 0.0, raise]));
                BinMesh { mesh, floor, letters, rim, lining, lining_floor, edges, items, pockets, size, origin }
            };
            let sizing = cfg!(target_arch = "wasm32") && resizing.is_some_and(|(id, _)| id == b.id);
            // Nor is it built for every letter typed on a tab.
            let typing = cfg!(target_arch = "wasm32") && s.editing == Some(b.id) && self.typed.1 < TYPED;
            let (mesh, ready) = self.bins.get(b.id, key, sizing || typing, build);
            // The mesh fits the box it was built for; stretch it onto the box drawn this frame.
            let mut place = (alo, Vec3::ONE);
            if let Some(m) = mesh {
                let fit = (ahi - alo) / m.size.max(Vec3::splat(1e-3));
                place = (alo + m.origin * fit, fit);
                let from = sc.mark();
                sc.mesh_scaled(&m.mesh, place.0, fit, lit(base));
                let filament = |f: u8| {
                    let c = crate::filament_colour(f);
                    lit(if bad { mix(c, st.bad, st.bad_mix) } else { c })
                };
                let letters = colours.text.map_or(lit(mix(base, [0.0, 0.0, 0.0, 1.0], LETTERS)), filament);
                sc.mesh_scaled(&m.letters, place.0, fit, letters);
                sc.cover(from, m.floor.0, m.floor.1);
                if let Some(l) = colours.pocket {
                    let from = sc.mark();
                    sc.mesh_scaled(&m.lining, place.0, fit, filament(l.filament));
                    sc.cover(from, m.lining_floor.0, m.lining_floor.1);
                }
                if let Some(r) = colours.rim {
                    sc.mesh_scaled(&m.rim, place.0, fit, filament(r.filament));
                }
                if editing.is_none() {
                    if selected {
                        if bad {
                            sc.highlight(from, Glow::Invalid, false);
                        }
                        sc.highlight(from, Glow::Selected, true);
                    } else if s.over_bin == Some(b.id) {
                        sc.highlight(from, Glow::Hovered, false);
                    }
                }
                sc.edges(&m.edges, place.0, fit, st.bin_edge);
            }
            self.moving |= !ready && !sizing;
            let at = alo + origin * scale;
            // What was just let go shows until the mesh has it.
            let (live, live_item) = if live.is_some() || live_item.is_some() {
                self.dropped.insert(b.id, (live, live_item));
                (live, live_item)
            } else if ready {
                self.dropped.remove(&b.id);
                (live, live_item)
            } else {
                self.dropped.get(&b.id).copied().unwrap_or_default()
            };
            if let Some(d) = live {
                let one = Inside { dividers: vec![d], ..Inside::default() };
                dividers(
                    &mut sc,
                    &mut self.fillets,
                    plan,
                    b,
                    &one,
                    at,
                    scale,
                    flat(st.wall),
                    st.wall_under.with_width(1.2),
                );
                // Its length, in a chip beside it.
                let o = bin_origin(plan, b);
                let [p, q] = d.ends();
                let y = inside_plane(plan, b);
                let mid = Vec3::new((o[0] + (p[0] + q[0]) / 2.0) as f32, y, (o[1] + (p[1] + q[1]) / 2.0) as f32);
                if let Some(c) = project(mid) {
                    let text = format!("{} mm", fmt_dim(d.to - d.from));
                    let tw = gridplanner_render3d::text_width(&text) * 9.0;
                    let at = c + Vec2::new(tw / 2.0 + 22.0, 0.0);
                    let half = Vec2::new(tw / 2.0 + 7.0, 9.0);
                    sc.screen_rect(at - half - 1.0, at + half + 1.0, st.readout_border);
                    sc.screen_rect(at - half, at + half, st.readout);
                    sc.screen_text(at, 9.0, &text, Stroke::solid(st.readout_text, 1.3));
                }
            }
            if s.editing == Some(b.id) {
                // The tab or scoop being dragged or placed, and the one picked.
                if let Some((kind, it)) = live_item {
                    let fp = plan.footprint(b);
                    // (One just let go was checked then.)
                    let ok = match s.gesture {
                        Gesture::ItemDrag { kind, index, .. } => {
                            b.inside.check_item(&fp, kind, &b.inside.snap_item(&fp, it), Some((kind, index))).is_ok()
                        }
                        Gesture::ItemPlace { .. } => {
                            b.inside.check_item(&fp, kind, &b.inside.snap_item(&fp, it), None).is_ok()
                        }
                        _ => true,
                    };
                    // One there already stays as it is, picked; a new one is solid like its ghost.
                    let new = s.item.is_none();
                    let (col, glow) = match (ok, new) {
                        (false, _) => (st.bad, Glow::Invalid),
                        (true, true) => (st.wall, Glow::Hovered),
                        (true, false) => (base, Glow::Selected),
                    };
                    let mid = draw_item(&mut sc, plan, b, kind, &it, col, glow);
                    // Its width, in a chip beside it.
                    if let Some(c) = project(mid) {
                        chip(&mut sc, c, &format!("{} mm", fmt_dim(it.width())), &st, false);
                    }
                } else if let Some((kind, i)) = s.item
                    && let Some(it) = b.inside.items(kind).get(i)
                    && let Some(part) = mesh.and_then(|m| m.item(kind, i, it))
                {
                    sc.highlight_mesh(part, place.0, place.1, Glow::Selected);
                }
                // The one under the pointer, which a click would pick.
                if let Some((kind, i)) = s.over.filter(|o| Some(*o) != s.item && live_item.is_none())
                    && let Some(it) = b.inside.items(kind).get(i)
                    && let Some(part) = mesh.and_then(|m| m.item(kind, i, it))
                {
                    sc.highlight_mesh(part, place.0, place.1, Glow::Hovered);
                }
                if room {
                    pocket_marks(&mut sc, s, plan, b, &st, mesh, place);
                }
                if let Some(kind) = s.tool.item()
                    && room
                    && !matches!(s.gesture, Gesture::ItemDrag { .. } | Gesture::ItemPlace { .. })
                {
                    item_hints(&mut sc, s, plan, b, kind, &st, &project);
                }
            }
            if s.editing == Some(b.id) && s.tool == crate::Tool::Paint {
                paint_grid(&mut sc, plan, b, &st);
            } else if s.editing == Some(b.id) && room {
                edit_grid(&mut sc, plan, b, &st);
            }
            if selected && !held {
                let dims = st.dims_selected;
                if editing.is_none() {
                    // Handles on its sides.
                    let mid = (alo + ahi) / 2.0;
                    for p in [
                        Vec3::new(alo.x, ahi.y, mid.z),
                        Vec3::new(ahi.x, ahi.y, mid.z),
                        Vec3::new(mid.x, ahi.y, alo.z),
                        Vec3::new(mid.x, ahi.y, ahi.z),
                    ] {
                        if let Some(c) = project(p) {
                            sc.screen_rect(c - 5.0, c + 5.0, st.handle_border);
                            sc.screen_rect(c - 3.5, c + 3.5, st.handle);
                        }
                    }
                    let u = plan.drawer.units;
                    let w = fmt_dim(u.from_mm((ahi.x - alo.x) as f64));
                    let h = fmt_dim(u.from_mm((ahi.y - alo.y) as f64));
                    dim(&mut sc, alo, Vec3::new(ahi.x, alo.y, alo.z), -Vec3::Z, 14.0, &w, 9.0, dims);
                    let out = Vec3::new(1.0, 0.0, -0.6).normalize();
                    dim(
                        &mut sc,
                        Vec3::new(ahi.x, alo.y, alo.z),
                        Vec3::new(ahi.x, ahi.y, alo.z),
                        out,
                        10.0,
                        &h,
                        9.0,
                        dims,
                    );
                } else {
                    // In the bin editor: its width and depth along the front and right at the top.
                    let u = plan.drawer.units;
                    let y = ahi.y;
                    let w = fmt_dim(u.from_mm((ahi.x - alo.x) as f64));
                    let d = fmt_dim(u.from_mm((ahi.z - alo.z) as f64));
                    let (a, b2, c) =
                        (Vec3::new(alo.x, y, alo.z), Vec3::new(ahi.x, y, alo.z), Vec3::new(ahi.x, y, ahi.z));
                    dim(&mut sc, a, b2, -Vec3::Z, 10.0, &w, 10.0, dims);
                    dim(&mut sc, b2, c, Vec3::X, 10.0, &d, 10.0, dims);
                }
            }
            let handle = match (resizing, s.hover) {
                (Some((id, h)), _) if id == b.id => Some((h, true)),
                (None, Some((id, h))) if id == b.id => Some((h, false)),
                _ => None,
            };
            if let Some((h, active)) = handle {
                let c = if active { st.resize_hint } else { mix(st.resize_hint, base, 0.35) };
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
        self.viewport.style = crate::theme::current().scene;
        self.viewport.ground = ground(&f.rt.state);
        self.moving |= moving || self.ghost[0] != goal;
        let scale = self.viewport.scale();
        let window = [f.size.0 as f32 / scale, f.size.1 as f32 / scale];
        let live = self.live(&f.rt.state, dt, &cam, window);
        let plan = f.rt.state.ed.plan.clone();
        let key = drawer_key(&plan.drawer);
        let style = self.viewport.style;
        let view = |aspect| View { view_proj: cam.view_proj(aspect), eye: cam.eye() };
        self.viewport.render(f, SLOT, view, key, || fixed(&plan, &style), &live);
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

#[cfg(test)]
#[path = "line_tests.rs"]
mod line_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gridplanner_core::Pad;
    use gridplanner_render3d::{Lit, Preset};

    const VIEW: [f32; 2] = [1280.0, 800.0];

    /// What is drawn once everything is built and at rest.
    pub(super) fn settled(s: &State) -> SceneData {
        let mut v = View3d::default();
        for _ in 0..1000 {
            v.moving = false;
            let d = v.live(s, 1.0, &s.cam, VIEW);
            if !v.moving {
                return d;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("never at rest");
    }

    /// Whether any of what `l` lights up is at the point `p` of the view.
    fn covers(d: &SceneData, l: &Lit, cam: &Camera, p: Vec2) -> bool {
        d.tris[l.tris.start as usize..l.tris.end as usize].as_chunks::<3>().0.iter().any(|t| {
            let c = [0, 1, 2].map(|k| cam.project(t[k].pos.into(), VIEW[0], VIEW[1]).unwrap());
            let side = [0, 1, 2].map(|k| (c[(k + 1) % 3] - c[k]).perp_dot(p - c[k]));
            side.iter().all(|s| *s >= 0.0) || side.iter().all(|s| *s <= 0.0)
        })
    }

    #[test]
    fn a_selected_bins_outline_follows_its_shape_not_its_box() {
        let mut s = State::new(crate::shaped_plan());
        let shaped: Vec<Bin> = s.plan().bins.iter().filter(|b| !b.off.is_empty()).cloned().collect();
        assert!(shaped.len() > 1);
        for b in &shaped {
            s.selected = Some(b.id);
            let (lo, hi) = bin_box(s.plan(), b);
            let mid = (lo + hi) / 2.0;
            s.cam = Camera { dist: 500.0, target: Vec3::new(mid.x, mid.y, -mid.z), ..s.cam };
            s.cam.pitch = 1.55;
            let d = settled(&s);
            let [l] = &d.lit[..] else { panic!("{:?}", d.lit) };
            assert!(l.glow == Glow::Selected && l.through);
            let (o, fp) = (bin_origin(s.plan(), b), s.plan().footprint(b));
            let (mut on, mut off) = (0, 0);
            for (j, i) in (0..fp.rows()).flat_map(|j| (0..fp.cols()).map(move |i| (j, i))) {
                for q in [[0.5, 0.5], [0.3, 0.5], [0.7, 0.5], [0.5, 0.3], [0.5, 0.7]] {
                    let [x, y] = [(&fp.xs, i, q[0]), (&fp.ys, j, q[1])].map(|(v, k, t)| v[k] + (v[k + 1] - v[k]) * t);
                    let p = Vec3::new((o[0] + x) as f32, hi.y, (o[1] + y) as f32);
                    let p = s.cam.project(to_world(p), VIEW[0], VIEW[1]).unwrap();
                    let is = fp.cell(i as i64, j as i64);
                    assert_eq!(covers(&d, l, &s.cam, p), is, "bin {} cell {i}, {j} at {q:?}", b.id);
                    *(if is { &mut on } else { &mut off }) += 1;
                }
            }
            assert!(on > 0 && off > 0);
        }
    }

    #[test]
    fn a_bin_is_lit_whole_where_it_is_picked_or_under_the_pointer() {
        let mut s = State::new(crate::sample_plan());
        s.camera(Preset::Iso);
        for b in s.plan().bins.clone() {
            s.selected = Some(b.id);
            s.over_bin = Some(b.id);
            let d = settled(&s);
            let [l] = &d.lit[..] else { panic!("{:?}", d.lit) };
            assert_eq!(l.glow, Glow::Selected, "picked wins over hovered");
            // As far as it reaches, its cells extended into the drawer's padding too.
            let (lo, hi) = bin_box(s.plan(), &b);
            let (lo, hi) = (Vec3::new(lo.x, lo.y, -hi.z), Vec3::new(hi.x, hi.y, -lo.z));
            let off = (Vec3::from(l.lo) - lo).abs().max((Vec3::from(l.hi) - hi).abs());
            assert!(off.max_element() < 0.05, "bin {}: {:?} to {:?}, not {lo} to {hi}", b.id, l.lo, l.hi);
        }
        let [a, b] = [0, 1].map(|k| s.plan().bins[k].id);
        (s.selected, s.over_bin) = (Some(a), Some(b));
        let glows: Vec<_> = settled(&s).lit.iter().map(|l| (l.glow, l.through)).collect();
        assert_eq!(glows, [(Glow::Selected, true), (Glow::Hovered, false)]);
        s.selected = None;
        s.look_away();
        assert!(settled(&s).lit.is_empty());
    }

    #[test]
    fn the_ground_grid_continues_the_baseplate_cells() {
        let mut s = State::new(crate::sample_plan());
        for pad in [[Pad::Start, Pad::End], [Pad::Even, Pad::Even], [Pad::End, Pad::Start]] {
            let mut d = s.plan().drawer;
            d.pad = pad;
            s.set_drawer(|x| *x = d);
            let g = s.plan().grid();
            let gr = ground(&s);
            assert_eq!(gr.origin, [g.grid[0] as f32, g.grid[1] as f32]);
            assert_eq!((gr.major, gr.minor), (42.0, 21.0));
            assert_eq!(gr.minor_origin, gr.origin);
        }
        let b = s.plan().bins[0].clone();
        s.editing = Some(b.id);
        let f = s.plan().footprint_mm(&b);
        let gr = ground(&s);
        assert_eq!(gr.minor_origin, [f[0] as f32, f[1] as f32]);
        assert_eq!(gr.minor, b.inside.grid.step() as f32);
    }

    #[test]
    fn a_bins_last_mesh_stands_in_until_its_new_one_is_built() {
        let s = State::new(crate::sample_plan());
        let id = s.plan().bins[0].id;
        let key = |w: i32| (w, 1, 3, [0; 4], vec![], vec![], vec![], Default::default(), 0, 0);
        let built = |w: f32| move || BinMesh { size: Vec3::splat(w), ..BinMesh::default() };
        let mut meshes = Meshes::default();
        let wait = |meshes: &mut Meshes, w: i32| {
            for _ in 0..500 {
                meshes.tidy(s.plan());
                if meshes.get(id, key(w), false, built(w as f32)).1 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            panic!("never built");
        };
        let (mesh, ready) = meshes.get(id, key(1), false, built(1.0));
        assert!(mesh.is_none() && !ready);
        wait(&mut meshes, 1);
        let (mesh, ready) = meshes.get(id, key(2), false, built(2.0));
        assert!(!ready && mesh.is_some_and(|m| m.size.x == 1.0), "its last one meanwhile");
        wait(&mut meshes, 2);
        assert!(meshes.get(id, key(2), false, built(9.0)).0.is_some_and(|m| m.size.x == 2.0));
        // One that can't be built isn't waited for.
        std::panic::set_hook(Box::new(|_| {}));
        meshes.get(id, key(3), false, || panic!("no such bin"));
        wait(&mut meshes, 3);
    }
}

#[cfg(test)]
mod colour_tests {
    use gridplanner_core::Print;

    use super::*;

    fn area(m: &FlatMesh) -> f32 {
        let of = |t: &[([f32; 3], [f32; 3]); 3]| {
            let [a, b, c] = t.map(|v| Vec3::from(v.0));
            (b - a).cross(c - a).length() / 2.0
        };
        m.0.as_chunks::<3>().0.iter().map(of).sum()
    }

    /// Splitting a bin's surface by colour loses none of it, and puts each part where it goes.
    #[test]
    fn colours_split_a_surface_whole() {
        let mut s = State::default();
        super::super::scene_editor_pliers(&mut s);
        let plan = s.plan();
        let b = &plan.bins[0];
        let (fp, fillet) = (plan.footprint(b), Print::FILLET);
        let straight = [EdgeProfile::Straight; 4];
        let m =
            gridplanner_geom::bin_filleted(b.w as u32, b.d as u32, b.h, [0.0; 4], &straight, &[], &b.inside, fillet);
        let pocket = FlatMesh::new(&gridplanner_geom::pocket_surface(&m, &fp, [0.0; 4], &b.inside, b.h, 0));
        let whole = FlatMesh::soft(&m);
        let [top, floor, _] = b.inside.pockets[0].levels(b.h);
        // Heights with corners right on them, and one with none.
        for to in [top, floor, floor + fillet, floor + 3.3] {
            for rim in [b.h as f64 * UNIT, b.h as f64 * UNIT + 1.7] {
                let mut rest = whole.clone();
                let (high, lining) = split_colours(&mut rest, Some(rim as f32), &[(&pocket, to as f32)]);
                let sum = area(&rest) + area(&high) + area(&lining);
                assert!((sum / area(&whole) - 1.0).abs() < 1e-4, "{to} {rim}: {sum} of {}", area(&whole));
                assert!(!lining.0.is_empty() && lining.0.iter().all(|v| v.0[1] <= to as f32 + 1e-4));
                assert!(!high.0.is_empty() && high.0.iter().all(|v| v.0[1] >= rim as f32 - 1e-4));
                assert!(rest.0.iter().all(|v| v.0[1] <= rim as f32 + 1e-4));
            }
        }
    }
}
