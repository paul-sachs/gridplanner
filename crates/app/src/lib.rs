//! GridPlanner: plan a Gridfinity drawer in 3D and export a printable kit.

mod input;
mod panels;
mod view3d;

use gridplanner_core::{BIN_REST_Z, Bin, Drawer, Editor, LIP, PITCH, Pad, Plan, Printer, UNIT, Units};
use gridplanner_render3d::{Camera, Preset, Vec3};
use rune::tok;
use rune::{App, AppSpec, Cx, El, Key, KeyEvent, TextEdit, Tx, col, row};

pub const SLOT: u32 = 7;

/// Bin colours (linear RGB), indexed by `Bin::color`.
pub const COLORS: [[f32; 3]; 8] = [
    [0.93, 0.50, 0.14],
    [0.18, 0.52, 0.90],
    [0.30, 0.74, 0.36],
    [0.62, 0.40, 0.86],
    [0.16, 0.70, 0.70],
    [0.92, 0.78, 0.20],
    [0.90, 0.42, 0.60],
    [0.50, 0.56, 0.64],
];

/// Bin presets in the palette: (w, d, h).
pub const PRESETS: [(i32, i32, u32); 8] =
    [(1, 1, 3), (2, 1, 3), (2, 2, 3), (3, 1, 3), (1, 1, 6), (2, 1, 6), (2, 2, 6), (3, 2, 2)];

/// What a pointer drag in the viewport (or from the palette) is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Idle,
    Orbit { yaw: f32, pitch: f32, moved: bool },
    Move { id: u32, plane_y: f32, grab: [f32; 2], cell: (i32, i32) },
    New { id: Option<u32>, w: i32, d: i32, h: u32, moved: bool },
}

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
    pub fields: [TextEdit; 10],
    pub bad_fields: [bool; 10],
    pub status: Option<String>,
    pub next_color: u8,
    /// Bumped on every change the 3D view must repaint for.
    pub epoch: u32,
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
            fields,
            bad_fields: [false; 10],
            status: None,
            next_color: 0,
            epoch: 0,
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

    fn after_history(&mut self) {
        if self.selected.is_some_and(|id| self.ed.plan.bin(id).is_none()) {
            self.selected = None;
        }
        self.sync_fields();
        self.bump();
    }

    /// Adds a bin from the palette at the first free floor spot (or on top at the origin).
    pub fn add_preset(&mut self, w: i32, d: i32, h: u32) {
        let color = self.take_color();
        let (x, y) = self.ed.plan.free_spot(w, d).unwrap_or((0, 0));
        let mut id = 0;
        self.ed.edit(|p| id = p.add(x, y, w, d, h, color));
        self.selected = Some(id);
        self.bump();
    }

    pub fn take_color(&mut self) -> u8 {
        let c = self.next_color % COLORS.len() as u8;
        self.next_color = self.next_color.wrapping_add(1);
        c
    }

    pub fn delete_selected(&mut self) {
        if let Some(id) = self.selected.take() {
            self.ed.edit(|p| p.remove(id));
            self.bump();
        }
    }

    pub fn resize_selected(&mut self, dw: i32, dd: i32, dh: i32) {
        let Some(b) = self.selected.and_then(|id| self.ed.plan.bin(id)).cloned() else { return };
        let h = (b.h as i32 + dh).clamp(1, 30) as u32;
        self.ed.edit(|p| p.resize(b.id, b.w + dw, b.d + dd, h));
        self.bump();
    }

    pub fn camera(&mut self, preset: Preset) {
        self.cam = Camera::framing(preset, drawer_size(&self.ed.plan.drawer));
        self.bump();
    }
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

/// World-space box of a bin, lip included.
pub fn bin_box(plan: &Plan, b: &Bin) -> (Vec3, Vec3) {
    let g = plan.grid();
    let lo = Vec3::new(
        (g.grid[0] + b.x as f64 * PITCH + 0.25) as f32,
        (BIN_REST_Z + b.z as f64 * UNIT) as f32,
        (g.grid[1] + b.y as f64 * PITCH + 0.25) as f32,
    );
    let size = Vec3::new(
        (b.w as f64 * PITCH - 0.5) as f32,
        (b.h as f64 * UNIT + LIP) as f32,
        (b.d as f64 * PITCH - 0.5) as f32,
    );
    (lo, lo + size)
}

/// A picking ray through a viewport point, in drawer space (world z mirrored to depth).
pub fn ray(s: &State, x: f32, y: f32, w: f32, h: f32) -> (Vec3, Vec3) {
    let (mut o, mut d) = s.cam.ray(x, y, w, h);
    o.z = -o.z;
    d.z = -d.z;
    (o, d)
}

/// The nearest bin under a viewport point (ignoring `except`), and where the ray meets it.
pub fn pick(s: &State, x: f32, y: f32, w: f32, h: f32, except: Option<u32>) -> Option<(u32, Vec3)> {
    let (o, d) = ray(s, x, y, w, h);
    let plan = s.plan();
    plan.bins
        .iter()
        .filter(|b| Some(b.id) != except)
        .filter_map(|b| {
            let (lo, hi) = bin_box(plan, b);
            gridplanner_render3d::ray_box(o, d, lo, hi).map(|t| (t, b.id))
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
        printer: Printer::BambuLarge,
        units: Units::Mm,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    });
    p.add(0, 0, 2, 1, 3, 0);
    p.add(2, 0, 1, 1, 3, 1);
    p.add(0, 0, 3, 1, 2, 2);
    p.add(4, 0, 1, 2, 4, 3);
    p.add(6, 4, 2, 2, 6, 4);
    p.add(0, 3, 2, 2, 3, 5);
    p.add(2, 3, 1, 1, 6, 6);
    p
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

fn scene_top(s: &mut State) {
    s.camera(Preset::Top);
}

fn scene_side(s: &mut State) {
    s.camera(Preset::Side);
}

fn scene_empty(s: &mut State) {
    *s = State::new(Plan::new(Drawer { width: 520.0, depth: 400.0, height: 60.0, ..Drawer::default() }));
}

fn scene_inches(s: &mut State) {
    s.set_drawer(|d| d.units = Units::Inch);
}

fn on_key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.text_focused() {
        return false;
    }
    if e.is_command('z') {
        if e.mods.shift {
            s.redo()
        } else {
            s.undo()
        }
        return true;
    }
    if e.is_command('y') {
        s.redo();
        return true;
    }
    match e.key {
        Key::Backspace | Key::Delete if s.selected.is_some() => {
            s.delete_selected();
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

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let viewport_rect = cx.layout_with("viewport", |r| r);
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(panels::left(s, viewport_rect))
        .child(input::viewport(s))
        .child(panels::right(s));
    col().w_full().h_full().fill(t.bg).child(panels::toolbar(s)).child(body)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let spec = AppSpec::<State> {
        scenes: &[
            ("default", |_| {}),
            ("selected", scene_selected),
            ("issues", scene_issues),
            ("top", scene_top),
            ("side", scene_side),
            ("empty", scene_empty),
            ("inches", scene_inches),
        ],
        ..AppSpec::new("GridPlanner", (1280.0, 800.0), State::default, view)
    };
    App::new(spec).on_key_capture(on_key).compositor(view3d::View3d::default()).run();
}
