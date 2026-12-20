//! The 3D drawer scene: a camera, picking rays, a vertex builder, and a viewport that renders
//! into its own colour + depth target and paints it at a Rune effect slot.

mod scene;
mod viewport;

pub use glam::{Mat4, Vec3, Vec4};
pub use scene::{Camera, FOV_Y, FlatMesh, MAX_PITCH, MIN_PITCH, Preset, Scene, Vertex, ray_box, ray_plane_y};
pub use viewport::Viewport3d;
