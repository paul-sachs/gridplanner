//! Gridfinity part generators built on robust mesh booleans (boolmesh): bins and split
//! baseplates, plus STL and zip writers for the printable kit.

mod baseplate;
mod bin;
mod kit;
mod mesh;
mod shape;
mod zip;

pub use baseplate::{
    Opening, PIN_CHAMFER, PIN_Z, PiecePreview, RIM_MIN, openings, piece, piece_preview, pin_fit_test, pin_positions,
};
pub use bin::{
    BIN_CLEARANCE, BIN_RADIUS, CAVITY_FLOOR, FOOT_H, SCOOP_R, TAB_DEPTH, bin, bin_with, divider_boxes, inside_top,
};
pub use kit::{Kit, kit};
pub use mesh::{Check, Mesh, check};
pub use zip::zip;

#[cfg(test)]
mod tests;
