//! The project library: named projects, each its own autosaved session (plan and camera) under
//! its own key, listed in a versioned index with names, times and a top-down sketch for the
//! thumbnail. The platform supplies a key-value [\`Store\`] (files in the app-data dir on desktop,
//! IndexedDB on the web); this module does no I/O of its own.
//!
//! Keys: \`index\` holds the index; \`project/<id>\` holds a project's session file. The index has
//! its own format version; project bodies are session files, which carry the plan format, so old
//! projects migrate like old plan files do.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session::{Session, session_from_json, session_to_json};
use crate::{FileError, Plan};

/// The index format this build writes.
pub const LIBRARY_VERSION: u32 = 1;

const FORMAT: &str = "gridplanner-library";

/// Where the index lives in the store.
pub const INDEX_KEY: &str = "index";
/// Where an index that couldn't be read is kept, so a newer build's index isn't overwritten.
pub const UNREADABLE_INDEX_KEY: &str = "index.unreadable";

/// The store key of project \`id\`'s session.
pub fn project_key(id: &str) -> String {
    format!("project/{id}")
}

/// A string key-value store: a directory of files, IndexedDB, or memory in tests.
pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    fn put(&mut self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&mut self, key: &str);
    /// Every key the store holds.
    fn keys(&self) -> Vec<String>;
}

/// A store in memory: for tests, headless scenes, and the web build's mirror of IndexedDB.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemStore(pub BTreeMap<String, String>);

impl Store for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn put(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.0.insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn keys(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

/// One cell of a bin in a thumbnail: drawer mm \`[x0, y0, x1, y1]\` (y from the front), its colour
/// index and the height unit its top is at, so taller bins draw over lower ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThumbCell {
    pub rect: [f32; 4],
    pub color: u8,
    pub top: u32,
}

/// A top-down sketch of a plan, small enough to keep in the index: the drawer's inside and the
/// bins' cells.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thumb {
    /// The drawer's inside, [width, depth] mm.
    pub size: [f32; 2],
    /// Lowest top first.
    pub cells: Vec<ThumbCell>,
}

impl Thumb {
    pub fn of(plan: &Plan) -> Thumb {
        let r = |v: f64| (v * 10.0).round() as f32 / 10.0;
        let mut cells = Vec::new();
        for b in &plan.bins {
            let [x0, y0, ..] = plan.footprint_mm(b);
            let fp = plan.footprint(b);
            let top = b.top();
            for j in 0..fp.rows() {
                for i in 0..fp.cols() {
                    if fp.cell(i as i64, j as i64) {
                        let rect = [x0 + fp.xs[i], y0 + fp.ys[j], x0 + fp.xs[i + 1], y0 + fp.ys[j + 1]].map(r);
                        cells.push(ThumbCell { rect, color: b.color, top });
                    }
                }
            }
        }
        cells.sort_by_key(|c| c.top);
        Thumb { size: [r(plan.drawer.width), r(plan.drawer.depth)], cells }
    }
}

/// What the library knows about a project without opening it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    /// Unix ms.
    pub created: i64,
    /// Unix ms of the last change to its plan.
    pub modified: i64,
    pub bins: usize,
    /// The drawer's inside, width × depth × height mm.
    pub drawer: [f64; 3],
    #[serde(default)]
    pub thumb: Thumb,
}

impl ProjectMeta {
    fn describe(&mut self, plan: &Plan) {
        let d = &plan.drawer;
        self.bins = plan.bins.len();
        self.drawer = [d.width, d.depth, d.height];
        self.thumb = Thumb::of(plan);
    }
}

#[derive(Serialize, Deserialize)]
struct IndexFile {
    format: String,
    version: u32,
    #[serde(default)]
    current: Option<String>,
    #[serde(default)]
    projects: Vec<ProjectMeta>,
}

#[derive(Debug)]
pub enum LibraryError {
    /// The index or a project can't be read.
    Damaged(String),
    /// Written by a newer build.
    NewerVersion(u32),
    /// No such project.
    Missing,
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Damaged(e) => write!(f, "{e}"),
            LibraryError::NewerVersion(v) => {
                write!(f, "saved by a newer GridPlanner (library format {v}); update GridPlanner")
            }
            LibraryError::Missing => write!(f, "the project is gone"),
        }
    }
}

impl std::error::Error for LibraryError {}

fn index_from_json(s: &str) -> Result<IndexFile, LibraryError> {
    let v: Value = serde_json::from_str(s).map_err(|e| LibraryError::Damaged(e.to_string()))?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(LibraryError::Damaged("not a GridPlanner project library".into()));
    }
    let version = v.get("version").and_then(Value::as_u64).unwrap_or(u64::MAX) as u32;
    if version > LIBRARY_VERSION {
        return Err(LibraryError::NewerVersion(version));
    }
    serde_json::from_value(v).map_err(|e| LibraryError::Damaged(e.to_string()))
}

/// A project taken out of the library, kept so the delete can be undone.
#[derive(Clone, Debug, PartialEq)]
pub struct Deleted {
    pub meta: ProjectMeta,
    body: Option<String>,
    at: usize,
}

/// How the library came to be when it was opened.
#[derive(Clone, Debug, PartialEq)]
pub enum Opened {
    /// From its index.
    Index,
    /// There was none: a first project was made from the old autosave session, or from the
    /// fallback plan when there was no session either.
    Migrated { from_session: bool },
    /// The index couldn't be read (kept under \`index.unreadable\`); it was rebuilt from the
    /// projects in the store.
    Rebuilt { error: String },
}

/// The projects, in the order they were made, and which one is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    pub projects: Vec<ProjectMeta>,
    pub current: Option<String>,
}

/// The name a project gets when there is nothing better: the first that's free of "Drawer",
/// "Drawer 2", "Drawer 3", …
pub const DEFAULT_NAME: &str = "Drawer";

/// Names are trimmed, single-line and at most this many characters.
pub const MAX_NAME: usize = 60;

/// \`name\` tidied for use as a project name, or \`None\` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let one_line: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one_line.chars().take(MAX_NAME).collect();
    let cut = cut.trim().to_string();
    (!cut.is_empty()).then_some(cut)
}

impl Library {
    /// Opens the library in \`store\`. With no index yet (the first run of a build with projects),
    /// the autosave session in \`legacy\` becomes the first project, named "Drawer", or the
    /// \`fallback\` plan does when there's no session. An index that can't be read is kept aside
    /// and rebuilt from the project bodies in the store, so no project is lost.
    pub fn open(
        store: &mut dyn Store,
        legacy: Option<Session>,
        fallback: impl FnOnce() -> Plan,
        now: i64,
    ) -> (Library, Opened) {
        let text = store.get(INDEX_KEY);
        let error = match text.as_deref().map(index_from_json) {
            Some(Ok(f)) => {
                let mut lib = Library { projects: f.projects, current: f.current };
                lib.projects.retain(|p| store.get(&project_key(&p.id)).is_some());
                if lib.current.as_ref().is_none_or(|c| lib.get(c).is_none()) {
                    lib.current = lib.recent().first().map(|p| p.id.clone());
                }
                if lib.projects.is_empty() {
                    let id = lib.create(store, DEFAULT_NAME, &Session { plan: fallback(), view: None }, now);
                    lib.set_current(store, &id);
                }
                return (lib, Opened::Index);
            }
            Some(Err(e)) => Some(e.to_string()),
            None => None,
        };
        let mut lib = Library { projects: Vec::new(), current: None };
        if let Some(error) = error {
            if let Some(t) = &text {
                store.put(UNREADABLE_INDEX_KEY, t).ok();
            }
            let mut ids: Vec<String> =
                store.keys().into_iter().filter_map(|k| k.strip_prefix("project/").map(str::to_string)).collect();
            ids.sort();
            for id in ids {
                if let Some(s) = store.get(&project_key(&id)).and_then(|t| session_from_json(&t).ok()) {
                    let name = lib.free_name("Recovered drawer");
                    let mut meta = ProjectMeta {
                        id,
                        name,
                        created: now,
                        modified: now,
                        bins: 0,
                        drawer: [0.0; 3],
                        thumb: Thumb::default(),
                    };
                    meta.describe(&s.plan);
                    lib.projects.push(meta);
                }
            }
            if lib.projects.is_empty() {
                let id = lib.create(store, DEFAULT_NAME, &Session { plan: fallback(), view: None }, now);
                lib.current = Some(id);
            } else {
                lib.current = lib.projects.last().map(|p| p.id.clone());
            }
            lib.write_index(store);
            return (lib, Opened::Rebuilt { error });
        }
        let from_session = legacy.is_some();
        let session = legacy.unwrap_or_else(|| Session { plan: fallback(), view: None });
        let id = lib.create(store, DEFAULT_NAME, &session, now);
        lib.set_current(store, &id);
        (lib, Opened::Migrated { from_session })
    }

    pub fn get(&self, id: &str) -> Option<&ProjectMeta> {
        self.projects.iter().find(|p| p.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut ProjectMeta> {
        self.projects.iter_mut().find(|p| p.id == id)
    }

    /// The open project.
    pub fn current(&self) -> Option<&ProjectMeta> {
        self.current.as_deref().and_then(|id| self.get(id))
    }

    /// The projects, most recently changed first.
    pub fn recent(&self) -> Vec<&ProjectMeta> {
        let mut v: Vec<&ProjectMeta> = self.projects.iter().collect();
        v.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.created.cmp(&a.created)));
        v
    }

    /// \`base\` if no project has that name, else the first free "\`base\` 2", "\`base\` 3", …
    pub fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.projects.iter().any(|p| p.name.eq_ignore_ascii_case(n));
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).expect("a free name")
    }

    /// A new id: unique in this library and unlikely to clash with another device's.
    fn new_id(&self, now: i64) -> String {
        let base = format!("p{:x}", now.max(0));
        if self.get(&base).is_none() {
            return base;
        }
        (2..).map(|i| format!("{base}-{i}")).find(|id| self.get(id).is_none()).expect("a free id")
    }

    /// Adds a project holding \`session\`, named \`name\` (or the next free version of it), and
    /// returns its id. The open project stays open.
    pub fn create(&mut self, store: &mut dyn Store, name: &str, session: &Session, now: i64) -> String {
        let id = self.new_id(now);
        let name = self.free_name(&clean_name(name).unwrap_or_else(|| DEFAULT_NAME.to_string()));
        let mut meta = ProjectMeta {
            id: id.clone(),
            name,
            created: now,
            modified: now,
            bins: 0,
            drawer: [0.0; 3],
            thumb: Thumb::default(),
        };
        meta.describe(&session.plan);
        store.put(&project_key(&id), &session_to_json(session)).ok();
        self.projects.push(meta);
        self.write_index(store);
        id
    }

    /// The session saved in project \`id\`.
    pub fn load(&self, store: &dyn Store, id: &str) -> Result<Session, LibraryError> {
        self.get(id).ok_or(LibraryError::Missing)?;
        let text = store.get(&project_key(id)).ok_or(LibraryError::Missing)?;
        session_from_json(&text).map_err(|e| match e {
            FileError::NewerVersion(v) => {
                LibraryError::Damaged(format!("saved by a newer GridPlanner (plan format {v}); update GridPlanner"))
            }
            e => LibraryError::Damaged(e.to_string()),
        })
    }

    pub fn set_current(&mut self, store: &mut dyn Store, id: &str) {
        if self.get(id).is_some() {
            self.current = Some(id.to_string());
            self.write_index(store);
        }
    }

    /// Project \`id\`'s entry brought up to date with \`plan\`; its change time moves to \`now\`
    /// when \`changed\`.
    pub fn refreshed(&self, id: &str, plan: &Plan, changed: bool, now: i64) -> Option<ProjectMeta> {
        let mut meta = self.get(id)?.clone();
        meta.describe(plan);
        if changed {
            meta.modified = now;
        }
        Some(meta)
    }

    /// Takes in a refreshed entry (from [\`Library::refreshed\`]) without writing anything.
    pub fn update(&mut self, meta: ProjectMeta) {
        if let Some(m) = self.get_mut(&meta.id) {
            *m = meta;
        }
    }

    /// What saving \`session\` into project \`id\` writes, as (key, value) pairs: the project body
    /// and the index with \`meta\` (its refreshed entry) in it. For autosave, which writes off the
    /// UI's path.
    pub fn save_writes(&self, meta: &ProjectMeta, session: &Session) -> Vec<(String, String)> {
        let mut projects = self.projects.clone();
        if let Some(m) = projects.iter_mut().find(|p| p.id == meta.id) {
            *m = meta.clone();
        }
        vec![
            (project_key(&meta.id), session_to_json(session)),
            (INDEX_KEY.to_string(), index_json(&projects, self.current.as_deref())),
        ]
    }

    /// Saves \`session\` into project \`id\` now, marking it changed when \`changed\`.
    pub fn save(&mut self, store: &mut dyn Store, id: &str, session: &Session, changed: bool, now: i64) {
        if let Some(meta) = self.refreshed(id, &session.plan, changed, now) {
            store.put(&project_key(id), &session_to_json(session)).ok();
            self.update(meta);
            self.write_index(store);
        }
    }

    /// Renames project \`id\`; false when the name is blank (nothing changes).
    pub fn rename(&mut self, store: &mut dyn Store, id: &str, name: &str) -> bool {
        let Some(name) = clean_name(name) else { return false };
        let Some(p) = self.get_mut(id) else { return false };
        p.name = name;
        self.write_index(store);
        true
    }

    /// Copies project \`id\` as "<name> copy"; returns the copy's id. The open project stays open.
    pub fn duplicate(&mut self, store: &mut dyn Store, id: &str, now: i64) -> Option<String> {
        let meta = self.get(id)?.clone();
        let body = store.get(&project_key(id))?;
        let new = self.new_id(now);
        let copy = ProjectMeta {
            id: new.clone(),
            name: self.free_name(&format!("{} copy", meta.name)),
            created: now,
            modified: now,
            ..meta
        };
        store.put(&project_key(&new), &body).ok();
        self.projects.push(copy);
        self.write_index(store);
        Some(new)
    }

    /// Takes project \`id\` out of the library and the store. When it was the open one, the most
    /// recent other project becomes current (\`None\` when it was the last). The returned
    /// [\`Deleted\`] puts it back with [\`Library::restore\`].
    pub fn delete(&mut self, store: &mut dyn Store, id: &str) -> Option<Deleted> {
        let at = self.projects.iter().position(|p| p.id == id)?;
        let meta = self.projects.remove(at);
        let body = store.get(&project_key(id));
        store.remove(&project_key(id));
        if self.current.as_deref() == Some(id) {
            self.current = self.recent().first().map(|p| p.id.clone());
        }
        self.write_index(store);
        Some(Deleted { meta, body, at })
    }

    /// Puts a deleted project back where it was in the list. It doesn't become current.
    pub fn restore(&mut self, store: &mut dyn Store, d: Deleted) {
        if self.get(&d.meta.id).is_some() {
            return;
        }
        if let Some(body) = &d.body {
            store.put(&project_key(&d.meta.id), body).ok();
        }
        let at = d.at.min(self.projects.len());
        self.projects.insert(at, d.meta);
        self.write_index(store);
    }

    pub fn to_json(&self) -> String {
        index_json(&self.projects, self.current.as_deref())
    }

    fn write_index(&self, store: &mut dyn Store) {
        store.put(INDEX_KEY, &self.to_json()).ok();
    }
}

fn index_json(projects: &[ProjectMeta], current: Option<&str>) -> String {
    let file = IndexFile {
        format: FORMAT.into(),
        version: LIBRARY_VERSION,
        current: current.map(str::to_string),
        projects: projects.to_vec(),
    };
    serde_json::to_string(&file).expect("indexes serialize")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Drawer, View};

    fn plan(bins: usize) -> Plan {
        let mut p = Plan::new(Drawer { width: 300.0, depth: 220.0, height: 60.0, ..Drawer::default() });
        for i in 0..bins {
            p.add(i as i32, 0, 1, 1, 3, i as u8);
        }
        p
    }

    fn session(bins: usize) -> Session {
        Session { plan: plan(bins), view: Some(View { yaw: 0.4, pitch: 0.6, dist: 500.0, target: [10.0, 0.0, -20.0] }) }
    }

    #[test]
    fn the_old_autosave_becomes_the_first_project() {
        let mut store = MemStore::default();
        let (lib, how) = Library::open(&mut store, Some(session(2)), || plan(0), 1000);
        assert_eq!(how, Opened::Migrated { from_session: true });
        assert_eq!(lib.projects.len(), 1);
        let p = lib.current().unwrap();
        assert_eq!((p.name.as_str(), p.bins, p.created), ("Drawer", 2, 1000));
        assert_eq!(lib.load(&store, &p.id).unwrap(), session(2), "plan and camera come along");

        // The next launch reads the index and ignores the session.
        let (again, how) = Library::open(&mut store, Some(session(5)), || plan(0), 2000);
        assert_eq!(how, Opened::Index);
        assert_eq!(again, lib);

        let mut fresh = MemStore::default();
        let (lib, how) = Library::open(&mut fresh, None, || plan(1), 1000);
        assert_eq!(how, Opened::Migrated { from_session: false });
        assert_eq!(lib.load(&fresh, lib.current.as_deref().unwrap()).unwrap().plan, plan(1));
    }

    #[test]
    fn create_rename_duplicate_and_list_by_recency() {
        let mut store = MemStore::default();
        let (mut lib, _) = Library::open(&mut store, None, || plan(0), 1000);
        let first = lib.current.clone().unwrap();
        let b = lib.create(&mut store, "Drawer", &session(3), 2000);
        assert_eq!(lib.get(&b).unwrap().name, "Drawer 2", "names stay unique");
        assert_eq!(lib.current.as_deref(), Some(first.as_str()), "creating doesn't switch");
        assert!(lib.rename(&mut store, &b, "  Kitchen\n  left  "));
        assert_eq!(lib.get(&b).unwrap().name, "Kitchen left");
        assert!(!lib.rename(&mut store, &b, "   "), "a blank name is refused");
        let c = lib.duplicate(&mut store, &b, 3000).unwrap();
        assert_eq!(lib.get(&c).unwrap().name, "Kitchen left copy");
        assert_eq!(lib.load(&store, &c).unwrap(), lib.load(&store, &b).unwrap());
        assert_ne!(b, c);
        let order: Vec<&str> = lib.recent().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order, [c.as_str(), b.as_str(), first.as_str()]);

        lib.save(&mut store, &first, &session(4), true, 4000);
        assert_eq!(lib.recent()[0].id, first);
        assert_eq!(lib.get(&first).unwrap().bins, 4);
        // A save that only moved the camera keeps the change time.
        lib.save(&mut store, &b, &session(3), false, 5000);
        assert_eq!(lib.get(&b).unwrap().modified, 2000);

        let (reopened, _) = Library::open(&mut store, None, || plan(0), 9000);
        assert_eq!(reopened, lib, "everything round-trips through the store");
    }

    #[test]
    fn delete_can_be_undone_and_moves_the_open_project() {
        let mut store = MemStore::default();
        let (mut lib, _) = Library::open(&mut store, None, || plan(0), 1000);
        let a = lib.current.clone().unwrap();
        let b = lib.create(&mut store, "B", &session(2), 2000);
        lib.set_current(&mut store, &b);
        let before = (lib.clone(), store.clone());
        let gone = lib.delete(&mut store, &b).unwrap();
        assert!(lib.get(&b).is_none() && store.get(&project_key(&b)).is_none());
        assert_eq!(lib.current.as_deref(), Some(a.as_str()), "the next most recent opens");
        lib.restore(&mut store, gone);
        lib.set_current(&mut store, &b);
        assert_eq!((lib, store), before);

        let mut store = MemStore::default();
        let (mut lib, _) = Library::open(&mut store, None, || plan(0), 1000);
        let only = lib.current.clone().unwrap();
        lib.delete(&mut store, &only).unwrap();
        assert!(lib.current.is_none() && lib.projects.is_empty());
    }

    #[test]
    fn an_unreadable_index_is_kept_aside_and_rebuilt_from_the_projects() {
        let mut store = MemStore::default();
        let (mut lib, _) = Library::open(&mut store, None, || plan(1), 1000);
        lib.create(&mut store, "Two", &session(2), 2000);
        store.put(INDEX_KEY, "{ not json").unwrap();
        let (rebuilt, how) = Library::open(&mut store, None, || plan(0), 3000);
        assert!(matches!(how, Opened::Rebuilt { .. }), "{how:?}");
        assert_eq!(store.get(UNREADABLE_INDEX_KEY).as_deref(), Some("{ not json"));
        let mut bins: Vec<usize> = rebuilt.projects.iter().map(|p| p.bins).collect();
        bins.sort();
        assert_eq!(bins, [1, 2]);
        assert!(rebuilt.projects.iter().all(|p| p.name.starts_with("Recovered drawer")));
    }

    #[test]
    fn a_newer_index_is_not_overwritten() {
        let mut store = MemStore::default();
        let (lib, _) = Library::open(&mut store, None, || plan(1), 1000);
        let newer = lib.to_json().replace("\"version\":1", "\"version\":99");
        store.put(INDEX_KEY, &newer).unwrap();
        let (_, how) = Library::open(&mut store, None, || plan(0), 2000);
        assert!(matches!(&how, Opened::Rebuilt { error } if error.contains("newer")), "{how:?}");
        assert_eq!(store.get(UNREADABLE_INDEX_KEY).as_deref(), Some(newer.as_str()));
    }

    #[test]
    fn projects_whose_body_is_missing_drop_out_of_the_index() {
        let mut store = MemStore::default();
        let (mut lib, _) = Library::open(&mut store, None, || plan(1), 1000);
        let b = lib.create(&mut store, "B", &session(2), 2000);
        store.remove(&project_key(&b));
        let (lib, _) = Library::open(&mut store, None, || plan(0), 3000);
        assert_eq!(lib.projects.len(), 1);
        assert!(lib.current().is_some());
    }

    #[test]
    fn save_writes_carry_the_refreshed_entry() {
        let mut store = MemStore::default();
        let (lib, _) = Library::open(&mut store, None, || plan(0), 1000);
        let id = lib.current.clone().unwrap();
        let meta = lib.refreshed(&id, &plan(3), true, 5000).unwrap();
        for (k, v) in lib.save_writes(&meta, &session(3)) {
            store.put(&k, &v).unwrap();
        }
        let (back, _) = Library::open(&mut store, None, || plan(0), 6000);
        assert_eq!(back.get(&id).unwrap(), &meta);
        assert_eq!(back.load(&store, &id).unwrap(), session(3));
    }

    #[test]
    fn thumbnails_sketch_each_cell_of_shaped_and_stacked_bins() {
        let mut p = plan(0);
        p.add_shaped(0, 0, 2, 2, &[[1, 1]], 3, 4);
        p.add(3, 0, 1, 1, 2, 1);
        p.add(3, 0, 1, 1, 2, 2);
        let t = Thumb::of(&p);
        assert_eq!(t.size, [300.0, 220.0]);
        assert_eq!(t.cells.iter().filter(|c| c.color == 4).count(), 3, "the L has three cells");
        let tops: Vec<u32> = t.cells.iter().map(|c| c.top).collect();
        assert!(tops.windows(2).all(|w| w[0] <= w[1]), "lowest first: {tops:?}");
        assert_eq!(t.cells.last().unwrap().color, 2, "the stacked bin draws last");
    }
}
