//! Drawer plan model: bins on the 42 mm Gridfinity grid, gravity stacking, support and height
//! validation, baseplate layout, bin insides (dividers, label tabs, scoops, tool pockets), and undo/redo. No UI and
//! no geometry.

mod colour;
mod drawer;
mod edge;
mod editor;
mod file;
mod inside;
mod label;
mod layout;
mod library;
mod plan;
mod pocket;
mod print;
mod session;
mod shape;
mod share;
mod svg;
mod wall;

pub use colour::{Colours, FILAMENT_COLOURS, FILAMENTS, Lining, Rim};
pub use drawer::{Drawer, Pad, Pins, Printer, Units};
pub use edge::{
    CHAMFER_ANGLES, COVE_RADII, EDGE_BASE, EDGE_KINDS, EDGE_TOP_MARGIN, EdgeCheck, EdgeProfile, FLAT_OK,
    PRINTABLE_ANGLE, STEP_HEIGHTS, edge_cap,
};
pub use editor::Editor;
pub use file::{FileError, PLAN_VERSION, from_json, to_json};
pub use inside::{
    Axis, DIVIDER_MARGIN, DIVIDER_MIN_GAP, DIVIDER_T, Divider, DividerError, DividerGrid, INSIDE_DROP,
    INSIDE_MIN_UNITS, Inside,
};
pub use label::{LABEL_MAX, LabelText, Turn};
pub use layout::{EXT_MIN, Edge, GridLayout, Piece, PlateLayout};
pub use library::{
    DEFAULT_NAME, Deleted, INDEX_KEY, LIBRARY_VERSION, Library, LibraryError, MAX_NAME, MemStore, Opened, ProjectMeta,
    Store, Thumb, ThumbCell, UNREADABLE_INDEX_KEY, clean_name, project_key,
};
pub use plan::{Bin, Issue, Plan, Span, fmt_mm};
pub use pocket::{
    FINGER_D, FINGER_DS, FINGER_EXTRA, FingerHole, POCKET_CLEARANCE, POCKET_CLEARANCES, POCKET_DEPTH, POCKET_DEPTH_MIN,
    POCKET_FLOOR, POCKET_MIN_FLOOR, POCKET_SNAP, POCKET_WALL, Pocket, PocketError, Shapes, circle,
};
pub use print::{ExportFormat, Material, Print};
pub use session::{SESSION_VERSION, Session, View, session_from_json, session_to_json};
pub use shape::{Footprint, ShapeError, check as check_shape, kind as shape_kind, rotate_cw};
pub use share::{LINK_VERSION, LONG_LINK, ShareError, WEB_URL, from_link, is_link, link as share_link};
pub use svg::{SvgError, SvgPart, svg_parts, svg_rings};
pub use wall::{
    Facing, ITEM_MARGIN, ITEM_MIN, ITEM_SNAP, ItemError, ItemKind, Placement, SCOOP_R, Stop, StopKind, TAB_DEPTH,
    WallItem, WallRun,
};

/// Grid pitch in mm.
pub const PITCH: f64 = 42.0;
/// One height unit in mm.
pub const UNIT: f64 = 7.0;
/// Height of a bin's stacking lip above its top unit, in mm.
pub const LIP: f64 = 4.4;
/// Baseplate height: the 0.7 / 1.8 / 2.15 mm profile with its top 0.45 mm left flat, as
/// KrissGrab's Spacerless generator makes it (0.9 mm wide ridges between cells).
pub const BASEPLATE_H: f64 = 4.2;
/// Where a seated bin's bottom sits above the drawer floor: on a plain frame, bins stand at the
/// standard height, on the floor.
pub const BIN_REST_Z: f64 = 0.0;

#[cfg(test)]
mod tests;
