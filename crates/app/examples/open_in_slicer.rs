//! "Open in slicer" without the UI: finds the slicers on this Mac and opens the sample drawer's kit
//! (or a plan file's) in one, through the same code as the export panel's button.
//! `cargo run -p gridplanner --example open_in_slicer -- [plan.json] [slicer key]`

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use gridplanner::slicer::{self, Slicer};
    use gridplanner_core::from_json;

    let mut args = std::env::args().skip(1).peekable();
    let plan = match args.next_if(|a| a.ends_with(".json")) {
        Some(path) => from_json(&std::fs::read_to_string(&path).expect("read plan")).expect("parse plan"),
        None => gridplanner::sample_plan(),
    };
    let want = args.next();
    let found = slicer::detect();
    for f in &found {
        println!("installed: {:<14} {}", f.slicer().name, f.path.display());
    }
    let Some(f) = slicer::default_slicer(&found, want.as_deref(), plan.drawer.printer) else {
        eprintln!("no slicer found; the app would offer Save 3MF Project… instead");
        std::process::exit(2);
    };
    if want.as_deref().is_some_and(|k| k != f.key || Slicer::by_key(k).is_none()) {
        eprintln!("{} isn't installed", want.unwrap_or_default());
        std::process::exit(2);
    }
    match slicer::send(&plan, "GridPlanner demo", f) {
        Ok(done) => println!("{done}\nkit folder: {}", slicer::kit_dir().display()),
        Err(e) => {
            eprintln!("couldn't open {}: {e}", f.slicer().name);
            std::process::exit(1);
        }
    }
}
