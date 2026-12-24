//! Gridfinity part generators built on robust mesh booleans (boolmesh): bins and split
//! baseplates, plus STL and zip writers for the printable kit.

mod baseplate;
mod bin;
mod colour;
mod edge;
mod hollow;
mod kit;
mod label;
mod mesh;
mod plates;
mod region;
mod seen;
mod shape;
mod sharp;
mod stack;
mod surface;
mod threemf;
mod zip;

pub use baseplate::{
    Opening, PIN_CHAMFER, PIN_Z, PiecePreview, RIM_MIN, openings, piece, piece_preview, pin_fit_test, pin_positions,
};
pub use bin::{
    BIN_CLEARANCE, BIN_RADIUS, CAVITY_FLOOR, EXT_FOOT_MIN, FOOT_H, SCOOP_R, TAB_DEPTH, bin, bin_edges_with, bin_ext,
    bin_ext_with, bin_filleted, bin_shape_with, bin_with, divider_boxes, divider_boxes_edges, divider_boxes_ext,
    divider_boxes_fillet, divider_boxes_shape, divider_fillets, divider_fillets_preview, inside_top, scoop_r,
};
pub use colour::{Body, LINING, colour_bodies, lined_to};
pub use kit::{Kit, PROJECT_NAME, bin_name, bin_name_edges, kit};
pub use label::{LABEL_CAP, LABEL_DEPTH, LabelProblem, label_problems, label_size};
pub use mesh::{Check, Mesh, check};
pub use plates::{
    PART_GAP, PLATE_EDGE, PartKind, PartSpec, PartStats, Placement, Plate, PrintSummary, StatsCache, Tower,
    filament_weight, fmt_minutes, footprint, part_specs, pins_needed, plate_minutes, summary,
};
pub use seen::{Seen, item_seen};
pub use sharp::{SharpEdge, sharp_edges};
pub use surface::{item_shape, item_surface, pocket_surface};
pub use threemf::{names_printer, plate_origin, three_mf, three_mf_files};
pub use zip::zip;

#[cfg(test)]
mod colour_tests;
#[cfg(test)]
mod label_tests;
#[cfg(test)]
mod round_tests;
#[cfg(test)]
mod tests;
