//! Saving as you go: the open project autosaves into the project library (\`projects.rs\`), and
//! the camera with it.
//!
//! On desktop the library is a directory in the platform app-data dir (\`GRIDPLANNER_LIBRARY\`
//! overrides it): \`library.json\` is the index and \`projects/<id>.json\` each project's session. A
//! worker thread writes them, debounced, so drags and orbits cost one write once they settle. The
//! session file earlier builds autosaved (\`session.json\`, or \`GRIDPLANNER_SESSION\`) becomes the
//! first project the first time this build runs, and is left where it was. The web build keeps
//! the library in IndexedDB instead (\`web.rs\`).

#[cfg(not(target_arch = "wasm32"))]
use std::cell::Cell;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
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

#[cfg(not(target_arch = "wasm32"))]
use gridplanner_core::{INDEX_KEY, Library, Store, UNREADABLE_INDEX_KEY, session_from_json};
use gridplanner_core::{Plan, Session, View};
use gridplanner_render3d::{Camera, Vec3};

use crate::State;
#[cfg(target_arch = "wasm32")]
pub use crate::web::Autosave;

pub(crate) const DEBOUNCE: Duration = Duration::from_millis(600);

/// Changes whenever the plan, the camera or the open project does.
pub(crate) fn change_key(s: &State) -> u64 {
    let mut h = DefaultHasher::new();
    s.epoch.hash(&mut h);
    for v in [s.cam.yaw, s.cam.pitch, s.cam.dist, s.cam.target.x, s.cam.target.y, s.cam.target.z] {
        v.to_bits().hash(&mut h);
    }
    s.projects.as_ref().and_then(|p| p.lib.current.as_deref()).hash(&mut h);
    h.finish()
}

/// The platform's app-data dir for GridPlanner, or \`None\` where there's no file system.
fn app_data() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    }?;
    Some(base.join("GridPlanner"))
}

/// The session file earlier builds autosaved to: moved into the library on the first run.
pub fn legacy_session_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GRIDPLANNER_SESSION") {
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    app_data().map(|d| d.join("session.json"))
}

/// Where the project library lives, or \`None\` where there's no file system to keep it in.
pub fn library_dir() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    if let Some(p) = std::env::var_os("GRIDPLANNER_LIBRARY") {
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    app_data()
}

/// The saved session at \`path\`. A file that can't be read as a session is moved aside to
/// \`*.unreadable\` (so a newer app's file isn't overwritten).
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

/// Shows \`session\` (from \`rune dev\`'s relaunch), keeping the library, autosave and estimate.
pub fn restore(s: &mut State, session: Session) {
    s.swap_in(state_for(session.plan, session.view));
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

/// The project library as files in \`dir\`: \`library.json\` and \`projects/<id>.json\`. Writes go
/// through a temporary file and a rename, so a crash never leaves half a file.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct DirStore {
    dir: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl DirStore {
    pub fn new(dir: PathBuf) -> DirStore {
        DirStore { dir }
    }

    /// The file a key lives in; \`None\` for a key that isn't the library's.
    fn path(&self, key: &str) -> Option<PathBuf> {
        match key {
            INDEX_KEY => Some(self.dir.join("library.json")),
            UNREADABLE_INDEX_KEY => Some(self.dir.join("library.json.unreadable")),
            _ => {
                let id = key.strip_prefix("project/")?;
                let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
                ok.then(|| self.dir.join("projects").join(format!("{id}.json")))
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Store for DirStore {
    fn get(&self, key: &str) -> Option<String> {
        fs::read_to_string(self.path(key)?).ok()
    }

    fn put(&mut self, key: &str, value: &str) -> Result<(), String> {
        let path = self.path(key).ok_or_else(|| format!("bad key {key}"))?;
        let tmp = path.with_extension("json.tmp");
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|_| fs::write(&tmp, value))
            .and_then(|_| fs::rename(&tmp, &path))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    fn remove(&mut self, key: &str) {
        if let Some(p) = self.path(key) {
            fs::remove_file(p).ok();
        }
    }

    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = [INDEX_KEY, UNREADABLE_INDEX_KEY]
            .into_iter()
            .filter(|k| self.path(k).is_some_and(|p| p.exists()))
            .map(str::to_string)
            .collect();
        if let Ok(dir) = fs::read_dir(self.dir.join("projects")) {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if let Some(id) = name.strip_suffix(".json") {
                    let key = format!("project/{id}");
                    if self.path(&key).is_some() {
                        keys.push(key);
                    }
                }
            }
        }
        keys
    }
}

/// The first state of a windowed run: the library in \`dir\` with its open project, autosaving.
#[cfg(not(target_arch = "wasm32"))]
pub fn initial(dir: PathBuf) -> State {
    let mut store = DirStore::new(dir);
    let legacy = if store.get(INDEX_KEY).is_none() { legacy_session_path().and_then(|p| load(&p)) } else { None };
    let (lib, how) = Library::open(&mut store, legacy, crate::sample_plan, crate::projects::now_ms());
    if let Some(note) = crate::projects::describe(&how) {
        eprintln!("gridplanner: {note} in {}", store.dir.display());
    }
    let mut s = State::default();
    s.attach_projects(crate::projects::Projects::new(lib, Box::new(store.clone())));
    s.autosave = Some(Autosave::spawn(store));
    s
}

#[cfg(not(target_arch = "wasm32"))]
enum Msg {
    Save(Vec<(String, String)>),
    Flush(SyncSender<()>),
}

/// Hands the open project to the writer thread whenever the plan or camera changes.
#[cfg(not(target_arch = "wasm32"))]
pub struct Autosave {
    tx: Sender<Msg>,
    seen: Cell<u64>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Autosave {
    pub fn spawn(store: DirStore) -> Autosave {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("gridplanner-autosave".into())
            .spawn(move || writer(store, &rx))
            .expect("spawn autosave thread");
        Autosave { tx, seen: Cell::new(0) }
    }

    /// Queues a save if the plan, camera or open project changed since the last call.
    pub fn notice(&self, s: &State) {
        let key = change_key(s);
        if key == self.seen.replace(key) {
            return;
        }
        if let Some(p) = &s.projects {
            let writes = p.autosave_writes(&session(s), crate::projects::now_ms());
            if !writes.is_empty() {
                self.tx.send(Msg::Save(writes)).ok();
            }
        }
    }

    /// Writes any pending save now (on quit, and before the library changes).
    pub fn flush(&self, s: &State) {
        self.notice(s);
        let (ack, done) = mpsc::sync_channel(1);
        if self.tx.send(Msg::Flush(ack)).is_ok() {
            done.recv_timeout(Duration::from_secs(2)).ok();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn writer(mut store: DirStore, rx: &mpsc::Receiver<Msg>) {
    let mut written: BTreeMap<String, String> = BTreeMap::new();
    let mut pending: BTreeMap<String, String> = BTreeMap::new();
    let mut write = |store: &mut DirStore, pending: &mut BTreeMap<String, String>| {
        for (k, v) in std::mem::take(pending) {
            if written.get(&k) == Some(&v) {
                continue;
            }
            match store.put(&k, &v) {
                Ok(()) => {
                    written.insert(k, v);
                }
                Err(e) => eprintln!("gridplanner: couldn't autosave: {e}"),
            }
        }
    };
    loop {
        let msg = if pending.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(DEBOUNCE)
        };
        match msg {
            Ok(Msg::Save(writes)) => pending.extend(writes),
            Ok(Msg::Flush(ack)) => {
                write(&mut store, &mut pending);
                ack.send(()).ok();
            }
            Err(RecvTimeoutError::Timeout) => write(&mut store, &mut pending),
            Err(RecvTimeoutError::Disconnected) => {
                write(&mut store, &mut pending);
                return;
            }
        }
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

    #[cfg(not(target_arch = "wasm32"))]
    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gridplanner-{name}-{}", std::process::id()));
        fs::remove_dir_all(&d).ok();
        d
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_dir_store_keeps_projects_as_files_and_refuses_odd_keys() {
        let dir = temp_dir("store");
        let mut st = DirStore::new(dir.clone());
        st.put(INDEX_KEY, "{}").unwrap();
        st.put("project/p1a-2", "one").unwrap();
        assert!(st.put("project/../evil", "x").is_err());
        assert!(st.put("elsewhere", "x").is_err());
        assert_eq!(st.get("project/p1a-2").as_deref(), Some("one"));
        assert!(dir.join("projects/p1a-2.json").exists() && dir.join("library.json").exists());
        let mut keys = st.keys();
        keys.sort();
        assert_eq!(keys, [INDEX_KEY, "project/p1a-2"]);
        st.remove("project/p1a-2");
        assert!(st.get("project/p1a-2").is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_autosave_writes_the_open_project_and_the_library_reopens_it() {
        let dir = temp_dir("autosave");
        let mut store = DirStore::new(dir.clone());
        let legacy = Session { plan: crate::shaped_plan(), view: None };
        let (lib, _) = Library::open(&mut store, Some(legacy), crate::sample_plan, 1000);
        let mut s = State::default();
        s.attach_projects(crate::projects::Projects::new(lib, Box::new(store.clone())));
        s.autosave = Some(Autosave::spawn(store.clone()));
        s.add_bin(1, 1, 3, &[]);
        let edited = s.plan().clone();
        s.autosave.as_ref().unwrap().flush(&s);

        let mut again = store.clone();
        let (lib, how) = Library::open(&mut again, None, crate::sample_plan, 2000);
        assert_eq!(how, gridplanner_core::Opened::Index);
        let id = lib.current.clone().unwrap();
        assert_eq!(lib.load(&again, &id).unwrap().plan, edited);
        assert!(lib.get(&id).unwrap().modified > 1000, "the edit moved its change time");
        fs::remove_dir_all(&dir).ok();
    }
}
