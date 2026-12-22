//! Saved projects: the library of named drawers, one of them open. The open project autosaves
//! into its own entry (\`persist::Autosave\`); switching, creating, importing, renaming,
//! duplicating and deleting go through here. Storage is the platform's [\`Store\`]: a directory in
//! the app-data dir on desktop (\`persist::DirStore\`), IndexedDB on the web (\`web::WebStore\`), or
//! memory in headless scenes and tests.

use std::cell::RefCell;

use gridplanner_core::{
    DEFAULT_NAME, Deleted, Library, MemStore, Opened, Plan, ProjectMeta, Session, Store, clean_name,
};
use rune::TextEdit;

use crate::{Overlay, State, persist};

/// The library and the store it lives in.
pub struct Projects {
    pub lib: Library,
    store: Box<dyn Store + Send>,
    /// The open project's plan as last seen, and when it last changed, so the list can say how
    /// long ago it was edited (a camera move isn't an edit).
    base: RefCell<Option<Base>>,
    /// The last deleted project, for Undo.
    deleted: Option<Deleted>,
}

struct Base {
    id: String,
    plan: Plan,
    modified: i64,
}

/// Unix ms now.
pub fn now_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    }
}

impl Projects {
    pub fn new(lib: Library, store: Box<dyn Store + Send>) -> Projects {
        Projects { lib, store, base: RefCell::new(None), deleted: None }
    }

    /// A library in memory, as [\`Library::open\`] makes it from \`legacy\` (or the demo).
    pub fn in_memory(legacy: Option<Session>, now: i64) -> Projects {
        let mut store = MemStore::default();
        let (lib, _) = Library::open(&mut store, legacy, crate::sample_plan, now);
        Projects::new(lib, Box::new(store))
    }

    pub fn store(&self) -> &dyn Store {
        &*self.store
    }

    /// The open project's entry brought up to date with \`plan\`. Its change time moves to \`now\`
    /// when the plan differs from the one seen last time.
    pub fn current_meta(&self, plan: &Plan, now: i64) -> Option<ProjectMeta> {
        let id = self.lib.current.as_deref()?;
        let stored = self.lib.get(id)?;
        let mut base = self.base.borrow_mut();
        match &mut *base {
            Some(b) if b.id == id => {
                if b.plan != *plan {
                    b.plan = plan.clone();
                    b.modified = now;
                }
            }
            _ => *base = Some(Base { id: id.to_string(), plan: plan.clone(), modified: stored.modified }),
        }
        let mut meta = self.lib.refreshed(id, plan, false, now)?;
        meta.modified = base.as_ref().map_or(meta.modified, |b| b.modified);
        Some(meta)
    }

    /// What autosaving \`session\` as the open project writes: its body and the index.
    pub fn autosave_writes(&self, session: &Session, now: i64) -> Vec<(String, String)> {
        self.current_meta(&session.plan, now).map_or_else(Vec::new, |m| self.lib.save_writes(&m, session))
    }

    /// Saves \`session\` as the open project right away.
    fn commit(&mut self, session: &Session, now: i64) {
        if let Some(meta) = self.current_meta(&session.plan, now) {
            for (k, v) in self.lib.save_writes(&meta, session) {
                if let Err(e) = self.store.put(&k, &v) {
                    eprintln!("gridplanner: couldn't save the project: {e}");
                }
            }
            self.lib.update(meta);
        }
    }

    /// Starts tracking project \`id\` as opened with \`plan\` (unchanged so far).
    fn opened(&mut self, id: &str, plan: &Plan) {
        let modified = self.lib.get(id).map_or(0, |m| m.modified);
        *self.base.borrow_mut() = Some(Base { id: id.to_string(), plan: plan.clone(), modified });
    }
}

/// A library of four drawers for headless scenes: the demo open, edited minutes ago; a shaped
/// workshop drawer from hours ago; a small desk tray from days ago; a garage drawer from weeks
/// ago.
pub fn demo_library(now: i64) -> Projects {
    use gridplanner_core::Drawer;
    let mut store = MemStore::default();
    let (mut lib, _) = Library::open(&mut store, None, crate::sample_plan, now - 40 * 86_400_000);
    let garage = lib.current.clone().unwrap_or_default();
    let mut g = Plan::new(Drawer { width: 600.0, depth: 450.0, height: 120.0, ..Drawer::default() });
    for (i, (x, y, w, d)) in
        [(0, 0, 3, 2), (3, 0, 3, 2), (6, 0, 2, 3), (0, 2, 2, 2), (2, 2, 4, 1)].into_iter().enumerate()
    {
        g.add(x, y, w, d, 6, i as u8 + 2);
    }
    lib.save(&mut store, &garage, &Session { plan: g, view: None }, false, 0);
    lib.rename(&mut store, &garage, "Garage drawer");
    let mut desk = Plan::new(Drawer { width: 300.0, depth: 220.0, height: 60.0, ..Drawer::default() });
    desk.add(0, 0, 2, 1, 3, 0);
    desk.add(2, 0, 1, 1, 3, 1);
    desk.add(0, 1, 3, 2, 2, 2);
    lib.create(&mut store, "Desk tray", &Session { plan: desk, view: None }, now - 3 * 86_400_000 - 3_600_000);
    lib.create(&mut store, "Workshop bits", &Session { plan: crate::shaped_plan(), view: None }, now - 3 * 3_600_000);
    let kitchen =
        lib.create(&mut store, "Kitchen drawer", &Session { plan: crate::sample_plan(), view: None }, now - 2 * 60_000);
    lib.set_current(&mut store, &kitchen);
    Projects::new(lib, Box::new(store))
}

/// A project name from a file name: without its folder and its \`.gridplan.json\` or \`.json\`.
pub fn name_from_file(file: &str) -> String {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let stem = base.strip_suffix(".json").unwrap_or(base);
    let stem = stem.strip_suffix(".gridplan").unwrap_or(stem);
    clean_name(stem).unwrap_or_else(|| DEFAULT_NAME.to_string())
}

/// How long ago \`then\` was, for the project list: "Just now", "5 min ago", "3 h ago",
/// "Yesterday", "4 days ago", else the date ("Dec 3", or "Dec 3, 2025" in another year).
pub fn ago(then: i64, now: i64) -> String {
    let secs = (now - then).max(0) / 1000;
    let (t, n) = (rune::LocalTime::at(then), rune::LocalTime::at(now));
    match secs {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 if t.day == n.day => format!("{} h ago", secs / 3600),
        _ if secs < 2 * 86_400 => "Yesterday".into(),
        _ if secs < 7 * 86_400 => format!("{} days ago", (secs + 86_399) / 86_400),
        _ => {
            const MONTHS: [&str; 12] =
                ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let m = MONTHS[(t.month as usize).clamp(1, 12) - 1];
            if t.year == n.year { format!("{m} {}", t.day) } else { format!("{m} {}, {}", t.day, t.year) }
        }
    }
}

impl State {
    /// The open project's name ("Drawer" without a library).
    pub fn project_name(&self) -> String {
        self.projects
            .as_ref()
            .and_then(|p| p.lib.current())
            .map_or_else(|| DEFAULT_NAME.to_string(), |m| m.name.clone())
    }

    fn name_of(&self, id: &str) -> String {
        self.projects.as_ref().and_then(|p| p.lib.get(id)).map_or_else(String::new, |m| m.name.clone())
    }

    /// Takes in a library and opens its current project (a fresh one when it can't be read).
    pub fn attach_projects(&mut self, projects: Projects) {
        self.projects = Some(projects);
        let Some(id) = self.projects.as_ref().and_then(|p| p.lib.current.clone()) else {
            return self.fresh_project(None);
        };
        self.show_project(&id);
    }

    /// Shows project \`id\` (already current in the library), or says why it can't and starts a
    /// fresh project instead, leaving the unreadable one in the list.
    fn show_project(&mut self, id: &str) {
        let Some(p) = &mut self.projects else { return };
        match p.lib.load(&*p.store, id) {
            Ok(session) => {
                p.lib.set_current(&mut *p.store, id);
                p.opened(id, &session.plan);
                let mut next = persist::state_for(session.plan, session.view);
                next.status = self.status.take();
                self.swap_in(next);
            }
            Err(e) => {
                let name = self.name_of(id);
                self.fresh_project(Some(format!("Couldn't open “{name}”: {e}")));
            }
        }
    }

    /// Replaces everything but the library, the autosave and the estimate's worker with \`next\`.
    pub fn swap_in(&mut self, mut next: State) {
        next.autosave = self.autosave.take();
        next.estimate = std::mem::take(&mut self.estimate);
        next.projects = self.projects.take();
        next.slicers = self.slicers.take();
        next.last_slicer = self.last_slicer.take();
        *self = next;
    }

    /// Saves the open project now: whatever autosave has pending, then its body and the index.
    fn commit_project(&mut self) {
        if let Some(a) = &self.autosave {
            a.flush(self);
        }
        let session = persist::session(self);
        if let Some(p) = &mut self.projects {
            p.commit(&session, now_ms());
        }
    }

    /// A new, empty project for the same drawer, printer and print settings, opened.
    fn fresh_project(&mut self, status: Option<String>) {
        let mut plan = Plan::new(self.plan().drawer);
        plan.print = self.plan().print;
        let Some(p) = &mut self.projects else { return };
        let name = p.lib.free_name(DEFAULT_NAME);
        let id = p.lib.create(&mut *p.store, &name, &Session { plan, view: None }, now_ms());
        p.lib.set_current(&mut *p.store, &id);
        self.status = status.or_else(|| Some(format!("New project “{name}”")));
        self.show_project(&id);
    }

    /// ⌘N: saves the open project and starts an empty one with the same drawer.
    pub fn new_project(&mut self) {
        if self.projects.is_none() {
            return;
        }
        self.commit_project();
        self.overlay = Overlay::None;
        self.fresh_project(None);
    }

    /// Saves the open project and opens project \`id\`.
    pub fn open_project(&mut self, id: &str) {
        self.overlay = Overlay::None;
        self.renaming = None;
        if self.projects.as_ref().is_none_or(|p| p.lib.current.as_deref() == Some(id)) {
            return self.bump();
        }
        self.commit_project();
        self.status = None;
        self.show_project(id);
    }

    /// Adds \`plan\` as a new project named after \`name\` and opens it. Without a library (headless
    /// runs) it replaces the open plan as one undoable step instead.
    pub fn import_project(&mut self, name: &str, plan: Plan) {
        if self.projects.is_none() {
            self.open_shared(plan);
            return;
        }
        self.commit_project();
        let Some(p) = &mut self.projects else { return };
        let id = p.lib.create(&mut *p.store, name, &Session { plan, view: None }, now_ms());
        p.lib.set_current(&mut *p.store, &id);
        self.status = Some(format!("Imported as a new project, “{}”", self.name_of(&id)));
        self.overlay = Overlay::None;
        self.show_project(&id);
    }

    /// ⌘S: everything is autosaved; this writes it now and says so.
    pub fn save_project(&mut self) {
        if self.projects.is_none() {
            return;
        }
        self.commit_project();
        self.status = Some(format!("Saved “{}” · changes save as you go", self.project_name()));
        self.bump();
    }

    /// Copies project \`id\` (the open one by default) into a new project, leaving the open one open.
    pub fn duplicate_project(&mut self, id: Option<&str>) {
        self.commit_project();
        let Some(p) = &mut self.projects else { return };
        let Some(id) = id.map(str::to_string).or_else(|| p.lib.current.clone()) else { return };
        if let Some(copy) = p.lib.duplicate(&mut *p.store, &id, now_ms()) {
            self.status = Some(format!("Duplicated as “{}”", self.name_of(&copy)));
        }
        self.bump();
    }

    /// Opens the projects popover with project \`id\` (the open one by default) being renamed.
    pub fn start_rename(&mut self, id: Option<&str>) {
        let Some(id) = id.map(str::to_string).or_else(|| self.projects.as_ref()?.lib.current.clone()) else { return };
        let name = self.name_of(&id);
        self.overlay = Overlay::Projects;
        self.renaming = Some((id, TextEdit::new(name)));
        self.bump();
    }

    /// Applies the name being typed; a blank one leaves the name as it was.
    pub fn finish_rename(&mut self) {
        let Some((id, field)) = self.renaming.take() else { return };
        if let Some(p) = &mut self.projects {
            p.lib.rename(&mut *p.store, &id, &field.text);
        }
        self.bump();
    }

    /// Deletes project \`id\`, with Undo in the toast. Deleting the open project opens the most
    /// recent other one, or a fresh one when it was the last.
    pub fn delete_project(&mut self, id: &str) {
        self.commit_project();
        self.renaming = None;
        let Some(p) = &mut self.projects else { return };
        let was_open = p.lib.current.as_deref() == Some(id);
        let Some(gone) = p.lib.delete(&mut *p.store, id) else { return };
        let msg = format!("Deleted “{}”", gone.meta.name);
        p.deleted = Some(gone);
        if was_open {
            let overlay = self.overlay;
            match p.lib.current.clone() {
                Some(next) => self.show_project(&next),
                None => self.fresh_project(None),
            }
            self.overlay = overlay;
        }
        self.status = Some(msg.clone());
        self.undo_toast = Some(msg);
        self.bump();
    }

    /// Puts back the last deleted project (it doesn't open).
    pub fn undo_delete_project(&mut self) {
        let Some(p) = &mut self.projects else { return };
        let Some(gone) = p.deleted.take() else { return };
        let name = gone.meta.name.clone();
        p.lib.restore(&mut *p.store, gone);
        self.undo_toast = None;
        self.status = Some(format!("Restored “{name}”"));
        self.bump();
    }

    /// The projects popover: the open project's entry is kept current so it lists right.
    pub fn open_projects(&mut self) {
        if self.overlay == Overlay::Projects {
            self.overlay = Overlay::None;
            self.renaming = None;
            return self.bump();
        }
        let session = persist::session(self);
        if let Some(p) = &mut self.projects
            && let Some(meta) = p.current_meta(&session.plan, now_ms())
        {
            p.lib.update(meta);
        }
        self.overlay = Overlay::Projects;
        self.bump();
    }
}

/// How a library was opened, for the log.
pub fn describe(how: &Opened) -> Option<String> {
    match how {
        Opened::Index => None,
        Opened::Migrated { from_session: true } => Some("moved the autosaved drawer into the project library".into()),
        Opened::Migrated { from_session: false } => Some("started a project library".into()),
        Opened::Rebuilt { error } => Some(format!("rebuilt the project list ({error}); kept the old one aside")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gridplanner_core::{Drawer, View};

    fn state() -> State {
        let legacy = Session {
            plan: crate::shaped_plan(),
            view: Some(View { yaw: 0.3, pitch: 0.6, dist: 700.0, target: [100.0, 0.0, -100.0] }),
        };
        let mut s = State::default();
        s.attach_projects(Projects::in_memory(Some(legacy), 1_000));
        s
    }

    fn names(s: &State) -> Vec<String> {
        s.projects.as_ref().unwrap().lib.recent().iter().map(|m| m.name.clone()).collect()
    }

    #[test]
    fn the_autosave_session_opens_as_the_first_project() {
        let s = state();
        assert_eq!(s.plan(), &crate::shaped_plan());
        assert_eq!(s.project_name(), "Drawer");
        assert_eq!(s.cam.yaw, 0.3, "the camera comes along");
    }

    #[test]
    fn new_open_and_switch_back_keep_each_projects_plan() {
        let mut s = state();
        let first = s.projects.as_ref().unwrap().lib.current.clone().unwrap();
        s.selected = Some(3);
        s.delete_selected();
        let edited = s.plan().clone();
        s.new_project();
        assert_eq!(s.project_name(), "Drawer 2");
        assert!(s.plan().bins.is_empty(), "a new project starts empty");
        assert_eq!(s.plan().drawer, edited.drawer, "with the same drawer");
        let id2 = s.projects.as_ref().unwrap().lib.current.clone().unwrap();
        s.add_bin(1, 1, 3, &[]);
        let second = s.plan().clone();
        s.open_project(&first);
        assert_eq!(s.plan(), &edited, "the first project kept its edit");
        assert!(!s.ed.can_undo(), "undo history doesn't cross projects");
        s.open_project(&id2);
        assert_eq!(s.plan(), &second);
        let mut all = names(&s);
        all.sort();
        assert_eq!(all, ["Drawer", "Drawer 2"]);
    }

    #[test]
    fn rename_duplicate_delete_and_undo() {
        let mut s = state();
        s.start_rename(None);
        assert_eq!(s.overlay, Overlay::Projects);
        s.renaming.as_mut().unwrap().1 = TextEdit::new("Kitchen left".to_string());
        s.finish_rename();
        assert_eq!(s.project_name(), "Kitchen left");
        s.duplicate_project(None);
        assert_eq!(names(&s), ["Kitchen left copy", "Kitchen left"]);
        assert_eq!(s.project_name(), "Kitchen left", "the original stays open");

        let open = s.projects.as_ref().unwrap().lib.current.clone().unwrap();
        s.delete_project(&open);
        assert_eq!(s.project_name(), "Kitchen left copy", "the other project opens");
        assert_eq!(s.plan(), &crate::shaped_plan());
        assert_eq!(s.status.as_deref(), Some("Deleted “Kitchen left”"));
        assert_eq!(s.undo_toast, s.status, "the toast offers Undo");
        s.undo_delete_project();
        assert_eq!(names(&s).len(), 2);
        assert!(s.projects.as_ref().unwrap().lib.get(&open).is_some());

        // Deleting the last project leaves a fresh one.
        for id in s.projects.as_ref().unwrap().lib.projects.iter().map(|m| m.id.clone()).collect::<Vec<_>>() {
            s.delete_project(&id);
        }
        assert_eq!(names(&s), ["Drawer"]);
        assert!(s.plan().bins.is_empty());
    }

    #[test]
    fn imports_become_new_projects_and_headless_imports_stay_undoable() {
        let mut s = state();
        let mut p = Plan::new(Drawer { width: 400.0, depth: 300.0, height: 50.0, ..Drawer::default() });
        p.add(0, 0, 2, 2, 3, 1);
        s.import_project(&name_from_file("/tmp/Desk tray.gridplan.json"), p.clone());
        assert_eq!(s.project_name(), "Desk tray");
        assert_eq!(s.plan(), &p);
        assert_eq!(names(&s), ["Desk tray", "Drawer"]);

        let mut bare = State::default();
        bare.import_project("x", p.clone());
        assert_eq!(bare.plan(), &p);
        bare.undo();
        assert_eq!(bare.plan(), &crate::sample_plan());
    }

    #[test]
    fn camera_moves_dont_count_as_edits() {
        let mut s = state();
        let id = s.projects.as_ref().unwrap().lib.current.clone().unwrap();
        let p = s.projects.as_ref().unwrap();
        let before = p.lib.get(&id).unwrap().modified;
        assert_eq!(p.current_meta(s.plan(), 50_000).unwrap().modified, before);
        s.pan(0.2, 0.0);
        assert_eq!(s.projects.as_ref().unwrap().current_meta(s.plan(), 60_000).unwrap().modified, before);
        s.add_bin(1, 1, 3, &[]);
        assert_eq!(s.projects.as_ref().unwrap().current_meta(s.plan(), 70_000).unwrap().modified, 70_000);
    }

    #[test]
    fn names_and_times() {
        assert_eq!(name_from_file("drawer.gridplan.json"), "drawer");
        assert_eq!(name_from_file("C:\\plans\\Tool chest.json"), "Tool chest");
        assert_eq!(name_from_file(".json"), "Drawer");
        let now = 1_766_400_000_000; // 2025-12-22 10:40 UTC
        assert_eq!(ago(now - 20_000, now), "Just now");
        assert_eq!(ago(now - 5 * 60_000, now), "5 min ago");
        let old = ago(now - 40 * 86_400_000, now);
        assert!(old.starts_with("Nov ") && !old.contains(','), "{old}");
        assert!(ago(now - 400 * 86_400_000, now).ends_with(", 2024"));
        assert_eq!(ago(now - 3 * 86_400_000 - 3_600_000, now), "4 days ago");
    }
}
