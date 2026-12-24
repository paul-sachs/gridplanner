//! Every command the app has, in one table: the native menu bar, the ≡ menu, the ⌘K palette
//! and the keyboard all run them from here.

use gridplanner_render3d::Preset;
use rune::{App, KeyEvent, MenuItem, Tx};

use crate::{Overlay, State, panels};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    NewProject,
    Projects,
    Save,
    DuplicateProject,
    RenameProject,
    Import,
    OpenLink,
    ExportPlan,
    CopyLink,
    Setup,
    Export,
    OpenInSlicer,
    Undo,
    Redo,
    Duplicate,
    Rotate,
    Delete,
    EditInside,
    AddTab,
    TurnLabel,
    AddScoop,
    AddPocket,
    View3d,
    ViewTop,
    ViewSide,
    Frame,
    Reset,
    Palette,
    Shortcuts,
}

impl Cmd {
    pub const ALL: [Cmd; 29] = [
        Cmd::NewProject,
        Cmd::Projects,
        Cmd::Save,
        Cmd::DuplicateProject,
        Cmd::RenameProject,
        Cmd::Import,
        Cmd::OpenLink,
        Cmd::ExportPlan,
        Cmd::CopyLink,
        Cmd::Setup,
        Cmd::Export,
        Cmd::OpenInSlicer,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::Duplicate,
        Cmd::Rotate,
        Cmd::Delete,
        Cmd::EditInside,
        Cmd::AddTab,
        Cmd::TurnLabel,
        Cmd::AddScoop,
        Cmd::AddPocket,
        Cmd::View3d,
        Cmd::ViewTop,
        Cmd::ViewSide,
        Cmd::Frame,
        Cmd::Reset,
        Cmd::Palette,
        Cmd::Shortcuts,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Cmd::NewProject => "New Project",
            Cmd::Projects => "Open Project…",
            Cmd::Save => "Save",
            Cmd::DuplicateProject => "Duplicate Project",
            Cmd::RenameProject => "Rename Project…",
            Cmd::Import => "Import Plan File…",
            Cmd::OpenLink => "Import Share Link…",
            Cmd::ExportPlan => "Export Plan File…",
            Cmd::CopyLink => "Copy Share Link",
            Cmd::Setup => "Drawer Setup…",
            Cmd::Export => "Export Kit…",
            Cmd::OpenInSlicer => "Open Kit in Slicer",
            Cmd::Undo => "Undo",
            Cmd::Redo => "Redo",
            Cmd::Duplicate => "Duplicate Bin",
            Cmd::Rotate => "Rotate Bin",
            Cmd::Delete => "Delete Bin",
            Cmd::EditInside => "Edit Inside",
            Cmd::AddTab => "Add Label Tab",
            Cmd::TurnLabel => "Rotate Label Text",
            Cmd::AddScoop => "Add Scoop",
            Cmd::AddPocket => "Add Tool Pocket from SVG…",
            Cmd::View3d => "View: 3D",
            Cmd::ViewTop => "View: Top",
            Cmd::ViewSide => "View: Side",
            Cmd::Frame => "Frame Selection",
            Cmd::Reset => "Reset View",
            Cmd::Palette => "Command Palette…",
            Cmd::Shortcuts => "Keyboard Shortcuts",
        }
    }

    /// The shortcut as shown beside it.
    pub fn keys(self) -> &'static str {
        match self {
            Cmd::NewProject => "⌘N",
            Cmd::Projects => "⌘O",
            Cmd::Save => "⌘S",
            Cmd::DuplicateProject => "⇧⌘S",
            Cmd::RenameProject => "",
            Cmd::Import => "⇧⌘O",
            Cmd::OpenLink => "",
            Cmd::ExportPlan => "⌥⇧⌘S",
            Cmd::CopyLink => "⌥⌘C",
            Cmd::Setup => "⌘,",
            Cmd::Export => "⇧⌘E",
            Cmd::OpenInSlicer => "⌘P",
            Cmd::Undo => "⌘Z",
            Cmd::Redo => "⇧⌘Z",
            Cmd::Duplicate => "⌘D",
            Cmd::Rotate | Cmd::TurnLabel => "R",
            Cmd::Delete => "⌫",
            Cmd::EditInside => "↵",
            Cmd::AddTab | Cmd::AddScoop | Cmd::AddPocket => "",
            Cmd::View3d => "⌘1",
            Cmd::ViewTop => "⌘2",
            Cmd::ViewSide => "⌘3",
            Cmd::Frame => "F",
            Cmd::Reset => "0",
            Cmd::Palette => "⌘K",
            Cmd::Shortcuts => "?",
        }
    }

    /// The native menu's key equivalent.
    fn accel(self) -> Option<&'static str> {
        Some(match self {
            Cmd::NewProject => "cmd+n",
            Cmd::Projects => "cmd+o",
            Cmd::Save => "cmd+s",
            Cmd::DuplicateProject => "shift+cmd+s",
            Cmd::Import => "shift+cmd+o",
            Cmd::ExportPlan => "alt+shift+cmd+s",
            Cmd::CopyLink => "alt+cmd+c",
            Cmd::Setup => "cmd+comma",
            Cmd::Export => "shift+cmd+e",
            Cmd::OpenInSlicer => "cmd+p",
            Cmd::Undo => "cmd+z",
            Cmd::Redo => "shift+cmd+z",
            Cmd::Duplicate => "cmd+d",
            Cmd::View3d => "cmd+1",
            Cmd::ViewTop => "cmd+2",
            Cmd::ViewSide => "cmd+3",
            Cmd::Palette => "cmd+k",
            _ => return None,
        })
    }

    /// The menu it lives in.
    pub fn menu(self) -> &'static str {
        match self {
            Cmd::NewProject
            | Cmd::Projects
            | Cmd::Save
            | Cmd::DuplicateProject
            | Cmd::RenameProject
            | Cmd::Import
            | Cmd::OpenLink
            | Cmd::ExportPlan
            | Cmd::CopyLink
            | Cmd::Setup
            | Cmd::Export
            | Cmd::OpenInSlicer => "File",
            Cmd::Undo | Cmd::Redo => "Edit",
            Cmd::Duplicate
            | Cmd::Rotate
            | Cmd::Delete
            | Cmd::EditInside
            | Cmd::AddTab
            | Cmd::TurnLabel
            | Cmd::AddScoop
            | Cmd::AddPocket => "Bin",
            Cmd::View3d | Cmd::ViewTop | Cmd::ViewSide | Cmd::Frame | Cmd::Reset | Cmd::Palette => "View",
            Cmd::Shortcuts => "Help",
        }
    }

    pub fn enabled(self, s: &State) -> bool {
        let bin = s.selected.is_some_and(|id| s.plan().bin(id).is_some());
        match self {
            Cmd::Undo => s.ed.can_undo(),
            Cmd::Redo => s.ed.can_redo(),
            Cmd::Duplicate | Cmd::Delete | Cmd::AddTab | Cmd::AddScoop => bin,
            Cmd::Rotate | Cmd::EditInside => bin && s.editing.is_none(),
            Cmd::TurnLabel => s.picked_tab().is_some(),
            Cmd::ViewSide => s.editing.is_none(),
            Cmd::NewProject | Cmd::Projects | Cmd::Save | Cmd::DuplicateProject | Cmd::RenameProject => {
                s.projects.is_some()
            }
            Cmd::OpenInSlicer => Cmd::OpenInSlicer.shown(),
            _ => true,
        }
    }

    /// Whether this build has it at all: the web build can't open a slicer.
    pub fn shown(self) -> bool {
        self != Cmd::OpenInSlicer || cfg!(not(target_arch = "wasm32"))
    }

    pub fn run(self, s: &mut State, tx: &mut Tx) {
        if !self.enabled(s) {
            return;
        }
        s.overlay = Overlay::None;
        match self {
            Cmd::NewProject => s.new_project(),
            Cmd::Projects => s.open_projects(),
            Cmd::Save => s.save_project(),
            Cmd::DuplicateProject => s.duplicate_project(None),
            Cmd::RenameProject => s.start_rename(None),
            Cmd::Import => panels::import_plan(s, tx),
            Cmd::OpenLink => s.link = Some(rune::TextEdit::new(String::new())),
            Cmd::ExportPlan => panels::export_plan(s, tx),
            Cmd::CopyLink => s.copy_share_link(tx),
            Cmd::Setup => s.overlay = Overlay::Setup,
            Cmd::Export => {
                s.overlay = Overlay::Export;
                s.slicer_menu = false;
            }
            Cmd::OpenInSlicer => panels::open_in_slicer(s, tx, None),
            Cmd::Undo => s.undo(),
            Cmd::Redo => s.redo(),
            Cmd::Duplicate => s.duplicate_selected(),
            Cmd::Rotate => s.rotate_selected(),
            Cmd::Delete if s.editing.is_some() && s.item.is_some() => s.delete_item(),
            Cmd::Delete if s.editing.is_some() && s.pocket.is_some() => s.delete_pocket(),
            Cmd::Delete => s.delete_selected(),
            Cmd::EditInside => {
                if let Some(id) = s.selected {
                    s.edit_bin(id)
                }
            }
            Cmd::AddTab => s.add_item(gridplanner_core::ItemKind::Tab),
            Cmd::TurnLabel => s.turn_label(),
            Cmd::AddScoop => s.add_item(gridplanner_core::ItemKind::Scoop),
            Cmd::AddPocket => panels::import_pocket(s, tx),
            Cmd::View3d if s.editing.is_some() => s.bin_view(false),
            Cmd::ViewTop if s.editing.is_some() => s.bin_view(true),
            Cmd::View3d => s.camera(Preset::Iso),
            Cmd::ViewTop => s.camera(Preset::Top),
            Cmd::ViewSide => s.camera(Preset::Side),
            Cmd::Frame => s.frame(),
            Cmd::Reset => s.reset_view(),
            Cmd::Palette => s.open_palette(),
            Cmd::Shortcuts => s.overlay = Overlay::Shortcuts,
        }
        s.bump();
    }

    /// The command a key press with ⌘ (or Ctrl) runs.
    pub fn for_key(e: &KeyEvent) -> Option<Cmd> {
        let c = |ch| e.is_command(ch);
        Some(match () {
            _ if c('z') && e.mods.shift => Cmd::Redo,
            _ if c('z') => Cmd::Undo,
            _ if c('y') => Cmd::Redo,
            _ if c('n') => Cmd::NewProject,
            _ if c('o') && e.mods.shift => Cmd::Import,
            _ if c('o') => Cmd::Projects,
            _ if c('s') && e.mods.shift && e.mods.alt => Cmd::ExportPlan,
            _ if c('s') && e.mods.shift => Cmd::DuplicateProject,
            _ if c('s') => Cmd::Save,
            _ if c('c') && e.mods.alt => Cmd::CopyLink,
            _ if c(',') => Cmd::Setup,
            _ if c('e') && e.mods.shift => Cmd::Export,
            _ if c('p') && Cmd::OpenInSlicer.shown() => Cmd::OpenInSlicer,
            _ if c('d') => Cmd::Duplicate,
            _ if c('k') => Cmd::Palette,
            _ if c('1') => Cmd::View3d,
            _ if c('2') => Cmd::ViewTop,
            _ if c('3') => Cmd::ViewSide,
            _ => return None,
        })
    }
}

/// The native menu bar (macOS): File, Edit, View, Bin and Help. Its key equivalents go to the
/// window first, where `on_key` runs the same commands, so text fields keep ⌘Z and friends.
pub fn native_menus(mut app: App<State>) -> App<State> {
    for menu in ["File", "Edit", "View", "Bin", "Help"] {
        for cmd in Cmd::ALL.into_iter().filter(|c| c.menu() == menu && c.shown()) {
            let mut item = MenuItem::with_action(cmd.title(), move |s: &mut State, tx: &mut Tx| cmd.run(s, tx))
                .id(format!("cmd-{cmd:?}").to_lowercase())
                .menu(menu)
                .keys_first();
            if let Some(sc) = cmd.accel().and_then(|a| a.parse().ok()) {
                item = item.key_equivalent(sc);
            }
            app = app.menu_item(item);
        }
    }
    app
}

/// What a palette row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Cmd(Cmd),
    /// Add a bin: width, depth, height and the cells turned off.
    Add(i32, i32, u32, Vec<[i32; 2]>),
    Taller,
    Shorter,
    OpenProject(String),
    /// Open the kit in this slicer (its key), and use it from now on.
    OpenIn(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub group: &'static str,
    pub title: String,
    pub keys: &'static str,
    pub act: Act,
}

/// Whether every character of `query` appears in `text` in order (case-insensitive).
fn fuzzy(query: &str, text: &str) -> bool {
    let mut t = text.chars().flat_map(char::to_lowercase);
    query.chars().flat_map(char::to_lowercase).filter(|c| !c.is_whitespace()).all(|q| t.any(|c| c == q))
}

/// A bin from "2x", "2x1", "2x1x3", "L 3x2" or "u3x2": its shape letter and sizes.
fn parse_bin(q: &str) -> Option<(Option<char>, Vec<i32>)> {
    let q = q.trim().to_lowercase();
    let (shape, rest) = match q.chars().next()? {
        c @ ('l' | 'u') => (Some(c.to_ascii_uppercase()), q[1..].trim_start().to_string()),
        _ => (None, q),
    };
    let rest = rest.replace(['×', '*', ' '], "x");
    if !rest.contains('x') {
        return None;
    }
    let nums: Vec<i32> = rest.split('x').filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (!nums.is_empty() && nums.len() <= 3 && nums.iter().all(|n| (1..=10).contains(n))).then_some((shape, nums))
}

/// The cells an L or a U of `w` × `d` leaves out.
fn shape_off(shape: Option<char>, w: i32, d: i32) -> Option<Vec<[i32; 2]>> {
    match shape {
        None => Some(vec![]),
        Some('L') if w >= 2 && d >= 2 => Some(vec![[w - 1, d - 1]]),
        Some('U') if w >= 3 && d >= 2 => Some((1..w - 1).map(|x| [x, d - 1]).collect()),
        _ => None,
    }
}

/// The palette's rows for `query`: bins to add, then what the selected bin can do, then commands.
pub fn palette_items(s: &State, query: &str) -> Vec<Item> {
    let mut out = Vec::new();
    if let Some((shape, nums)) = parse_bin(query) {
        let sizes: Vec<(i32, i32, u32)> = match nums.as_slice() {
            [w] => (1..=3).map(|d| (*w, d, 3)).collect(),
            [w, d] => vec![(*w, *d, 3), (*w, *d, 6)],
            [w, d, h] => vec![(*w, *d, *h as u32)],
            _ => vec![],
        };
        for (w, d, h) in sizes {
            if let Some(off) = shape_off(shape, w, d) {
                let name = shape.map_or(String::new(), |c| format!("{c} "));
                out.push(Item {
                    group: "Add bin",
                    title: format!("Add {name}{w} × {d} × {h} bin"),
                    keys: "",
                    act: Act::Add(w, d, h, off),
                });
            }
        }
    }
    if let Some(b) = s.selected.and_then(|id| s.plan().bin(id))
        && s.editing.is_none()
    {
        let n = b.id;
        let rows = [
            (format!("Edit inside Bin {n}"), "↵", Act::Cmd(Cmd::EditInside)),
            (format!("Duplicate Bin {n}"), "⌘D", Act::Cmd(Cmd::Duplicate)),
            (format!("Rotate Bin {n}"), "R", Act::Cmd(Cmd::Rotate)),
            (format!("Add a label tab to Bin {n}"), "", Act::Cmd(Cmd::AddTab)),
            (format!("Add a scoop to Bin {n}"), "", Act::Cmd(Cmd::AddScoop)),
            (format!("Make Bin {n} taller ({}u)", b.h + 1), "", Act::Taller),
            (format!("Make Bin {n} shorter ({}u)", b.h.saturating_sub(1).max(1)), "", Act::Shorter),
            (format!("Delete Bin {n}"), "⌫", Act::Cmd(Cmd::Delete)),
        ];
        for (title, keys, act) in rows {
            if fuzzy(query, &title) {
                out.push(Item { group: "Selected", title, keys, act });
            }
        }
    }
    if let Some(p) = &s.projects {
        let open = p.lib.current.as_deref();
        for m in p.lib.recent().into_iter().filter(|m| Some(m.id.as_str()) != open) {
            let title = format!("Open project “{}”", m.name);
            if !query.trim().is_empty() && fuzzy(query, &title) {
                out.push(Item { group: "Projects", title, keys: "", act: Act::OpenProject(m.id.clone()) });
            }
        }
    }
    if !query.trim().is_empty() {
        for f in s.slicers.as_deref().unwrap_or(&[]) {
            let title = format!("Open kit in {}", f.slicer().name);
            if fuzzy(query, &title) {
                out.push(Item { group: "Slicers", title, keys: "", act: Act::OpenIn(f.key) });
            }
        }
    }
    for cmd in Cmd::ALL {
        if cmd != Cmd::Palette && cmd.enabled(s) && fuzzy(query, cmd.title()) {
            out.push(Item { group: "Commands", title: cmd.title().to_string(), keys: cmd.keys(), act: Act::Cmd(cmd) });
        }
    }
    out
}

pub fn run_item(s: &mut State, act: &Act, tx: &mut Tx) {
    s.overlay = Overlay::None;
    match act {
        Act::Cmd(c) => c.run(s, tx),
        Act::Add(w, d, h, off) => s.add_bin(*w, *d, *h, off),
        Act::Taller => s.resize_selected(0, 0, 1),
        Act::Shorter => s.resize_selected(0, 0, -1),
        Act::OpenProject(id) => s.open_project(id),
        Act::OpenIn(key) => panels::open_in_slicer(s, tx, Some(key)),
    }
    s.bump();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_reads_bin_sizes() {
        let s = State::default();
        let titles = |q: &str| {
            palette_items(&s, q).into_iter().filter(|i| i.group == "Add bin").map(|i| i.title).collect::<Vec<_>>()
        };
        assert_eq!(titles("2x"), ["Add 2 × 1 × 3 bin", "Add 2 × 2 × 3 bin", "Add 2 × 3 × 3 bin"]);
        assert_eq!(titles("2x1x4"), ["Add 2 × 1 × 4 bin"]);
        assert_eq!(titles("L 3x2"), ["Add L 3 × 2 × 3 bin", "Add L 3 × 2 × 6 bin"]);
        assert!(titles("U 2x2").is_empty(), "a U needs three columns");
        assert!(titles("export").is_empty());
        assert!(palette_items(&s, "expo").iter().any(|i| i.act == Act::Cmd(Cmd::Export)));
    }

    #[test]
    fn installed_slicers_are_in_the_palette_and_the_file_menu() {
        let mut s = State::default();
        assert!(palette_items(&s, "slicer").iter().any(|i| i.act == Act::Cmd(Cmd::OpenInSlicer)));
        assert_eq!(Cmd::OpenInSlicer.menu(), "File");
        assert!(Cmd::OpenInSlicer.shown() && Cmd::OpenInSlicer.enabled(&s));
        let app = |key| crate::slicer::Found { key, path: format!("/Applications/{key}.app").into() };
        s.slicers = Some(vec![app("flashstudio"), app("orca")]);
        let rows: Vec<(String, Act)> = palette_items(&s, "open in")
            .into_iter()
            .filter(|i| i.group == "Slicers")
            .map(|i| (i.title, i.act))
            .collect();
        assert_eq!(
            rows,
            [
                ("Open kit in Flash Studio".to_string(), Act::OpenIn("flashstudio")),
                ("Open kit in OrcaSlicer".to_string(), Act::OpenIn("orca")),
            ]
        );
        assert!(palette_items(&s, "").iter().all(|i| i.group != "Slicers"), "not listed until asked for");
        assert_eq!(s.default_slicer().map(|f| f.key), Some("flashstudio"), "Paul's printer is a FlashForge");
        s.last_slicer = Some("orca".into());
        assert_eq!(s.default_slicer().map(|f| f.key), Some("orca"));
    }

    #[test]
    fn tabs_and_scoops_are_added_from_the_palette_and_the_editor_picks_the_tool() {
        let mut s = State::new(gridplanner_core::Plan::default());
        s.add_bin(2, 1, 3, &[]);
        let id = s.selected.unwrap();
        let titles: Vec<String> = palette_items(&s, "add").into_iter().map(|i| i.title).collect();
        assert!(titles.contains(&format!("Add a label tab to Bin {id}")), "{titles:?}");
        s.add_item(gridplanner_core::ItemKind::Tab);
        s.add_item(gridplanner_core::ItemKind::Tab);
        s.add_item(gridplanner_core::ItemKind::Scoop);
        let b = s.plan().bin(id).unwrap();
        let walls: Vec<&str> = b.inside.tabs.iter().map(|t| t.facing.wall_name()).collect();
        assert_eq!(walls, ["back wall", "front wall"], "the second tab takes the next free wall");
        // Every wall is under a tab, so the scoop goes on the front wall, under that tab.
        let scoops: Vec<&str> = b.inside.scoops.iter().map(|t| t.facing.wall_name()).collect();
        assert_eq!(scoops, ["front wall"]);
        assert!(s.status.as_deref().unwrap_or("").starts_with("Added a scoop"), "{:?}", s.status);
        s.ed.undo();
        assert!(s.plan().bin(id).unwrap().inside.scoops.is_empty());
        s.ed.undo();
        assert_eq!(s.plan().bin(id).unwrap().inside.tabs.len(), 1, "each add is one undo step");
        s.edit_bin(id);
        s.add_item(gridplanner_core::ItemKind::Scoop);
        assert_eq!(s.tool, crate::Tool::Scoop);
        s.item = Some((gridplanner_core::ItemKind::Tab, 0));
        s.delete_item();
        assert!(s.plan().bin(id).unwrap().inside.tabs.is_empty());
    }

    #[test]
    fn tool_pockets_get_a_bin_and_always_keep_a_finger_hole() {
        let svg =
            r#"<svg width="62mm" height="22mm" viewBox="0 0 62 22"><polygon points="1,1 61,1 61,21 1,21"/></svg>"#;
        let mut s = State::new(gridplanner_core::Plan::default());
        s.add_pocket_svg("/tmp/wrench.svg", "<html/>");
        assert!(s.plan().bins.is_empty());
        assert!(s.status.as_deref().unwrap_or("").contains("isn't an SVG"), "{:?}", s.status);

        // With no bin picked, the pocket gets a bin made for it, and the editor opens on it.
        s.add_pocket_svg("/tmp/wrench.svg", svg);
        let id = s.selected.unwrap();
        assert_eq!(s.editing, Some(id));
        assert_eq!(s.pocket, Some(0));
        let b = s.plan().bin(id).unwrap();
        assert_eq!((b.w, b.d, b.h), (2, 1, 4));
        let q = &b.inside.pockets[0];
        assert_eq!((q.name.as_str(), q.fingers.len()), ("wrench", 1));
        assert!(q.fits(&s.plan().footprint(b)));
        assert!(s.status.as_deref().unwrap_or("").starts_with("Made Bin"), "{:?}", s.status);
        let palette: Vec<String> = palette_items(&s, "pocket").into_iter().map(|i| i.title).collect();
        assert!(palette.iter().any(|t| t.contains("Pocket from SVG")), "{palette:?}");

        s.pocket_depth(3.0);
        s.pocket_clearance(0.2);
        s.finger_size(4.0);
        let q = &s.plan().bin(id).unwrap().inside.pockets[0];
        assert_eq!((q.depth, q.clearance, q.fingers[0].d), (15.0, 0.7, 24.0));

        // The last finger hole stays; a second can come and go.
        s.remove_finger();
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets[0].fingers.len(), 1);
        assert!(s.status.as_deref().unwrap_or("").contains("at least one finger hole"), "{:?}", s.status);
        s.add_finger();
        assert_eq!((s.plan().bin(id).unwrap().inside.pockets[0].fingers.len(), s.finger), (2, 1));
        s.remove_finger();
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets[0].fingers.len(), 1);

        s.delete_pocket();
        assert!(s.plan().bin(id).unwrap().inside.pockets.is_empty());
        s.ed.undo();
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets.len(), 1);
    }

    #[test]
    fn dropped_svgs_become_pockets_and_depth_stops_at_the_floor() {
        let svg = include_str!("../../core/tests/fixtures/tracefinity-pliers.svg");
        let mut s = State::new(gridplanner_core::Plan::default());
        crate::panels::drop_pockets(&mut s, &[rune::FileHandle::from_bytes("notes.txt", b"hi".to_vec())]);
        assert!(s.plan().bins.is_empty());
        assert!(s.status.as_deref().unwrap_or("").contains("Drop an SVG"));
        crate::panels::drop_pockets(&mut s, &[rune::FileHandle::from_bytes("pliers.svg", svg.as_bytes().to_vec())]);
        let id = s.editing.unwrap();
        let b = s.plan().bin(id).unwrap();
        assert_eq!((b.inside.pockets.len(), b.inside.pockets[0].name.as_str()), (1, "pliers"));

        // A 4u bin takes 21.05 mm at most; asking for more stops there, with the reason.
        for _ in 0..12 {
            s.pocket_depth(1.0);
        }
        let q = &s.plan().bin(id).unwrap().inside.pockets[0];
        assert!((q.depth - gridplanner_core::Pocket::max_depth(4)).abs() < 1e-9, "{}", q.depth);
        assert!(s.status.as_deref().unwrap_or("").contains("1.2 mm floor"), "{:?}", s.status);
        s.pocket_depth(-1.0);
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets[0].depth, 20.0);
        assert_eq!(s.status, None);
    }
}
