//! Gridfinity part generators built on robust mesh booleans (boolmesh): bins and split
//! baseplates, plus STL and zip writers for the printable kit.

mod baseplate;
mod bin;
mod kit;
mod mesh;
mod shape;
mod zip;

pub use baseplate::{Opening, PIN_CHAMFER, PIN_Z, RIM_MIN, openings, piece, pin_fit_test, pin_positions, pocket_walls};
pub use bin::{BIN_CLEARANCE, BIN_RADIUS, FOOT_H, bin};
pub use kit::{Kit, kit};
pub use mesh::{Check, Mesh, check};
pub use zip::zip;

#[cfg(test)]
mod tests;
