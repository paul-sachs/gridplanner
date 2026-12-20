//! Autosave and restore of the open plan and camera.
//!
//! The session lives in the platform app-data dir (`GRIDPLANNER_SESSION` overrides the path). A
//! worker thread writes it, debounced, so drags and orbits cost one write once they settle. The
//! web build keeps it in the browser's localStorage instead (`web.rs`).

#[cfg(not(target_arch = "wasm32"))]
use std::cell::Cell;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, RecvTimeoutError, Sender, SyncSender};
#[cfg(not(target_arch = "wasm32"))]
use std::thread;
use std::time::Duration;

use gridplanner_core::{Plan, Session, View};
#[cfg(not(target_arch = "wasm32"))]
use gridplanner_core::{session_from_json, session_to_json};
use gridplanner_render3d::{Camera, Vec3};

use crate::State;
#[cfg(target_arch = "wasm32")]
pub use crate::web::Autosave;

pub(crate) const DEBOUNCE: Duration = Duration::from_millis(600);

/// Changes whenever the plan or the camera does.
pub(crate) fn change_key(s: &State) -> u64 {
    let mut h = DefaultHasher::new();
    s.epoch.hash(&mut h);
    for v in [s.cam.yaw, s.cam.pitch, s.cam.dist, s.cam.target.x, s.cam.target.y, s.cam.target.z] {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Where the session file lives, or `None` where there's no file system to keep it in.
pub fn path() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    if let Some(p) = std::env::var_os("GRIDPLANNER_SESSION") {
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    }?;
    Some(base.join("GridPlanner").join("session.json"))
}

/// The saved session at `path`. A file that can't be read as a session is moved aside to
/// `*.unreadable` (so a newer app's file isn't overwritten) and the app starts from its demo.
#[cfg(not(target_arch = "wasm32"))]
pub fn load(path: &Path) -> Option<Session> {
    let text = fs::read_to_string(path).ok()?;
    match session_from_json(&text) {
        Ok(s) => Some(s),
        Err(e) => {
            let aside = path.with_extension("json.unreadable");
            eprintln!("gridplanner: ignoring saved session {} ({e}); moved to {}", path.display(), aside.display());
            fs::rename(path, aside).ok();
            None
        }
    }
}

pub fn session(s: &State) -> Session {
    let c = &s.cam;
    Session {
        plan: s.ed.plan.clone(),
        view: Some(View { yaw: c.yaw, pitch: c.pitch, dist: c.dist, target: [c.target.x, c.target.y, c.target.z] }),
    }
}

/// A state showing `session`, keeping `s`'s autosave.
pub fn restore(s: &mut State, session: Session) {
    let autosave = s.autosave.take();
    let estimate = std::mem::take(&mut s.estimate);
    *s = state_for(session.plan, session.view);
    s.autosave = autosave;
    s.estimate = estimate;
}

pub(crate) fn state_for(plan: Plan, view: Option<View>) -> State {
    let mut s = State::new(plan);
    if let Some(v) = view {
        // The saved target carries the pan; a hand-edited or stale one is pulled back near the
        // drawer.
        s.cam = s.clamped(Camera { yaw: v.yaw, pitch: v.pitch, dist: v.dist, target: Vec3::from_array(v.target) });
    }
    s
}

/// The first state of a windowed run: the saved session if there is one, else the demo, either
/// way autosaving to `path`.
#[cfg(not(target_arch = "wasm32"))]
pub fn initial(path: PathBuf) -> State {
    let mut s = match load(&path) {
        Some(session) => state_for(session.plan, session.view),
        None => State::default(),
    };
    s.autosave = Some(Autosave::spawn(path));
    s
}

#[cfg(not(target_arch = "wasm32"))]
enum Msg {
    Save(String),
    Flush(SyncSender<()>),
}

/// Hands sessions to the writer thread whenever the plan or camera changes.
#[cfg(not(target_arch = "wasm32"))]
pub struct Autosave {
    tx: Sender<Msg>,
    seen: Cell<u64>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Autosave {
    pub fn spawn(path: PathBuf) -> Autosave {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("gridplanner-autosave".into())
            .spawn(move || writer(&path, &rx))
            .expect("spawn autosave thread");
        Autosave { tx, seen: Cell::new(0) }
    }

    /// Queues a save if the plan or camera changed since the last call.
    pub fn notice(&self, s: &State) {
        let key = change_key(s);
        if key != self.seen.replace(key) {
            self.tx.send(Msg::Save(session_to_json(&session(s)))).ok();
        }
    }

    /// Writes any pending save now (on quit).
    pub fn flush(&self, s: &State) {
        self.notice(s);
        let (ack, done) = mpsc::sync_channel(1);
        if self.tx.send(Msg::Flush(ack)).is_ok() {
            done.recv_timeout(Duration::from_secs(2)).ok();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn writer(path: &Path, rx: &mpsc::Receiver<Msg>) {
    let mut written = fs::read_to_string(path).unwrap_or_default();
    let mut pending: Option<String> = None;
    loop {
        let msg = if pending.is_some() {
            rx.recv_timeout(DEBOUNCE)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match msg {
            Ok(Msg::Save(json)) => {
                pending = Some(json);
                continue;
            }
            Ok(Msg::Flush(ack)) => {
                write(path, &mut written, pending.take());
                ack.send(()).ok();
            }
            Err(RecvTimeoutError::Timeout) => write(path, &mut written, pending.take()),
            Err(RecvTimeoutError::Disconnected) => {
                write(path, &mut written, pending.take());
                return;
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write(path: &Path, written: &mut String, json: Option<String>) {
    let Some(json) = json.filter(|j| j != written) else { return };
    let tmp = path.with_extension("json.tmp");
    let res = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(&tmp, &json))
        .and_then(|_| fs::rename(&tmp, path));
    match res {
        Ok(()) => *written = json,
        Err(e) => eprintln!("gridplanner: couldn't autosave to {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panned_camera_round_trips_and_a_lost_one_is_clamped() {
        let mut s = State::default();
        s.pan(0.3, -0.1);
        let panned = s.cam;
        let back = state_for(s.ed.plan.clone(), session(&s).view);
        assert_eq!(back.cam, panned);

        let view = View { yaw: 0.5, pitch: 0.7, dist: 900.0, target: [9000.0, 0.0, 9000.0] };
        let lost = state_for(s.ed.plan.clone(), Some(view));
        let d = &lost.ed.plan.drawer;
        assert!(lost.cam.target.x < d.width as f32 + 200.0 && lost.cam.target.z <= 200.0, "{:?}", lost.cam.target);
    }
}
