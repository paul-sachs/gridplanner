//! Open in slicer (desktop): the kit goes to a temporary folder and an installed slicer opens it
//! through the system (`open -a` on macOS), so there's no Save dialog and no Downloads folder.
//!
//! Slicers are found by their bundle ID, never by an app's name alone (`/Applications/Orca.app`
//! is an unrelated app): Spotlight is asked for the IDs, and the usual app paths are checked too
//! for Macs with Spotlight off, each kept only when its Info.plist carries a slicer's ID. Orca,
//! Flash Studio and Bambu Studio read our 3MF with its plates and plate names; PrusaSlicer and Cura
//! would pile every part onto one bed, so they get the kit's STLs instead. The last slicer picked
//! is remembered in `settings.json` next to the project library. Kits older than a day are cleared
//! out of the temporary folder whenever another is written.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, SystemTime};

use gridplanner_core::Printer;

pub struct Slicer {
    /// Stable key, kept in settings.
    pub key: &'static str,
    pub name: &'static str,
    /// Bundle IDs that are this slicer.
    ids: &'static [&'static str],
    /// Bundle ID prefixes that are this slicer (Cura puts its version in its ID).
    prefixes: &'static [&'static str],
    /// Where it usually is, under /Applications or ~/Applications; checked by bundle ID.
    pub apps: &'static [&'static str],
    /// Whether it reads the 3MF's plates (else it gets the STLs).
    pub plates: bool,
}

/// Every slicer GridPlanner can open a kit in, in the order a default is picked.
pub const SLICERS: [Slicer; 5] = [
    Slicer {
        key: "flashstudio",
        name: "Flash Studio",
        ids: &["com.flashforge.orca-flashforge"],
        prefixes: &[],
        apps: &["Flash Studio.app", "Orca-Flashforge.app"],
        plates: true,
    },
    Slicer {
        key: "orca",
        name: "OrcaSlicer",
        ids: &["com.orcaslicer.OrcaSlicer", "com.softfever3d.orca-slicer"],
        prefixes: &[],
        apps: &["OrcaSlicer.app"],
        plates: true,
    },
    Slicer {
        key: "bambu",
        name: "Bambu Studio",
        ids: &["com.bambulab.bambu-studio"],
        prefixes: &[],
        apps: &["BambuStudio.app", "Bambu Studio.app"],
        plates: true,
    },
    Slicer {
        key: "prusa",
        name: "PrusaSlicer",
        ids: &["com.prusa3d.slic3r/", "com.prusa3d.slic3r"],
        prefixes: &[],
        apps: &["PrusaSlicer.app", "Original Prusa Drivers/PrusaSlicer.app"],
        plates: false,
    },
    Slicer {
        key: "cura",
        name: "UltiMaker Cura",
        ids: &["nl.ultimaker.cura"],
        prefixes: &["nl.ultimaker.cura_"],
        apps: &["UltiMaker Cura.app", "Ultimaker Cura.app"],
        plates: false,
    },
];

impl Slicer {
    pub fn by_key(key: &str) -> Option<&'static Slicer> {
        SLICERS.iter().find(|s| s.key == key)
    }

    /// The slicer whose app carries `bundle_id`.
    pub fn identify(bundle_id: &str) -> Option<&'static Slicer> {
        SLICERS.iter().find(|s| s.ids.contains(&bundle_id) || s.prefixes.iter().any(|p| bundle_id.starts_with(p)))
    }

    /// What it's handed, for the menu.
    pub fn takes(&self) -> &'static str {
        if self.plates { "3MF with plates" } else { "STLs, no plates" }
    }
}

/// An installed slicer and its app.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub key: &'static str,
    pub path: PathBuf,
}

impl Found {
    pub fn slicer(&self) -> &'static Slicer {
        Slicer::by_key(self.key).unwrap_or(&SLICERS[0])
    }
}

/// The slicers among candidate apps (path, bundle ID), each once, in [`SLICERS`] order. Apps in
/// the Trash are skipped; the first candidate for a slicer wins.
pub fn pick(candidates: impl IntoIterator<Item = (PathBuf, Option<String>)>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (path, id) in candidates {
        if path.components().any(|c| c.as_os_str() == ".Trash") {
            continue;
        }
        if let Some(s) = id.as_deref().and_then(Slicer::identify)
            && !found.iter().any(|f| f.key == s.key)
        {
            found.push(Found { key: s.key, path });
        }
    }
    found.sort_by_key(|f| SLICERS.iter().position(|s| s.key == f.key));
    found
}

/// The slicer the button opens: the one picked last while it's still installed, else the plan's
/// printer maker's own (Flash Studio for FlashForge, Bambu Studio for Bambu), else the first found.
pub fn default_slicer<'a>(found: &'a [Found], last: Option<&str>, printer: Printer) -> Option<&'a Found> {
    let by = |k: &str| found.iter().find(|f| f.key == k);
    let maker = match printer {
        Printer::FlashForgeCreator5Pro => Some("flashstudio"),
        Printer::A1Mini | Printer::BambuLarge => Some("bambu"),
        _ => None,
    };
    last.and_then(by).or_else(|| maker.and_then(by)).or_else(|| found.first())
}

/// The kit's file name (without extension) for a project: "Kitchen drawer" → "kitchen-drawer-kit".
pub fn file_stem(project: &str) -> String {
    let mut slug = String::new();
    for c in project.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(48).collect();
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "gridplanner-kit".to_string() } else { format!("{slug}-kit") }
}

/// The folder kits are written to before a slicer opens them.
pub fn kit_dir() -> PathBuf {
    std::env::temp_dir().join("GridPlanner")
}

/// Removes what's in `dir` that was last changed more than `max_age` before `now`; how many.
#[cfg(not(target_arch = "wasm32"))]
pub fn clean_old(dir: &Path, max_age: Duration, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for e in entries.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        let old = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age > max_age);
        if !old {
            continue;
        }
        let gone = if meta.is_dir() { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
        removed += usize::from(gone.is_ok());
    }
    removed
}

/// Writes the kit for `slicer` into `dir`: the 3MF project, or a folder of STLs for a slicer
/// that doesn't read plates. Returns the files to open and how many plates the 3MF has.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_kit(
    dir: &Path,
    stem: &str,
    kit: &gridplanner_geom::Kit,
    slicer: &Slicer,
) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    if slicer.plates {
        let file = dir.join(format!("{stem}.3mf"));
        write_atomic(&file, &kit.three_mf())?;
        return Ok(vec![file]);
    }
    let folder = dir.join(format!("{stem}-stl"));
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    std::fs::create_dir_all(&folder)?;
    let mut out = Vec::new();
    for (name, bytes) in &kit.files {
        let file = folder.join(name);
        std::fs::write(&file, bytes)?;
        if name.ends_with(".stl") {
            out.push(file);
        }
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = file.with_extension("part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, file)
}

/// Opens `files` in the app at `app`, starting it if it isn't running.
#[cfg(not(target_arch = "wasm32"))]
pub fn open(app: &Path, files: &[PathBuf]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let out =
            std::process::Command::new("open").arg("-a").arg(app).args(files).output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() { out.status.to_string() } else { err })
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, files);
        Err("opening a slicer is only supported on macOS".to_string())
    }
}

/// What happened, for the toast: "Opened 4 plates in Flash Studio".
#[cfg(not(target_arch = "wasm32"))]
pub fn send(plan: &gridplanner_core::Plan, project: &str, found: &Found) -> Result<String, String> {
    let slicer = found.slicer();
    let dir = kit_dir();
    clean_old(&dir, Duration::from_secs(24 * 3600), SystemTime::now());
    let kit = gridplanner_geom::kit(plan);
    let files =
        write_kit(&dir, &file_stem(project), &kit, slicer).map_err(|e| format!("couldn't write the kit: {e}"))?;
    open(&found.path, &files)?;
    let printer = plan.drawer.printer.name();
    Ok(if slicer.plates {
        let n = kit.summary.plates.len();
        format!("Opened {n} plate{} in {}. Pick the {printer} there", if n == 1 { "" } else { "s" }, slicer.name)
    } else {
        format!("Opened {} STLs in {} (it doesn't read plates)", files.len(), slicer.name)
    })
}

/// The slicers installed on this Mac. Spotlight's answers come after the usual app paths, so an
/// app in /Applications wins over a copy on a backup disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn detect() -> Vec<Found> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let roots: Vec<PathBuf> =
            std::iter::once(PathBuf::from("/Applications")).chain(home.map(|h| h.join("Applications"))).collect();
        let mut paths: Vec<PathBuf> =
            SLICERS.iter().flat_map(|s| s.apps).flat_map(|a| roots.iter().map(move |r| r.join(a))).collect();
        paths.extend(spotlight());
        pick(paths.into_iter().filter(|p| p.exists()).map(|p| {
            let id = bundle_id(&p);
            (p, id)
        }))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
fn spotlight() -> Vec<PathBuf> {
    let query: Vec<String> = SLICERS
        .iter()
        .flat_map(|s| s.ids.iter().map(|id| id.to_string()).chain(s.prefixes.iter().map(|p| format!("{p}*"))))
        .map(|id| format!("kMDItemCFBundleIdentifier == '{id}'"))
        .collect();
    let Ok(out) = std::process::Command::new("mdfind").arg(query.join(" || ")).output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.ends_with(".app")).map(PathBuf::from).collect()
}

#[cfg(target_os = "macos")]
fn bundle_id(app: &Path) -> Option<String> {
    let plist = app.join("Contents/Info.plist");
    let out = std::process::Command::new("plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(plist)
        .output()
        .ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !id.is_empty()).then_some(id)
}

#[cfg(not(target_arch = "wasm32"))]
static DETECTED: OnceLock<Vec<Found>> = OnceLock::new();

/// Starts looking for slicers in the background (Spotlight can take a moment).
#[cfg(not(target_arch = "wasm32"))]
pub fn start_detecting() {
    std::thread::spawn(|| {
        let _ = DETECTED.set(detect());
    });
}

/// The slicers found, once the search is done.
#[cfg(not(target_arch = "wasm32"))]
pub fn detected() -> Option<&'static [Found]> {
    DETECTED.get().map(Vec::as_slice)
}

/// The slicers found, waiting for the search (or running it) when it isn't done.
#[cfg(not(target_arch = "wasm32"))]
pub fn detected_now() -> &'static [Found] {
    DETECTED.get_or_init(detect)
}

#[cfg(not(target_arch = "wasm32"))]
fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

/// The slicer last picked, from the app settings in `dir`.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_last(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(settings_path(dir)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("slicer")?.as_str().filter(|k| Slicer::by_key(k).is_some()).map(str::to_string)
}

/// Remembers `key` as the slicer last picked, keeping any other settings in the file.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_last(dir: &Path, key: &str) -> std::io::Result<()> {
    let path = settings_path(dir);
    let mut v: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    v["slicer"] = serde_json::Value::String(key.to_string());
    std::fs::create_dir_all(dir)?;
    write_atomic(&path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn found(keys: &[&'static str]) -> Vec<Found> {
        keys.iter().map(|k| Found { key: k, path: PathBuf::from(format!("/Applications/{k}.app")) }).collect()
    }

    #[test]
    fn slicers_are_known_by_bundle_id_not_by_name() {
        let apps = [
            ("/Applications/Orca.app", Some("com.stablyai.orca")),
            ("/Applications/OrcaSlicer.app", Some("com.orcaslicer.OrcaSlicer")),
            ("/Applications/Flash Studio.app", Some("com.flashforge.orca-flashforge")),
            ("/Users/p/.Trash/BambuStudio.app", Some("com.bambulab.bambu-studio")),
            ("/Applications/Renamed Prusa.app", Some("com.prusa3d.slic3r/")),
            ("/Applications/UltiMaker Cura.app", Some("nl.ultimaker.cura_UltiMaker_Cura_5.9.0")),
            ("/Applications/PrusaSlicer.app", None),
            ("/Volumes/Backup/Applications/OrcaSlicer.app", Some("com.orcaslicer.OrcaSlicer")),
        ];
        let got = pick(apps.iter().map(|(p, id)| (PathBuf::from(p), id.map(str::to_string))));
        let keys: Vec<(&str, &str)> = got.iter().map(|f| (f.key, f.path.to_str().unwrap())).collect();
        assert_eq!(
            keys,
            [
                ("flashstudio", "/Applications/Flash Studio.app"),
                ("orca", "/Applications/OrcaSlicer.app"),
                ("prusa", "/Applications/Renamed Prusa.app"),
                ("cura", "/Applications/UltiMaker Cura.app"),
            ]
        );
        assert!(Slicer::identify("com.stablyai.orca").is_none());
        assert!(Slicer::identify("nl.ultimaker.cura").is_some_and(|s| !s.plates));
    }

    #[test]
    fn the_default_is_the_last_pick_then_the_printers_maker_then_flash_studio() {
        let pauls = found(&["flashstudio", "orca"]);
        let ff = Printer::FlashForgeCreator5Pro;
        assert_eq!(default_slicer(&pauls, None, ff).unwrap().key, "flashstudio");
        assert_eq!(default_slicer(&pauls, None, Printer::PrusaMk4).unwrap().key, "flashstudio");
        assert_eq!(default_slicer(&pauls, Some("orca"), ff).unwrap().key, "orca");
        assert_eq!(default_slicer(&pauls, Some("bambu"), ff).unwrap().key, "flashstudio", "uninstalled since");
        let more = found(&["orca", "bambu", "prusa"]);
        assert_eq!(default_slicer(&more, None, Printer::A1Mini).unwrap().key, "bambu");
        assert_eq!(default_slicer(&more, None, ff).unwrap().key, "orca");
        assert!(default_slicer(&[], Some("orca"), ff).is_none());
    }

    #[test]
    fn kit_files_are_named_for_the_project() {
        assert_eq!(file_stem("Drawer"), "drawer-kit");
        assert_eq!(file_stem("  Kitchen / junk drawer #2 "), "kitchen-junk-drawer-2-kit");
        assert_eq!(file_stem("…"), "gridplanner-kit");
        assert!(file_stem(&"x".repeat(200)).len() <= 52);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gridplanner-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn old_kits_are_cleared_and_new_ones_kept() {
        let d = scratch("clean");
        std::fs::write(d.join("a-kit.3mf"), b"x").unwrap();
        std::fs::create_dir_all(d.join("a-kit-stl")).unwrap();
        std::fs::write(d.join("a-kit-stl/bin.stl"), b"x").unwrap();
        let day = Duration::from_secs(24 * 3600);
        assert_eq!(clean_old(&d, day, SystemTime::now()), 0, "fresh kits stay");
        assert_eq!(clean_old(&d, day, SystemTime::now() + 2 * day), 2);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        assert_eq!(clean_old(&d.join("missing"), day, SystemTime::now()), 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn plate_slicers_get_the_3mf_and_the_others_the_stls() {
        let d = scratch("write");
        let plan = crate::sample_plan();
        let kit = gridplanner_geom::kit(&plan);
        let orca = Slicer::by_key("orca").unwrap();
        let files = write_kit(&d, "drawer-kit", &kit, orca).unwrap();
        assert_eq!(files, [d.join("drawer-kit.3mf")]);
        assert_eq!(std::fs::read(&files[0]).unwrap(), kit.three_mf(), "the same project Export writes");
        let prusa = Slicer::by_key("prusa").unwrap();
        let stls = write_kit(&d, "drawer-kit", &kit, prusa).unwrap();
        assert_eq!(stls.len(), kit.files.iter().filter(|f| f.0.ends_with(".stl")).count());
        assert!(stls.iter().all(|f| f.extension().is_some_and(|e| e == "stl") && f.exists()));
        assert!(d.join("drawer-kit-stl/parts-list.txt").exists(), "the parts list goes along");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn tool_pockets_go_to_the_slicer_in_the_3mf_and_the_stls() {
        let d = scratch("pockets");
        let mut plan = gridplanner_core::Plan::default();
        let svg = include_str!("../../core/tests/fixtures/tracefinity-pliers.svg");
        let q = gridplanner_core::Pocket::from_svg("pliers", svg, [0.0, 0.0]).unwrap();
        let [w, dd, h, _] = plan.pocket_bin_size(&q);
        let id = plan.add(0, 0, w as i32, dd as i32, h, 0);
        plan.add_pocket(id, q);
        let kit = gridplanner_geom::kit(&plan);
        let name = "bin-2x5x4-pocket-pliers.stl";
        let stl = &kit.files.iter().find(|f| f.0 == name).expect("the pocket bin is in the kit").1;
        let orca = Slicer::by_key("orca").unwrap();
        let files = write_kit(&d, "pliers-kit", &kit, orca).unwrap();
        let mf = std::fs::read(&files[0]).unwrap();
        assert_eq!(mf, kit.three_mf());
        // A plain bin of that size is a different part: the pocket's solid is what's sent.
        let mut plain = gridplanner_core::Plan::default();
        plain.add(0, 0, w as i32, dd as i32, h, 0);
        assert_ne!(gridplanner_geom::kit(&plain).three_mf(), mf);
        let prusa = Slicer::by_key("prusa").unwrap();
        let stls = write_kit(&d, "pliers-kit", &kit, prusa).unwrap();
        let sent = stls.iter().find(|f| f.file_name().is_some_and(|n| n == name)).expect("the pocket bin's STL");
        assert_eq!(&std::fs::read(sent).unwrap(), stl);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_last_pick_is_remembered_beside_other_settings() {
        let d = scratch("settings");
        assert_eq!(load_last(&d), None);
        std::fs::write(d.join("settings.json"), r#"{"theme":"graphite"}"#).unwrap();
        save_last(&d, "orca").unwrap();
        assert_eq!(load_last(&d).as_deref(), Some("orca"));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("settings.json")).unwrap()).unwrap();
        assert_eq!(v["theme"], "graphite");
        std::fs::write(d.join("settings.json"), r#"{"slicer":"nope"}"#).unwrap();
        assert_eq!(load_last(&d), None, "an unknown slicer is ignored");
        std::fs::remove_dir_all(&d).ok();
    }
}
