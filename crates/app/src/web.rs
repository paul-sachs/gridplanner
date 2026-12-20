//! The web build's platform side: the autosave lives in the browser's localStorage, a share link
//! in the page's URL opens its plan, saves and exports download, and Open reads a picked file.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use gridplanner_core::{Session, from_json, from_link, is_link, session_from_json, session_to_json};
use rune::{App, AppHandle, FileHandleResult, Tx};
use wasm_bindgen::JsCast;

use crate::{State, persist};

const KEY: &str = "gridplanner.session";

thread_local! {
    static APP: RefCell<Option<AppHandle<State>>> = const { RefCell::new(None) };
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn warn(msg: &str) {
    web_sys::console::warn_1(&msg.into());
}

/// The saved session, if there is a readable one. An unreadable one (damaged, or from a newer
/// build) is moved aside so it isn't overwritten, and the app starts from its demo.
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

fn write(json: &str) {
    if let Some(store) = storage()
        && let Err(e) = store.set_item(KEY, json)
    {
        warn(&format!("gridplanner: couldn't autosave: {e:?}"));
    }
}

/// Saves the session to localStorage about half a second after the plan or camera last changed.
pub struct Autosave {
    seen: Cell<u64>,
    pending: Arc<Mutex<Option<String>>>,
    generation: Arc<AtomicU32>,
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
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(session_to_json(&persist::session(s)));
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let (pending, latest) = (Arc::clone(&self.pending), Arc::clone(&self.generation));
        rune::task::spawn_after("gridplanner-autosave", persist::DEBOUNCE, move || {
            if latest.load(Ordering::Relaxed) == generation
                && let Some(json) = pending.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                write(&json);
            }
        })
        .ok();
    }

    /// Writes any pending save now (the page is going away).
    pub fn flush(&self, s: &State) {
        self.notice(s);
        if let Some(json) = self.pending.lock().unwrap_or_else(|e| e.into_inner()).take() {
            write(&json);
        }
    }
}

/// The first state: the saved session (or the demo), then the plan in the page's share link if
/// it has one.
fn initial() -> State {
    let mut s = match load() {
        Some(session) => persist::state_for(session.plan, session.view),
        None => State::default(),
    };
    s.autosave = Some(Autosave::new());
    if let Some(url) = rune::web::current_url() {
        open_url(&mut s, &url);
        if is_link(&url) {
            rune::web::replace_url(&page(&url)).ok();
        }
    }
    s
}

/// Opens the plan in `url`'s share link, if it has one.
fn open_url(s: &mut State, url: &str) {
    if is_link(url) {
        match from_link(url) {
            Ok(plan) => s.open_shared(plan),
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

/// Reads a plan file picked in the browser's file picker and opens it.
pub fn open_picked(r: FileHandleResult) {
    let h = match r {
        Ok(Some(h)) => h,
        Ok(None) => return,
        Err(e) => return update(move |s| s.status = Some(format!("Open failed: {e:?}"))),
    };
    wasm_bindgen_futures::spawn_local(async move {
        let name = h.name().to_string();
        let read = h.read().await.map_err(|e| e.to_string()).and_then(|bytes| {
            let text = String::from_utf8(bytes).map_err(|_| "not a text file".to_string())?;
            from_json(&text).map_err(|e| e.to_string())
        });
        update(move |s| match read {
            Ok(plan) => {
                s.replace_plan(plan);
                s.status = Some(format!("Opened {name}"));
            }
            Err(e) => s.status = Some(format!("Open failed: {e}")),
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

/// Wires the web build: the localStorage autosave, share links in the URL, and the WebGPU notice.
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
