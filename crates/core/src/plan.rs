use serde::{Deserialize, Serialize};

use crate::{BIN_REST_Z, Drawer, GridLayout, INSIDE_MIN_UNITS, Inside, LIP, PITCH, UNIT};

/// A rectangular bin sitting in the drawer.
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
    /// Dividers, label tab and scoop (plan format 2; absent in older plans).
    #[serde(default)]
    pub inside: Inside,
}

impl Bin {
    /// The level a bin stacked on this one rests at: Gridfinity feet nest into the lip.
    pub fn top(&self) -> u32 {
        self.z + self.h
    }

    pub fn overlaps(&self, x: i32, y: i32, w: i32, d: i32) -> bool {
        self.x < x + w && x < self.x + self.w && self.y < y + d && y < self.y + self.d
    }

    /// The footprint on the grid in mm, the frame divider positions are measured in.
    pub fn span(&self) -> [f64; 2] {
        [self.w as f64 * PITCH, self.d as f64 * PITCH]
    }

    /// Whether the bin is tall enough for its dividers, tab and scoop to be built.
    pub fn has_room_inside(&self) -> bool {
        self.h >= INSIDE_MIN_UNITS
    }

    pub fn label(&self) -> String {
        format!("{}×{}×{}", self.w, self.d, self.h)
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
    /// Lies outside the grid (the drawer shrank under it).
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
        let name = plan.bin(self.id()).map(|b| format!("Bin {} ({})", b.id, b.label())).unwrap_or_default();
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

    /// Clamps a footprint's corner into the grid.
    pub fn clamp(&self, x: i32, y: i32, w: i32, d: i32) -> (i32, i32) {
        let g = self.grid();
        (x.clamp(0, (g.cols - w).max(0)), y.clamp(0, (g.rows - d).max(0)))
    }

    /// The level a footprint comes to rest at: the highest top beneath it, ignoring `except`.
    pub fn rest_level(&self, x: i32, y: i32, w: i32, d: i32, except: Option<u32>) -> u32 {
        self.bins.iter().filter(|b| Some(b.id) != except && b.overlaps(x, y, w, d)).map(Bin::top).max().unwrap_or(0)
    }

    /// The top of what is under one cell below `below`, if anything (excluding `except`).
    fn cell_top(&self, x: i32, y: i32, below: u32, except: u32) -> Option<u32> {
        self.bins.iter().filter(|b| b.id != except && b.overlaps(x, y, 1, 1) && b.top() <= below).map(Bin::top).max()
    }

    /// Whether every cell under the bin is held at exactly its level.
    pub fn supported(&self, b: &Bin) -> bool {
        b.z == 0 || (b.x..b.x + b.w).all(|x| (b.y..b.y + b.d).all(|y| self.cell_top(x, y, b.z, b.id) == Some(b.z)))
    }

    /// Everything wrong with the plan, in bin order.
    pub fn issues(&self) -> Vec<Issue> {
        let g = self.grid();
        let limit = self.drawer.usable_height();
        let mut out = Vec::new();
        for b in &self.bins {
            if b.x < 0 || b.y < 0 || b.x + b.w > g.cols || b.y + b.d > g.rows {
                out.push(Issue::OutsideGrid { id: b.id });
            }
            if !self.supported(b) {
                let under = (b.y..b.y + b.d)
                    .flat_map(|y| (b.x..b.x + b.w).map(move |x| (x, y)))
                    .map(|(x, y)| self.cell_top(x, y, b.z, b.id))
                    .collect();
                out.push(Issue::Unsupported { id: b.id, z: b.z, under });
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
            let z = placed
                .iter()
                .map(|&j| &self.bins[j])
                .filter(|o| o.overlaps(b.x, b.y, b.w, b.d))
                .map(Bin::top)
                .max()
                .unwrap_or(0);
            self.bins[i].z = z;
            placed.push(i);
        }
    }

    /// Adds a bin at a cell, dropped on whatever is there. Returns its id.
    pub fn add(&mut self, x: i32, y: i32, w: i32, d: i32, h: u32, color: u8) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let g = self.grid();
        let (w, d) = (w.clamp(1, g.cols.max(1)), d.clamp(1, g.rows.max(1)));
        let (x, y) = self.clamp(x, y, w, d);
        let z = self.rest_level(x, y, w, d, None);
        self.bins.push(Bin { id, x, y, w, d, h: h.max(1), z, color, inside: Inside::default() });
        id
    }

    /// A free floor spot for a new footprint, scanning front-left first.
    pub fn free_spot(&self, w: i32, d: i32) -> Option<(i32, i32)> {
        let g = self.grid();
        (0..=g.rows - d)
            .flat_map(|y| (0..=g.cols - w).map(move |x| (x, y)))
            .find(|&(x, y)| self.rest_level(x, y, w, d, None) == 0)
    }

    /// Lifts `id` out of its stack, lets the rest settle, then drops it at a cell.
    pub fn place(&mut self, id: u32, x: i32, y: i32) {
        let Some(i) = self.index(id) else { return };
        let (w, d) = (self.bins[i].w, self.bins[i].d);
        let (x, y) = self.clamp(x, y, w, d);
        self.settle(Some(id));
        let z = self.rest_level(x, y, w, d, Some(id));
        let b = &mut self.bins[i];
        (b.x, b.y, b.z) = (x, y, z);
    }

    /// Changes a bin's size, keeping its corner (clamped into the grid), and resettles.
    pub fn resize(&mut self, id: u32, w: i32, d: i32, h: u32) {
        let Some(i) = self.index(id) else { return };
        let g = self.grid();
        let (w, d) = (w.clamp(1, g.cols.max(1)), d.clamp(1, g.rows.max(1)));
        let (x, y) = self.clamp(self.bins[i].x, self.bins[i].y, w, d);
        let b = &mut self.bins[i];
        (b.x, b.y, b.w, b.d, b.h) = (x, y, w, d, h.max(1));
        let span = b.span();
        b.inside.fit(span);
        self.settle(None);
    }

    /// Edits a bin's insides, given its span; returns what `f` returns, or None for no such bin.
    pub fn edit_inside<R>(&mut self, id: u32, f: impl FnOnce(&mut Inside, [f64; 2]) -> R) -> Option<R> {
        let i = self.index(id)?;
        let b = &mut self.bins[i];
        let span = b.span();
        Some(f(&mut b.inside, span))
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

    /// Pulls every bin back inside the grid (shrinking any wider than it), then resettles.
    pub fn fit_bins(&mut self) {
        let g = self.grid();
        for b in &mut self.bins {
            if g.cols >= 1 {
                b.w = b.w.min(g.cols);
                b.x = b.x.clamp(0, g.cols - b.w);
            }
            if g.rows >= 1 {
                b.d = b.d.min(g.rows);
                b.y = b.y.clamp(0, g.rows - b.d);
            }
        }
        self.settle(None);
    }
}
