//! GridPlanner: plan a Gridfinity drawer in 3D and export a printable kit.

pub(crate) mod commands;
mod estimate;
pub(crate) mod input;
pub(crate) mod panels;
pub mod persist;
#[cfg(test)]
mod pick_tests;
pub mod projects;
pub mod slicer;
pub mod theme;
mod view3d;
#[cfg(target_arch = "wasm32")]
mod web;

use gridplanner_core::{
    Axis, BIN_REST_Z, Bin, Colours, Divider, DividerGrid, Drawer, Editor, FINGER_DS, Footprint, ItemKind, LIP,
    LONG_LINK, LabelText, Lining, PITCH, POCKET_CLEARANCES, POCKET_DEPTH_MIN, Pad, Placement, Plan, Pocket, Print,
    Printer, Rim, UNIT, Units, WallItem, from_link, session_from_json, session_to_json, share_link,
};
use gridplanner_render3d::{Camera, MAX_PITCH, MIN_PITCH, Preset, Vec3, ray_plane_y};
use rune::{App, AppSpec, Chrome, Cx, El, Key, KeyEvent, TextEdit, Tx, el};

pub const SLOT: u32 = 7;

/// Whether the app's commands live in an in-window ≡ menu: on the web and wherever there's no
/// macOS menu bar. On macOS they are native menu bar items.
pub const IN_WINDOW_MENU: bool = cfg!(any(target_arch = "wasm32", not(target_os = "macos")));

/// The popover or menu that is open over the view, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    None,
    /// Drawer setup, from the document title.
    Setup,
    /// The ≡ menu.
    Menu,
    /// The ⌘K command palette.
    Palette,
    /// A bin's right-click menu, at a point in the window.
    Context {
        id: u32,
        x: f32,
        y: f32,
    },
    /// The selected bin's ⋯ menu.
    BinMenu,
    Export,
    Shortcuts,
    Checks,
    /// The project library, from the document title or ⌘O.
    Projects,
}

/// How close and how far the camera may get, mm.
pub const MIN_DIST: f32 = 80.0;
pub const MAX_DIST: f32 = 6000.0;

/// Bin colours (sRGB), indexed by `Bin::color`: the theme's palette.
pub const COLORS: [[f32; 4]; 8] = gridplanner_render3d::SceneStyle::BLUEPRINT.bins;

/// What filament `f` (from 1) is shown as, sRGB.
pub fn filament_colour(f: u8) -> [f32; 4] {
    let c = gridplanner_core::FILAMENT_COLOURS[(f.max(1) as usize - 1) % gridplanner_core::FILAMENT_COLOURS.len()];
    let v = |shift: u32| (c >> shift & 0xFF) as f32 / 255.0;
    [v(16), v(8), v(0), 1.0]
}

/// A length for a dimension line: at most one decimal, "83.5", "472".
pub fn fmt_dim(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// A bin in the palette: a `w` × `d` box, `h` units tall, with the `off` cells turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BinPreset {
    pub w: i32,
    pub d: i32,
    pub h: u32,
    pub off: &'static [[i32; 2]],
}

impl BinPreset {
    const fn rect(w: i32, d: i32, h: u32) -> BinPreset {
        BinPreset { w, d, h, off: &[] }
    }

    /// "2×1×3", or "L 2×2×3" for a shape.
    pub fn name(&self) -> String {
        let size = format!("{}×{}×{}", self.w, self.d, self.h);
        match gridplanner_core::shape_kind(self.w, self.d, self.off) {
            Some(k) => format!("{k} {size}"),
            None => size,
        }
    }
}

/// Bin presets in the palette: rectangles, then an L and a U.
pub const PRESETS: [BinPreset; 10] = [
    BinPreset::rect(1, 1, 3),
    BinPreset::rect(2, 1, 3),
    BinPreset::rect(2, 2, 3),
    BinPreset::rect(3, 1, 3),
    BinPreset::rect(1, 1, 6),
    BinPreset::rect(2, 1, 6),
    BinPreset::rect(2, 2, 6),
    BinPreset::rect(3, 2, 2),
    BinPreset { w: 2, d: 2, h: 3, off: &[[1, 1]] },
    BinPreset { w: 3, d: 2, h: 3, off: &[[1, 1]] },
];

/// Which part of a bin an ⌥-drag resizes: a side (0 left, 1 front, 2 right, 3 back) or the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Side(usize),
    Top,
}

/// What a drag on the bin does in the bin editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Draws, moves and deletes divider walls.
    Walls,
    /// Turns cells on and off.
    Paint,
    /// Places label tabs on walls; drags tabs and scoops along them.
    Tab,
    /// Places scoops on walls; drags tabs and scoops along them.
    Scoop,
}

impl Tool {
    /// The tab or scoop it places, if it places one.
    pub fn item(self) -> Option<ItemKind> {
        match self {
            Tool::Tab => Some(ItemKind::Tab),
            Tool::Scoop => Some(ItemKind::Scoop),
            _ => None,
        }
    }
}

/// Which part of a tab or scoop a drag holds: its middle slides it along its wall, an end
/// resizes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Slide,
    From,
    To,
}

/// What a pointer drag in the viewport (or from the palette) is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Idle,
    /// Orbiting from a drag on empty space or a right-drag; a right-click on a bin that doesn't
    /// move opens that bin's menu (`menu`).
    Orbit {
        yaw: f32,
        pitch: f32,
        moved: bool,
        menu: Option<u32>,
    },
    /// Sliding the view with the middle button or Shift-drag, from the camera at the press.
    Pan {
        from: Camera,
    },
    /// Moving a bin: `grab` is the pointer's offset from the bin's corner on the extended grid
    /// (`Bin::corner`), `cell` that corner.
    Move {
        id: u32,
        plane_y: f32,
        grab: [f32; 2],
        cell: (i32, i32),
    },
    /// Resizing a bin by dragging one of its sides (snapped to grid lines and partial cells) or
    /// its top (snapped to height units). `grab` is the pointer's offset from the dragged side
    /// or top, in mm; `at` the line or height it is on now.
    Resize {
        id: u32,
        handle: Handle,
        plane: [f32; 4],
        grab: f32,
        at: i32,
    },
    New {
        id: Option<u32>,
        preset: BinPreset,
        moved: bool,
    },
    /// Painting a bin's cells in the bin editor: each cell the pointer crosses is turned `on`
    /// (or off), when that keeps the bin in one piece.
    Paint {
        id: u32,
        on: bool,
        last: Option<(i32, i32)>,
    },
    /// Drawing a divider inside the bin being edited, from `a` to `b` (bin mm).
    DividerDraw {
        id: u32,
        a: [f64; 2],
        b: [f64; 2],
        moved: bool,
        /// The tab or scoop the press was on: letting go without drawing picks it.
        pick: Option<(ItemKind, usize)>,
    },
    /// Dragging divider `index` to the line `at`; `off` when the pointer left the bin (deletes).
    DividerMove {
        id: u32,
        index: usize,
        at: f64,
        moved: bool,
        off: bool,
        /// The tab or scoop the press was on, right beside the divider: letting go without
        /// dragging picks it rather than deleting the divider.
        pick: Option<(ItemKind, usize)>,
    },
    /// A press with the Label or Scoop tool on a wall: releasing it adds `item` there.
    ItemPlace {
        id: u32,
        kind: ItemKind,
        item: WallItem,
    },
    /// Dragging tab or scoop `index` (its middle slides it, an end resizes it) from where the
    /// press was `u0` mm along its wall, at the height `y`; `item` is where it would go now.
    ItemDrag {
        id: u32,
        kind: ItemKind,
        index: usize,
        grab: Grab,
        u0: f64,
        y: f32,
        item: WallItem,
        moved: bool,
    },
    /// Dragging pocket `index` of the bin being edited: its middle goes to `pos` (bin mm), the
    /// press having been `grab` mm from it.
    PocketMove {
        id: u32,
        index: usize,
        grab: [f64; 2],
        pos: [f64; 2],
        moved: bool,
    },
    /// Sliding finger hole `finger` of pocket `index` along the pocket's edge to `at`.
    FingerDrag {
        id: u32,
        index: usize,
        finger: usize,
        at: f64,
        moved: bool,
    },
}

/// How near (mm) a press must be to a divider to grab it.
pub const DIVIDER_GRAB: f64 = 3.0;

/// The drawer-setup text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Width,
    Depth,
    Height,
    Clearance,
    BedWidth,
    BedDepth,
    PinMouth,
    PinEnd,
    PinDepth,
    WallGap,
}

impl Field {
    pub const ALL: [Field; 10] = [
        Field::Width,
        Field::Depth,
        Field::Height,
        Field::Clearance,
        Field::BedWidth,
        Field::BedDepth,
        Field::PinMouth,
        Field::PinEnd,
        Field::PinDepth,
        Field::WallGap,
    ];

    fn tag(self) -> &'static str {
        match self {
            Field::Width => "width",
            Field::Depth => "depth",
            Field::Height => "height",
            Field::Clearance => "clearance",
            Field::BedWidth => "bed-width",
            Field::BedDepth => "bed-depth",
            Field::PinMouth => "pin-mouth",
            Field::PinEnd => "pin-end",
            Field::PinDepth => "pin-depth",
            Field::WallGap => "wall-gap",
        }
    }

    /// The field's value in mm, from the drawer.
    fn get(self, d: &Drawer) -> f64 {
        let bed = d.printer.bed();
        match self {
            Field::Width => d.width,
            Field::Depth => d.depth,
            Field::Height => d.height,
            Field::Clearance => d.clearance,
            Field::BedWidth => bed[0],
            Field::BedDepth => bed[1],
            Field::PinMouth => d.pins.mouth,
            Field::PinEnd => d.pins.end,
            Field::PinDepth => d.pins.depth,
            Field::WallGap => d.wall_gap,
        }
    }

    fn set(self, d: &mut Drawer, mm: f64) {
        match self {
            Field::Width => d.width = mm,
            Field::Depth => d.depth = mm,
            Field::Height => d.height = mm,
            Field::Clearance => d.clearance = mm,
            Field::BedWidth | Field::BedDepth => {
                let [mut w, mut dd] = d.printer.bed();
                if self == Field::BedWidth {
                    w = mm
                } else {
                    dd = mm
                }
                d.printer = Printer::Custom { width: w, depth: dd };
            }
            Field::PinMouth => d.pins.mouth = mm,
            Field::PinEnd => d.pins.end = mm,
            Field::PinDepth => d.pins.depth = mm,
            Field::WallGap => d.wall_gap = mm,
        }
    }

    /// Pin holes are always edited in mm: their sizes are a few tenths apart.
    pub fn units(self, drawer: Units) -> Units {
        match self {
            Field::PinMouth | Field::PinEnd | Field::PinDepth => Units::Mm,
            _ => drawer,
        }
    }

    fn valid(self, mm: f64) -> bool {
        match self {
            Field::Clearance => (0.0..=200.0).contains(&mm),
            Field::BedWidth | Field::BedDepth => (50.0..=2000.0).contains(&mm),
            // Holes must stay inside the 4.3 mm wall arms with some wall left.
            Field::PinMouth | Field::PinEnd => (1.0..=3.0).contains(&mm),
            Field::PinDepth => (3.0..=20.0).contains(&mm),
            Field::WallGap => (0.0..=5.0).contains(&mm),
            _ => (10.0..=3000.0).contains(&mm),
        }
    }
}

pub struct State {
    pub ed: Editor,
    pub cam: Camera,
    pub gesture: Gesture,
    pub selected: Option<u32>,
    /// The bin being dragged: drawn lifted, with its landing spot marked.
    pub held: Option<u32>,
    /// The bin whose dividers are being drawn, seen from above; and the camera to go back to.
    pub editing: Option<u32>,
    /// What drags on the bin do in the bin editor.
    pub tool: Tool,
    /// The tab or scoop picked in the bin editor, for ⌫ and the context menu.
    pub item: Option<(ItemKind, usize)>,
    /// The picked label tab's text as it is being typed, and what it was last in step with: which
    /// tab of which bin, saying what.
    pub label: TextEdit,
    label_of: Option<(u32, usize, LabelText)>,
    /// The pocket picked in the bin editor, and which of its finger holes.
    pub pocket: Option<usize>,
    pub finger: usize,
    /// The tab or scoop under the pointer that a click would pick.
    pub over: Option<(ItemKind, usize)>,
    /// The tool pocket under the pointer, in the bin editor.
    pub over_pocket: Option<usize>,
    /// The bin under the pointer, in the drawer.
    pub over_bin: Option<u32>,
    /// With the Label or Scoop tool, what a click where the pointer is would add.
    pub ghost: Option<Placement>,
    pub cam_before: Option<Camera>,
    /// Bumped when the camera should fly to `cam` on a spring (entering or leaving the bin
    /// editor, a preset) instead of following it closely.
    pub fly: u32,
    /// The bin part under the pointer while ⌥ is held: what an ⌥-drag would resize.
    pub hover: Option<(u32, Handle)>,
    /// The flight is a short one (a key press panning or zooming), on a quicker spring.
    pub fly_quick: bool,
    /// Two-finger trackpad scrolling is under way, so scrolls pan rather than zoom.
    pub trackpad: bool,
    pub fields: [TextEdit; 10],
    pub bad_fields: [bool; 10],
    pub status: Option<String>,
    pub next_color: u8,
    /// Bumped on every change the 3D view must repaint for.
    pub epoch: u32,
    /// Saves the plan and camera as they change; `None` in headless and scripted runs.
    pub autosave: Option<persist::Autosave>,
    /// The kit's plates and print totals, worked out in the background.
    pub estimate: estimate::Estimate,
    /// The "Open link" field, while it shows: a share link being pasted in.
    pub link: Option<TextEdit>,
    pub overlay: Overlay,
    /// The ⌘K palette's query and highlighted row.
    pub palette: TextEdit,
    pub palette_sel: usize,
    /// In drawer setup: the printer list is open; the pin-hole fields show.
    pub printer_open: bool,
    pub advanced: bool,
    /// The project library; `None` in headless runs and tests that don't set one up.
    pub projects: Option<projects::Projects>,
    /// The project whose name is being typed in the projects popover.
    pub renaming: Option<(String, TextEdit)>,
    /// The toast message that offers Undo (a deleted project), while it shows.
    pub undo_toast: Option<String>,
    /// The toast showing and the clock time it appeared, to take it down after a while.
    pub toast_at: Option<(String, f64)>,
    /// The slicers installed (desktop), once they've been looked for.
    pub slicers: Option<Vec<slicer::Found>>,
    /// The slicer picked last, from the app settings.
    pub last_slicer: Option<String>,
    /// The export panel's list of slicers is open.
    pub slicer_menu: bool,
}

impl Default for State {
    fn default() -> Self {
        State::new(sample_plan())
    }
}

impl State {
    pub fn new(plan: Plan) -> State {
        let fields = Field::ALL.map(|f| TextEdit::new(fmt_len(f.get(&plan.drawer), f.units(plan.drawer.units))));
        let mut s = State {
            cam: Camera::framing(Preset::Iso, drawer_size(&plan.drawer)),
            ed: Editor::new(plan),
            gesture: Gesture::Idle,
            selected: None,
            held: None,
            editing: None,
            tool: Tool::Walls,
            item: None,
            label: TextEdit::new(String::new()),
            label_of: None,
            pocket: None,
            finger: 0,
            over: None,
            over_pocket: None,
            over_bin: None,
            ghost: None,
            cam_before: None,
            fly: 0,
            hover: None,
            fly_quick: false,
            trackpad: false,
            fields,
            bad_fields: [false; 10],
            status: None,
            next_color: 0,
            epoch: 0,
            autosave: None,
            estimate: Default::default(),
            link: None,
            overlay: Overlay::None,
            palette: TextEdit::new(String::new()),
            palette_sel: 0,
            printer_open: false,
            advanced: false,
            projects: None,
            renaming: None,
            undo_toast: None,
            toast_at: None,
            slicers: None,
            last_slicer: None,
            slicer_menu: false,
        };
        s.next_color = s.ed.plan.bins.len() as u8;
        s
    }

    pub fn plan(&self) -> &Plan {
        &self.ed.plan
    }

    pub fn bump(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Rewrites every drawer field from the plan (after undo, a unit switch, or a preset pick).
    pub fn sync_fields(&mut self) {
        let d = self.ed.plan.drawer;
        for (i, f) in Field::ALL.into_iter().enumerate() {
            self.fields[i].replace_text(fmt_len(f.get(&d), f.units(d.units)));
            self.bad_fields[i] = false;
        }
    }

    /// Applies a drawer field the user typed into.
    pub fn apply_field(&mut self, f: Field) {
        let i = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
        let units = f.units(self.ed.plan.drawer.units);
        let parsed = self.fields[i].text.trim().replace(',', ".").parse::<f64>().ok().map(|v| units.to_mm(v));
        match parsed.filter(|mm| f.valid(*mm)) {
            Some(mm) => {
                self.bad_fields[i] = false;
                self.ed.edit_coalesced(f.tag(), |p| {
                    let mut d = p.drawer;
                    f.set(&mut d, mm);
                    p.set_drawer(d);
                });
                self.bump();
            }
            None => self.bad_fields[i] = true,
        }
    }

    /// Opens a plan from a share link as one undoable step, so undo brings back the plan that was
    /// open before.
    pub fn open_shared(&mut self, plan: Plan) {
        if self.ed.in_gesture() {
            self.ed.cancel();
        }
        self.gesture = Gesture::Idle;
        self.held = None;
        self.hover = None;
        self.editing = None;
        self.cam_before = None;
        self.selected = None;
        self.ed.edit(|p| *p = plan);
        self.next_color = self.ed.plan.bins.len() as u8;
        self.sync_fields();
        self.camera(Preset::Iso);
        self.status = Some("Opened a shared plan; Undo brings back the one you had".into());
    }

    /// Copies a link that opens this plan in the web build, warning when it is long enough that
    /// chat apps may cut it.
    pub fn copy_share_link(&mut self, tx: &mut Tx) {
        let url = share_link(&share_base(), self.plan());
        self.status = Some(copied_status(url.len()));
        tx.copy(url);
    }

    /// Opens the share link typed or pasted into the "Open link" field as a new project.
    pub fn open_link_field(&mut self) {
        let Some(text) = self.link.as_ref().map(|t| t.text.clone()) else { return };
        match from_link(&text) {
            Ok(plan) => {
                self.link = None;
                self.import_project("Shared drawer", plan);
            }
            Err(e) => self.status = Some(format!("Couldn't open the link: {e}")),
        }
        self.bump();
    }

    /// Changes the print settings (material, infill, walls, export choice) as one undo step.
    pub fn set_print(&mut self, f: impl FnOnce(&mut Print)) {
        self.ed.edit(|p| f(&mut p.print));
        self.bump();
    }

    pub fn set_drawer(&mut self, f: impl FnOnce(&mut Drawer)) {
        self.ed.edit(|p| {
            let mut d = p.drawer;
            f(&mut d);
            p.set_drawer(d);
        });
        self.sync_fields();
        self.bump();
    }

    pub fn undo(&mut self) {
        if self.ed.undo() {
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if self.ed.redo() {
            self.after_history();
        }
    }

    /// Forgets what is under the pointer, till it moves again.
    pub fn look_away(&mut self) {
        (self.over, self.over_pocket, self.over_bin, self.ghost) = (None, None, None, None);
    }

    fn after_history(&mut self) {
        self.look_away();
        if self.selected.is_some_and(|id| self.ed.plan.bin(id).is_none()) {
            self.selected = None;
        }
        if self.editing.is_some_and(|id| self.ed.plan.bin(id).is_none()) {
            self.stop_editing();
        }
        self.sync_fields();
        self.bump();
    }

    /// Adds a bin from the palette at the first free floor spot (or on top at the origin).
    pub fn add_preset(&mut self, p: BinPreset) {
        self.add_bin(p.w, p.d, p.h, p.off);
    }

    /// Adds a `w` × `d` bin `h` units tall with the `off` cells turned off, at the first free
    /// floor spot (or on top at the origin), and selects it.
    pub fn add_bin(&mut self, w: i32, d: i32, h: u32, off: &[[i32; 2]]) {
        let color = self.take_color();
        let (x, y) = self.ed.plan.free_spot_shaped(w, d, off).unwrap_or((0, 0));
        let mut id = 0;
        self.ed.edit(|plan| id = plan.add_shaped(x, y, w, d, off, h, color));
        self.selected = Some(id);
        self.bump();
    }

    /// Adds a copy of the selected bin (its size, shape, height and insides) at the first free
    /// spot, as one undo step, and selects it.
    pub fn duplicate_selected(&mut self) {
        let Some(b) = self.selected.and_then(|id| self.ed.plan.bin(id)).cloned() else { return };
        let color = self.take_color();
        let (x, y) = self.ed.plan.free_spot_shaped(b.w, b.d, &b.off).unwrap_or((0, 0));
        let mut id = 0;
        self.ed.edit(|plan| {
            id = plan.add_shaped(x, y, b.w, b.d, &b.off, b.h, color);
            plan.edit_inside(id, |i, fp| {
                *i = b.inside.clone();
                i.fit(fp);
            });
        });
        self.selected = Some(id);
        self.status = Some(format!("Duplicated Bin {} as Bin {id}", b.id));
        self.bump();
    }

    /// Opens `o`, or closes it if it is open.
    pub fn toggle(&mut self, o: Overlay) {
        self.overlay = if self.overlay == o { Overlay::None } else { o };
        self.printer_open = false;
        self.slicer_menu = false;
        self.bump();
    }

    /// The slicer "Open in slicer" uses: see [`slicer::default_slicer`].
    pub fn default_slicer(&self) -> Option<&slicer::Found> {
        let found = self.slicers.as_deref().unwrap_or(&[]);
        slicer::default_slicer(found, self.last_slicer.as_deref(), self.plan().drawer.printer)
    }

    pub fn open_palette(&mut self) {
        self.palette = TextEdit::new(String::new());
        self.palette_sel = 0;
        self.overlay = Overlay::Palette;
        self.bump();
    }

    /// Runs the palette's highlighted row.
    pub fn run_palette(&mut self, tx: &mut Tx) {
        let items = commands::palette_items(self, &self.palette.text);
        if let Some(it) = items.get(self.palette_sel.min(items.len().saturating_sub(1))) {
            let act = it.act.clone();
            commands::run_item(self, &act, tx);
        }
    }

    /// Turns the selected bin a quarter clockwise, seen from above (the R key).
    pub fn rotate_selected(&mut self) {
        let Some(id) = self.selected else { return };
        if self.ed.in_gesture() {
            self.ed.plan.rotate(id);
        } else {
            self.ed.edit(|p| p.rotate(id));
        }
        self.bump();
    }

    /// Paints one cell of a bin (extended grid) on or off; says why not in the status line.
    pub fn paint_cell(&mut self, id: u32, cell: (i32, i32), on: bool) {
        self.status = match self.ed.plan.paint(id, cell.0, cell.1, on) {
            Ok(_) => None,
            Err(gridplanner_core::ShapeError::Outside) => self.status.take(),
            Err(e) => Some(e.message().to_string()),
        };
        self.bump();
    }

    pub fn take_color(&mut self) -> u8 {
        let c = self.next_color % COLORS.len() as u8;
        self.next_color = self.next_color.wrapping_add(1);
        c
    }

    pub fn delete_selected(&mut self) {
        if let Some(id) = self.selected.take() {
            if self.editing == Some(id) {
                self.stop_editing();
            }
            self.ed.edit(|p| p.remove(id));
            self.bump();
        }
    }

    /// The inspector's steppers: width and depth step through whole cells and the partial cells
    /// at the grid's edges (`Plan::grow`), height through units.
    pub fn resize_selected(&mut self, dw: i32, dd: i32, dh: i32) {
        let Some(b) = self.selected.and_then(|id| self.ed.plan.bin(id)).cloned() else { return };
        let h = (b.h as i32 + dh).clamp(1, MAX_UNITS as i32) as u32;
        self.ed.edit(|p| {
            p.grow(b.id, 0, dw);
            p.grow(b.id, 1, dd);
            p.set_height(b.id, h);
        });
        self.bump();
    }

    pub fn camera(&mut self, preset: Preset) {
        self.fly_to(Camera::framing(preset, drawer_size(&self.ed.plan.drawer)));
    }

    /// Moves the camera with a spring rather than the quick ease used while orbiting.
    pub fn fly_to(&mut self, cam: Camera) {
        self.cam = cam;
        self.fly = self.fly.wrapping_add(1);
        self.fly_quick = false;
        self.bump();
    }

    /// Moves the camera on a quick spring that keeps its speed across repeated key presses.
    pub fn glide_to(&mut self, cam: Camera) {
        self.fly_to(cam);
        self.fly_quick = true;
    }

    /// `cam` with its target kept within 30 mm of the drawer's box, so the point the view centres
    /// on is always in or right beside the drawer and panning can't lose it; and its distance in
    /// range.
    pub fn clamped(&self, mut cam: Camera) -> Camera {
        let d = drawer_size(&self.ed.plan.drawer);
        let m = 30.0;
        cam.target = cam.target.clamp(Vec3::new(-m, -20.0, -(d.z + m)), Vec3::new(d.x + m, d.y + m, m));
        cam.dist = cam.dist.clamp(MIN_DIST, MAX_DIST);
        cam
    }

    /// Slides the view by `right` and `up` view heights, following the pointer closely.
    pub fn pan(&mut self, right: f32, up: f32) {
        self.cam = self.clamped(self.cam.panned(right, up));
        self.bump();
    }

    /// Zooms by moving the camera `factor` times as far away, following closely.
    pub fn zoom(&mut self, factor: f32) {
        self.cam.dist = (self.cam.dist * factor).clamp(MIN_DIST, MAX_DIST);
        self.bump();
    }

    /// Frames the selected bin, or the whole drawer when nothing is selected, from the current
    /// angle.
    pub fn frame(&mut self) {
        let (lo, hi) = match self.selected.and_then(|id| self.ed.plan.bin(id)) {
            Some(b) => bin_box(self.plan(), b),
            None => (Vec3::ZERO, drawer_size(&self.ed.plan.drawer)),
        };
        let c = (lo + hi) / 2.0;
        let r = ((hi - lo).length() / 2.0).max(20.0);
        let cam = Camera { target: Vec3::new(c.x, c.y, -c.z), dist: Camera::fit_dist(r) * 1.05, ..self.cam };
        self.fly_to(self.clamped(cam));
    }

    /// Back to the starting view: the 3D preset, or in the bin editor the view into the bin.
    pub fn reset_view(&mut self) {
        if self.editing.is_some() {
            self.bin_view(true);
        } else {
            self.camera(Preset::Iso);
        }
    }

    /// Opens the bin editor on a bin: the camera flies in to frame it from above, the rest of the
    /// drawer fades to a ghost, and the left panel shows the bin's settings.
    pub fn edit_bin(&mut self, id: u32) {
        if self.ed.plan.bin(id).is_none() {
            return;
        }
        if self.editing.is_none() {
            self.cam_before = Some(self.cam);
        }
        self.selected = Some(id);
        self.editing = Some(id);
        self.tool = Tool::Walls;
        self.item = None;
        self.pocket = None;
        self.bin_view(true);
    }

    /// In the bin editor, looks into the bin straight down (`top`) or from a three-quarter view.
    pub fn bin_view(&mut self, top: bool) {
        let Some(b) = self.editing.and_then(|id| self.ed.plan.bin(id)).cloned() else { return };
        let o = bin_origin(self.plan(), &b);
        let [w, d] = self.plan().inside_span(&b);
        let span = w.max(d) as f32;
        let y = inside_plane(self.plan(), &b);
        let centre = Vec3::new((o[0] + w / 2.0) as f32, y, -((o[1] + d / 2.0) as f32));
        self.fly_to(if top {
            Camera { yaw: 0.0, pitch: MAX_PITCH, dist: (span * 2.1).max(150.0), target: centre }
        } else {
            let h = (b.h as f64 * UNIT + LIP) as f32;
            Camera {
                yaw: 0.55,
                pitch: 0.72,
                dist: ((span + h) * 2.0).max(170.0),
                target: centre - Vec3::Y * (h * 0.35),
            }
        });
    }

    /// In the bin editor, looks at the bin level from beside it so one side's edge profile shows
    /// in outline: from the front for the left and right sides, from the right for the front and
    /// back.
    pub fn bin_side_view(&mut self, side: usize) {
        let Some(b) = self.editing.and_then(|id| self.ed.plan.bin(id)).cloned() else { return };
        let o = bin_origin(self.plan(), &b);
        let [w, d] = self.plan().inside_span(&b);
        let h = (b.h as f64 * UNIT + LIP) as f32;
        let across = if side.is_multiple_of(2) { w } else { d } as f32;
        let base = (BIN_REST_Z + b.z as f64 * UNIT) as f32;
        let centre = Vec3::new((o[0] + w / 2.0) as f32, base + h * 0.5, -((o[1] + d / 2.0) as f32));
        let yaw = if side.is_multiple_of(2) { 0.0 } else { std::f32::consts::FRAC_PI_2 };
        self.fly_to(Camera { yaw, pitch: 0.06, dist: (across.max(h) * 2.4).max(140.0), target: centre });
    }

    /// Whether the bin editor is looking at the bin level from beside it.
    pub fn side_on(&self) -> bool {
        self.cam.pitch < 0.2
    }

    /// Sets how one side of the selected bin's extension is shaped, as one undoable step, and
    /// turns the editor to look at that side's profile.
    pub fn set_edge(
        &mut self,
        side: usize,
        f: impl FnOnce(gridplanner_core::EdgeProfile) -> gridplanner_core::EdgeProfile,
    ) {
        let Some(id) = self.selected else { return };
        self.ed.edit(|p| {
            if let Some(e) = p.bin(id).map(|b| f(b.edges[side])) {
                p.set_edge(id, side, e);
            }
        });
        if self.editing.is_some() && !self.side_on() {
            self.bin_side_view(side);
        } else {
            self.bump();
        }
    }

    /// Changes which filaments the selected bin prints in, as one undoable step.
    pub fn set_colours(&mut self, f: impl FnOnce(&mut Colours)) {
        let Some(id) = self.selected else { return };
        self.ed.edit(|p| {
            if let Some(b) = p.bins.iter_mut().find(|b| b.id == id) {
                f(&mut b.colours);
            }
        });
        self.bump();
    }

    /// Prints the selected bin's top in filament `f`; 1 is its body's, so none of its own.
    pub fn set_rim(&mut self, f: u8) {
        self.set_colours(|c| {
            let height = c.rim.map_or(Rim::HEIGHT, |r| r.height);
            c.rim = (f > 1).then_some(Rim { filament: f, height });
        });
    }

    /// Steps the height of its coloured top through those there are.
    pub fn step_rim(&mut self, up: bool) {
        self.set_colours(|c| {
            let Some(r) = &mut c.rim else { return };
            let next = if up {
                Rim::HEIGHTS.into_iter().find(|h| *h > r.height + 1e-6)
            } else {
                Rim::HEIGHTS.into_iter().rev().find(|h| *h < r.height - 1e-6)
            };
            r.height = next.unwrap_or(r.height);
        });
    }

    /// Prints its pockets' surface in filament `f`, as `set_rim`.
    pub fn set_lining(&mut self, f: u8) {
        self.set_colours(|c| {
            let walls = c.pocket.is_some_and(|l| l.walls);
            c.pocket = (f > 1).then_some(Lining { filament: f, walls });
        });
    }

    /// Fills its labels' text with filament `f`, as `set_rim`; 1 leaves it engraved.
    pub fn set_text_filament(&mut self, f: u8) {
        self.set_colours(|c| c.text = (f > 1).then_some(f));
    }

    /// Gives every bin the selected one's filaments, as one undoable step.
    pub fn colours_to_all(&mut self) {
        let Some(c) = self.selected.and_then(|id| self.plan().bin(id)).map(|b| b.colours) else { return };
        self.ed.edit(|p| p.bins.iter_mut().for_each(|b| b.colours = c));
        self.status = Some(format!("Set the filaments of all {} bins", self.plan().bins.len()));
        self.bump();
    }

    /// Whether the bin editor is looking straight down.
    pub fn top_down(&self) -> bool {
        self.cam.pitch > 1.4
    }

    /// Leaves the bin editor, flying back to the drawer camera from before it.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.item = None;
        self.look_away();
        self.pocket = None;
        match self.cam_before.take() {
            Some(c) => self.fly_to(c),
            None => self.bump(),
        }
    }

    /// Resizes the bin being edited and reframes it.
    pub fn resize_edited(&mut self, dw: i32, dd: i32, dh: i32) {
        let top = self.top_down();
        self.resize_selected(dw, dd, dh);
        self.bin_view(top);
    }

    /// Picks what drags on the bin do in the bin editor.
    pub fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.item = None;
        self.look_away();
        self.status = None;
        self.bump();
    }

    /// Adds a label tab or scoop to the selected bin. Outside the bin editor it goes where it
    /// fits first (the back wall for a tab, the front for a scoop, else a free compartment); in
    /// the editor the Label or Scoop tool is picked so a click places it.
    pub fn add_item(&mut self, kind: ItemKind) {
        let Some(id) = self.selected else { return };
        if self.editing == Some(id) {
            self.set_tool(if kind == ItemKind::Tab { Tool::Tab } else { Tool::Scoop });
            return;
        }
        let mut result = Ok(0);
        self.ed.edit(|p| {
            p.edit_inside(id, |i, fp| result = i.add_anywhere(fp, kind));
        });
        let short = self.plan().bin(id).is_some_and(|b| !b.has_room_inside());
        self.status = Some(match result {
            Ok(_) if short => format!("Added a {}; it's built once the bin is 2u or taller", kind.name()),
            Ok(_) => format!("Added a {} to Bin {id}; Edit inside to move it", kind.name()),
            Err(e) => format!("No room for a {}: {}", kind.name(), e.message()),
        });
        self.bump();
    }

    /// The label tab picked in the bin editor: its bin, which of its tabs, and the tab.
    pub fn picked_tab(&self) -> Option<(&Bin, usize, &WallItem)> {
        let (ItemKind::Tab, i) = self.item? else { return None };
        let b = self.plan().bin(self.editing?)?;
        Some((b, i, b.inside.tabs.get(i)?))
    }

    /// Whether the field still says what the picked tab does: not once another tab is picked, or
    /// its text changed some other way (undo).
    pub fn label_fresh(&self) -> bool {
        self.picked_tab().is_none_or(|(b, i, t)| self.label_of == Some((b.id, i, t.text)))
    }

    /// The field for the picked tab's text, brought up to date with it.
    pub fn label_edit(&mut self) -> &mut TextEdit {
        if !self.label_fresh()
            && let Some((id, i, text)) = self.picked_tab().map(|(b, i, t)| (b.id, i, t.text))
        {
            self.ed.seal();
            self.label_of = Some((id, i, text));
            self.label.replace_text(&*text);
        }
        &mut self.label
    }

    /// Puts what was typed on the picked tab. Typing it all is one undo step.
    pub fn apply_label(&mut self) {
        let Some((id, i)) = self.picked_tab().map(|(b, i, _)| (b.id, i)) else { return };
        let text = LabelText::new(&self.label.text);
        self.label_of = Some((id, i, text));
        self.ed.edit_coalesced("label-text", |p| {
            p.edit_inside(id, |inside, _| inside.tabs[i].text = text);
        });
        self.bump();
    }

    /// Turns the picked tab's text a quarter clockwise.
    pub fn turn_label(&mut self) {
        let Some((id, i)) = self.picked_tab().map(|(b, i, _)| (b.id, i)) else { return };
        self.ed.edit(|p| {
            p.edit_inside(id, |inside, _| inside.tabs[i].turn = inside.tabs[i].turn.next());
        });
        self.bump();
    }

    /// Goes to typing the picked tab's text, all of it selected.
    pub fn type_label(&mut self, tx: &mut Tx) {
        let edit = self.label_edit();
        edit.set_selection(0, edit.text.len());
        tx.focus("label-text", false);
        self.bump();
    }

    /// Deletes the tab or scoop picked in the bin editor.
    pub fn delete_item(&mut self) {
        let (Some(id), Some((kind, i))) = (self.editing, self.item.take()) else { return };
        self.ed.edit(|p| {
            p.edit_inside(id, |inside, _| inside.remove_item(kind, i));
        });
        self.look_away();
        self.status = Some(format!("Deleted the {}", kind.name()));
        self.bump();
    }

    /// Adds a pocket for the tool outline in an SVG file: into the bin being edited (or the
    /// selected bin), else into a new bin sized for it. The editor opens on it with the pocket
    /// picked.
    pub fn add_pocket_svg(&mut self, file: &str, svg: &str) {
        let name = projects::name_from_file(file);
        let name = name.trim_end_matches(".svg").to_string();
        let mut pocket = match Pocket::from_svg(&name, svg, [0.0, 0.0]) {
            Ok(p) => p,
            Err(e) => {
                self.status = Some(format!("Couldn't make a pocket from {file}: {}", e.message()));
                self.bump();
                return;
            }
        };
        let target = self.editing.or(self.selected).filter(|id| self.plan().bin(*id).is_some());
        let new = match target {
            Some(_) => None,
            None => {
                let [w, d, h, turns] = self.plan().pocket_bin_size(&pocket);
                if turns == 1 {
                    pocket.angle = 90.0;
                }
                let (x, y) = self.ed.plan.free_spot(w as i32, d as i32).unwrap_or((0, 0));
                Some((x, y, w as i32, d as i32, h, self.take_color()))
            }
        };
        let (mut id, mut index) = (target.unwrap_or(0), None);
        self.ed.edit(|p| {
            if let Some((x, y, w, d, h, color)) = new {
                id = p.add(x, y, w, d, h, color);
            }
            index = p.add_pocket(id, pocket);
        });
        let Some(b) = self.plan().bin(id).cloned() else { return };
        self.selected = Some(id);
        if self.editing != Some(id) {
            self.edit_bin(id);
        }
        self.tool = Tool::Walls;
        self.item = None;
        self.pocket = index;
        self.finger = 0;
        let fits = index.and_then(|i| b.inside.pockets.get(i)).is_some_and(|q| q.fits(&self.plan().footprint(&b)));
        self.status = Some(if !fits {
            format!("{name} doesn't fit inside Bin {id}'s walls: make the bin bigger, or turn or move the pocket")
        } else if new.is_some() {
            format!("Made Bin {id} for {name}: drag the pocket to move it, its finger hole to slide it round the edge")
        } else {
            format!("Added {name}: drag the pocket to move it, its finger hole to slide it round the edge")
        });
        self.bump();
    }

    /// Changes the pocket picked in the bin editor, as one undoable step.
    pub fn edit_pocket(&mut self, f: impl FnOnce(&mut Pocket, usize)) {
        let (Some(id), Some(i)) = (self.editing, self.pocket) else { return };
        let finger = self.finger;
        self.ed.edit(|p| {
            p.edit_inside(id, |inside, _| {
                if let Some(q) = inside.pockets.get_mut(i) {
                    f(q, finger);
                }
            });
        });
        self.bump();
    }

    /// The pocket picked in the bin editor.
    pub fn picked_pocket(&self) -> Option<&Pocket> {
        self.editing.and_then(|id| self.plan().bin(id)).and_then(|b| b.inside.pockets.get(self.pocket?))
    }

    /// Deepens or shallows the picked pocket by `by` mm, at most as deep as keeps the bin's floor
    /// under it (saying so when it stops there).
    pub fn pocket_depth(&mut self, by: f64) {
        let Some(units) = self.editing.and_then(|id| self.plan().bin(id)).map(|b| b.h) else { return };
        let max = Pocket::max_depth(units);
        let Some(depth) = self.picked_pocket().map(|q| q.depth) else { return };
        let want = (depth + by).round().max(POCKET_DEPTH_MIN);
        let to = if by > 0.0 && want > max { max.max(depth.min(max)) } else { want };
        self.edit_pocket(|q, _| q.depth = to);
        self.status = (by > 0.0 && want > max + 1e-6).then(|| {
            format!(
                "A {units}u bin takes a pocket {} mm deep at most, keeping its {} mm floor; make the bin taller for more",
                gridplanner_core::fmt_mm(max),
                gridplanner_core::fmt_mm(gridplanner_core::POCKET_MIN_FLOOR)
            )
        });
    }

    pub fn pocket_clearance(&mut self, by: f64) {
        self.edit_pocket(|q, _| {
            q.clearance = ((q.clearance + by) * 10.0).round() / 10.0;
            q.clearance = q.clearance.clamp(POCKET_CLEARANCES.0, POCKET_CLEARANCES.1);
        });
    }

    /// Turns the picked pocket by `deg` degrees counter-clockwise about its middle.
    pub fn pocket_turn(&mut self, deg: f64) {
        self.edit_pocket(|q, _| q.angle = (q.angle + deg).rem_euclid(360.0));
    }

    pub fn finger_size(&mut self, by: f64) {
        self.edit_pocket(|q, k| {
            if let Some(f) = q.fingers.get_mut(k) {
                f.d = (f.d + by).clamp(FINGER_DS.0, FINGER_DS.1);
            }
        });
    }

    /// Adds a finger hole to the picked pocket, across from the picked one, and picks it.
    pub fn add_finger(&mut self) {
        let Some(q) = self.picked_pocket() else { return };
        let n = q.fingers.len();
        self.edit_pocket(|q, k| {
            let (at, d) = q.fingers.get(k).map_or((0.5, gridplanner_core::FINGER_D), |f| (f.at + 0.5, f.d));
            q.fingers.push(gridplanner_core::FingerHole { at: at.rem_euclid(1.0), d });
        });
        self.finger = n;
        self.status = Some("Added a finger hole: drag it along the pocket's edge".into());
    }

    /// Removes the picked finger hole, unless it is the pocket's last.
    pub fn remove_finger(&mut self) {
        let mut result = Ok(());
        self.edit_pocket(|q, k| result = q.remove_finger(k));
        match result {
            Ok(()) => {
                self.finger = self.finger.saturating_sub(1);
                self.status = None;
            }
            Err(e) => self.status = Some(e.message().to_string()),
        }
    }

    /// Deletes the picked pocket.
    pub fn delete_pocket(&mut self) {
        let (Some(id), Some(i)) = (self.editing, self.pocket.take()) else { return };
        self.ed.edit(|p| {
            p.edit_inside(id, |inside, _| {
                if i < inside.pockets.len() {
                    inside.pockets.remove(i);
                }
            });
        });
        self.status = Some("Deleted the pocket".into());
        self.bump();
    }

    /// Edits the selected bin's insides as one undoable step.
    pub fn edit_inside(&mut self, f: impl FnOnce(&mut gridplanner_core::Inside, &Footprint)) {
        let Some(id) = self.selected else { return };
        self.ed.edit(|p| {
            p.edit_inside(id, f);
        });
        self.bump();
    }
}

/// Drawer coordinates of a bin's front-left footprint corner (extensions included), the origin its dividers are measured from.
pub fn bin_origin(plan: &Plan, b: &Bin) -> [f64; 2] {
    let f = plan.footprint_mm(b);
    [f[0], f[1]]
}

/// The height above the drawer floor of a bin's divider tops, where divider drawing happens.
pub fn inside_plane(_plan: &Plan, b: &Bin) -> f32 {
    (BIN_REST_Z + b.z as f64 * UNIT + gridplanner_geom::inside_top(b.h)) as f32
}

/// How near, in screen points, the pointer must come to a wall for the Label or Scoop tool to
/// find it.
pub const HOVER_PX: f64 = 28.0;

/// The pointer's reach in mm on a bin's divider-top plane at viewport point (x, y): `HOVER_PX`
/// at the zoom there, at most 30 mm.
pub fn slop_at(s: &State, b: &Bin, x: f32, y: f32, w: f32, h: f32) -> f64 {
    let (Some(p), Some(q), Some(r)) =
        (bin_point(s, b, x, y, w, h), bin_point(s, b, x + 1.0, y, w, h), bin_point(s, b, x, y + 1.0, w, h))
    else {
        return 0.0;
    };
    let per_px = ((q[0] - p[0]).hypot(q[1] - p[1]) + (r[0] - p[0]).hypot(r[1] - p[1])) / 2.0;
    (HOVER_PX * per_px).min(30.0)
}

/// What a click in the bin editor does at a point of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// Picks this tab or scoop; a drag from there takes hold of it at the height `y` (world).
    Item { kind: ItemKind, index: usize, y: f32 },
    /// Adds this tab or scoop, if it can go there.
    Place(Placement),
}

/// How far off a tab or scoop, in screen points, the Label and Scoop tools still find it.
const EDGE_PX: f32 = 4.0;

/// What a click at viewport point (x, y) on bin `b` does with the tool in hand: picks the tab or
/// scoop whose surface shows there, or adds one to the wall it is near. The Label and Scoop tools
/// never add one where their own kind already is: they pick that. Where the other kind shows they
/// add one over (or under) it if it has room, else they pick the one that shows. Painting cells
/// picks nothing.
pub fn aim(s: &State, b: &Bin, x: f32, y: f32, w: f32, h: f32) -> Option<Aim> {
    if s.tool == Tool::Paint {
        return None;
    }
    let mut seen = seen_at(s, b, x, y, w, h);
    if s.tool.item().is_some() {
        // Its very edge will do.
        let by = [[-EDGE_PX, 0.0], [EDGE_PX, 0.0], [0.0, -EDGE_PX], [0.0, EDGE_PX]];
        seen = seen.or_else(|| by.iter().find_map(|d| seen_at(s, b, x + d[0], y + d[1], w, h)));
    }
    let pick = seen.map(|(kind, index, at)| Aim::Item { kind, index, y: at.y });
    let Some(kind) = s.tool.item().filter(|k| seen.is_none_or(|(o, ..)| o != *k)) else { return pick };
    let fp = s.plan().footprint(b);
    let along = |it: &WallItem, p: [f64; 2]| WallItem::local(it.facing, it.at, p).0;
    let (p, slop) = (bin_point(s, b, x, y, w, h), slop_at(s, b, x, y, w, h));
    let near = |slop: f64| p.and_then(|p| b.inside.place_near(&fp, kind, p, slop)).zip(p);
    let (place, u) = match seen {
        Some((other, index, at)) => {
            let it = b.inside.items(other)[index];
            // By a corner, where its wall and another are both in reach, the one the pointer is
            // in front of.
            let front = |p: &[f64; 2]| {
                let [x0, y0, x1, y1] = it.rect(kind.reach() + slop);
                (x0..=x1).contains(&p[0]) && (y0..=y1).contains(&p[1])
            };
            match near(0.0).filter(|(place, p)| place.result.is_ok() && front(p)) {
                Some((place, p)) => (place, along(&place.item, p)),
                None => {
                    let o = bin_origin(s.plan(), b);
                    let u = along(&it, [at.x as f64 - o[0], at.z as f64 - o[1]]);
                    (b.inside.place_with(&fp, kind, &it, u)?, u)
                }
            }
        }
        None => {
            let (place, p) = near(slop)?;
            (place, along(&place.item, p))
        }
    };
    // One of its own kind already there on that wall, or taking all the room by it.
    let off = |it: &WallItem| (it.from - u).max(u - it.to).max(0.0);
    let same = |it: &WallItem| it.facing == place.item.facing && (it.at - place.item.at).abs() < 1e-6;
    let own = b.inside.items(kind).iter().enumerate().filter(|(_, it)| same(it));
    let own = own.min_by(|a, b| off(a.1).total_cmp(&off(b.1)).then(a.1.width().total_cmp(&b.1.width())));
    match own {
        Some((index, it)) if off(it) == 0.0 || place.result == Err(gridplanner_core::ItemError::Taken) => {
            // (A scoop is reached through the tab over it, not a tab through the scoop below.)
            pick.filter(|_| kind == ItemKind::Tab).or(Some(Aim::Item { kind, index, y: inside_plane(s.plan(), b) }))
        }
        _ if place.result.is_err() && pick.is_some() => pick,
        _ => Some(Aim::Place(place)),
    }
}

/// The tab or scoop of bin `b` that shows at viewport point (x, y), and where its surface is there
/// (world).
pub fn seen_at(s: &State, b: &Bin, x: f32, y: f32, w: f32, h: f32) -> Option<(ItemKind, usize, Vec3)> {
    let (o, d) = ray(s, x, y, w, h);
    let org = bin_origin(s.plan(), b);
    let base = BIN_REST_Z + b.z as f64 * UNIT;
    let eye = [o.x as f64 - org[0], o.z as f64 - org[1], o.y as f64 - base];
    let dir = [d.x as f64, d.z as f64, d.y as f64];
    let seen = gridplanner_geom::item_seen(&s.plan().footprint(b), &b.inside, b.h, eye, dir)?;
    let [u, v, up] = seen.at;
    Some((seen.kind, seen.index, Vec3::new((u + org[0]) as f32, (up + base) as f32, (v + org[1]) as f32)))
}

/// Where a viewport point lands on a bin's divider-top plane, in the bin's mm.
pub fn bin_point(s: &State, b: &Bin, x: f32, y: f32, w: f32, h: f32) -> Option<[f64; 2]> {
    bin_point_at(s, b, inside_plane(s.plan(), b), x, y, w, h)
}

/// Where a viewport point lands on the level plane at the height `at` (world), in the bin's mm.
pub fn bin_point_at(s: &State, b: &Bin, at: f32, x: f32, y: f32, w: f32, h: f32) -> Option<[f64; 2]> {
    let (o, d) = ray(s, x, y, w, h);
    let p = ray_plane_y(o, d, at)?;
    let org = bin_origin(s.plan(), b);
    Some([p.x as f64 - org[0], p.z as f64 - org[1]])
}

/// The dividers a bin shows right now: its own, with a divider being dragged moved (or gone).
/// Also returns the divider being drawn or dragged, to highlight.
pub fn shown_dividers(s: &State, b: &Bin) -> (gridplanner_core::Inside, Option<Divider>) {
    let mut inside = b.inside.clone();
    let live = match s.gesture {
        Gesture::DividerDraw { id, a, b: to, .. } if id == b.id => {
            let d = inside.stroke(&s.plan().footprint(b), a, to);
            (d.to - d.from >= 1.0).then_some(d)
        }
        Gesture::DividerMove { id, index, at, off, moved: true, .. } if id == b.id && index < inside.dividers.len() => {
            let d = inside.dividers.remove(index);
            (!off).then_some(Divider { at, ..d })
        }
        _ => None,
    };
    (inside, live)
}

/// A bin's tabs and scoops as they show right now: with one being dragged taken out, and that
/// one where the drag has it (or one about to be placed), to draw live.
pub fn shown_items(s: &State, b: &Bin) -> (gridplanner_core::Inside, Option<(ItemKind, WallItem)>) {
    let mut inside = b.inside.clone();
    let live = match s.gesture {
        Gesture::ItemDrag { id, kind, index, item, moved: true, .. }
            if id == b.id && index < inside.items(kind).len() =>
        {
            inside.remove_item(kind, index);
            Some((kind, item))
        }
        Gesture::ItemPlace { id, kind, item } if id == b.id => Some((kind, item)),
        _ => None,
    };
    (inside, live)
}

/// The tool pocket of bin `b` at viewport point (x, y), and which of its finger holes is there: the
/// picked one's finger holes first, then any's, then the pockets themselves.
pub fn pocket_at(s: &State, b: &Bin, x: f32, y: f32, w: f32, h: f32) -> Option<(usize, Option<usize>)> {
    let pockets = &b.inside.pockets;
    if pockets.is_empty() || s.tool == Tool::Paint {
        return None;
    }
    let p = bin_point(s, b, x, y, w, h)?;
    let order: Vec<usize> = s.pocket.into_iter().chain(0..pockets.len()).filter(|&i| i < pockets.len()).collect();
    let finger = order.iter().find_map(|&i| pockets[i].finger_near(p).map(|f| (i, Some(f))));
    finger.or_else(|| order.into_iter().find(|&i| pockets[i].hit(p)).map(|i| (i, None)))
}

/// The grid line positions (mm) shown across one axis of a bin while drawing dividers.
pub fn grid_lines(grid: DividerGrid, span: f64) -> Vec<f64> {
    let step = if grid == DividerGrid::Mm { PITCH / 8.0 } else { grid.step() };
    let n = (span / step).round() as i32;
    (1..n).map(|i| i as f64 * step).collect()
}

/// How long a toast stays up, seconds; one with Undo stays longer.
pub const TOAST_SECS: f64 = 6.0;
pub const TOAST_UNDO_SECS: f64 = 10.0;

/// Takes the toast down once it has been up for its time, and asks to be woken then.
fn toast_timer(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let Some(msg) = &s.status else {
        s.toast_at = None;
        return false;
    };
    let ttl = if s.undo_toast.as_deref() == Some(msg.as_str()) { TOAST_UNDO_SECS } else { TOAST_SECS };
    let since = match &s.toast_at {
        Some((seen, at)) if seen == msg => *at,
        _ => {
            s.toast_at = Some((msg.clone(), clock));
            clock
        }
    };
    if clock - since >= ttl {
        s.status = None;
        s.toast_at = None;
        s.bump();
        return true;
    }
    tx.wake_after(std::time::Duration::from_secs_f64(ttl - (clock - since)));
    false
}

/// What the status line says after copying a share link `n` characters long.
fn copied_status(n: usize) -> String {
    if n > LONG_LINK {
        format!(
            "Copied a long share link ({n} characters): some apps cut links that long, so Export Plan File… to share it"
        )
    } else {
        format!("Copied a share link ({n} characters)")
    }
}

/// The page share links open in: the published web build, or on the web this page.
pub fn share_base() -> String {
    #[cfg(target_arch = "wasm32")]
    return web::base_url();
    #[cfg(not(target_arch = "wasm32"))]
    gridplanner_core::WEB_URL.to_string()
}

/// The drawer's inside as a world-space box size (x, height, depth).
pub fn drawer_size(d: &Drawer) -> Vec3 {
    Vec3::new(d.width as f32, d.height as f32, d.depth as f32)
}

pub fn fmt_len(mm: f64, units: Units) -> String {
    let v = units.from_mm(mm);
    match units {
        Units::Mm => {
            let s = format!("{v:.2}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        Units::Inch => {
            let s = format!("{v:.3}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    }
}

/// The tallest bin the height stepper and top drag make, in units.
pub const MAX_UNITS: u32 = 30;

/// World-space box of a bin, lip and any extensions included.
pub fn bin_box(plan: &Plan, b: &Bin) -> (Vec3, Vec3) {
    let [x0, y0, x1, y1] = plan.footprint_mm(b);
    let lo = Vec3::new((x0 + 0.25) as f32, (BIN_REST_Z + b.z as f64 * UNIT) as f32, (y0 + 0.25) as f32);
    let hi = Vec3::new((x1 - 0.25) as f32, lo.y + (b.h as f64 * UNIT + LIP) as f32, (y1 - 0.25) as f32);
    (lo, hi)
}

/// Where a bin's mesh origin sits in the drawer: the centre of its whole cells, on its level.
pub fn mesh_origin(plan: &Plan, b: &Bin) -> Vec3 {
    let o = plan.grid().cell_origin(b.x, b.y);
    Vec3::new(
        (o[0] + b.w as f64 * PITCH / 2.0) as f32,
        (BIN_REST_Z + b.z as f64 * UNIT) as f32,
        (o[1] + b.d as f64 * PITCH / 2.0) as f32,
    )
}

/// The part of a bin an ⌥-drag starting at `p` (a point on its box) resizes: the side nearest
/// `p` when it is within a quarter of the bin's size (at most 14 mm) of one, else the top.
pub fn handle_at(plan: &Plan, b: &Bin, p: Vec3) -> Handle {
    let (lo, hi) = bin_box(plan, b);
    let d = [p.x - lo.x, p.z - lo.z, hi.x - p.x, hi.z - p.z];
    let reach = [(hi.x - lo.x), (hi.z - lo.z)].map(|s| (s / 4.0).min(14.0));
    let (k, dist) = d.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).map(|(k, v)| (k, *v)).unwrap();
    if p.y < hi.y - 0.5 || dist <= reach[k % 2] { Handle::Side(k) } else { Handle::Top }
}

/// A picking ray through a viewport point, in drawer space (world z mirrored to depth).
pub fn ray(s: &State, x: f32, y: f32, w: f32, h: f32) -> (Vec3, Vec3) {
    let (mut o, mut d) = s.cam.ray(x, y, w, h);
    o.z = -o.z;
    d.z = -d.z;
    (o, d)
}

/// The world-space boxes of a bin's cells (just its box, for a rectangle), lip included.
pub fn cell_boxes(plan: &Plan, b: &Bin) -> Vec<(Vec3, Vec3)> {
    let (lo, hi) = bin_box(plan, b);
    if !b.is_shaped() {
        return vec![(lo, hi)];
    }
    let fp = plan.footprint(b);
    let o = bin_origin(plan, b);
    let mut out = Vec::new();
    for j in 0..fp.rows() {
        for i in 0..fp.cols() {
            if fp.cell(i as i64, j as i64) {
                let (x0, x1) = ((o[0] + fp.xs[i]) as f32, (o[0] + fp.xs[i + 1]) as f32);
                let (z0, z1) = ((o[1] + fp.ys[j]) as f32, (o[1] + fp.ys[j + 1]) as f32);
                out.push((Vec3::new(x0.max(lo.x), lo.y, z0.max(lo.z)), Vec3::new(x1.min(hi.x), hi.y, z1.min(hi.z))));
            }
        }
    }
    out
}

/// The nearest bin under a viewport point (ignoring `except`), and where the ray meets it. A
/// shaped bin is hit only on its cells.
pub fn pick(s: &State, x: f32, y: f32, w: f32, h: f32, except: Option<u32>) -> Option<(u32, Vec3)> {
    let (o, d) = ray(s, x, y, w, h);
    let plan = s.plan();
    plan.bins
        .iter()
        .filter(|b| Some(b.id) != except)
        .filter_map(|b| {
            cell_boxes(plan, b)
                .into_iter()
                .filter_map(|(lo, hi)| gridplanner_render3d::ray_box(o, d, lo, hi))
                .min_by(|a, b| a.total_cmp(b))
                .map(|t| (t, b.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(t, id)| (id, o + d * t))
}

/// A sample drawer that shows stacking with mixed heights: Paul's 472 × 363 × 100 drawer, padded
/// right and back as his KrissGrab frame is.
pub fn sample_plan() -> Plan {
    let mut p = Plan::new(Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        clearance: 2.0,
        printer: Printer::FlashForgeCreator5Pro,
        units: Units::Mm,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    p.add(0, 0, 2, 1, 3, 0);
    p.add(2, 0, 1, 1, 3, 1);
    p.add(0, 0, 3, 1, 2, 2);
    p.add(4, 0, 1, 2, 4, 3);
    p.add(6, 4, 2, 2, 6, 4);
    let quad = p.add(0, 3, 2, 2, 3, 5);
    p.add(2, 3, 1, 1, 6, 6);
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    // A 2 × 2 with six compartments and a label tab in each back one and on the shelf wall in
    // front of the first two; a tall 1 × 2 with a scoop, a tab and a shelf split; the 2 × 2 × 6
    // with a scoop.
    p.edit_inside(quad, |i, s| {
        let _ = i.add(s, line(Axis::Y, 42.0, 0.0, 84.0));
        let _ = i.add(s, line(Axis::X, 42.0, 0.0, 84.0));
        let _ = i.add(s, line(Axis::Y, 21.0, 0.0, 42.0));
        let _ = i.add(s, line(Axis::Y, 63.0, 0.0, 42.0));
        for at in [[20.0, 80.0], [60.0, 80.0], [10.0, 38.0], [30.0, 38.0]] {
            if let Some(it) = i.item_at(s, ItemKind::Tab, at) {
                let _ = i.add_item(s, ItemKind::Tab, it);
            }
        }
    });
    p.edit_inside(4, |i, s| {
        *i = std::mem::take(i).with_classic(s, true, true);
        let _ = i.add(s, line(Axis::X, 42.0, 0.0, 42.0));
    });
    p.edit_inside(5, |i, s| *i = std::mem::take(i).with_classic(s, false, true));
    // Grown into the partial cells: 9 mm on the right, and the back-right corner.
    let r = p.add(9, 0, 2, 1, 3, 1);
    p.place(r, 10, 0);
    let c = p.add(10, 7, 1, 1, 4, 2);
    p.place(c, 11, 8);
    // Its dividers span the extension: one along the whole cell's edge, one across the back.
    p.edit_inside(c, |i, s| {
        *i = std::mem::take(i).with_classic(s, true, false);
        let _ = i.add(s, line(Axis::Y, 42.0, 0.0, s[1]));
        let _ = i.add(s, line(Axis::X, 42.0, 0.0, s[0]));
    });
    p
}

/// The export panel on a Mac with Paul's two slicers (Flash Studio, OrcaSlicer).
fn scene_slicers(s: &mut State, menu: bool) {
    let app = |key, name: &str| slicer::Found { key, path: format!("/Applications/{name}.app").into() };
    s.slicers = Some(vec![app("flashstudio", "Flash Studio"), app("orca", "OrcaSlicer")]);
    s.overlay = Overlay::Export;
    s.slicer_menu = menu;
}

fn scene_extended(s: &mut State) {
    s.selected = s.ed.plan.bins.last().map(|b| b.id);
    s.camera(Preset::Top);
}

fn scene_resize_hover(s: &mut State) {
    let id = s.ed.plan.bins.iter().rev().nth(1).map(|b| b.id);
    s.selected = id;
    s.hover = id.map(|id| (id, Handle::Side(2)));
    s.bump();
}

fn scene_issues(s: &mut State) {
    let c = s.take_color();
    s.ed.plan.add(5, 0, 1, 1, 2, 7);
    s.ed.plan.add(4, 0, 2, 1, 2, c);
    s.ed.plan.add(6, 4, 1, 1, 5, 1);
    s.selected = s.ed.plan.bins.last().map(|b| b.id);
    s.bump();
}

fn scene_selected(s: &mut State) {
    s.selected = Some(3);
}

/// A bin picked, and the camera on it.
fn pick_bin(s: &mut State, id: u32) {
    s.selected = Some(id);
    let Some(b) = s.plan().bin(id).cloned() else { return };
    let (lo, hi) = bin_box(s.plan(), &b);
    let mid = (lo + hi) / 2.0;
    s.cam = Camera { yaw: 0.55, pitch: 0.75, dist: 330.0, target: Vec3::new(mid.x, mid.y, -mid.z) };
}

/// One of each kind of bin picked in the sample drawer: a plain one, the white one, one under
/// others, one extended into the padding.
fn scene_selected_plain(s: &mut State) {
    pick_bin(s, 5);
}

fn scene_selected_white(s: &mut State) {
    pick_bin(s, 6);
}

fn scene_selected_stacked(s: &mut State) {
    pick_bin(s, 1);
}

fn scene_selected_extended(s: &mut State) {
    let id = s.plan().bins.last().map_or(0, |b| b.id);
    pick_bin(s, id);
}

fn scene_selected_shaped(s: &mut State) {
    scene_shaped(s);
    let id = s.plan().bins.iter().find(|b| b.w == 3 && b.d == 2 && b.off.len() == 1).map_or(0, |b| b.id);
    pick_bin(s, id);
}

/// The pointer over the bin beside the one picked.
fn scene_bin_hover(s: &mut State) {
    scene_selected_shaped(s);
    let at = s.selected.and_then(|id| s.plan().bin(id)).map(|b| (b.x, b.y));
    s.over_bin = at.and_then(|(x, y)| s.plan().bins.iter().find(|b| b.x + b.w == x && b.y == y).map(|b| b.id));
}

/// A bin picked that is where it can't be.
fn scene_selected_bad(s: &mut State) {
    scene_issues(s);
    let id = s.plan().issues().first().map_or(0, |i| i.id());
    pick_bin(s, id);
}

fn scene_selected_tab(s: &mut State) {
    s.edit_bin(6);
    s.bin_view(false);
    s.item = Some((ItemKind::Tab, 2));
}

fn scene_top(s: &mut State) {
    s.camera(Preset::Top);
}

fn scene_kit_mini(s: &mut State) {
    s.set_drawer(|d| d.printer = Printer::A1Mini);
    s.set_print(|p| p.export = gridplanner_core::ExportFormat::ThreeMf);
}

fn scene_kit_custom(s: &mut State) {
    s.set_drawer(|d| d.printer = Printer::Custom { width: 300.0, depth: 300.0 });
    s.set_print(|p| {
        p.material = gridplanner_core::Material::Petg;
        p.infill = 0.25;
        p.walls = 3;
    });
}

fn scene_side(s: &mut State) {
    s.camera(Preset::Side);
}

fn scene_empty(s: &mut State) {
    *s = State::new(Plan::new(Drawer { width: 520.0, depth: 400.0, height: 60.0, ..Drawer::default() }));
}

fn scene_editor(s: &mut State) {
    s.edit_bin(6);
}

fn scene_editor_extended(s: &mut State) {
    let id = s.ed.plan.bins.last().map(|b| b.id).unwrap_or(0);
    s.edit_bin(id);
}

fn scene_editor_extended_3d(s: &mut State) {
    scene_editor_extended(s);
    s.bin_view(false);
}

/// The demo's extended bins with floating edges: the 2 × 1 chamfered at 45° over the right
/// padding, the corner bin (5u) coved over the right and chamfered over the back.
fn scene_edges(s: &mut State) {
    use gridplanner_core::EdgeProfile;
    let ids: Vec<u32> = s.ed.plan.bins.iter().rev().take(2).map(|b| b.id).collect();
    let (corner, right) = (ids[0], ids[1]);
    let p = &mut s.ed.plan;
    p.resize(corner, 1, 1, 5);
    p.set_edge(right, 2, EdgeProfile::Chamfer { angle: 45.0 });
    p.set_edge(corner, 2, EdgeProfile::Cove { radius: 6.0 });
    p.set_edge(corner, 3, EdgeProfile::Chamfer { angle: 45.0 });
    s.selected = Some(corner);
    s.bump();
}

fn scene_editor_edges(s: &mut State) {
    scene_edges(s);
    scene_editor_extended(s);
    s.bin_view(false);
}

fn scene_editor_edges_side(s: &mut State) {
    scene_edges(s);
    scene_editor_extended(s);
    s.bin_side_view(2);
}

/// The corner bin back at 3u: its 45° back edge is capped and needs supports.
fn scene_editor_edges_supports(s: &mut State) {
    scene_edges(s);
    let id = s.ed.plan.bins.last().map(|b| b.id).unwrap_or(0);
    s.ed.plan.resize(id, 1, 1, 3);
    scene_editor_extended(s);
    s.bin_side_view(3);
}

/// The ghost of what the tool in hand adds `slop` mm or nearer to the point `p` of the bin being
/// edited.
fn ghost_at(s: &mut State, p: [f64; 2], slop: f64) {
    let b = s.editing.and_then(|id| s.plan().bin(id)).zip(s.tool.item());
    s.ghost = b.and_then(|(b, kind)| b.inside.place_near(&s.plan().footprint(b), kind, p, slop));
}

/// The 2 × 2 with tabs in its compartments, the Label tool on and the pointer by the front wall
/// of its front-right compartment: the walls it can use lit, and the tab a click adds outlined.
fn scene_editor_tabs(s: &mut State) {
    s.edit_bin(6);
    s.set_tool(Tool::Tab);
    ghost_at(s, [60.0, 6.0], 0.0);
}

fn scene_editor_tabs_3d(s: &mut State) {
    scene_editor_tabs(s);
    s.item = Some((ItemKind::Tab, 2));
    s.bin_view(false);
}

/// The 2 × 2's tabs with text on them, the back-left one picked.
fn scene_editor_labels(s: &mut State) {
    s.ed.plan.edit_inside(6, |i, _| {
        for (t, text) in i.tabs.iter_mut().zip(["Hex keys", "Bits ½\"", "M3 × 10", "Nuts"]) {
            t.text = LabelText::new(text);
        }
    });
    s.edit_bin(6);
    s.item = Some((ItemKind::Tab, 0));
    s.label_edit();
}

fn scene_editor_labels_3d(s: &mut State) {
    scene_editor_labels(s);
    s.bin_view(false);
}

/// The same with their text in another filament.
fn scene_editor_label_colours(s: &mut State) {
    scene_editor_labels_3d(s);
    s.set_text_filament(3);
}

/// The same with more on the picked tab than fits it.
fn scene_editor_label_long(s: &mut State) {
    scene_editor_labels(s);
    s.label = TextEdit::new("Countersunk screws 3.5 × 40".to_string());
    s.apply_label();
}

/// The tabs' text turned: not at all, and one, two and three quarters clockwise.
fn scene_editor_turned(s: &mut State) {
    use gridplanner_core::Turn;
    s.ed.plan.edit_inside(6, |i, _| {
        for ((t, text), turn) in i.tabs.iter_mut().zip(["Nuts", "Bits", "Hex", "M3"]).zip(Turn::ALL) {
            (t.text, t.turn) = (LabelText::new(text), turn);
        }
    });
    s.edit_bin(6);
    s.item = Some((ItemKind::Tab, 1));
    s.label_edit();
}

fn scene_editor_turned_3d(s: &mut State) {
    scene_editor_turned(s);
    s.bin_view(false);
}

/// The same with more on the picked tab than fits it sideways.
fn scene_editor_turned_long(s: &mut State) {
    scene_editor_turned(s);
    s.label = TextEdit::new("Hex keys".to_string());
    s.apply_label();
}

/// Close up on the lettering of the picked tab.
fn scene_editor_label_close(s: &mut State) {
    scene_editor_labels(s);
    s.bin_view(false);
    let Some((b, _, t)) = s.picked_tab() else { return };
    let (o, y) = (bin_origin(s.plan(), b), inside_plane(s.plan(), b));
    let p = t.point((t.from + t.to) / 2.0, 9.0);
    let target = Vec3::new((o[0] + p[0]) as f32, y, -((o[1] + p[1]) as f32));
    s.fly_to(Camera { yaw: 0.25, pitch: 0.9, dist: 75.0, target });
}

/// Bins that say what is in them, a tab on each side of the last.
fn scene_labels(s: &mut State) {
    use gridplanner_core::Facing;
    let mut p = Plan::new(Drawer { width: 300.0, depth: 216.0, height: 60.0, ..Drawer::default() });
    let texts = ["Screwdriver bits", "Hex keys", "M3 × 10", "Wood screws"];
    for (k, text) in texts.into_iter().enumerate() {
        let k = k as i32;
        let id = p.add(3 * (k % 2), 1 + k / 2 * 2, 2 + k % 2, 2, 3, k as u8);
        p.edit_inside(id, |i, fp| {
            if let Ok(t) = i.add_anywhere(fp, ItemKind::Tab) {
                i.tabs[t].text = LabelText::new(text);
            }
            let _ = i.add_anywhere(fp, ItemKind::Scoop);
        });
    }
    let id = p.add(6, 1, 1, 4, 4, 4);
    p.edit_inside(id, |i, fp| {
        for (facing, at, from, to, text) in [
            (Facing::Front, 168.0, 0.0, 42.0, "Front"),
            (Facing::Left, 42.0, 100.0, 142.0, "Left"),
            (Facing::Right, 0.0, 40.0, 82.0, "Right"),
            (Facing::Back, 0.0, 0.0, 42.0, "Back"),
        ] {
            let it = WallItem { text: LabelText::new(text), ..WallItem::new(facing, at, from, to) };
            let _ = i.add_item(fp, ItemKind::Tab, it);
        }
    });
    *s = State::new(p);
}

fn scene_labels_top(s: &mut State) {
    scene_labels(s);
    s.camera(Preset::Top);
}

/// The tall 2 × 2 (Bin 5) with scoops overlapping round its front-left corner and a label tab
/// over them, and the Label tool's ghost for a point just past the back wall's rim.
fn scene_editor_overlap(s: &mut State) {
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    s.ed.plan.edit_inside(5, |i, fp| {
        let _ = i.add_item(fp, ItemKind::Scoop, it(gridplanner_core::Facing::Right, 0.0, 0.0, 84.0));
        let _ = i.add_item(fp, ItemKind::Scoop, it(gridplanner_core::Facing::Back, 0.0, 30.0, 70.0));
        let _ = i.add_item(fp, ItemKind::Tab, it(gridplanner_core::Facing::Back, 0.0, 0.0, 50.0));
    });
    s.edit_bin(5);
    s.set_tool(Tool::Tab);
    ghost_at(s, [60.0, 87.0], 8.0);
}

/// A combination wrench's traced outline, as Tracefinity's tool.svg draws one.
const WRENCH_SVG: &str = include_str!("../scenes/combination-wrench.svg");

/// The wrench added from its SVG with nothing picked: a bin made for it, the editor open from
/// above with the pocket picked, and a second finger hole at its ring end.
fn scene_editor_pocket(s: &mut State) {
    *s = State::new(Plan::new(Drawer { width: 320.0, depth: 200.0, height: 60.0, ..Drawer::default() }));
    s.add_pocket_svg("combination-wrench.svg", WRENCH_SVG);
    s.status = None;
}

fn scene_pocket_hover(s: &mut State) {
    scene_editor_pocket_3d(s);
    s.pocket = None;
    s.over_pocket = Some(0);
}

fn scene_editor_pocket_3d(s: &mut State) {
    scene_editor_pocket(s);
    s.add_finger();
    s.status = None;
    s.bin_view(false);
}

/// The wrench dragged against the bin's front wall: its outline red, the reason on the hint line.
fn scene_editor_pocket_bad(s: &mut State) {
    scene_editor_pocket(s);
    let id = s.editing.unwrap_or(0);
    let pos = s.picked_pocket().map_or([0.0; 2], |q| q.pos);
    s.gesture = Gesture::PocketMove { id, index: 0, grab: [0.0; 2], pos: [pos[0], pos[1] - 9.0], moved: true };
}

/// A real Tracefinity export (pliers traced from its own test photo), dropped on the view.
fn scene_editor_pliers(s: &mut State) {
    *s = State::new(Plan::new(Drawer { width: 320.0, depth: 260.0, height: 60.0, ..Drawer::default() }));
    s.add_pocket_svg("pliers.svg", include_str!("../../core/tests/fixtures/tracefinity-pliers.svg"));
    s.status = None;
    s.bin_view(false);
}

/// The pliers' bin, its top in one filament and its pocket in another.
fn scene_editor_colours(s: &mut State) {
    scene_editor_pliers(s);
    s.set_rim(2);
    s.set_lining(3);
    s.pocket = None;
    s.status = None;
}

/// A drawer of bins with coloured tops, one of them picked, and a pocket with its floor coloured.
fn scene_colours(s: &mut State) {
    scene_editor_pliers(s);
    s.set_lining(3);
    s.stop_editing();
    let mut plan = s.plan().clone();
    plan.drawer = Drawer { width: 472.0, depth: 300.0, height: 90.0, have_baseplate: true, ..Drawer::default() };
    let rim = |filament, height| Some(Rim { filament, height });
    for (x, y, w, d, h, color, top) in [
        (5, 0, 2, 2, 6, 1, rim(4, 4.4)),
        (7, 0, 2, 1, 4, 2, rim(2, 1.0)),
        (9, 0, 2, 2, 3, 3, None),
        (7, 1, 2, 2, 4, 4, rim(2, 2.0)),
        (5, 2, 1, 3, 5, 6, rim(3, 2.0)),
        (9, 3, 2, 2, 5, 0, rim(4, 1.0)),
    ] {
        let id = plan.add(x, y, w, d, h, color);
        plan.bins.iter_mut().filter(|b| b.id == id).for_each(|b| b.colours.rim = top);
    }
    let last = plan.bins.last().map(|b| b.id);
    *s = State::new(plan);
    s.camera(Preset::Iso);
    s.selected = last;
}

/// The wrench's bin in the drawer, from the usual angle.
fn scene_pocket(s: &mut State) {
    scene_editor_pocket(s);
    s.stop_editing();
    s.camera(Preset::Iso);
}

fn scene_editor_overlap_3d(s: &mut State) {
    scene_editor_overlap(s);
    s.set_tool(Tool::Walls);
    s.bin_view(false);
}

/// Paul's bin from his hard-edges screenshot: 193.5 × 83.5 mm with a scoop down its left wall and
/// its right extension stepped up over the padding, seen from where he took it.
fn scene_shelf(s: &mut State) {
    use gridplanner_core::EdgeProfile;
    let mut p = Plan::new(Drawer { width: 279.0, depth: 211.0, height: 60.0, clearance: 0.0, ..Drawer::default() });
    p.drawer.pad = [Pad::End, Pad::End];
    let id = p.add(0, 1, 4, 2, 6, 4);
    p.place(id, 3, 1);
    p.set_edge(id, 2, EdgeProfile::Step { height: 7.0 });
    p.edit_inside(id, |i, fp| {
        let it = WallItem::new(gridplanner_core::Facing::Right, 0.0, 0.0, fp[1]);
        let _ = i.add_item(fp, ItemKind::Scoop, it);
    });
    *s = State::new(p);
    s.edit_bin(id);
    s.bin_view(false);
    let m = s.cam.target;
    s.cam = Camera { yaw: 0.03, pitch: 0.92, dist: 380.0, target: m + Vec3::new(28.0, 0.0, 6.0) };
}

/// The three spots he circled, close up.
fn scene_shelf_scoop(s: &mut State) {
    scene_shelf(s);
    let m = s.cam.target;
    s.cam = Camera { yaw: 0.35, pitch: 0.9, dist: 75.0, target: m + Vec3::new(-78.0, -10.0, -36.0) };
}

fn scene_shelf_step(s: &mut State) {
    scene_shelf(s);
    let m = s.cam.target;
    s.cam = Camera { yaw: -0.35, pitch: 0.9, dist: 75.0, target: m + Vec3::new(73.0, -10.0, -38.0) };
}

fn scene_shelf_floor(s: &mut State) {
    scene_shelf(s);
    let m = s.cam.target;
    s.cam = Camera { yaw: -0.5, pitch: 0.9, dist: 85.0, target: m + Vec3::new(92.0, -4.0, -34.0) };
}

/// The Label tool at the back wall of the tall 1 × 1 (Bin 7) with a shelf 8 mm in front of it:
/// a red ghost, and the reason on the hint line.
fn scene_editor_hover_bad(s: &mut State) {
    s.ed.plan.edit_inside(7, |i, fp| {
        let _ = i.add(fp, Divider { axis: Axis::X, at: 34.0, from: 0.0, to: 42.0 });
    });
    s.edit_bin(7);
    s.set_tool(Tool::Tab);
    ghost_at(s, [20.0, 41.0], 0.0);
}

/// The Scoop tool: every wall lights up.
fn scene_editor_scoops(s: &mut State) {
    s.edit_bin(6);
    s.set_tool(Tool::Scoop);
    ghost_at(s, [20.0, 6.0], 0.0);
}

/// A 2 × 2 × 4 with a wall down its middle, a scoop on each side of it, one along the front wall
/// that meets the right one in the corner, and a label tab over part of that.
fn scene_divider_scoops(s: &mut State) {
    use gridplanner_core::Facing;
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    let mut p = Plan::new(Drawer { width: 260.0, depth: 200.0, height: 60.0, ..Drawer::default() });
    let id = p.add(1, 1, 2, 2, 4, 2);
    p.edit_inside(id, |i, fp| {
        let _ = i.add(fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: fp[1] });
        let _ = i.add_item(fp, ItemKind::Scoop, it(Facing::Left, 42.0, 0.0, fp[1]));
        let _ = i.add_item(fp, ItemKind::Scoop, it(Facing::Right, 42.0, 0.0, fp[1]));
        let _ = i.add_item(fp, ItemKind::Scoop, it(Facing::Back, 0.0, 42.0, fp[0]));
        let _ = i.add_item(fp, ItemKind::Tab, it(Facing::Right, 42.0, 50.0, fp[1]));
    });
    *s = State::new(p);
    s.edit_bin(id);
}

/// Steep and straight on, to show both sides of the wall.
fn scene_divider_scoops_3d(s: &mut State) {
    scene_divider_scoops(s);
    s.bin_view(false);
    s.cam = Camera { yaw: 0.0, pitch: 1.2, ..s.cam };
}

/// The Scoop tool with the pointer on the scoop on the wall's left: lit, for a click to pick.
fn scene_divider_scoops_hover(s: &mut State) {
    scene_divider_scoops_3d(s);
    s.set_tool(Tool::Scoop);
    s.over = Some((ItemKind::Scoop, 0));
}

fn scene_divider_scoops_picked(s: &mut State) {
    scene_divider_scoops_3d(s);
    s.item = Some((ItemKind::Scoop, 0));
}

fn scene_editor_3d(s: &mut State) {
    s.edit_bin(6);
    s.bin_view(false);
}

fn scene_inside(s: &mut State) {
    s.selected = Some(6);
    s.cam = Camera { yaw: 0.35, pitch: 0.95, dist: 420.0, target: Vec3::new(110.0, 15.0, -150.0) };
}

fn scene_padding(s: &mut State) {
    // The back-right corner, where Paul's 9 mm right padding is open at the wall and the 26 mm
    // back padding has a rim.
    let d = s.plan().drawer;
    s.cam = Camera {
        yaw: -0.6,
        pitch: 0.75,
        dist: 190.0,
        target: Vec3::new(d.width as f32 - 30.0, 0.0, -(d.depth as f32 - 30.0)),
    };
}

/// The sample drawer with shaped bins: an L, a U holding a 1 × 1 in its notch, a zig-zag with
/// dividers, label tab and scoop extended into the back-right partial cells, and an L stacked on
/// a T.
pub fn shaped_plan() -> Plan {
    let mut p = sample_plan();
    p.add_shaped(4, 3, 2, 2, &[[1, 1]], 4, 3);
    let u = p.add_shaped(5, 0, 3, 2, &[[1, 1]], 3, 6);
    p.add(6, 1, 1, 1, 6, 2);
    let z = p.add_shaped(8, 6, 3, 2, &[[0, 0], [2, 1]], 4, 5);
    p.place(z, 9, 7);
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    p.edit_inside(z, |i, fp| {
        *i = std::mem::take(i).with_classic(fp, true, true);
        let _ = i.add(fp, line(Axis::Y, 63.0, 0.0, fp[1]));
        let _ = i.add(fp, line(Axis::Y, 105.0, 0.0, fp[1]));
    });
    p.edit_inside(u, |i, fp| {
        *i = std::mem::take(i).with_classic(fp, false, true);
        let _ = i.add(fp, line(Axis::X, 63.0, 0.0, fp[0]));
    });
    p.add_shaped(8, 3, 3, 2, &[[0, 1], [2, 1]], 2, 1);
    p.add_shaped(9, 3, 2, 2, &[[1, 1]], 2, 4);
    p
}

fn scene_shaped(s: &mut State) {
    *s = State::new(shaped_plan());
}

fn scene_shaped_top(s: &mut State) {
    scene_shaped(s);
    s.camera(Preset::Top);
}

fn scene_shaped_rotated(s: &mut State) {
    scene_shaped(s);
    for b in s.ed.plan.bins.clone().iter().filter(|b| b.is_shaped()) {
        s.selected = Some(b.id);
        s.rotate_selected();
    }
    s.camera(Preset::Top);
}

fn scene_editor_shaped(s: &mut State) {
    scene_shaped(s);
    let id = s.plan().bins.iter().find(|b| b.w == 3 && b.d == 2 && b.off.len() == 2 && b.z == 0).map(|b| b.id);
    if let Some(id) = id {
        s.edit_bin(id);
    }
}

fn scene_editor_shaped_3d(s: &mut State) {
    scene_editor_shaped(s);
    s.bin_view(false);
}

fn scene_editor_paint(s: &mut State) {
    scene_shaped(s);
    let id = s.plan().bins.iter().find(|b| b.w == 3 && b.d == 2 && b.off == [[1, 1]] && b.z == 0).map(|b| b.id);
    if let Some(id) = id {
        s.edit_bin(id);
        s.tool = Tool::Paint;
    }
}

/// A 2 × 2 bin with a crossing, a T and walls meeting the outer walls, open in the bin editor in 3D,
/// its inside corners filleted `fillet` mm.
fn scene_fillets(s: &mut State, fillet: f64) {
    let mut p = Plan::new(Drawer { width: 260.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = p.add(1, 1, 2, 2, 5, 2);
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    p.edit_inside(id, |i, fp| {
        let _ = i.add(fp, line(Axis::X, 42.0, 0.0, fp[0]));
        let _ = i.add(fp, line(Axis::Y, 42.0, 0.0, fp[1]));
        let _ = i.add(fp, line(Axis::Y, 21.0, 42.0, fp[1]));
    });
    let l = p.add_shaped(4, 0, 2, 2, &[[1, 1]], 4, 4);
    p.edit_inside(l, |i, fp| {
        let _ = i.add(fp, line(Axis::Y, 21.0, 0.0, fp[1]));
    });
    p.print.fillet = fillet;
    *s = State::new(p);
    s.edit_bin(id);
    s.bin_view(false);
}

/// A 2 × 2 × 5 bin with walls meeting in an L (front-left compartment), a T and a wall standing
/// free, its inside corners filleted `fillet` mm: the L's outside and the free wall's ends rounded.
fn scene_rounded_walls(s: &mut State, fillet: f64) {
    let mut p = Plan::new(Drawer { width: 260.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = p.add(1, 1, 2, 2, 5, 2);
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    p.edit_inside(id, |i, fp| {
        let _ = i.add(fp, line(Axis::X, 42.0, 0.0, 42.0));
        let _ = i.add(fp, line(Axis::Y, 42.0, 0.0, 42.0));
        let _ = i.add(fp, line(Axis::Y, 21.0, 42.0, fp[1]));
        let _ = i.add(fp, line(Axis::X, 21.0, 52.0, 74.0));
    });
    p.print.fillet = fillet;
    *s = State::new(p);
    s.edit_bin(id);
    s.bin_view(false);
}

/// The demo's corner bin with floating edges, seen low from its back-right corner: the corners
/// its cove and chamfer make with the standing sides rounded up the undersides.
fn scene_rounded_floating(s: &mut State) {
    scene_edges(s);
    scene_editor_extended(s);
    s.bin_view(false);
    let mut cam = s.cam;
    cam.yaw = 2.35;
    cam.pitch = MIN_PITCH;
    cam.dist *= 0.75;
    s.fly_to(cam);
}

fn scene_open_link(s: &mut State) {
    let link = share_link(gridplanner_core::WEB_URL, &shaped_plan());
    s.link = Some(TextEdit::new(link));
    s.status = None;
}

fn scene_long_link(s: &mut State) {
    s.status = Some(copied_status(LONG_LINK + 1234));
}

fn scene_inches(s: &mut State) {
    s.set_drawer(|d| d.units = Units::Inch);
}

fn on_key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    // The palette's own keys, while its field has focus.
    if s.overlay == Overlay::Palette {
        let n = commands::palette_items(s, &s.palette.text).len();
        match e.key {
            Key::Down => s.palette_sel = (s.palette_sel + 1).min(n.saturating_sub(1)),
            Key::Up => s.palette_sel = s.palette_sel.saturating_sub(1),
            Key::Enter => s.run_palette(tx),
            Key::Escape => s.overlay = Overlay::None,
            _ => return false,
        }
        s.bump();
        return true;
    }
    if tx.text_focused() {
        if e.key == Key::Escape && s.renaming.is_some() {
            s.renaming = None;
            s.bump();
            return true;
        }
        if e.key == Key::Escape && (s.overlay != Overlay::None || s.link.is_some()) {
            s.overlay = Overlay::None;
            s.link = None;
            s.bump();
            return true;
        }
        // Done typing a label; the next Esc leaves the editor.
        if e.key == Key::Escape && s.picked_tab().is_some() {
            tx.blur();
            return true;
        }
        return false;
    }
    if let Some(cmd) = commands::Cmd::for_key(e) {
        if cmd == commands::Cmd::Palette {
            cmd.run(s, tx);
            tx.focus("palette-input", false);
        } else {
            cmd.run(s, tx);
        }
        return true;
    }
    if e.key == Key::Escape && (s.overlay != Overlay::None || s.link.is_some()) {
        s.overlay = Overlay::None;
        s.link = None;
        s.bump();
        return true;
    }
    if !(e.mods.cmd || e.mods.ctrl) && nudge_key(s, e) {
        return true;
    }
    if !(e.mods.cmd || e.mods.ctrl || e.mods.alt) && camera_key(s, e) {
        return true;
    }
    let text = match &e.key {
        Key::Text(t) => t.to_lowercase(),
        _ => String::new(),
    };
    let plain = !(e.mods.cmd || e.mods.ctrl || e.mods.alt);
    if plain && text == "r" && s.selected.is_some() && s.editing.is_none() {
        s.rotate_selected();
        return true;
    }
    if plain && text == "r" && s.picked_tab().is_some() {
        s.turn_label();
        return true;
    }
    if plain && text == "?" {
        s.toggle(Overlay::Shortcuts);
        return true;
    }
    match e.key {
        Key::Enter if s.editing.is_none() && s.selected.is_some() => {
            commands::Cmd::EditInside.run(s, tx);
            true
        }
        Key::Enter if s.picked_tab().is_some() => {
            s.type_label(tx);
            true
        }
        Key::Backspace | Key::Delete if s.editing.is_some() && s.item.is_some() => {
            s.delete_item();
            true
        }
        Key::Backspace | Key::Delete if s.selected.is_some() => {
            s.delete_selected();
            true
        }
        Key::Escape if s.editing.is_some() => {
            s.stop_editing();
            true
        }
        Key::Escape if s.selected.is_some() => {
            s.selected = None;
            s.bump();
            true
        }
        _ => false,
    }
}

/// With a tab or scoop picked in the bin editor, the arrow that points along its wall on screen
/// slides it 1 mm (⇧: 5 mm) that way, and with ⌥ moves its far end to resize it. An end on a
/// corner steps off past the 5 mm margin, and one coming within it lands on the corner. Held keys
/// undo as one step. Other arrows pan as usual.
fn nudge_key(s: &mut State, e: &KeyEvent) -> bool {
    let (Some(id), Some((kind, i))) = (s.editing, s.item) else { return false };
    let (x, y) = match e.key {
        Key::Left => (-1.0, 0.0),
        Key::Right => (1.0, 0.0),
        Key::Up => (0.0, 1.0),
        Key::Down => (0.0, -1.0),
        _ => return false,
    };
    let Some(b) = s.plan().bin(id) else { return false };
    let Some(it) = b.inside.items(kind).get(i).copied() else { return false };
    // On the ground, in drawer terms: world x is the drawer's x, world -z its depth.
    let (right, up) = s.cam.screen_axes();
    let k = right * x + up * y;
    let k = Vec3::new(k.x, 0.0, -k.z);
    if k.length() < 1e-3 {
        return false;
    }
    let along = if it.facing.axis() == Axis::X { k.x } else { k.z } / k.length();
    if along.abs() < 0.5 {
        return false;
    }
    let by = if e.mods.shift { 5.0 } else { 1.0 } * along.signum() as f64;
    let fp = s.plan().footprint(b);
    let Some(next) = b.inside.nudged(&fp, kind, i, by, e.mods.alt) else {
        s.status = Some(format!("The {} can't go further that way", kind.name()));
        s.bump();
        return true;
    };
    let mut result = Ok(());
    s.ed.edit_coalesced("nudge-item", |p| {
        p.edit_inside(id, |inside, fp| result = inside.set_item(fp, kind, i, next));
    });
    s.status = result.err().map(|e| e.message().to_string());
    s.bump();
    true
}

/// The camera keys: arrows or WASD pan (Shift for bigger steps), + and − zoom, F frames the
/// selection or the drawer, 0 or Home resets the view.
fn camera_key(s: &mut State, e: &KeyEvent) -> bool {
    let step = if e.mods.shift { 0.25 } else { 0.08 };
    let text = match &e.key {
        Key::Text(t) => t.to_lowercase(),
        _ => String::new(),
    };
    let nudge = |s: &mut State, right: f32, up: f32| s.glide_to(s.clamped(s.cam.panned(right, up)));
    let zoom = |s: &mut State, k: f32| s.glide_to(s.clamped(Camera { dist: s.cam.dist * k, ..s.cam }));
    match (&e.key, text.as_str()) {
        (Key::Left, _) | (_, "a") => nudge(s, -step, 0.0),
        (Key::Right, _) | (_, "d") => nudge(s, step, 0.0),
        (Key::Up, _) | (_, "w") => nudge(s, 0.0, step),
        (Key::Down, _) | (_, "s") => nudge(s, 0.0, -step),
        (_, "+" | "=") => zoom(s, 0.8),
        (_, "-" | "_") => zoom(s, 1.25),
        (_, "f") => s.frame(),
        (Key::Home, _) | (_, "0") => s.reset_view(),
        _ => return false,
    }
    true
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let sheet = theme::current().scene.sheet[1];
    let viewport_rect = cx.layout_with("viewport", |r| r);
    let window = cx.window_size();
    let title_block = cx.layout_with("title-block", |r| r);
    let mut root =
        el().key("root").w_full().h_full().fill(theme::from_srgb(sheet)).child(input::viewport(s, viewport_rect));
    for e in panels::floating(s, viewport_rect, window, title_block) {
        root = root.child(e);
    }
    root.child(panels::titlebar(s, cx.titlebar_inset()))
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let spec = AppSpec::<State> {
        scenes: &[
            ("default", |_| {}),
            ("selected", scene_selected),
            ("selected-plain", scene_selected_plain),
            ("selected-white", scene_selected_white),
            ("selected-stacked", scene_selected_stacked),
            ("selected-extended", scene_selected_extended),
            ("selected-shaped", scene_selected_shaped),
            ("selected-tab", scene_selected_tab),
            ("selected-bad", scene_selected_bad),
            ("bin-hover", scene_bin_hover),
            ("pocket-hover", scene_pocket_hover),
            ("issues", scene_issues),
            ("top", scene_top),
            ("side", scene_side),
            ("empty", scene_empty),
            ("inches", scene_inches),
            ("editor", scene_editor),
            ("editor-3d", scene_editor_3d),
            ("inside", scene_inside),
            ("padding", scene_padding),
            ("extended", scene_extended),
            ("editor-extended", scene_editor_extended),
            ("editor-extended-3d", scene_editor_extended_3d),
            ("edges", scene_edges),
            ("editor-edges", scene_editor_edges),
            ("editor-edges-side", scene_editor_edges_side),
            ("editor-edges-supports", scene_editor_edges_supports),
            ("resize-hover", scene_resize_hover),
            ("shaped", scene_shaped),
            ("shaped-top", scene_shaped_top),
            ("shaped-rotated", scene_shaped_rotated),
            ("editor-shaped", scene_editor_shaped),
            ("editor-shaped-3d", scene_editor_shaped_3d),
            ("editor-paint", scene_editor_paint),
            ("fillets", |s| scene_fillets(s, gridplanner_core::Print::FILLET)),
            ("fillets-square", |s| scene_fillets(s, 0.0)),
            ("fillets-floating", |s| {
                scene_edges(s);
                let id = s.ed.plan.bins.last().map(|b| b.id).unwrap_or(0);
                s.ed.plan.edit_inside(id, |i, fp| {
                    let _ = i.add(fp, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: fp[0] });
                    let _ = i.add(fp, Divider { axis: Axis::Y, at: 21.0, from: 0.0, to: fp[1] });
                });
                scene_editor_extended(s);
                s.bin_view(false);
            }),
            ("rounded-walls", |s| scene_rounded_walls(s, gridplanner_core::Print::FILLET)),
            ("rounded-walls-square", |s| scene_rounded_walls(s, 0.0)),
            ("rounded-floating", scene_rounded_floating),
            ("fillets-shaped", |s| {
                scene_fillets(s, gridplanner_core::Print::FILLET);
                s.edit_bin(2);
                s.bin_view(false);
            }),
            ("editor-tabs", scene_editor_tabs),
            ("editor-tabs-3d", scene_editor_tabs_3d),
            ("editor-labels", scene_editor_labels),
            ("editor-labels-3d", scene_editor_labels_3d),
            ("editor-label-colours", scene_editor_label_colours),
            ("label-colours", |s| {
                scene_editor_label_colours(s);
                s.stop_editing();
            }),
            ("editor-label-close", scene_editor_label_close),
            ("editor-turned", scene_editor_turned),
            ("editor-turned-3d", scene_editor_turned_3d),
            ("editor-turned-long", scene_editor_turned_long),
            ("editor-label-long", scene_editor_label_long),
            ("labels", scene_labels),
            ("labels-top", scene_labels_top),
            ("editor-scoops", scene_editor_scoops),
            ("divider-scoops", scene_divider_scoops),
            ("divider-scoops-3d", scene_divider_scoops_3d),
            ("divider-scoops-hover", scene_divider_scoops_hover),
            ("divider-scoops-picked", scene_divider_scoops_picked),
            ("editor-overlap", scene_editor_overlap),
            ("editor-overlap-3d", scene_editor_overlap_3d),
            ("shelf", scene_shelf),
            ("shelf-scoop", scene_shelf_scoop),
            ("shelf-step", scene_shelf_step),
            ("shelf-floor", scene_shelf_floor),
            ("pocket", scene_pocket),
            ("editor-pocket", scene_editor_pocket),
            ("editor-pocket-3d", scene_editor_pocket_3d),
            ("editor-pocket-bad", scene_editor_pocket_bad),
            ("editor-pliers", scene_editor_pliers),
            ("editor-colours", scene_editor_colours),
            ("colours", scene_colours),
            ("export-colours", |s| {
                scene_colours(s);
                s.overlay = Overlay::Export;
            }),
            ("editor-hover-bad", scene_editor_hover_bad),
            ("kit-mini", scene_kit_mini),
            ("kit-custom", scene_kit_custom),
            ("open-link", scene_open_link),
            ("long-link", scene_long_link),
            ("setup", |s| s.overlay = Overlay::Setup),
            ("setup-advanced", |s| {
                s.overlay = Overlay::Setup;
                s.advanced = true;
                s.printer_open = true;
            }),
            ("menu", |s| s.overlay = Overlay::Menu),
            ("palette", |s| {
                scene_selected(s);
                s.open_palette();
                s.palette = TextEdit::new("2x".to_string());
            }),
            ("context", |s| {
                scene_selected(s);
                s.overlay = Overlay::Context { id: 3, x: 640.0, y: 420.0 };
            }),
            ("export", |s| s.overlay = Overlay::Export),
            ("shortcuts", |s| s.overlay = Overlay::Shortcuts),
            ("projects", |s| {
                s.attach_projects(projects::demo_library(projects::now_ms()));
                s.overlay = Overlay::Projects;
            }),
            ("projects-rename", |s| {
                s.attach_projects(projects::demo_library(projects::now_ms()));
                let id = s.projects.as_ref().and_then(|p| p.lib.recent().get(1).map(|m| m.id.clone()));
                s.start_rename(id.as_deref());
            }),
            ("projects-deleted", |s| {
                s.attach_projects(projects::demo_library(projects::now_ms()));
                s.overlay = Overlay::Projects;
                let id = s.projects.as_ref().and_then(|p| p.lib.recent().get(2).map(|m| m.id.clone()));
                if let Some(id) = id {
                    s.delete_project(&id);
                }
            }),
            ("projects-new", |s| {
                s.attach_projects(projects::demo_library(projects::now_ms()));
                s.new_project();
            }),
            ("toast", |s| s.status = Some("Duplicated Bin 3 as Bin 10".into())),
            ("toast-selected", |s| {
                scene_selected(s);
                s.status = Some("Added a label tab to Bin 3; Edit inside to move it".into());
            }),
            ("toast-editor", |s| {
                scene_editor(s);
                s.status = Some("No room for a scoop: There isn't room in front of that wall.".into());
            }),
            ("export-slicer", |s| scene_slicers(s, false)),
            ("export-slicer-menu", |s| scene_slicers(s, true)),
            ("toast-export", |s| {
                s.overlay = Overlay::Export;
                s.status = Some("Exported the kit to gridplanner-kit.zip".into());
            }),
            ("checks", |s| {
                scene_issues(s);
                s.overlay = Overlay::Checks;
            }),
        ],
        setup: Some(|s: &mut State, waker| s.estimate.set_waker(waker)),
        poll: Some(|s: &mut State, clock, tx: &mut Tx| {
            let plan = s.ed.plan.clone();
            let toast = toast_timer(s, clock, tx);
            s.estimate.poll(&plan) | toast | take_slicers(s)
        }),
        ..AppSpec::new("GridPlanner", (1280.0, 800.0), State::default, view)
    };
    // macOS: the window buttons sit in the toolbar, centred on its 48 pt height; the toolbar
    // leaves room for them and drags the window.
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 17.0)), drag_regions: true };
    let mut app = App::new(spec).chrome(chrome).on_key_capture(on_key).compositor(view3d::View3d::default()).dev_state(
        |s| session_to_json(&persist::session(s)).into_bytes(),
        |s, bytes| {
            if let Some(session) = String::from_utf8(bytes).ok().and_then(|j| session_from_json(&j).ok()) {
                persist::restore(s, session);
            }
        },
    );
    #[cfg(target_arch = "wasm32")]
    {
        app = web::install(app);
    }
    if !IN_WINDOW_MENU {
        app = commands::native_menus(app);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !rune::is_headless() {
        slicer::start_detecting();
    }
    // The Dock's icon on macOS (Apple's icon grid, with its margin and shadow) and the windows'
    // and taskbar's elsewhere, for runs outside a bundle; a bundle also carries GridPlanner.icns.
    #[cfg(target_os = "macos")]
    let icon: &[u8] = include_bytes!("../icons/dock.png");
    #[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
    let icon: &[u8] = include_bytes!("../icons/window.png");
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = rune::set_app_icon(icon) {
        eprintln!("gridplanner: couldn't set the app icon: {e}");
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = persist::library_dir().filter(|_| !rune::is_headless()) {
        app = app
            .init(move || persist::initial(dir))
            .on_frame_drawn(|rt| {
                if let Some(a) = &rt.state.autosave {
                    a.notice(&rt.state)
                }
            })
            .on_quit(|s, _| {
                if let Some(a) = &s.autosave {
                    a.flush(s)
                }
            });
    }
    app.run();
}

/// Takes the slicers found in the background, and the one picked last; true when they landed.
fn take_slicers(s: &mut State) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if s.slicers.is_none()
        && let Some(found) = slicer::detected()
    {
        s.slicers = Some(found.to_vec());
        if s.last_slicer.is_none() {
            s.last_slicer = persist::library_dir().and_then(|d| slicer::load_last(&d));
        }
        return true;
    }
    let _ = s;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_share_link_opens_as_one_undoable_step() {
        let mut s = State { selected: Some(3), ..State::default() };
        let shared = shaped_plan();
        s.link = Some(TextEdit::new(format!("  {}\n", share_link(gridplanner_core::WEB_URL, &shared))));
        s.open_link_field();
        assert_eq!(s.plan(), &shared);
        assert!(s.link.is_none() && s.selected.is_none());
        s.undo();
        assert_eq!(s.plan(), &sample_plan(), "undo brings back the plan that was open");

        s.link = Some(TextEdit::new("https://paul-sachs.github.io/gridplanner/#plan=1.AAAA"));
        s.open_link_field();
        assert_eq!(s.plan(), &sample_plan());
        assert!(s.link.is_some(), "the field stays open to fix the link");
        assert!(s.status.as_deref().is_some_and(|m| m.contains("damaged")), "{:?}", s.status);
    }

    #[test]
    fn long_share_links_get_a_warning() {
        assert_eq!(copied_status(700), "Copied a share link (700 characters)");
        assert!(copied_status(LONG_LINK + 1).contains("Export Plan File…"));
    }
}
