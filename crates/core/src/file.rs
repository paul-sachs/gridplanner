//! Plan files: JSON with a format version, so later versions can migrate old plans.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Plan;

/// The plan format this build writes. 2 added each bin's `inside` (dividers, label tab, scoop);
/// 3 lets bins extend into the partial cells of the padding (`Bin::ext`); 4 adds shaped bins, with
/// some cells of their box turned off (`Bin::off`); 5 adds the print settings (`Plan::print`:
/// material, infill, walls, export choice); 6 adds edge profiles to extensions (`Bin::edges`:
/// chamfered, coved or stepped floating sides); 7 adds the corner fillet (`Print::fillet`); 8
/// replaces each bin's label and scoop switches with lists of tabs and scoops placed on its walls
/// (`Inside::tabs`, `Inside::scoops`); 9 adds tool pockets cut into a solid fill (`Inside::pockets`); 10
/// adds text to label tabs (`WallItem::text`); 11 lets that text be turned (`WallItem::turn`); 12
/// adds a bin's colours (`Bin::colours`); 13 adds
/// their labels' text to those (`Colours::text`). Older plans load with plain, unextended, rectangular bins
/// with straight edges and the default print settings (format 6 and older plans with the default
/// fillet), and an old label (scoop) switch becomes a tab on the back wall (a scoop on the front
/// wall). Until the fillet lost its Off choice, plans could hold a fillet of 0; whatever their
/// version, they load with the default one.
pub const PLAN_VERSION: u32 = 13;

#[derive(Serialize, Deserialize)]
struct PlanFile {
    format: String,
    version: u32,
    plan: Plan,
}

#[derive(Debug)]
pub enum FileError {
    Json(serde_json::Error),
    NotAPlan,
    NewerVersion(u32),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileError::Json(e) => write!(f, "not a readable plan: {e}"),
            FileError::NotAPlan => write!(f, "not a GridPlanner plan"),
            FileError::NewerVersion(v) => {
                write!(f, "plan format {v} is newer than this app ({PLAN_VERSION}); update GridPlanner")
            }
        }
    }
}

impl std::error::Error for FileError {}

pub fn to_json(plan: &Plan) -> String {
    let file = PlanFile { format: "gridplanner".into(), version: PLAN_VERSION, plan: plan.clone() };
    serde_json::to_string_pretty(&file).expect("plans serialize")
}

pub fn from_json(s: &str) -> Result<Plan, FileError> {
    plan_from_value(serde_json::from_str(s).map_err(FileError::Json)?)
}

pub(crate) fn plan_to_value(plan: &Plan) -> serde_json::Value {
    let file = PlanFile { format: "gridplanner".into(), version: PLAN_VERSION, plan: plan.clone() };
    serde_json::to_value(&file).expect("plans serialize")
}

pub(crate) fn plan_from_value(v: serde_json::Value) -> Result<Plan, FileError> {
    if v.get("format").and_then(|f| f.as_str()) != Some("gridplanner") {
        return Err(FileError::NotAPlan);
    }
    let version = v.get("version").and_then(|n| n.as_u64()).ok_or(FileError::NotAPlan)? as u32;
    if version > PLAN_VERSION {
        return Err(FileError::NewerVersion(version));
    }
    let file: PlanFile = serde_json::from_value(v).map_err(FileError::Json)?;
    let mut plan = file.plan;
    plan.next_id = plan.next_id.max(plan.bins.iter().map(|b| b.id + 1).max().unwrap_or(1));
    plan.migrate();
    plan.settle(None);
    Ok(plan)
}
