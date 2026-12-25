//! How the kit is printed: the material and slicer assumptions behind the filament estimate, which
//! files an export writes, and how round the bins' inside corners are. Saved with the plan (format
//! 5; the corner fillet since format 7).

use serde::{Deserialize, Serialize};

/// Filament the kit is printed in; it sets the density used for the weight estimate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    Pla,
    Petg,
    Abs,
    Asa,
}

impl Material {
    pub const ALL: [Material; 4] = [Material::Pla, Material::Petg, Material::Abs, Material::Asa];

    pub fn name(self) -> &'static str {
        match self {
            Material::Pla => "PLA",
            Material::Petg => "PETG",
            Material::Abs => "ABS",
            Material::Asa => "ASA",
        }
    }

    /// Typical density in g/cm³ (the figures Bambu and Prusa use in their filament profiles).
    pub fn density(self) -> f64 {
        match self {
            Material::Pla => 1.24,
            Material::Petg => 1.27,
            Material::Abs => 1.04,
            Material::Asa => 1.07,
        }
    }
}

/// What an export writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// A zip of STLs (one per distinct part) and parts-list.txt.
    Stl,
    /// A Bambu Studio / OrcaSlicer project with every part laid out on plates.
    ThreeMf,
    /// One zip holding the STLs, parts-list.txt and the 3MF project.
    #[default]
    Both,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [ExportFormat::Stl, ExportFormat::ThreeMf, ExportFormat::Both];

    pub fn name(self) -> &'static str {
        match self {
            ExportFormat::Stl => "STL zip",
            ExportFormat::ThreeMf => "3MF project",
            ExportFormat::Both => "Both",
        }
    }

    pub fn stl(self) -> bool {
        self != ExportFormat::ThreeMf
    }

    pub fn three_mf(self) -> bool {
        self != ExportFormat::Stl
    }
}

/// Slicer assumptions for the filament and time estimates, and the export choice.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Print {
    pub material: Material,
    /// Sparse infill density, 0–1.
    pub infill: f64,
    /// Wall loops (perimeters).
    pub walls: u32,
    pub export: ExportFormat,
    /// Radius in mm of the fillets in a bin's inside corners, where walls and dividers meet each
    /// other and the floor; one of [`Print::FILLETS`].
    pub fillet: f64,
}

impl Default for Print {
    /// Bambu Studio's and OrcaSlicer's "0.20mm Standard" process: 15% infill, 2 walls.
    fn default() -> Self {
        Print { material: Material::Pla, infill: 0.15, walls: 2, export: ExportFormat::Both, fillet: Print::FILLET }
    }
}

impl Print {
    pub const INFILLS: [f64; 4] = [0.10, 0.15, 0.25, 0.40];
    pub const WALLS: [u32; 3] = [2, 3, 4];
    /// The default corner fillet, mm: enough that a nozzle never turns a sharp inside corner.
    pub const FILLET: f64 = 1.5;
    /// The fillets on offer, smallest first. None is 0: a bin's edges below its lip are always round.
    pub const FILLETS: [f64; 3] = [1.0, 1.5, 2.5];
    /// Assumed nozzle line width and layer height, mm.
    pub const LINE_WIDTH: f64 = 0.42;
    pub const LAYER: f64 = 0.2;
    /// Solid top and bottom skin layers (the 0.20mm Standard process).
    pub const TOP_LAYERS: u32 = 4;
    pub const BOTTOM_LAYERS: u32 = 3;
    /// Filament diameter, mm.
    pub const FILAMENT: f64 = 1.75;
}
