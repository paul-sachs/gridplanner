use serde::{Deserialize, Serialize};

use crate::{BIN_REST_Z, Drawer, GridLayout, INSIDE_MIN_UNITS, Inside, LIP, UNIT};

fn no_ext(e: &[bool; 4]) -> bool {
    !e.iter().any(|v| *v)
}

/// A footprint on the extended grid: [x0, y0, x1, y1], end exclusive. Cell -1 is the partial cell
/// in the left (front) padding and cell `cols` (`rows`) the one in the right (back) padding.
pub type Span = [i32; 4];

/// A plain rectangular bin sitting in the drawer.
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
    /// Dividers, label tab and scoop (plan format 2; absent in older plans), in mm from the
    /// front-left corner of the bin's whole footprint, extensions included.
    #[serde(default)]
    pub inside: Inside,
}

impl Bin {
    /// The level a bin stacked on this one rests at: Gridfinity feet nest into the lip.
    pub fn top(&self) -> u32 {
        self.z + self.h
    }

    /// The cells it covers on the extended grid, partial cells included.
    pub fn cells(&self) -> Span {
        let e = self.ext.map(i32::from);
        [self.x - e[0], self.y - e[1], self.x + self.w + e[2], self.y + self.d + e[3]]
    }

    pub fn overlaps(&self, s: Span) -> bool {
        let o = self.cells();
        o[0] < s[2] && s[0] < o[2] && o[1] < s[3] && s[1] < o[3]
    }

    /// Whether the bin is tall enough for its dividers, tab and scoop to be built.
    pub fn has_room_inside(&self) -> bool {
        self.h >= INSIDE_MIN_UNITS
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

    /// Takes a footprint on the extended grid (at least one whole cell each way).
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
}

impl Default for Plan {
    fn default() -> Self {
        Plan::new(Drawer::default())
    }
}

impl Plan {
    pub fn new(drawer: Drawer) -> Plan {
        Plan { drawer, bins: Vec::new(), next_id: 1 }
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

    /// Edits a bin's insides, given its span; returns what `f` returns, or None for no such bin.
    pub fn edit_inside<R>(&mut self, id: u32, f: impl FnOnce(&mut Inside, [f64; 2]) -> R) -> Option<R> {
        let i = self.index(id)?;
        let span = self.inside_span(&self.bins[i]);
        Some(f(&mut self.bins[i].inside, span))
    }

    /// What a bin's insides are measured against before a reshape: its extensions and span.
    fn inside_frame(&self, i: usize) -> ([f64; 4], [f64; 2]) {
        (self.ext_mm(&self.bins[i]), self.inside_span(&self.bins[i]))
    }

    /// Keeps a reshaped bin's dividers where they were: when an extension comes or goes they
    /// shift with the footprint's corner, and walls they met follow the bin's outer walls into
    /// (or out of) the partial cell. Then they are fitted to the new span.
    fn refit_inside(&mut self, i: usize, (ext, span): ([f64; 4], [f64; 2])) {
        let (now, new_span) = self.inside_frame(i);
        let inside = &mut self.bins[i].inside;
        if now != ext {
            inside.shift([now[0] - ext[0], now[1] - ext[1]], span);
        }
        inside.fit(new_span);
    }

    /// The bin's size, with any extensions: "2×1×3 +9R +26B".
    pub fn label(&self, b: &Bin) -> String {
        let mut out = format!("{}×{}×{}", b.w, b.d, b.h);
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

    /// The top of what is under one cell below `below`, if anything (excluding `except`).
    fn cell_top(&self, x: i32, y: i32, below: u32, except: u32) -> Option<u32> {
        self.bins
            .iter()
            .filter(|b| b.id != except && b.overlaps([x, y, x + 1, y + 1]) && b.top() <= below)
            .map(Bin::top)
            .max()
    }

    /// The tops under each cell of a bin's footprint, partial cells included, row by row.
    fn under(&self, b: &Bin) -> Vec<Option<u32>> {
        let s = b.cells();
        (s[1]..s[3])
            .flat_map(|y| (s[0]..s[2]).map(move |x| (x, y)))
            .map(|(x, y)| self.cell_top(x, y, b.z, b.id))
            .collect()
    }

    /// Whether every cell under the bin is held at exactly its level. Partial cells count like
    /// whole ones: an extended bin stacks only on bins that fill its partial cells at its level,
    /// as its feet there stand on their lips.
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
            let s = self.bins[i].cells();
            let z = placed.iter().map(|&j| &self.bins[j]).filter(|o| o.overlaps(s)).map(Bin::top).max().unwrap_or(0);
            self.bins[i].z = z;
            placed.push(i);
        }
    }

    /// Adds a bin of whole cells at a cell, clamped into the grid and dropped on whatever is
    /// there. Returns its id.
    pub fn add(&mut self, x: i32, y: i32, w: i32, d: i32, h: u32, color: u8) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let g = self.grid();
        let (w, d) = (w.clamp(1, g.cols.max(1)), d.clamp(1, g.rows.max(1)));
        let (x, y) = self.clamp(x, y, w, d);
        let z = self.rest_level([x, y, x + w, y + d], None);
        self.bins.push(Bin { id, x, y, w, d, h: h.max(1), z, color, ext: [false; 4], inside: Inside::default() });
        id
    }

    /// A free floor spot for a new footprint, scanning front-left first.
    pub fn free_spot(&self, w: i32, d: i32) -> Option<(i32, i32)> {
        let g = self.grid();
        (0..=g.rows - d)
            .flat_map(|y| (0..=g.cols - w).map(move |x| (x, y)))
            .find(|&(x, y)| self.rest_level([x, y, x + w, y + d], None) == 0)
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
        let z = self.rest_level(span, Some(id));
        let b = &mut self.bins[i];
        b.set_cells(span, &g);
        b.z = z;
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
            self.bins[i].set_cells(s, &g);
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
            self.bins[i].set_cells(s, &g);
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
            b.drop_stale_ext(&g);
            self.refit_inside(i, before);
        }
        self.settle(None);
    }
}

/// A length in mm with at most one decimal: "9", "26.5".
pub fn fmt_mm(mm: f64) -> String {
    let s = format!("{mm:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
