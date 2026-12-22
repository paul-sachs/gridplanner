//! The web build's platform side: the project library lives in IndexedDB (localStorage where
//! IndexedDB isn't available), a share link in the page's URL imports its plan as a new project,
//! saves and exports download, and Import reads a picked file.
//!
//! IndexedDB is asynchronous, so the page first shows the open project from a copy kept in
//! localStorage (`gridplanner.session`, which is also where builds before the library autosaved),
//! then takes in the library once it has loaded. The library's store keeps every key in memory
//! and writes through to IndexedDB.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use gridplanner_core::{Library, Plan, Session, Store, from_json, from_link, is_link, session_from_json};
use rune::{App, AppHandle, FileHandleResult, Tx};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbRequest, IdbTransactionMode};

use crate::projects::{Projects, describe, name_from_file, now_ms};
use crate::{State, persist};

/// The open project's session, for a quick start (and the old autosave).
const KEY: &str = "gridplanner.session";
const DB_NAME: &str = "gridplanner";
const OBJECTS: &str = "kv";
/// The library's keys in localStorage when there's no IndexedDB.
const FALLBACK_PREFIX: &str = "gridplanner.lib.";

thread_local! {
    static APP: RefCell<Option<AppHandle<State>>> = const { RefCell::new(None) };
    static MIRROR: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    static DB: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) };
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn warn(msg: &str) {
    web_sys::console::warn_1(&msg.into());
}

/// The library's store: every key in memory, written through to IndexedDB (or localStorage).
#[derive(Clone, Copy, Debug, Default)]
pub struct WebStore;

impl Store for WebStore {
    fn get(&self, key: &str) -> Option<String> {
        MIRROR.with(|m| m.borrow().get(key).cloned())
    }

    fn put(&mut self, key: &str, value: &str) -> Result<(), String> {
        MIRROR.with(|m| m.borrow_mut().insert(key.to_string(), value.to_string()));
        persist_key(key, Some(value))
    }

    fn remove(&mut self, key: &str) {
        MIRROR.with(|m| m.borrow_mut().remove(key));
        if let Err(e) = persist_key(key, None) {
            warn(&format!("gridplanner: couldn't delete {key}: {e}"));
        }
    }

    fn keys(&self) -> Vec<String> {
        MIRROR.with(|m| m.borrow().keys().cloned().collect())
    }
}

fn persist_key(key: &str, value: Option<&str>) -> Result<(), String> {
    let err = |e: JsValue| format!("{e:?}");
    DB.with(|db| match &*db.borrow() {
        Some(db) => {
            let tx = db.transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readwrite).map_err(err)?;
            let objects = tx.object_store(OBJECTS).map_err(err)?;
            match value {
                Some(v) => objects.put_with_key(&JsValue::from_str(v), &JsValue::from_str(key)).map(drop),
                None => objects.delete(&JsValue::from_str(key)).map(drop),
            }
            .map_err(err)
        }
        None => {
            let store = storage().ok_or("no storage")?;
            let k = format!("{FALLBACK_PREFIX}{key}");
            match value {
                Some(v) => store.set_item(&k, v),
                None => store.remove_item(&k),
            }
            .map_err(err)
        }
    })
}

/// Resolves with an IndexedDB request's result once it succeeds.
fn request(req: &IdbRequest) -> JsFuture {
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let r = req.clone();
        let ok = Closure::once_into_js(move || {
            resolve.call1(&JsValue::UNDEFINED, &r.result().unwrap_or(JsValue::UNDEFINED)).ok();
        });
        let r = req.clone();
        let fail = Closure::once_into_js(move || {
            let e =
                r.error().ok().flatten().map_or_else(|| JsValue::from_str("IndexedDB request failed"), JsValue::from);
            reject.call1(&JsValue::UNDEFINED, &e).ok();
        });
        req.set_onsuccess(Some(ok.unchecked_ref()));
        req.set_onerror(Some(fail.unchecked_ref()));
    });
    JsFuture::from(promise)
}

/// Opens the database (making its one object store the first time) and reads every key.
async fn open_db() -> Result<(IdbDatabase, BTreeMap<String, String>), JsValue> {
    let factory = web_sys::window().ok_or("no window")?.indexed_db()?.ok_or("no IndexedDB")?;
    let open = factory.open_with_u32(DB_NAME, 1)?;
    let upgrade = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        let db = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::IdbOpenDbRequest>().ok())
            .and_then(|r| r.result().ok())
            .and_then(|d| d.dyn_into::<IdbDatabase>().ok());
        if let Some(db) = db
            && !db.object_store_names().contains(OBJECTS)
        {
            db.create_object_store(OBJECTS).ok();
        }
    });
    open.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let db: IdbDatabase = request(&open).await?.dyn_into()?;
    drop(upgrade);
    let tx = db.transaction_with_str(OBJECTS)?;
    let objects = tx.object_store(OBJECTS)?;
    // Both requests go in before either is awaited, while the transaction is still active.
    let (keys, values) = (objects.get_all_keys()?, objects.get_all()?);
    let keys: js_sys::Array = request(&keys).await?.dyn_into()?;
    let values: js_sys::Array = request(&values).await?.dyn_into()?;
    let all = keys.iter().zip(values.iter()).filter_map(|(k, v)| Some((k.as_string()?, v.as_string()?))).collect();
    Ok((db, all))
}

/// The library's keys kept in localStorage, where there's no IndexedDB.
fn fallback_keys() -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    if let Some(store) = storage() {
        for i in 0..store.length().unwrap_or(0) {
            if let Some(k) = store.key(i).ok().flatten()
                && let Some(key) = k.strip_prefix(FALLBACK_PREFIX)
                && let Some(v) = store.get_item(&k).ok().flatten()
            {
                all.insert(key.to_string(), v);
            }
        }
    }
    all
}

/// The quick-start session, if there is a readable one. An unreadable one (damaged, or from a
/// newer build) is moved aside so it isn't overwritten.
fn load() -> Option<Session> {
    let store = storage()?;
    let text = store.get_item(KEY).ok()??;
    match session_from_json(&text) {
        Ok(s) => Some(s),
        Err(e) => {
            warn(&format!("gridplanner: ignoring the saved session ({e}); kept it as {KEY}.unreadable"));
            store.set_item(&format!("{KEY}.unreadable"), &text).ok();
            store.remove_item(KEY).ok();
            None
        }
    }
}

/// Store keys and values to write.
type Writes = Vec<(String, String)>;

/// Saves the open project about half a second after the plan or camera last changed.
pub struct Autosave {
    seen: Cell<u64>,
    pending: Arc<Mutex<Option<Writes>>>,
    generation: Arc<AtomicU32>,
}

fn write(writes: Writes) {
    let mut store = WebStore;
    for (k, v) in writes {
        let res = if k == KEY {
            storage()
                .ok_or_else(|| "no storage".to_string())
                .and_then(|s| s.set_item(&k, &v).map_err(|e| format!("{e:?}")))
        } else {
            store.put(&k, &v)
        };
        if let Err(e) = res {
            warn(&format!("gridplanner: couldn't autosave {k}: {e}"));
        }
    }
}

impl Autosave {
    fn new() -> Autosave {
        Autosave { seen: Cell::new(0), pending: Default::default(), generation: Default::default() }
    }

    pub fn notice(&self, s: &State) {
        let key = persist::change_key(s);
        if key == self.seen.replace(key) {
            return;
        }
        let Some(p) = &s.projects else { return };
        let session = persist::session(s);
        let mut writes = p.autosave_writes(&session, now_ms());
        if writes.is_empty() {
            return;
        }
        if let Some(body) = writes.iter().find(|(k, _)| k.starts_with("project/")).map(|(_, v)| v.clone()) {
            writes.push((KEY.to_string(), body));
        }
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(writes);
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let (pending, latest) = (Arc::clone(&self.pending), Arc::clone(&self.generation));
        rune::task::spawn_after("gridplanner-autosave", persist::DEBOUNCE, move || {
            if latest.load(Ordering::Relaxed) == generation
                && let Some(w) = pending.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                write(w);
            }
        })
        .ok();
    }

    /// Writes any pending save now (the page is going away, or the library is about to change).
    pub fn flush(&self, s: &State) {
        self.notice(s);
        if let Some(w) = self.pending.lock().unwrap_or_else(|e| e.into_inner()).take() {
            write(w);
        }
    }
}

/// The first state: the quick-start copy of the open project (or the demo). The library loads
/// next; a share link in the page's URL is imported into it as a new project then.
fn initial() -> State {
    let legacy = load();
    let mut s = match &legacy {
        Some(session) => persist::state_for(session.plan.clone(), session.view),
        None => State::default(),
    };
    s.autosave = Some(Autosave::new());
    let mut shared = None;
    if let Some(url) = rune::web::current_url()
        && is_link(&url)
    {
        match from_link(&url) {
            Ok(plan) => {
                s.open_shared(plan.clone());
                shared = Some(plan);
            }
            Err(e) => s.status = Some(format!("Couldn't open the shared plan: {e}")),
        }
        rune::web::replace_url(&page(&url)).ok();
    }
    wasm_bindgen_futures::spawn_local(async move {
        match open_db().await {
            Ok((db, all)) => {
                DB.with(|d| *d.borrow_mut() = Some(db));
                MIRROR.with(|m| *m.borrow_mut() = all);
            }
            Err(e) => {
                warn(&format!("gridplanner: no IndexedDB ({e:?}); keeping projects in localStorage"));
                MIRROR.with(|m| *m.borrow_mut() = fallback_keys());
            }
        }
        update(move |s| attach(s, legacy, shared));
    });
    s
}

/// Takes in the loaded library: opens its current project, then imports a shared plan.
fn attach(s: &mut State, legacy: Option<Session>, shared: Option<Plan>) {
    let mut store = WebStore;
    let (lib, how) = Library::open(&mut store, legacy, crate::sample_plan, now_ms());
    if let Some(note) = describe(&how) {
        web_sys::console::info_1(&format!("gridplanner: {note}").into());
    }
    let status = s.status.take();
    s.attach_projects(Projects::new(lib, Box::new(store)));
    s.status = status;
    if let Some(plan) = shared {
        s.import_project("Shared drawer", plan);
    }
}

/// Imports the plan in `url`'s share link as a new project, if it has one.
fn open_url(s: &mut State, url: &str) {
    if is_link(url) {
        match from_link(url) {
            Ok(plan) => s.import_project("Shared drawer", plan),
            Err(e) => s.status = Some(format!("Couldn't open the shared plan: {e}")),
        }
    }
}

/// `url` without its fragment.
fn page(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_string()
}

/// The address share links point at: this page.
pub fn base_url() -> String {
    rune::web::current_url().map(|u| page(&u)).unwrap_or_else(|| gridplanner_core::WEB_URL.to_string())
}

/// Hands `bytes` to the browser as a download named `name`.
pub fn download(name: &str, mime: &str, bytes: &[u8]) -> Result<(), String> {
    let err = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(err)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(err)?;
    let a: web_sys::HtmlAnchorElement = doc.create_element("a").map_err(err)?.unchecked_into();
    a.set_href(&url);
    a.set_download(name);
    a.style().set_property("display", "none").ok();
    let body = doc.body().ok_or("no page body")?;
    body.append_child(&a).map_err(err)?;
    a.click();
    a.remove();
    // The browser has taken the blob once the click returns; free it a little later.
    rune::task::spawn_after("gridplanner-revoke", std::time::Duration::from_secs(5), move || {
        web_sys::Url::revoke_object_url(&url).ok();
    })
    .ok();
    Ok(())
}

/// Reads a plan file picked in the browser's file picker into a new project.
pub fn open_picked(r: FileHandleResult) {
    let h = match r {
        Ok(Some(h)) => h,
        Ok(None) => return,
        Err(e) => return update(move |s| s.status = Some(format!("Import failed: {e:?}"))),
    };
    wasm_bindgen_futures::spawn_local(async move {
        let name = h.name().to_string();
        let read = h.read().await.map_err(|e| e.to_string()).and_then(|bytes| {
            let text = String::from_utf8(bytes).map_err(|_| "not a text file".to_string())?;
            from_json(&text).map_err(|e| e.to_string())
        });
        update(move |s| match read {
            Ok(plan) => s.import_project(&name_from_file(&name), plan),
            Err(e) => s.status = Some(format!("Import failed: {e}")),
        });
    });
}

/// Reads a picked SVG into a tool pocket (see `State::add_pocket_svg`).
pub fn pocket_picked(r: FileHandleResult) {
    let h = match r {
        Ok(Some(h)) => h,
        Ok(None) => return,
        Err(e) => return update(move |s| s.status = Some(format!("Import failed: {e:?}"))),
    };
    wasm_bindgen_futures::spawn_local(async move {
        let name = h.name().to_string();
        let read = h
            .read()
            .await
            .map_err(|e| e.to_string())
            .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "not a text file".to_string()));
        update(move |s| match read {
            Ok(svg) => s.add_pocket_svg(&name, &svg),
            Err(e) => s.status = Some(format!("Import failed: {e}")),
        });
    });
}

fn update(f: impl FnOnce(&mut State) + Send + 'static) {
    APP.with(|a| {
        if let Some(app) = &*a.borrow() {
            app.update(move |s, _| {
                f(s);
                s.bump();
            });
        }
    });
}

/// Shows the page's "needs WebGPU" notice: without it the app has no 3D view.
fn needs_webgpu(reason: &str) {
    warn(&format!("gridplanner: no WebGPU ({reason})"));
    let doc = web_sys::window().and_then(|w| w.document());
    if let Some(notice) = doc.and_then(|d| d.get_element_by_id("needs-webgpu")) {
        notice.remove_attribute("hidden").ok();
    }
}

/// Wires the web build: the library and its autosave, share links in the URL, and the WebGPU
/// notice.
pub fn install(app: App<State>) -> App<State> {
    APP.with(|a| *a.borrow_mut() = Some(app.handle()));
    app.init(initial)
        .on_frame_drawn(|rt| {
            if let Some(a) = &rt.state.autosave {
                a.notice(&rt.state)
            }
        })
        .on_quit(|s, _| {
            if let Some(a) = &s.autosave {
                a.flush(s)
            }
        })
        .on_url_change(|s: &mut State, url: &str, tx: &mut Tx| {
            if is_link(url) {
                open_url(s, url);
                tx.replace_url(&page(url)).ok();
            }
        })
        .on_gpu_fallback(|f| needs_webgpu(&format!("{:?}: {}", f.stage(), f.reason())))
}
