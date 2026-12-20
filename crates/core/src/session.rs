//! The autosaved session: the open plan plus the camera, so a relaunch comes back to where the
//! user left off. Anything unreadable is an error and the app starts from its demo plan instead.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Plan;
use crate::file::{FileError, plan_from_value, plan_to_value};

/// The session format this build writes.
pub const SESSION_VERSION: u32 = 1;

const FORMAT: &str = "gridplanner-session";

/// An orbit camera: yaw and pitch in radians, distance and target in mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: [f32; 3],
}

impl View {
    fn is_sane(&self) -> bool {
        let all = [self.yaw, self.pitch, self.dist, self.target[0], self.target[1], self.target[2]];
        all.iter().all(|v| v.is_finite()) && self.dist > 0.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub plan: Plan,
    /// `None` when the saved camera was missing or unusable: the app frames the drawer instead.
    pub view: Option<View>,
}

pub fn session_to_json(s: &Session) -> String {
    let mut v = serde_json::json!({ "format": FORMAT, "version": SESSION_VERSION, "plan": plan_to_value(&s.plan) });
    if let Some(view) = s.view {
        v["view"] = serde_json::to_value(view).expect("views serialize");
    }
    serde_json::to_string_pretty(&v).expect("sessions serialize")
}

pub fn session_from_json(s: &str) -> Result<Session, FileError> {
    let mut v: Value = serde_json::from_str(s).map_err(FileError::Json)?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(FileError::NotAPlan);
    }
    let version = v.get("version").and_then(Value::as_u64).ok_or(FileError::NotAPlan)? as u32;
    if version > SESSION_VERSION {
        return Err(FileError::NewerVersion(version));
    }
    let plan = plan_from_value(v.get_mut("plan").map(Value::take).ok_or(FileError::NotAPlan)?)?;
    let d = &plan.drawer;
    let sane = |mm: f64| (10.0..=3000.0).contains(&mm);
    if !(sane(d.width) && sane(d.depth) && sane(d.height)) {
        return Err(FileError::NotAPlan);
    }
    let view =
        v.get_mut("view").map(Value::take).and_then(|v| serde_json::from_value::<View>(v).ok()).filter(View::is_sane);
    Ok(Session { plan, view })
}
