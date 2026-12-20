use glam::{Mat4, Vec3, Vec4};
use gridplanner_geom::Mesh;

/// One vertex: position (Y up, mm), normal, and colour. Alpha 0 draws unlit (lines, overlays),
/// 1 lit; 2 to 5 likewise, fading with the viewport's ghost amount (see `Scene::ghostable`).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub col: [f32; 4],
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

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(FOV_Y, aspect.max(0.1), 5.0, 20_000.0)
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
        let (a, b) = (p(0.0), p(1.0));
        (a, (b - a).normalize())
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

/// A list of triangles to draw this frame.
#[derive(Default)]
pub struct Scene {
    pub verts: Vec<Vertex>,
}

impl Scene {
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
    pub fn into_world(mut self) -> Vec<Vertex> {
        for v in &mut self.verts {
            v.pos[2] = -v.pos[2];
            v.nrm[2] = -v.nrm[2];
        }
        self.verts
    }

    /// Marks everything added since vertex `from` as fading with the viewport's ghost amount;
    /// with `drop`, it disappears once the fade is halfway, so it can't hide what's in focus.
    pub fn ghostable(&mut self, from: usize, drop: bool) {
        for v in &mut self.verts[from..] {
            if v.col[3] < 1.5 {
                v.col[3] += if drop { 4.0 } else { 2.0 };
            }
        }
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
