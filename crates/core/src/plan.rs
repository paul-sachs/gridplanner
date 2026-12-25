use serde::{Deserialize, Serialize};

use crate::edge::{self, EdgeProfile};
use crate::shape::{self, Footprint, ShapeError};
use crate::{
    BIN_REST_Z, Colours, Drawer, FINGER_EXTRA, GridLayout, INSIDE_DROP, INSIDE_MIN_UNITS, Inside, LIP, PITCH,
    POCKET_DEPTH_MIN, POCKET_FLOOR, POCKET_WALL, Pocket, Print, UNIT,
};

fn no_ext(e: &[bool; 4]) -> bool {
    !e.iter().any(|v| *v)
}

/// A footprint on the extended grid: [x0, y0, x1, y1], end exclusive. Cell -1 is the partial cell
/// in the left (front) padding and cell `cols` (`rows`) the one in the right (back) padding.
pub type Span = [i32; 4];

/// A bin sitting in the drawer: a box of whole cells, maybe with some turned off (a shaped bin).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bin {
    pub id: u32,
    /// Grid cell of the bin's front-left corner.
    pub x: i32,
    pub y: i32,
    /// Footprint in cells.
    pub w: i32,
    pub d: i32,
    /// Height in 7 mm units, without the stacking lip.
    pub h: u32,
    /// The level its bottom rests at, in units above the baseplate (set by gravity).
    pub z: u32,
    /// Index into the app's colour palette.
    #[serde(default)]
    pub color: u8,
    /// Sides (left, front, right, back) where the bin grows past its whole cells into the partial
    /// cell of the padding beside it, by that padding's exact width (KrissGrab's spacerless
    /// extensions). Only a side touching the grid's edge can extend.
    #[serde(default, skip_serializing_if = "no_ext")]
    pub ext: [bool; 4],
    /// How each side's extension meets the frame (plan format 6; absent in older plans and when
    /// every side is straight): straight down into the partial cell, or floating over it with a
    /// chamfered, coved or stepped underside. A side that isn't extended keeps its profile, unused,
    /// so pulling a bin in and out again doesn't lose it.
    #[serde(default, skip_serializing_if = "edge::all_straight")]
    pub edges: [EdgeProfile; 4],
    /// Cells of its box that are turned off, [column, row] from (x, y), sorted (plan format 4;
    /// absent in older plans and for rectangular bins). The rest stay one piece with no holes. A
    /// side's extension grows only the cells along that side that are on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<[i32; 2]>,
    /// Dividers, label tabs and scoops (plan format 2; absent in older plans), in mm from the
    /// front-left corner of the bin's whole footprint, extensions included.
    #[serde(default)]
    pub inside: Inside,
    /// What of it prints in another filament than its body (plan format 12; absent in older plans
    /// and for bins of one colour).
    #[serde(default, skip_serializing_if = "Colours::is_plain")]
    pub colours: Colours,
}

impl Bin {
    /// The level a bin stacked on this one rests at: Gridfinity feet nest into the lip.
    pub fn top(&self) -> u32 {
        self.z + self.h
    }

    /// The box of cells it covers on the extended grid, partial cells included (a shaped bin
    /// covers only some of them: see `has`).
    pub fn cells(&self) -> Span {
        let e = self.ext.map(i32::from);
        [self.x - e[0], self.y - e[1], self.x + self.w + e[2], self.y + self.d + e[3]]
    }

    /// Whether a cell of the extended grid is part of the bin. A partial cell is when the whole
    /// cell beside it is.
    pub fn has(&self, x: i32, y: i32) -> bool {
        let s = self.cells();
        if x < s[0] || x >= s[2] || y < s[1] || y >= s[3] {
            return false;
        }
        let i = (x - self.x).clamp(0, self.w - 1);
        let j = (y - self.y).clamp(0, self.d - 1);
        !self.off.contains(&[i, j])
    }

    /// Every cell of the extended grid it covers, row by row.
    pub fn cell_list(&self) -> Vec<(i32, i32)> {
        let s = self.cells();
        (s[1]..s[3]).flat_map(|y| (s[0]..s[2]).map(move |x| (x, y))).filter(|&(x, y)| self.has(x, y)).collect()
    }

    /// Whether it covers any cell of a span.
    pub fn overlaps(&self, s: Span) -> bool {
        let o = self.cells();
        let (x0, y0, x1, y1) = (o[0].max(s[0]), o[1].max(s[1]), o[2].min(s[2]), o[3].min(s[3]));
        (y0..y1).any(|y| (x0..x1).any(|x| self.has(x, y)))
    }

    /// Whether two bins share a cell.
    pub fn meets(&self, other: &Bin) -> bool {
        other.overlaps(self.cells()) && self.cell_list().iter().any(|&(x, y)| other.has(x, y))
    }

    /// Whether some cells of its box are turned off.
    pub fn is_shaped(&self) -> bool {
        !self.off.is_empty()
    }

    /// Keeps the off cells inside the box; if they no longer leave one tight, whole piece (a
    /// resize cut through the shape), the bin goes back to a rectangle.
    fn fit_off(&mut self) {
        shape::tidy(self.w, self.d, &mut self.off);
        if shape::check(self.w, self.d, &self.off).is_err() || !shape::is_tight(self.w, self.d, &self.off) {
            self.off.clear();
        }
    }

    /// The profile of each side that is extended and floating, else None.
    pub fn floating(&self) -> [Option<EdgeProfile>; 4] {
        std::array::from_fn(|k| (self.ext[k] && self.edges[k].is_floating()).then_some(self.edges[k]))
    }

    /// Whether a cell of the extended grid is a partial cell under a floating side: it hangs
    /// over whatever is there instead of standing on it.
    pub fn floats_over(&self, x: i32, y: i32) -> bool {
        let f = self.floating();
        (f[0].is_some() && x < self.x)
            || (f[1].is_some() && y < self.y)
            || (f[2].is_some() && x >= self.x + self.w)
            || (f[3].is_some() && y >= self.y + self.d)
    }

    /// Whether the bin is tall enough for its dividers, tabs and scoops to be built.
    pub fn has_room_inside(&self) -> bool {
        self.h >= INSIDE_MIN_UNITS
    }

    /// Its colours as built: only those of what it has, and only where they aren't the body's.
    pub fn colours_built(&self) -> Colours {
        let pockets = self.has_room_inside() && !self.inside.pockets.is_empty();
        // (A bin filled round its pockets has no tabs.)
        let texts = self.has_room_inside() && !pockets && self.inside.tabs.iter().any(|t| !t.text.is_empty());
        let Colours { rim, pocket, text } = self.colours;
        Colours {
            rim: rim.filter(|r| r.filament > 1),
            pocket: pocket.filter(|l| pockets && l.filament > 1),
            text: text.filter(|f| texts && *f > 1),
        }
    }

    /// Its corner on the extended grid as a drag sees it: a bin extended into the left (front)
    /// partial cell sits at -1, one extended into the right (back) one a cell further than its
    /// whole cells, as if each partial cell were a column of its own.
    pub fn corner(&self) -> (i32, i32) {
        let e = self.ext.map(i32::from);
        (self.x - e[0] + e[2], self.y - e[1] + e[3])
    }

    /// Drops extensions on sides that no longer touch the grid's edge beside a partial cell.
    fn drop_stale_ext(&mut self, g: &GridLayout) {
        let at_edge = [self.x == 0, self.y == 0, self.x + self.w == g.cols, self.y + self.d == g.rows];
        for (k, e) in self.ext.iter_mut().enumerate() {
            *e &= at_edge[k] && g.partial(k).is_some();
        }
    }

    /// Takes a new box on the extended grid for a resize, keeping off cells where they are in
    /// the drawer.
    fn reshape(&mut self, s: Span, g: &GridLayout) {
        let (x, y) = (self.x, self.y);
        self.set_cells(s, g);
        let (dx, dy) = (x - self.x, y - self.y);
        for c in &mut self.off {
            *c = [c[0] + dx, c[1] + dy];
        }
        self.fit_off();
    }

    /// Takes a footprint on the extended grid (at least one whole cell each way); its shape
    /// moves with it.
    fn set_cells(&mut self, s: Span, g: &GridLayout) {
        let (x0, x1) = (s[0].max(0), s[2].min(g.cols));
        let (y0, y1) = (s[1].max(0), s[3].min(g.rows));
        (self.x, self.y, self.w, self.d) = (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1));
        self.ext = [s[0] < 0, s[1] < 0, s[2] > g.cols, s[3] > g.rows];
    }
}

/// Something wrong with a bin that the planner flags in red.
#[derive(Clone, Debug, PartialEq)]
pub enum Issue {
    /// Rests on a level the cells under it don't all reach. `under` holds each cell's top
    /// (None for a cell with nothing under it).
    Unsupported { id: u32, z: u32, under: Vec<Option<u32>> },
    /// Its lip rises above the drawer's usable height.
    TooTall { id: u32, top_mm: f64, limit_mm: f64 },
    /// Lies outside the grid, or extends into padding that is no longer there (the drawer
    /// changed under it).
    OutsideGrid { id: u32 },
}

impl Issue {
    pub fn id(&self) -> u32 {
        match *self {
            Issue::Unsupported { id, .. } | Issue::TooTall { id, .. } | Issue::OutsideGrid { id } => id,
        }
    }

    /// One sentence saying what is wrong and how to fix it.
    pub fn message(&self, plan: &Plan) -> String {
        let name = plan.bin(self.id()).map(|b| format!("Bin {} ({})", b.id, plan.label(b))).unwrap_or_default();
        match self {
            Issue::Unsupported { z, under, .. } => {
                let empty = under.iter().any(Option::is_none);
                let mut lower: Vec<u32> = under.iter().flatten().copied().filter(|t| t < z).collect();
                lower.sort_unstable();
                lower.dedup();
                let fix = if empty {
                    "fill the empty cells under it or move it to the floor".to_string()
                } else {
                    let list: Vec<String> = lower.iter().map(|t| format!("{t}u")).collect();
                    format!(
                        "raise the bins under it that stop at {} to {z}u, or swap them for {z}u bins",
                        list.join(" / ")
                    )
                };
                format!("{name} overhangs: part of its footprint isn't held at level {z}u — {fix}.")
            }
            Issue::TooTall { top_mm, limit_mm, .. } => {
                format!(
                    "{name} is too tall: its lip reaches {top_mm:.1} mm, over the drawer's {limit_mm:.1} mm — use a shorter bin or unstack it."
                )
            }
            Issue::OutsideGrid { .. } => format!("{name} no longer fits the drawer — move or resize it."),
        }
    }
}

/// A drawer and the bins in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub drawer: Drawer,
    pub bins: Vec<Bin>,
    pub next_id: u32,
    /// Material, slicer assumptions and export choice (plan format 4; defaults in older plans).
    #[serde(default)]
    pub print: Print,
}

impl Default for Plan {
    fn default() -> Self {
        Plan::new(Drawer::default())
    }
}

impl Plan {
    pub fn new(drawer: Drawer) -> Plan {
        Plan { drawer, bins: Vec::new(), next_id: 1, print: Print::default() }
    }

    pub fn grid(&self) -> GridLayout {
        GridLayout::new(&self.drawer)
    }

    pub fn bin(&self, id: u32) -> Option<&Bin> {
        self.bins.iter().find(|b| b.id == id)
    }

    fn index(&self, id: u32) -> Option<usize> {
        self.bins.iter().position(|b| b.id == id)
    }

    /// Height above the drawer floor of a bin's lip, in mm.
    pub fn top_mm(&self, b: &Bin) -> f64 {
        BIN_REST_Z + b.top() as f64 * UNIT + LIP
    }

    /// The tallest bin height (units) that still fits on the floor.
    pub fn max_units(&self) -> u32 {
        (((self.drawer.usable_height() - BIN_REST_Z - LIP) / UNIT) + 1e-9).floor().max(0.0) as u32
    }

    /// How far a bin reaches past its whole cells on each side (left, front, right, back), in mm:
    /// the partial cell's width where it extends, else 0.
    pub fn ext_mm(&self, b: &Bin) -> [f64; 4] {
        let g = self.grid();
        let pad = g.padding();
        std::array::from_fn(|k| if b.ext[k] { pad[k].max(0.0) } else { 0.0 })
    }

    /// The cells a bin covers, as a drawer-space rectangle [x0, y0, x1, y1] in mm (cell
    /// boundaries, before the bin's 0.25 mm clearance on each side).
    pub fn footprint_mm(&self, b: &Bin) -> [f64; 4] {
        let g = self.grid();
        let s = b.cells();
        // A side extended into padding that has gone flat still ends on its whole cells.
        let line = |axis: usize, l: i32| g.line_mm(axis, l);
        [line(0, s[0]), line(1, s[1]), line(0, s[2]), line(1, s[3])]
    }

    /// The footprint dividers are measured in, [width, depth] mm: whole cells and extensions.
    pub fn inside_span(&self, b: &Bin) -> [f64; 2] {
        let f = self.footprint_mm(b);
        [f[2] - f[0], f[3] - f[1]]
    }

    /// What a bin's insides are laid out in: its box in mm (extensions included) and which of
    /// its cells are on.
    pub fn footprint(&self, b: &Bin) -> Footprint {
        let s = b.cells();
        let g = self.grid();
        let xs: Vec<f64> = (s[0]..=s[2]).map(|l| g.line_mm(0, l)).collect();
        let ys: Vec<f64> = (s[1]..=s[3]).map(|l| g.line_mm(1, l)).collect();
        let on = (s[1]..s[3]).flat_map(|y| (s[0]..s[2]).map(move |x| b.has(x, y))).collect();
        Footprint {
            span: [xs[xs.len() - 1] - xs[0], ys[ys.len() - 1] - ys[0]],
            xs: xs.iter().map(|v| v - xs[0]).collect(),
            ys: ys.iter().map(|v| v - ys[0]).collect(),
            on,
        }
    }

    /// Turns old plans' label and scoop switches into tabs and scoops on the walls they stood on
    /// (see `Inside::migrate`), and a fillet that was turned off (0) into the default one.
    pub(crate) fn migrate(&mut self) {
        if self.print.fillet < Print::FILLETS[0] {
            self.print.fillet = Print::FILLET;
        }
        for i in 0..self.bins.len() {
            let fp = self.footprint(&self.bins[i]);
            self.bins[i].inside.migrate(&fp);
            self.bins[i].colours.tidy();
        }
    }

    /// Edits a bin's insides, given its footprint; returns what `f` returns, or None for no such
    /// bin.
    pub fn edit_inside<R>(&mut self, id: u32, f: impl FnOnce(&mut Inside, &Footprint) -> R) -> Option<R> {
        let i = self.index(id)?;
        let fp = self.footprint(&self.bins[i]);
        Some(f(&mut self.bins[i].inside, &fp))
    }

    /// Adds a tool pocket to a bin, in the middle of its insides (kept clear of its walls), and
    /// returns its index; None without the bin.
    pub fn add_pocket(&mut self, id: u32, mut pocket: Pocket) -> Option<usize> {
        let i = self.index(id)?;
        let span = self.inside_span(&self.bins[i]);
        pocket.pos = [span[0] / 2.0, span[1] / 2.0];
        pocket.keep_in(span);
        let inside = &mut self.bins[i].inside;
        inside.pockets.push(pocket);
        Some(inside.pockets.len() - 1)
    }

    /// The bin a pocket needs: whole cells round it and its finger holes clear of the walls,
    /// turned to lie along the longer side of the drawer's grid if that fits better, and tall
    /// enough for its depth and the finger holes below it. [w, d, units, quarter turns].
    pub fn pocket_bin_size(&self, pocket: &Pocket) -> [u32; 4] {
        let g = self.grid();
        let cells = |p: &Pocket| {
            let mut p = p.clone();
            p.pos = [0.0, 0.0];
            let e = p.extent();
            [0, 1].map(|k| (((e[k + 2] - e[k]) + 2.0 * POCKET_WALL) / PITCH).ceil().max(1.0) as u32)
        };
        let flat = cells(pocket);
        let mut turned = pocket.clone();
        turned.angle += 90.0;
        let up = cells(&turned);
        let fits = |c: [u32; 2]| c[0] as i32 <= g.cols.max(1) && c[1] as i32 <= g.rows.max(1);
        let (c, turns) = if !fits(flat) && fits(up) || (fits(up) && up[0] * up[1] < flat[0] * flat[1]) {
            (up, 1)
        } else {
            (flat, 0)
        };
        let need = pocket.depth.max(POCKET_DEPTH_MIN) + FINGER_EXTRA + POCKET_FLOOR + INSIDE_DROP;
        let units = ((need / UNIT).ceil() as u32).clamp(INSIDE_MIN_UNITS, self.max_units().max(INSIDE_MIN_UNITS));
        [c[0], c[1], units, turns]
    }

    /// What a bin's insides are measured against before a reshape: its extensions and span.
    fn inside_frame(&self, i: usize) -> ([f64; 4], [f64; 2]) {
        (self.ext_mm(&self.bins[i]), self.inside_span(&self.bins[i]))
    }

    /// Keeps a reshaped bin's dividers where they were: when an extension comes or goes they
    /// shift with the footprint's corner, and walls they met follow the bin's outer walls into
    /// (or out of) the partial cell. Then they are fitted to the new span.
    fn refit_inside(&mut self, i: usize, (ext, span): ([f64; 4], [f64; 2])) {
        let now = self.ext_mm(&self.bins[i]);
        if now != ext {
            self.bins[i].inside.shift([now[0] - ext[0], now[1] - ext[1]], span);
        } else if self.inside_span(&self.bins[i]) != span {
            // Tabs and scoops on the far walls follow them.
            self.bins[i].inside.shift_items([0.0, 0.0], span);
        }
        let fp = self.footprint(&self.bins[i]);
        self.bins[i].inside.fit(&fp);
    }

    /// The bin's size, with its shape and any extensions: "2×1×3 +9R +26B", "2×2×3 L".
    pub fn label(&self, b: &Bin) -> String {
        let mut out = format!("{}×{}×{}", b.w, b.d, b.h);
        if let Some(k) = shape::kind(b.w, b.d, &b.off) {
            out.push_str(&format!(" {k}"));
        }
        for (k, mm) in self.ext_mm(b).iter().enumerate() {
            if b.ext[k] {
                out.push_str(&format!(" +{}{}", fmt_mm(*mm), ["L", "F", "R", "B"][k]));
            }
        }
        out
    }

    /// Whether every extended side of a bin touches the grid's edge beside a partial cell.
    fn ext_valid(&self, b: &Bin) -> bool {
        let g = self.grid();
        let at_edge = [b.x == 0, b.y == 0, b.x + b.w == g.cols, b.y + b.d == g.rows];
        (0..4).all(|k| !b.ext[k] || (at_edge[k] && g.partial(k).is_some()))
    }

    /// Clamps a footprint's corner into the grid.
    pub fn clamp(&self, x: i32, y: i32, w: i32, d: i32) -> (i32, i32) {
        let g = self.grid();
        (x.clamp(0, (g.cols - w).max(0)), y.clamp(0, (g.rows - d).max(0)))
    }

    /// The level a footprint comes to rest at: the highest top beneath it, ignoring `except`.
    pub fn rest_level(&self, s: Span, except: Option<u32>) -> u32 {
        self.bins.iter().filter(|b| Some(b.id) != except && b.overlaps(s)).map(Bin::top).max().unwrap_or(0)
    }

    /// The level a bin's own cells come to rest at, ignoring itself.
    fn rest_level_of(&self, b: &Bin) -> u32 {
        self.bins.iter().filter(|o| o.id != b.id && o.meets(b)).map(Bin::top).max().unwrap_or(0)
    }

    /// The top of what is under one cell below `below`, if anything (excluding `except`).
    fn cell_top(&self, x: i32, y: i32, below: u32, except: u32) -> Option<u32> {
        self.bins.iter().filter(|b| b.id != except && b.has(x, y) && b.top() <= below).map(Bin::top).max()
    }

    /// The tops under each cell of a bin's footprint that stands on something, partial cells
    /// included, row by row. Partial cells under a floating side hang over whatever is there, so
    /// they are left out.
    fn under(&self, b: &Bin) -> Vec<Option<u32>> {
        b.cell_list()
            .into_iter()
            .filter(|&(x, y)| !b.floats_over(x, y))
            .map(|(x, y)| self.cell_top(x, y, b.z, b.id))
            .collect()
    }

    /// Whether every cell under the bin is held at exactly its level. Partial cells count like
    /// whole ones: an extended bin stacks only on bins that fill its partial cells at its level,
    /// as its feet there stand on their lips. A floating side's partial cells need nothing under
    /// them.
    pub fn supported(&self, b: &Bin) -> bool {
        b.z == 0 || self.under(b).iter().all(|t| *t == Some(b.z))
    }

    /// Everything wrong with the plan, in bin order.
    pub fn issues(&self) -> Vec<Issue> {
        let g = self.grid();
        let limit = self.drawer.usable_height();
        let mut out = Vec::new();
        for b in &self.bins {
            if b.x < 0 || b.y < 0 || b.x + b.w > g.cols || b.y + b.d > g.rows || !self.ext_valid(b) {
                out.push(Issue::OutsideGrid { id: b.id });
            }
            if !self.supported(b) {
                out.push(Issue::Unsupported { id: b.id, z: b.z, under: self.under(b) });
            }
            let top = self.top_mm(b);
            if top > limit + 1e-9 {
                out.push(Issue::TooTall { id: b.id, top_mm: top, limit_mm: limit });
            }
        }
        out
    }

    /// Drops every bin, lowest first, onto what is beneath it. `held` stays out of the stack.
    pub fn settle(&mut self, held: Option<u32>) {
        let mut order: Vec<usize> = (0..self.bins.len()).filter(|&i| Some(self.bins[i].id) != held).collect();
        order.sort_by_key(|&i| (self.bins[i].z, self.bins[i].id));
        let mut placed: Vec<usize> = Vec::with_capacity(order.len());
        for i in order {
            let b = &self.bins[i];
            let z = placed.iter().map(|&j| &self.bins[j]).filter(|o| o.meets(b)).map(Bin::top).max().unwrap_or(0);
            self.bins[i].z = z;
            placed.push(i);
        }
    }

    /// Adds a bin of whole cells at a cell, clamped into the grid and dropped on whatever is
    /// there. Returns its id.
    pub fn add(&mut self, x: i32, y: i32, w: i32, d: i32, h: u32, color: u8) -> u32 {
        self.add_shaped(x, y, w, d, &[], h, color)
    }

    /// Adds a shaped bin: a `w` × `d` box with the `off` cells turned off (ignored if they don't
    /// leave a valid shape, or the box doesn't fit the grid).
    #[allow(clippy::too_many_arguments)]
    pub fn add_shaped(&mut self, x: i32, y: i32, w: i32, d: i32, off: &[[i32; 2]], h: u32, color: u8) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let g = self.grid();
        let (w, d) = (w.clamp(1, g.cols.max(1)), d.clamp(1, g.rows.max(1)));
        let (x, y) = self.clamp(x, y, w, d);
        let mut b = Bin {
            id,
            x,
            y,
            w,
            d,
            h: h.max(1),
            z: 0,
            color,
            ext: [false; 4],
            edges: Default::default(),
            off: off.to_vec(),
            inside: Inside::default(),
            colours: Colours::default(),
        };
        b.fit_off();
        b.z = self.rest_level_of(&b);
        self.bins.push(b);
        id
    }

    /// A free floor spot for a new footprint, scanning front-left first.
    pub fn free_spot(&self, w: i32, d: i32) -> Option<(i32, i32)> {
        self.free_spot_shaped(w, d, &[])
    }

    /// A free floor spot for a shaped footprint (see `add_shaped`), scanning front-left first.
    pub fn free_spot_shaped(&self, w: i32, d: i32, off: &[[i32; 2]]) -> Option<(i32, i32)> {
        let g = self.grid();
        let probe = |x: i32, y: i32| Bin {
            id: u32::MAX,
            x,
            y,
            w,
            d,
            h: 1,
            z: 0,
            color: 0,
            ext: [false; 4],
            edges: Default::default(),
            off: off.to_vec(),
            inside: Inside::default(),
            colours: Colours::default(),
        };
        (0..=g.rows - d).flat_map(|y| (0..=g.cols - w).map(move |x| (x, y))).find(|&(x, y)| {
            let b = probe(x, y);
            !self.bins.iter().any(|o| o.meets(&b))
        })
    }

    /// Where a bin of `w` × `d` whole cells lands for a corner on the extended grid (see
    /// `Bin::corner`): pushed one cell past the grid's edge, it stays on its whole cells and
    /// extends into the partial cell there; further out it is clamped.
    pub fn snap(&self, cx: i32, cy: i32, w: i32, d: i32) -> Span {
        let g = self.grid();
        let axis = |c: i32, w: i32, a: usize| {
            let n = g.cells(a);
            let w = w.clamp(1, n.max(1));
            let (lo, hi) = (-(g.partial(a).is_some() as i32), n - w + g.partial(a + 2).is_some() as i32);
            let c = c.clamp(lo, hi.max(lo));
            if c < 0 {
                (-1, w)
            } else if c > n - w {
                (n - w, n + 1)
            } else {
                (c, c + w)
            }
        };
        let (x0, x1) = axis(cx, w, 0);
        let (y0, y1) = axis(cy, d, 1);
        [x0, y0, x1, y1]
    }

    /// Lifts `id` out of its stack, lets the rest settle, then drops it with its corner at a
    /// cell of the extended grid (see `snap`).
    pub fn place(&mut self, id: u32, x: i32, y: i32) {
        let Some(i) = self.index(id) else { return };
        let span = self.snap(x, y, self.bins[i].w, self.bins[i].d);
        self.drop_at(i, span);
    }

    fn drop_at(&mut self, i: usize, span: Span) {
        let g = self.grid();
        let before = self.inside_frame(i);
        let id = self.bins[i].id;
        self.settle(Some(id));
        self.bins[i].set_cells(span, &g);
        self.bins[i].z = self.rest_level_of(&self.bins[i]);
        self.refit_inside(i, before);
    }

    /// Changes a bin's size, keeping its corner (clamped into the grid), and resettles.
    /// Extensions stay on the sides that still touch the grid's edge.
    pub fn resize(&mut self, id: u32, w: i32, d: i32, h: u32) {
        let Some(i) = self.index(id) else { return };
        let g = self.grid();
        let before = self.inside_frame(i);
        let (w, d) = (w.clamp(1, g.cols.max(1)), d.clamp(1, g.rows.max(1)));
        let (x, y) = self.clamp(self.bins[i].x, self.bins[i].y, w, d);
        let b = &mut self.bins[i];
        (b.x, b.y, b.w, b.d, b.h) = (x, y, w, d, h.max(1));
        b.fit_off();
        b.drop_stale_ext(&g);
        self.refit_inside(i, before);
        self.settle(None);
    }

    /// Grows (`delta` > 0) or shrinks a bin by one step along an axis (0 = x, 1 = y), the way the
    /// inspector's steppers do: growing takes the next whole cell on the right (back), then the
    /// partial cell there, then cells on the left (front) and its partial cell; shrinking gives
    /// back a partial cell first, then the right (back) whole cell.
    pub fn grow(&mut self, id: u32, axis: usize, delta: i32) {
        let Some(i) = self.index(id) else { return };
        let g = self.grid();
        let (lo, hi) = g.line_range(axis);
        let n = g.cells(axis);
        let mut s = self.bins[i].cells();
        let (a, b) = (axis, axis + 2);
        if delta > 0 {
            if s[b] < hi {
                s[b] += 1;
            } else if s[a] > lo {
                s[a] -= 1;
            }
        } else if delta < 0 {
            if s[b] > n {
                s[b] = n;
            } else if s[a] < 0 {
                s[a] = 0;
            } else if s[b] - s[a] > 1 {
                s[b] -= 1;
            }
        }
        if s != self.bins[i].cells() {
            let before = self.inside_frame(i);
            self.bins[i].reshape(s, &g);
            self.refit_inside(i, before);
            self.settle(None);
        }
    }

    /// Moves one side (0 left, 1 front, 2 right, 3 back) of a bin to a line of the extended grid
    /// (see `GridLayout::line_mm`), keeping at least one whole cell, and resettles: dragging a
    /// side past the grid's last line extends the bin into the partial cell there.
    pub fn set_side(&mut self, id: u32, side: usize, line: i32) {
        let Some(i) = self.index(id) else { return };
        let g = self.grid();
        let axis = side % 2;
        let (lo, hi) = g.line_range(axis);
        let n = g.cells(axis);
        let mut s = self.bins[i].cells();
        if side < 2 {
            let far = s[axis + 2].min(n);
            s[side] = line.clamp(lo, (far - 1).max(lo));
        } else {
            let near = s[axis].max(0);
            s[side] = line.clamp((near + 1).min(hi), hi);
        }
        if s != self.bins[i].cells() {
            let before = self.inside_frame(i);
            self.bins[i].reshape(s, &g);
            self.refit_inside(i, before);
            self.settle(None);
        }
    }

    /// Sets a bin's height in units and resettles.
    pub fn set_height(&mut self, id: u32, h: u32) {
        let Some(i) = self.index(id) else { return };
        if self.bins[i].h != h.max(1) {
            self.bins[i].h = h.max(1);
            self.settle(None);
        }
    }

    pub fn remove(&mut self, id: u32) {
        self.bins.retain(|b| b.id != id);
        self.settle(None);
    }

    /// Changes the drawer and resettles. Bins the smaller grid no longer holds stay where they
    /// are and are flagged, so typing a size digit by digit never scrambles the plan.
    pub fn set_drawer(&mut self, drawer: Drawer) {
        self.drawer = drawer;
        self.settle(None);
    }

    /// Pulls every bin back inside the grid (shrinking any wider than it, and dropping extensions
    /// into padding that is no longer beside it), then resettles.
    pub fn fit_bins(&mut self) {
        let g = self.grid();
        for i in 0..self.bins.len() {
            let before = self.inside_frame(i);
            let b = &mut self.bins[i];
            if g.cols >= 1 {
                b.w = b.w.min(g.cols);
                b.x = b.x.clamp(0, g.cols - b.w);
            }
            if g.rows >= 1 {
                b.d = b.d.min(g.rows);
                b.y = b.y.clamp(0, g.rows - b.d);
            }
            b.fit_off();
            b.drop_stale_ext(&g);
            self.refit_inside(i, before);
        }
        self.settle(None);
    }

    /// Turns a cell of a bin on or off (painting its shape): `x`, `y` on the extended grid, a
    /// partial cell standing for the whole cell beside it. Turning off a whole edge row or column
    /// shrinks the box. Returns whether anything changed, or why it can't.
    pub fn paint(&mut self, id: u32, x: i32, y: i32, on: bool) -> Result<bool, ShapeError> {
        let Some(i) = self.index(id) else { return Ok(false) };
        let b = &self.bins[i];
        let s = b.cells();
        if x < s[0] || x >= s[2] || y < s[1] || y >= s[3] {
            return Err(ShapeError::Outside);
        }
        let c = [(x - b.x).clamp(0, b.w - 1), (y - b.y).clamp(0, b.d - 1)];
        if b.off.contains(&c) != on {
            return Ok(false);
        }
        let mut off = b.off.clone();
        if on {
            off.retain(|o| *o != c);
        } else {
            off.push(c);
        }
        shape::check(b.w, b.d, &off)?;
        let g = self.grid();
        let before = self.inside_frame(i);
        let corner = self.footprint_mm(&self.bins[i]);
        let b = &mut self.bins[i];
        let (cut, size) = shape::trim(b.w, b.d, &mut off);
        let span = [b.x + cut[0], b.y + cut[1], b.x + cut[0] + size[0], b.y + cut[1] + size[1]];
        // Extensions stay on sides still at the grid's edge.
        let ext = b.ext;
        let s = [
            span[0] - (ext[0] && span[0] == 0) as i32,
            span[1] - (ext[1] && span[1] == 0) as i32,
            span[2] + (ext[2] && span[2] == g.cols) as i32,
            span[3] + (ext[3] && span[3] == g.rows) as i32,
        ];
        b.set_cells(s, &g);
        b.off = off;
        b.drop_stale_ext(&g);
        // Dividers stay where they are in the drawer as the box's corner moves in.
        let now = self.footprint_mm(&self.bins[i]);
        let by = [corner[0] - now[0], corner[1] - now[1]];
        if by != [0.0, 0.0] {
            self.bins[i].inside.shift(by, before.1);
        } else if self.inside_span(&self.bins[i]) != before.1 {
            self.bins[i].inside.shift_items(by, before.1);
        }
        let fp = self.footprint(&self.bins[i]);
        self.bins[i].inside.fit(&fp);
        self.settle(None);
        Ok(true)
    }

    /// Sets how one side (0 left, 1 front, 2 right, 3 back) of a bin's extension is shaped,
    /// within the profile's limits. Returns whether anything changed.
    pub fn set_edge(&mut self, id: u32, side: usize, profile: EdgeProfile) -> bool {
        let Some(i) = self.index(id) else { return false };
        if side > 3 {
            return false;
        }
        let profile = profile.clamped();
        let changed = self.bins[i].edges[side] != profile;
        self.bins[i].edges[side] = profile;
        changed
    }

    /// Its floating sides in words: "right cove r6, back chamfer 45°"; empty if none float.
    pub fn edge_summary(&self, b: &Bin) -> String {
        let sides = ["left", "front", "right", "back"];
        let f = b.floating();
        (0..4).filter_map(|k| f[k].map(|p| format!("{} {}", sides[k], p.describe()))).collect::<Vec<_>>().join(", ")
    }

    /// One sentence per floating side of a bin that won't print without supports, saying why and
    /// how to fix it.
    pub fn edge_notes(&self, b: &Bin) -> Vec<String> {
        let ext = self.ext_mm(b);
        let mut out = Vec::new();
        for (k, p) in b.floating().iter().enumerate() {
            let Some(p) = p else { continue };
            let side = ["Left", "Front", "Right", "Back"][k];
            let c = p.check(ext[k], b.h);
            if c.printable() {
                continue;
            }
            let why = if c.shallow {
                format!("a chamfer under {}° needs supports — make it steeper", fmt_mm(edge::PRINTABLE_ANGLE))
            } else if c.capped && !matches!(p, EdgeProfile::Step { .. }) {
                format!(
                    "{} mm of it is flat and needs supports — make the bin {}u or taller",
                    fmt_mm(c.flat_mm),
                    p.units_needed(ext[k])
                )
            } else {
                format!("its {} mm flat underside needs supports — try a chamfer or cove", fmt_mm(c.flat_mm))
            };
            out.push(format!("{side} edge ({}): {why}.", p.describe()));
        }
        out
    }

    /// Turns a bin a quarter clockwise (seen from above) about its middle: its shape, its
    /// extensions (kept where the turned side still meets a partial cell), its dividers, tabs,
    /// scoops and pockets.
    pub fn rotate(&mut self, id: u32) {
        let Some(i) = self.index(id) else { return };
        let g = self.grid();
        let old = self.bins[i].clone();
        let span = self.inside_span(&old);
        let (w, d) = (old.d.min(g.cols.max(1)), old.w.min(g.rows.max(1)));
        if (w, d) != (old.d, old.w) {
            return;
        }
        let cx2 = 2 * old.x + old.w;
        let cy2 = 2 * old.y + old.d;
        let (x, y) = self.clamp((cx2 - w).div_euclid(2), (cy2 - d).div_euclid(2), w, d);
        let e = old.ext;
        // Clockwise: the left side turns to the back, the back to the right, and so on.
        let ext = [e[1], e[2], e[3], e[0]];
        // An extended side that lands a cell short of its edge (rounding about the middle) moves
        // out to it, so a bin in a corner stays there.
        let nudge = |c: i32, n: i32, size: i32, lo: bool, hi: bool| {
            if lo && c == 1 {
                0
            } else if hi && c + size == n - 1 {
                c + 1
            } else {
                c
            }
        };
        let x = nudge(x, g.cols, w, ext[0], ext[2]);
        let y = nudge(y, g.rows, d, ext[1], ext[3]);
        let b = &mut self.bins[i];
        b.off = shape::rotate_cw(old.w, old.d, &old.off);
        (b.x, b.y, b.w, b.d) = (x, y, w, d);
        b.ext = ext;
        let p = old.edges;
        b.edges = [p[1], p[2], p[3], p[0]];
        b.drop_stale_ext(&g);
        let new_span = self.inside_span(&self.bins[i]);
        let inside = &mut self.bins[i].inside;
        for dv in &mut inside.dividers {
            // A point (u, v) moves to (v, W - u) in the turned bin; stretch for extensions that
            // came or went.
            let k = [new_span[0] / span[1], new_span[1] / span[0]];
            let [[u0, v0], [u1, v1]] = dv.ends();
            let p = [v0 * k[0], (span[0] - u0) * k[1]];
            let q = [v1 * k[0], (span[0] - u1) * k[1]];
            dv.axis = if dv.axis == crate::Axis::X { crate::Axis::Y } else { crate::Axis::X };
            let (along, across) = if dv.axis == crate::Axis::X { (0, 1) } else { (1, 0) };
            dv.at = p[across];
            dv.from = p[along].min(q[along]);
            dv.to = p[along].max(q[along]);
        }
        let k = [new_span[0] / span[1], new_span[1] / span[0]];
        for it in inside.tabs.iter_mut().chain(inside.scoops.iter_mut()) {
            let ([u0, v0], [u1, v1]) = (it.point(it.from, 0.0), it.point(it.to, 0.0));
            let p = [v0 * k[0], (span[0] - u0) * k[1]];
            let q = [v1 * k[0], (span[0] - u1) * k[1]];
            it.facing = it.facing.turned_cw();
            let (along, across) = if it.facing.axis() == crate::Axis::X { (0, 1) } else { (1, 0) };
            it.at = p[across];
            it.from = p[along].min(q[along]);
            it.to = p[along].max(q[along]);
        }
        for p in &mut inside.pockets {
            p.pos = [p.pos[1] * k[0], (span[0] - p.pos[0]) * k[1]];
            p.angle = (p.angle - 90.0).rem_euclid(360.0);
        }
        let fp = self.footprint(&self.bins[i]);
        self.bins[i].inside.fit(&fp);
        self.settle(None);
    }
}

/// A length in mm with at most one decimal: "9", "26.5".
pub fn fmt_mm(mm: f64) -> String {
    let s = format!("{mm:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
