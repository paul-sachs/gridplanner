//! The kit's plates and print totals for the inspector, worked out off the UI thread: building a
//! baseplate piece's mesh takes a moment, so a drawer edit must not wait for it. Part statistics
//! are cached by geometry, so moving bins around costs nothing and adding one builds one mesh.

use std::sync::{Arc, Mutex};

use gridplanner_core::Plan;
use gridplanner_geom::{PrintSummary, StatsCache, part_specs, summary};
use rune::{Latest, Waker};

#[derive(Default)]
pub struct Estimate {
    latest: Latest<(String, PrintSummary)>,
    cache: Arc<Mutex<StatsCache>>,
    /// The latest summary, and the key of the plan it was made for.
    pub summary: Option<PrintSummary>,
    key: String,
}

/// What the summary depends on: the parts (their geometry and counts), the printer and the
/// print settings. Where the bins sit doesn't matter.
fn key_of(plan: &Plan) -> String {
    let (_, parts) = part_specs(plan);
    let mut k = format!("{:?}|{:?}|", plan.drawer.printer, plan.print);
    for p in &parts {
        k.push_str(&format!("{}×{}|", p.count, p.key()));
    }
    k
}

impl Estimate {
    pub fn set_waker(&self, waker: Waker) {
        self.latest.set_waker(waker);
    }

    /// Whether the summary shown is for an older plan.
    pub fn stale(&self, plan: &Plan) -> bool {
        self.summary.is_none() || self.key != key_of(plan)
    }

    /// Asks for a new summary when the plan's parts changed, and takes one that has landed; true
    /// when the summary changed. Headless runs (snapshots, scripts) work it out at once.
    pub fn poll(&mut self, plan: &Plan) -> bool {
        let key = key_of(plan);
        if key != self.key && rune::is_headless() {
            let s = summary(plan, &mut self.cache.lock().unwrap_or_else(|e| e.into_inner()));
            self.summary = Some(s);
            self.key = key;
            return true;
        }
        let cache = Arc::clone(&self.cache);
        let plan = plan.clone();
        self.latest.request_if_changed(&key, move |key| {
            let s = summary(&plan, &mut cache.lock().unwrap_or_else(|e| e.into_inner()));
            (key, s)
        });
        match self.latest.take() {
            Some((key, s)) => {
                self.summary = Some(s);
                self.key = key;
                true
            }
            None => false,
        }
    }
}
