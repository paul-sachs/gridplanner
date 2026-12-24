use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3, Vec4};
use gridplanner_geom::Mesh;

use crate::edges::{CREASE_COS, Edge};
use crate::style::Stroke;

/// One vertex: position (Y up, mm), normal, and colour. Alpha 0 draws unlit (lines, overlays),
/// 1 lit; 2 to 5 likewise, fading with the viewport's ghost amount (see `Scene::ghostable`);
/// `HIDDEN` isn't drawn, but can be highlighted.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub col: [f32; 4],
}

/// The colour of a vertex only there to be highlighted (see `Scene::highlight_mesh`).
const HIDDEN: [f32; 4] = [0.0, 0.0, 0.0, -1.0];

/// How a highlighted surface is lit up (see `SceneStyle::selected` and its like).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glow {
    Selected,
    Hovered,
    Invalid,
}

/// Triangles to highlight: a range of `SceneData::tris`, and the box they are in. The tint covers
/// what shows of them, and the line follows its outline on screen; with `through`, a faint line
/// goes on round what something hides of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub tris: std::ops::Range<u32>,
    pub glow: Glow,
    pub through: bool,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

/// Triangles facing up that no line is on: a range of `SceneData::tris`. They hide every line under
/// them, from any distance; `room` is how far over them, mm, there are no lines to hide by mistake.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    pub tris: std::ops::Range<u32>,
    pub room: f32,
}

/// One line of the line-work pass, drawn as a screen-space quad `w` points wide with square
/// caps. World lines are in drawer space until `Scene::into_world`; screen lines are in the
/// viewport's points (top-left origin).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Line {
    pub a: [f32; 3],
    pub w: f32,
    pub b: [f32; 3],
    pub flags: u32,
    pub na: [f32; 3],
    pub dash_on: f32,
    pub nb: [f32; 3],
    pub dash_off: f32,
    pub col: [f32; 4],
}

impl Line {
    /// `a` and `b` are viewport points (z ignored); drawn over everything.
    pub const SCREEN: u32 = 1;
    /// Drawn only where one of the faces either side (normals `na`, `nb`) faces the camera
    /// and the other faces away.
    pub const SILHOUETTE: u32 = 2;
    /// Fades with the viewport's ghost amount.
    pub const GHOST: u32 = 4;
    /// Disappears once the ghost fade is halfway.
    pub const DROP: u32 = 8;
}

/// A soft-edged horizontal rectangle (contact shadows, marks on the floor), alpha-blended.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Soft {
    pub pos: [f32; 3],
    /// 0 drawn normally, 1 fades with the ghost amount, 2 also drops out halfway.
    pub ghost: f32,
    /// Where this corner is across the rectangle, -1 to 1 on each axis.
    pub uv: [f32; 2],
    /// The fraction of each half-width that fades out.
    pub feather: [f32; 2],
    pub col: [f32; 4],
}

/// What one frame draws: lit and unlit triangles, soft quads, lines, and which triangles are
/// highlighted or cover lines.
#[derive(Clone, Debug, Default)]
pub struct SceneData {
    pub tris: Vec<Vertex>,
    pub soft: Vec<Soft>,
    pub lines: Vec<Line>,
    pub lit: Vec<Lit>,
    pub covers: Vec<Cover>,
}

/// Camera presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Three-quarter view from the front-right.
    Iso,
    /// Straight down.
    Top,
    /// From the front, nearly level.
    Side,
}

/// An orbit camera around `target`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
}

pub const MIN_PITCH: f32 = 0.05;
pub const MAX_PITCH: f32 = 1.553;
/// Vertical field of view, radians.
pub const FOV_Y: f32 = 35.0 * std::f32::consts::PI / 180.0;

impl Camera {
    /// A preset framing a box `size` (x, y, z) mm whose minimum corner is the origin.
    pub fn framing(preset: Preset, size: Vec3) -> Camera {
        let target = Vec3::new(size.x / 2.0, size.y * 0.15, -size.z / 2.0);
        let span = size.x.max(size.z).max(120.0);
        let (yaw, pitch, k) = match preset {
            Preset::Iso => (0.5, 0.72, 2.05),
            Preset::Top => (0.0, MAX_PITCH, 1.75),
            Preset::Side => (0.0, 0.12, 1.9),
        };
        Camera { yaw, pitch, dist: span * k, target }
    }

    pub fn eye(&self) -> Vec3 {
        self.target
            + self.dist
                * Vec3::new(self.pitch.cos() * self.yaw.sin(), self.pitch.sin(), self.pitch.cos() * self.yaw.cos())
    }

    /// The world direction the view's "up" is aimed at (looking straight down has no Y to use).
    fn up_hint(&self) -> Vec3 {
        if self.pitch > 1.5 { Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos()) } else { Vec3::Y }
    }

    /// World to clip space, with depth 1 at the near plane and 0 at the far one: that spreads a
    /// float's precision evenly over distance, where the other way round leaves half a millimetre
    /// of it at the farthest zoom.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(FOV_Y, aspect.max(0.1), 20_000.0, 5.0)
            * Mat4::look_at_rh(self.eye(), self.target, self.up_hint())
    }

    /// The screen's right and up directions in world space.
    pub fn screen_axes(&self) -> (Vec3, Vec3) {
        let fwd = (self.target - self.eye()).normalize();
        let right = fwd.cross(self.up_hint()).normalize();
        (right, right.cross(fwd))
    }

    /// The height of the view at the target, mm.
    pub fn view_height(&self) -> f32 {
        2.0 * self.dist * (FOV_Y / 2.0).tan()
    }

    /// The camera slid across the screen by `right` and `up` view heights, keeping its angle and
    /// distance. Dragging the scene by (dx, dy) points in a view `h` points tall is
    /// `panned(-dx / h, dy / h)`.
    pub fn panned(&self, right: f32, up: f32) -> Camera {
        let (r, u) = self.screen_axes();
        let k = self.view_height();
        Camera { target: self.target + (r * right + u * up) * k, ..*self }
    }

    /// The distance at which a sphere of `radius` fills the view's height.
    pub fn fit_dist(radius: f32) -> f32 {
        radius / (FOV_Y / 2.0).sin()
    }

    /// A world ray through a point of the viewport, given in its own points.
    pub fn ray(&self, x: f32, y: f32, w: f32, h: f32) -> (Vec3, Vec3) {
        let inv = self.view_proj(w / h.max(1.0)).inverse();
        let (nx, ny) = (2.0 * x / w.max(1.0) - 1.0, 1.0 - 2.0 * y / h.max(1.0));
        let p = |z: f32| {
            let v = inv * Vec4::new(nx, ny, z, 1.0);
            v.truncate() / v.w
        };
        let (a, b) = (p(1.0), p(0.0));
        (a, (b - a).normalize())
    }

    /// Where a world point lands in a `w` × `h` point viewport, if in front of the camera.
    pub fn project(&self, p: Vec3, w: f32, h: f32) -> Option<Vec2> {
        let c = self.view_proj(w / h.max(1.0)) * p.extend(1.0);
        (c.w > 1e-3).then(|| Vec2::new((c.x / c.w + 1.0) * w / 2.0, (1.0 - c.y / c.w) * h / 2.0))
    }

    /// Eases toward `to` by fraction `k`, taking the short way round in yaw.
    pub fn ease(&mut self, to: &Camera, k: f32) -> bool {
        let mut dyaw = (to.yaw - self.yaw) % std::f32::consts::TAU;
        if dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU
        }
        if dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU
        }
        self.yaw += dyaw * k;
        self.pitch += (to.pitch - self.pitch) * k;
        self.dist += (to.dist - self.dist) * k;
        self.target += (to.target - self.target) * k;
        let moving = dyaw.abs() > 1e-3
            || (to.pitch - self.pitch).abs() > 1e-3
            || (to.dist - self.dist).abs() > 0.05
            || (to.target - self.target).length() > 0.05;
        if !moving {
            *self = Camera { yaw: to.yaw, ..*to };
        }
        moving
    }
}

/// Distance along a ray to an axis-aligned box, if it hits.
pub fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let inv = d.recip();
    let (t0, t1) = ((lo - o) * inv, (hi - o) * inv);
    let (tmin, tmax) = (t0.min(t1).max_element(), t0.max(t1).min_element());
    (tmax >= tmin.max(0.0)).then_some(tmin.max(0.0))
}

/// Where a ray meets the horizontal plane at height `y`, if in front of it.
pub fn ray_plane_y(o: Vec3, d: Vec3, y: f32) -> Option<Vec3> {
    if d.y.abs() < 1e-5 {
        return None;
    }
    let t = (y - o.y) / d.y;
    (t > 0.0).then(|| o + d * t)
}

/// A geometry mesh unrolled into flat-shaded triangles, converted from Z up to Y up (drawer space).
#[derive(Clone, Debug, Default)]
pub struct FlatMesh(pub Vec<([f32; 3], [f32; 3])>);

impl FlatMesh {
    /// Like [`FlatMesh::new`], shaded softly over rounded edges: a corner's normal is that of all
    /// the faces round it that no crease parts from its own, the largest counting most, so flats
    /// stay flat up to where a round leaves them.
    pub fn soft(m: &Mesh) -> FlatMesh {
        let mut out = FlatMesh::new(m);
        let mut round: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let id = |p: [f64; 3]| p.map(|v| (v * 1e3).round() as i64);
        for (f, t) in m.tri.iter().enumerate() {
            for i in t {
                round.entry(id(m.pos[*i])).or_default().push(f);
            }
        }
        // The normals as they are, as long as their faces are large.
        let faces: Vec<Vec3> = out.0.chunks(3).map(|t| Vec3::from(t[0].1)).collect();
        let unit: Vec<Vec3> = faces.iter().map(|n| n.normalize_or_zero()).collect();
        for (f, t) in m.tri.iter().enumerate() {
            for (k, i) in [t[0], t[2], t[1]].into_iter().enumerate() {
                let with = |g: &&usize| unit[f].dot(unit[**g]) > CREASE_COS as f32;
                let n: Vec3 = round[&id(m.pos[i])].iter().filter(with).map(|g| faces[*g]).sum();
                if n.length_squared() > 0.0 {
                    out.0[3 * f + k].1 = n.normalize().into();
                }
            }
        }
        out
    }

    pub fn new(m: &Mesh) -> FlatMesh {
        let mut out = Vec::with_capacity(m.tri.len() * 3);
        for t in &m.tri {
            let [a, b, c] = t.map(|i| m.pos[i]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            // (x, y, z) Z-up -> (x, z, y) Y-up mirrors handedness, so flip the winding too.
            let n = [n[0] as f32, n[2] as f32, n[1] as f32];
            for p in [a, c, b] {
                out.push(([p[0] as f32, p[2] as f32, p[1] as f32], n));
            }
        }
        FlatMesh(out)
    }
}

/// Where a scene was when `Scene::mark` was called, to mark what came after as ghostable.
#[derive(Clone, Copy, Debug)]
pub struct Mark(usize, usize, usize);

/// Triangles, soft quads and lines to draw, built in drawer space.
#[derive(Default)]
pub struct Scene {
    pub verts: Vec<Vertex>,
    pub soft: Vec<Soft>,
    pub lines: Vec<Line>,
    pub lit: Vec<Lit>,
    pub covers: Vec<Cover>,
}

impl Scene {
    /// Highlights the triangles added since `from` (see [`Lit`]).
    pub fn highlight(&mut self, from: Mark, glow: Glow, through: bool) {
        let at = |v: &Vertex| Vec3::from(v.pos);
        let new = &self.verts[from.0..];
        if new.is_empty() {
            return;
        }
        let lo = new.iter().map(at).fold(Vec3::INFINITY, Vec3::min).into();
        let hi = new.iter().map(at).fold(Vec3::NEG_INFINITY, Vec3::max).into();
        self.lit.push(Lit { tris: from.0 as u32..self.verts.len() as u32, glow, through, lo, hi });
    }

    /// Highlights part of a surface drawn already: `m`, placed as `Scene::mesh_scaled` places it.
    pub fn highlight_mesh(&mut self, m: &FlatMesh, at: Vec3, scale: Vec3, glow: Glow) {
        let from = self.mark();
        self.mesh_scaled(m, at, scale, HIDDEN);
        self.highlight(from, glow, false);
    }

    /// The first `count` vertices added since `from` cover the lines under them (see [`Cover`]).
    pub fn cover(&mut self, from: Mark, count: usize, room: f32) {
        if count > 0 {
            self.covers.push(Cover { tris: from.0 as u32..(from.0 + count) as u32, room });
        }
    }

    pub fn mark(&self) -> Mark {
        Mark(self.verts.len(), self.soft.len(), self.lines.len())
    }

    /// A world line.
    pub fn line(&mut self, a: Vec3, b: Vec3, s: Stroke) {
        self.line_flags(a, b, s, 0);
    }

    pub fn line_flags(&mut self, a: Vec3, b: Vec3, s: Stroke, flags: u32) {
        self.lines.push(Line {
            a: a.into(),
            w: s.width,
            b: b.into(),
            flags,
            na: [0.0; 3],
            dash_on: s.dash[0],
            nb: [0.0; 3],
            dash_off: s.dash[1],
            col: s.col,
        });
    }

    /// A line in viewport points, drawn over everything.
    pub fn screen_line(&mut self, a: Vec2, b: Vec2, s: Stroke) {
        self.line_flags(a.extend(0.0), b.extend(0.0), s, Line::SCREEN);
    }

    /// A filled rectangle in viewport points (a fat screen line).
    pub fn screen_rect(&mut self, lo: Vec2, hi: Vec2, col: [f32; 4]) {
        let h = (hi.y - lo.y).max(0.0);
        let y = (lo.y + hi.y) / 2.0;
        self.screen_line(
            Vec2::new(lo.x + h / 2.0, y),
            Vec2::new((hi.x - h / 2.0).max(lo.x + h / 2.0), y),
            Stroke::solid(col, h),
        );
    }

    /// The twelve edges of a box.
    pub fn box_edges(&mut self, lo: Vec3, hi: Vec3, s: Stroke) {
        let c = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z })
        };
        for &(p, q) in &[
            ((false, false, false), (true, false, false)),
            ((false, true, false), (true, true, false)),
            ((false, false, true), (true, false, true)),
            ((false, true, true), (true, true, true)),
            ((false, false, false), (false, true, false)),
            ((true, false, false), (true, true, false)),
            ((false, false, true), (false, true, true)),
            ((true, false, true), (true, true, true)),
            ((false, false, false), (false, false, true)),
            ((true, false, false), (true, false, true)),
            ((false, true, false), (false, true, true)),
            ((true, true, false), (true, true, true)),
        ] {
            self.line(c(p.0, p.1, p.2), c(q.0, q.1, q.2), s);
        }
    }

    /// A mesh's feature edges (see `edges::feature_edges`), placed as `Scene::mesh_scaled`
    /// places its mesh.
    pub fn edges(&mut self, edges: &[Edge], at: Vec3, scale: Vec3, s: Stroke) {
        let n = |n: [f32; 3]| (Vec3::from(n) / scale).normalize_or_zero().into();
        self.lines.extend(edges.iter().map(|e| Line {
            a: (at + Vec3::from(e.a) * scale).into(),
            w: s.width,
            b: (at + Vec3::from(e.b) * scale).into(),
            flags: if e.silhouette_only { Line::SILHOUETTE } else { 0 },
            na: n(e.na),
            dash_on: s.dash[0],
            nb: n(e.nb),
            dash_off: s.dash[1],
            col: s.col,
        }));
    }

    /// Lettering in the scene: `text` centred on `at`, running along `right` with its
    /// letters standing along `up`, `size` mm tall.
    pub fn text(&mut self, at: Vec3, right: Vec3, up: Vec3, size: f32, text: &str, s: Stroke) {
        let w = crate::font::text_width(text) * size;
        let o = at - right * (w / 2.0) - up * (size / 2.0);
        crate::font::strokes(text, |p, q| {
            let p = o + (right * p[0] + up * p[1]) * size;
            let q = o + (right * q[0] + up * q[1]) * size;
            self.line(p, q, s);
        });
    }

    /// Lettering in viewport points, centred on `at`, `size` points tall.
    pub fn screen_text(&mut self, at: Vec2, size: f32, text: &str, s: Stroke) {
        let w = crate::font::text_width(text) * size;
        let o = at + Vec2::new(-w / 2.0, size / 2.0);
        crate::font::strokes(text, |p, q| {
            let p = o + Vec2::new(p[0], -p[1]) * size;
            let q = o + Vec2::new(q[0], -q[1]) * size;
            self.screen_line(p, q, s);
        });
    }

    /// Lettering in viewport points centred on `at`, running along `dir` (turned so it never
    /// reads upside down), `size` points tall.
    pub fn screen_text_along(&mut self, at: Vec2, dir: Vec2, size: f32, text: &str, s: Stroke) {
        let mut r = dir.normalize_or(Vec2::X);
        if r.x < -1e-3 || (r.x.abs() <= 1e-3 && r.y > 0.0) {
            r = -r;
        }
        // Screen y runs down: the letters' up is the right direction turned a quarter anticlockwise
        // on screen.
        let up = Vec2::new(r.y, -r.x);
        let w = crate::font::text_width(text) * size;
        let o = at - r * (w / 2.0) - up * (size / 2.0);
        crate::font::strokes(text, |p, q| {
            let p = o + (r * p[0] + up * p[1]) * size;
            let q = o + (r * q[0] + up * q[1]) * size;
            self.screen_line(p, q, s);
        });
    }

    /// A dimension line from `a` to `b`, drawn `off` mm out along `out` (a unit vector) with
    /// extension lines and ticks. Returns where its label goes (`gap` mm further out) and its
    /// direction, for `Scene::screen_text_along` once projected.
    pub fn dimension(&mut self, a: Vec3, b: Vec3, out: Vec3, off: f32, gap: f32, s: Stroke) -> (Vec3, Vec3) {
        let (a2, b2) = (a + out * off, b + out * off);
        self.line(a + out * 2.0, a2 + out * 3.0, s.with_width(s.width * 0.8));
        self.line(b + out * 2.0, b2 + out * 3.0, s.with_width(s.width * 0.8));
        self.line(a2, b2, s);
        let along = (b2 - a2).normalize_or_zero();
        let tick = (along + out).normalize_or_zero() * 2.2;
        for p in [a2, b2] {
            self.line(p - tick, p + tick, s);
        }
        ((a2 + b2) / 2.0 + out * gap, along)
    }

    /// A soft-edged horizontal rectangle at height `y`, fading out over `spread` mm past
    /// `lo`..`hi` (x, z).
    pub fn soft_rect(&mut self, lo: Vec2, hi: Vec2, y: f32, spread: f32, col: [f32; 4]) {
        let (lo, hi) = (lo - Vec2::splat(spread), hi + Vec2::splat(spread));
        let half = ((hi - lo) / 2.0).max(Vec2::splat(1e-3));
        let feather = [(spread * 2.0 / half.x).min(1.0), (spread * 2.0 / half.y).min(1.0)];
        let corner = |u: f32, v: f32| Soft {
            pos: [if u < 0.0 { lo.x } else { hi.x }, y, if v < 0.0 { lo.y } else { hi.y }],
            ghost: 0.0,
            uv: [u, v],
            feather,
            col,
        };
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            self.soft.push(corner(u, v));
        }
    }

    pub fn quad(&mut self, p: [Vec3; 4], n: Vec3, col: [f32; 4]) {
        for i in [0, 1, 2, 0, 2, 3] {
            self.verts.push(Vertex { pos: p[i].into(), nrm: n.into(), col });
        }
    }

    pub fn cuboid(&mut self, lo: Vec3, hi: Vec3, col: [f32; 4]) {
        let c = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z })
        };
        let (f, t) = (false, true);
        self.quad([c(f, t, f), c(f, t, t), c(t, t, t), c(t, t, f)], Vec3::Y, col);
        self.quad([c(f, f, f), c(t, f, f), c(t, f, t), c(f, f, t)], -Vec3::Y, col);
        self.quad([c(f, f, f), c(f, f, t), c(f, t, t), c(f, t, f)], -Vec3::X, col);
        self.quad([c(t, f, f), c(t, t, f), c(t, t, t), c(t, f, t)], Vec3::X, col);
        self.quad([c(f, f, f), c(f, t, f), c(t, t, f), c(t, f, f)], -Vec3::Z, col);
        self.quad([c(f, f, t), c(t, f, t), c(t, t, t), c(f, t, t)], Vec3::Z, col);
    }

    /// Twelve thin bars outlining a box.
    pub fn outline(&mut self, lo: Vec3, hi: Vec3, t: f32, col: [f32; 4]) {
        let xs = [lo.x, hi.x];
        let ys = [lo.y, hi.y];
        let zs = [lo.z, hi.z];
        for &y in &ys {
            for &z in &zs {
                self.cuboid(Vec3::new(lo.x - t, y - t, z - t), Vec3::new(hi.x + t, y + t, z + t), col);
            }
        }
        for &x in &xs {
            for &z in &zs {
                self.cuboid(Vec3::new(x - t, lo.y - t, z - t), Vec3::new(x + t, hi.y + t, z + t), col);
            }
            for &y in &ys {
                self.cuboid(Vec3::new(x - t, y - t, lo.z - t), Vec3::new(x + t, y + t, hi.z + t), col);
            }
        }
    }

    /// Mirrors everything built so far across z = 0: scenes are built in drawer space (x right,
    /// y up, z = depth away from the front), which the camera sees as world z = -depth so the
    /// drawer's front faces the viewer.
    pub fn into_world(mut self) -> SceneData {
        for v in &mut self.verts {
            v.pos[2] = -v.pos[2];
            v.nrm[2] = -v.nrm[2];
        }
        for v in &mut self.soft {
            v.pos[2] = -v.pos[2];
        }
        for l in &mut self.lines {
            if l.flags & Line::SCREEN == 0 {
                l.a[2] = -l.a[2];
                l.b[2] = -l.b[2];
                l.na[2] = -l.na[2];
                l.nb[2] = -l.nb[2];
            }
        }
        for l in &mut self.lit {
            (l.lo[2], l.hi[2]) = (-l.hi[2], -l.lo[2]);
        }
        SceneData { tris: self.verts, soft: self.soft, lines: self.lines, lit: self.lit, covers: self.covers }
    }

    /// Marks everything added since `from` as fading with the viewport's ghost amount; with
    /// `drop`, it disappears once the fade is halfway, so it can't hide what's in focus.
    pub fn ghostable(&mut self, from: Mark, drop: bool) {
        for v in &mut self.verts[from.0..] {
            if (0.0..1.5).contains(&v.col[3]) {
                v.col[3] += if drop { 4.0 } else { 2.0 };
            }
        }
        for v in &mut self.soft[from.1..] {
            v.ghost = v.ghost.max(if drop { 2.0 } else { 1.0 });
        }
        for l in &mut self.lines[from.2..] {
            if l.flags & Line::SCREEN == 0 {
                l.flags |= Line::GHOST | if drop { Line::DROP } else { 0 };
            }
        }
    }

    /// A mesh with each triangle coloured by its normal (unlit), as a drafting fill.
    pub fn mesh_by_normal(&mut self, m: &FlatMesh, at: Vec3, col: impl Fn(Vec3) -> [f32; 4]) {
        self.verts.extend(m.0.iter().map(|&(p, n)| Vertex {
            pos: [p[0] + at.x, p[1] + at.y, p[2] + at.z],
            nrm: n,
            col: col(Vec3::from(n).normalize_or_zero()),
        }));
    }

    /// A mesh stretched by `scale` (per axis) about its origin, which lands at `at`: a bin
    /// springing between two sizes is drawn as its new mesh scaled for the frames in between.
    pub fn mesh_scaled(&mut self, m: &FlatMesh, at: Vec3, scale: Vec3, col: [f32; 4]) {
        self.verts.extend(m.0.iter().map(|&(p, n)| {
            let n = (Vec3::from(n) / scale).normalize_or_zero();
            Vertex { pos: (at + Vec3::from(p) * scale).into(), nrm: n.into(), col }
        }));
    }

    pub fn mesh(&mut self, m: &FlatMesh, at: Vec3, col: [f32; 4]) {
        self.verts.extend(m.0.iter().map(|&(p, n)| Vertex {
            pos: [p[0] + at.x, p[1] + at.y, p[2] + at.z],
            nrm: n,
            col,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a world point lands in a `w` × `h` point viewport.
    fn project(cam: &Camera, p: Vec3, w: f32, h: f32) -> (f32, f32) {
        let c = cam.view_proj(w / h) * p.extend(1.0);
        let (nx, ny) = (c.x / c.w, c.y / c.w);
        ((nx + 1.0) * w / 2.0, (1.0 - ny) * h / 2.0)
    }

    #[test]
    fn panning_drags_the_target_with_the_pointer() {
        let (w, h) = (900.0, 600.0);
        for cam in [
            Camera::framing(Preset::Iso, Vec3::new(472.0, 100.0, 363.0)),
            Camera::framing(Preset::Top, Vec3::new(472.0, 100.0, 363.0)),
            Camera::framing(Preset::Side, Vec3::new(472.0, 100.0, 363.0)),
        ] {
            let (dx, dy) = (120.0, -45.0);
            let moved = cam.panned(-dx / h, dy / h);
            assert_eq!((moved.yaw, moved.pitch, moved.dist), (cam.yaw, cam.pitch, cam.dist));
            let (x, y) = project(&moved, cam.target, w, h);
            assert!((x - (w / 2.0 + dx)).abs() < 0.5 && (y - (h / 2.0 + dy)).abs() < 0.5, "{cam:?}: ({x}, {y})");
        }
    }

    #[test]
    fn a_fitted_sphere_fills_the_view_height() {
        let cam = Camera { dist: Camera::fit_dist(100.0), ..Camera::framing(Preset::Iso, Vec3::splat(200.0)) };
        let (_, up) = cam.screen_axes();
        let (_, y) = project(&cam, cam.target + up * 100.0 / (FOV_Y / 2.0).cos(), 600.0, 600.0);
        assert!(y.abs() < 1.0, "top of the sphere at y = {y}");
    }
}
