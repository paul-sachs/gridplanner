//! Drawer plan model: bins on the 42 mm Gridfinity grid, gravity stacking, support and height
//! validation, baseplate layout, and undo/redo. No UI and no geometry.

mod drawer;
mod editor;
mod file;
mod layout;
mod plan;

pub use drawer::{Drawer, Printer, Units};
pub use editor::Editor;
pub use file::{FileError, PLAN_VERSION, from_json, to_json};
pub use layout::{Edge, GridLayout, KNOB_REACH, Piece, PlateLayout, Seam};
pub use plan::{Bin, Issue, Plan};

/// Grid pitch in mm.
pub const PITCH: f64 = 42.0;
/// One height unit in mm.
pub const UNIT: f64 = 7.0;
/// Height of a bin's stacking lip above its top unit, in mm.
pub const LIP: f64 = 4.4;
/// Standard Gridfinity baseplate profile height (0.7 + 1.8 + 2.15 mm).
pub const PROFILE_H: f64 = 4.65;
/// Straight skirt under the profile that carries the seam joints.
pub const SKIRT_H: f64 = 2.4;
/// Total baseplate height.
pub const BASEPLATE_H: f64 = SKIRT_H + PROFILE_H;
/// Where a seated bin's bottom sits above the drawer floor: its 0.8 / 1.8 / 2.15 mm feet rest on
/// the plate's 0.7 / 1.8 / 2.15 mm profile 0.35 mm below the profile's foot.
pub const BIN_REST_Z: f64 = SKIRT_H - 0.35;
/// How much smaller than the drawer the baseplate is in each axis, so it drops in.
pub const FIT_GAP: f64 = 0.5;

#[cfg(test)]
mod tests;
