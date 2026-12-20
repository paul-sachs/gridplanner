use serde::{Deserialize, Serialize};

/// A printer's usable bed, for splitting the baseplate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Printer {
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
    pub const PRESETS: [Printer; 3] = [Printer::A1Mini, Printer::BambuLarge, Printer::PrusaMk4];

    pub fn name(&self) -> &'static str {
        match self {
            Printer::A1Mini => "Bambu A1 mini",
            Printer::BambuLarge => "Bambu A1 / P1 / X1",
            Printer::PrusaMk4 => "Prusa MK4",
            Printer::Custom { .. } => "Custom",
        }
    }

    /// Bed size in mm.
    pub fn bed(&self) -> [f64; 2] {
        match *self {
            Printer::A1Mini => [180.0, 180.0],
            Printer::BambuLarge => [256.0, 256.0],
            Printer::PrusaMk4 => [250.0, 210.0],
            Printer::Custom { width, depth } => [width, depth],
        }
    }

    /// The area a part may cover, leaving a margin for brims and the purge line.
    pub fn usable(&self) -> [f64; 2] {
        self.bed().map(|v| (v - 10.0).max(0.0))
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
}

impl Default for Drawer {
    fn default() -> Self {
        Drawer {
            width: 300.0,
            depth: 220.0,
            height: 70.0,
            clearance: 2.0,
            printer: Printer::BambuLarge,
            units: Units::Mm,
        }
    }
}

impl Drawer {
    /// The highest a stack may reach above the drawer floor.
    pub fn usable_height(&self) -> f64 {
        self.height - self.clearance
    }
}
