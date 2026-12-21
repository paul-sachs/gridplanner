//! Edge profiles for a bin's extensions (KrissGrab's "floating" spacerless extensions): instead
//! of walls and feet going down into the partial cell, an extended side can hang over it, with an
//! underside shaped so it prints without supports, clears a drawer wall's slope, fillet or lip,
//! and needs nothing beneath it.
//!
//! A profile is measured in the bin's section across that side: `u` mm outward from the last
//! whole cell's grid line, and the underside's rise above the body's bottom ([`EDGE_BASE`] above
//! the feet). It starts at the grid line at the body's bottom and rises outward to the
//! extension's outer face.

use serde::{Deserialize, Serialize};

use crate::UNIT;

/// The body's bottom above a bin's feet, where a floating extension's underside starts (geom's
/// `FOOT_H`): above the 4.2 mm frame, so a floating side clears rims and open padding alike.
pub const EDGE_BASE: f64 = 4.75;
/// At the outer face the underside stays at least this far below the bin's top, so the stacking
/// lip's support and a floor fit above it. A profile that would rise higher is capped flat there.
pub const EDGE_TOP_MARGIN: f64 = 4.0;
/// A flat overhang up to this wide prints without supports; wider ones need them.
pub const FLAT_OK: f64 = 5.0;
/// Overhangs at least this steep (from horizontal) print without supports.
pub const PRINTABLE_ANGLE: f64 = 45.0;
/// Chamfer angles, in degrees from horizontal.
pub const CHAMFER_ANGLES: (f64, f64) = (30.0, 75.0);
/// Cove radii, in mm.
pub const COVE_RADII: (f64, f64) = (2.0, 41.0);
/// Step heights above the body's bottom, in mm.
pub const STEP_HEIGHTS: (f64, f64) = (0.0, 60.0);

/// How the underside of one extended side is shaped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EdgeProfile {
    /// Walls straight down into the partial cell, with a foot there when it's wide enough.
    #[default]
    Straight,
    /// A straight slope at `angle` degrees from horizontal.
    Chamfer { angle: f64 },
    /// A concave arc of `radius` mm leaving the body vertically and turning out to 45°, then a
    /// 45° slope: printable at any radius.
    Cove { radius: f64 },
    /// A flat underside `height` mm above the body's bottom, with a vertical face at the grid
    /// line: clears a lip of known height, but a wide one needs supports.
    Step { height: f64 },
}

/// The kinds of profile, in the order the editor offers them.
pub const EDGE_KINDS: [EdgeProfile; 4] = [
    EdgeProfile::Straight,
    EdgeProfile::Chamfer { angle: 45.0 },
    EdgeProfile::Cove { radius: 10.0 },
    EdgeProfile::Step { height: 7.0 },
];

/// How printable a floating side is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeCheck {
    /// Width of flat (horizontal) underside, in mm.
    pub flat_mm: f64,
    /// A chamfer shallower than [`PRINTABLE_ANGLE`].
    pub shallow: bool,
    /// The profile was capped by the bin's height.
    pub capped: bool,
}

impl EdgeCheck {
    pub fn printable(&self) -> bool {
        !self.shallow && self.flat_mm <= FLAT_OK + 1e-9
    }
}

/// The highest the underside may rise at the outer face of a bin `units` tall.
pub fn edge_cap(units: u32) -> f64 {
    (units as f64 * UNIT - EDGE_TOP_MARGIN - EDGE_BASE).max(0.0)
}

impl EdgeProfile {
    /// Whether the side hangs over its partial cell rather than standing in it.
    pub fn is_floating(&self) -> bool {
        !matches!(self, EdgeProfile::Straight)
    }

    pub fn name(&self) -> &'static str {
        match self {
            EdgeProfile::Straight => "Straight",
            EdgeProfile::Chamfer { .. } => "Chamfer",
            EdgeProfile::Cove { .. } => "Cove",
            EdgeProfile::Step { .. } => "Step",
        }
    }

    /// Whether two profiles are the same kind, whatever their values.
    pub fn same_kind(&self, other: &EdgeProfile) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Its value (angle, radius or height) kept within limits, rounded to 0.5.
    pub fn clamped(self) -> EdgeProfile {
        let fit = |v: f64, (lo, hi): (f64, f64)| ((v * 2.0).round() / 2.0).clamp(lo, hi);
        match self {
            EdgeProfile::Straight => self,
            EdgeProfile::Chamfer { angle } => EdgeProfile::Chamfer { angle: fit(angle, CHAMFER_ANGLES) },
            EdgeProfile::Cove { radius } => EdgeProfile::Cove { radius: fit(radius, COVE_RADII) },
            EdgeProfile::Step { height } => EdgeProfile::Step { height: fit(height, STEP_HEIGHTS) },
        }
    }

    /// The profile's one value and its unit ("°" or "mm"), if it has one.
    pub fn value(&self) -> Option<(f64, &'static str)> {
        match *self {
            EdgeProfile::Straight => None,
            EdgeProfile::Chamfer { angle } => Some((angle, "°")),
            EdgeProfile::Cove { radius } => Some((radius, "mm")),
            EdgeProfile::Step { height } => Some((height, "mm")),
        }
    }

    /// The same kind with its value moved by `steps` of its stepper (5°, 1 mm), within limits.
    pub fn nudged(self, steps: i32) -> EdgeProfile {
        let s = steps as f64;
        match self {
            EdgeProfile::Straight => self,
            EdgeProfile::Chamfer { angle } => EdgeProfile::Chamfer { angle: angle + 5.0 * s },
            EdgeProfile::Cove { radius } => EdgeProfile::Cove { radius: radius + s },
            EdgeProfile::Step { height } => EdgeProfile::Step { height: height + s },
        }
        .clamped()
    }

    /// For file names: "c45", "v10", "s7"; empty for a straight side.
    pub fn code(&self) -> String {
        let n = |v: f64| crate::fmt_mm(v).replace('.', "p");
        match *self {
            EdgeProfile::Straight => String::new(),
            EdgeProfile::Chamfer { angle } => format!("c{}", n(angle)),
            EdgeProfile::Cove { radius } => format!("v{}", n(radius)),
            EdgeProfile::Step { height } => format!("s{}", n(height)),
        }
    }

    /// For people: "chamfer 45°", "cove r10", "step 7 mm"; "straight".
    pub fn describe(&self) -> String {
        let n = crate::fmt_mm;
        match *self {
            EdgeProfile::Straight => "straight".into(),
            EdgeProfile::Chamfer { angle } => format!("chamfer {}°", n(angle)),
            EdgeProfile::Cove { radius } => format!("cove r{}", n(radius)),
            EdgeProfile::Step { height } => format!("step {} mm", n(height)),
        }
    }

    /// The underside before capping, as (u, rise) points from (0, 0) out to `u = width`, rising
    /// (or level) all the way. Empty for a straight side.
    fn raw(&self, width: f64) -> Vec<[f64; 2]> {
        let w = width.max(0.0);
        match *self {
            EdgeProfile::Straight => Vec::new(),
            EdgeProfile::Chamfer { angle } => vec![[0.0, 0.0], [w, w * angle.to_radians().tan()]],
            EdgeProfile::Cove { radius: r } => {
                // The arc about (r, 0) from straight up (phi = 0) to 45°, or to the outer face.
                let quarter = std::f64::consts::FRAC_PI_4;
                let end = if r * (1.0 - quarter.cos()) >= w { (1.0 - w / r).acos() } else { quarter };
                let n = 12;
                let mut pts: Vec<[f64; 2]> = (0..=n)
                    .map(|i| {
                        let phi = end * i as f64 / n as f64;
                        [r - r * phi.cos(), r * phi.sin()]
                    })
                    .collect();
                let [u, z] = pts[n];
                if w - u > 1e-9 {
                    pts.push([w, z + (w - u)]);
                }
                pts
            }
            EdgeProfile::Step { height } => vec![[0.0, 0.0], [0.0, height], [w, height]],
        }
    }

    /// How high the underside would rise at the outer face, uncapped.
    pub fn rise(&self, width: f64) -> f64 {
        self.raw(width).last().map_or(0.0, |p| p[1])
    }

    /// The underside as (u, rise) points from (0, 0) to `u = width`, never rising above `cap`
    /// (flat from where it reaches it). Empty for a straight side.
    pub fn underside(&self, width: f64, cap: f64) -> Vec<[f64; 2]> {
        let raw = self.raw(width);
        let cap = cap.max(0.0);
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(raw.len() + 1);
        for (k, &p) in raw.iter().enumerate() {
            if p[1] <= cap + 1e-9 {
                out.push(p);
                continue;
            }
            let q = raw[k - 1];
            let s = if (p[1] - q[1]).abs() < 1e-12 { 0.0 } else { (cap - q[1]) / (p[1] - q[1]) };
            out.push([q[0] + s * (p[0] - q[0]), cap]);
            break;
        }
        if let Some(&[u, z]) = out.last()
            && width - u > 1e-9
        {
            out.push([width, z]);
        }
        out.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        out
    }

    /// How printable this side is on a bin `units` tall with an extension `width` mm wide.
    pub fn check(&self, width: f64, units: u32) -> EdgeCheck {
        if !self.is_floating() {
            return EdgeCheck::default();
        }
        let pts = self.underside(width, edge_cap(units));
        let flat_mm = pts.windows(2).filter(|s| (s[1][1] - s[0][1]).abs() < 1e-9).map(|s| s[1][0] - s[0][0]).sum();
        let shallow = matches!(*self, EdgeProfile::Chamfer { angle } if angle < PRINTABLE_ANGLE - 1e-9);
        EdgeCheck { flat_mm, shallow, capped: self.rise(width) > edge_cap(units) + 1e-9 }
    }

    /// The shortest bin (units) whose height takes the whole profile without capping it.
    pub fn units_needed(&self, width: f64) -> u32 {
        ((self.rise(width) + EDGE_BASE + EDGE_TOP_MARGIN) / UNIT - 1e-9).ceil().max(1.0) as u32
    }
}

/// Whether every side is straight (what older plans have).
pub fn all_straight(e: &[EdgeProfile; 4]) -> bool {
    e.iter().all(|p| !p.is_floating())
}
