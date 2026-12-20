use serde::{Deserialize, Serialize};

/// A printer's usable bed, for splitting the baseplate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Printer {
    /// FlashForge Creator 5 Pro: 256 × 256 mm with no excluded areas (FlashForge's user guide, and
    /// the printable_area of its OrcaSlicer and Flash Studio machine profiles).
    #[serde(rename = "flashforge_creator_5_pro")]
    FlashForgeCreator5Pro,
    /// Bambu Lab A1 mini, 180 × 180 mm.
    A1Mini,
    /// Bambu Lab A1, P1P/P1S, X1: 256 × 256 mm.
    BambuLarge,
    /// Prusa MK4: 250 × 210 mm.
    PrusaMk4,
    Custom {
        width: f64,
        depth: f64,
    },
}

impl Printer {
    pub const PRESETS: [Printer; 4] =
        [Printer::FlashForgeCreator5Pro, Printer::A1Mini, Printer::BambuLarge, Printer::PrusaMk4];

    pub fn name(&self) -> &'static str {
        match self {
            Printer::FlashForgeCreator5Pro => "FlashForge Creator 5 Pro",
            Printer::A1Mini => "Bambu A1 mini",
            Printer::BambuLarge => "Bambu A1 / P1 / X1",
            Printer::PrusaMk4 => "Prusa MK4",
            Printer::Custom { .. } => "Custom",
        }
    }

    /// Bed size in mm.
    pub fn bed(&self) -> [f64; 2] {
        match *self {
            Printer::FlashForgeCreator5Pro => [256.0, 256.0],
            Printer::A1Mini => [180.0, 180.0],
            Printer::BambuLarge => [256.0, 256.0],
            Printer::PrusaMk4 => [250.0, 210.0],
            Printer::Custom { width, depth } => [width, depth],
        }
    }

    /// The area a part may cover, leaving 2 mm all round: a 256 mm bed takes six cells (252 mm)
    /// like KrissGrab's tiling.
    pub fn usable(&self) -> [f64; 2] {
        self.bed().map(|v| (v - 4.0).max(0.0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    #[default]
    Mm,
    Inch,
}

impl Units {
    pub fn to_mm(self, v: f64) -> f64 {
        match self {
            Units::Mm => v,
            Units::Inch => v * 25.4,
        }
    }

    pub fn from_mm(self, mm: f64) -> f64 {
        match self {
            Units::Mm => mm,
            Units::Inch => mm / 25.4,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Inch => "in",
        }
    }
}

/// The drawer's inside, in mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawer {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    /// Headroom kept free under whatever closes over the drawer.
    pub clearance: f64,
    pub printer: Printer,
    /// How the app shows lengths; the plan always stores mm.
    #[serde(default)]
    pub units: Units,
    /// The drawer already has a baseplate: the plan still lays bins out on its grid, but the kit
    /// leaves the baseplate and pins out.
    #[serde(default)]
    pub have_baseplate: bool,
    /// Filament pin holes joining baseplate pieces: tapered from `mouth` at the seam to `end`.
    #[serde(default)]
    pub pins: Pins,
    /// Gap between the baseplate and each drawer wall, in mm.
    #[serde(default = "default_wall_gap")]
    pub wall_gap: f64,
    /// Where the leftover beside the whole cells goes, across (x) and front to back (y).
    #[serde(default)]
    pub pad: [Pad; 2],
}

fn default_wall_gap() -> f64 {
    0.5
}

/// Where the padding goes on one axis, as KrissGrab's "fit distribution".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pad {
    /// Split evenly on both sides.
    #[default]
    Even,
    /// All on the left (x) or front (y).
    Start,
    /// All on the right (x) or back (y).
    End,
}

/// Tapered holes for filament pins across each seam. The defaults are KrissGrab's: his published
/// best fit of 2.25 mm narrowing to 1.75 mm, and the 14.6 mm depth of his pin test plates, for
/// pins of 1.75 mm filament 20–24 mm long (PLA).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pins {
    pub mouth: f64,
    pub end: f64,
    /// Depth of each hole from the seam face, including its 0.6 mm countersink.
    pub depth: f64,
}

impl Default for Pins {
    fn default() -> Self {
        Pins { mouth: 2.25, end: 1.75, depth: 14.6 }
    }
}

impl Default for Drawer {
    fn default() -> Self {
        Drawer {
            width: 300.0,
            depth: 220.0,
            height: 70.0,
            clearance: 2.0,
            printer: Printer::FlashForgeCreator5Pro,
            units: Units::Mm,
            have_baseplate: false,
            pins: Pins::default(),
            wall_gap: default_wall_gap(),
            pad: [Pad::Even; 2],
        }
    }
}

impl Drawer {
    /// The highest a stack may reach above the drawer floor.
    pub fn usable_height(&self) -> f64 {
        self.height - self.clearance
    }
}
