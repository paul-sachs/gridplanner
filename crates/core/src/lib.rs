//! Drawer plan model: bins on the 42 mm Gridfinity grid, gravity stacking, support and height
//! validation, baseplate layout, and undo/redo. No UI and no geometry.

mod drawer;
mod editor;
mod file;
mod layout;
mod plan;

pub use drawer::{Drawer, Pins, Printer, Units};
pub use editor::Editor;
pub use file::{FileError, PLAN_VERSION, from_json, to_json};
pub use layout::{Edge, GridLayout, Piece, PlateLayout};
pub use plan::{Bin, Issue, Plan};

/// Grid pitch in mm.
pub const PITCH: f64 = 42.0;
/// One height unit in mm.
pub const UNIT: f64 = 7.0;
/// Height of a bin's stacking lip above its top unit, in mm.
pub const LIP: f64 = 4.4;
/// Standard Gridfinity baseplate height: a plain frame of the 0.7 / 1.8 / 2.15 mm profile.
pub const BASEPLATE_H: f64 = 4.65;
/// Where a seated bin's bottom sits above the drawer floor: on a plain frame, bins stand at the
/// standard height, on the floor.
pub const BIN_REST_Z: f64 = 0.0;
/// How much smaller than the drawer the baseplate is in each axis, so it drops in.
pub const FIT_GAP: f64 = 0.5;

#[cfg(test)]
mod tests;
