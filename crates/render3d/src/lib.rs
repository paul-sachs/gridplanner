//! The 3D drawer scene: a camera, picking rays, a vertex builder, and a viewport that renders
//! into its own colour + depth target and paints it at a Rune effect slot.

mod edges;
mod font;
mod scene;
mod style;
mod viewport;

pub use edges::{Edge, feature_edges};
pub use font::text_width;
pub use glam::{Mat4, Vec2, Vec3, Vec4};
pub use scene::{
    Camera, Cover, FOV_Y, FlatMesh, Glow, Line, Lit, MAX_PITCH, MIN_PITCH, Mark, Preset, Scene, SceneData, Soft,
    Vertex, ray_box, ray_plane_y,
};
pub use style::{Highlight, MUSTARD, SceneStyle, Stroke, rgb};
pub use viewport::{Ground, View, Viewport3d};
