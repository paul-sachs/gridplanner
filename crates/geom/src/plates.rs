//! The kit as print jobs: every part to print with its quantity, the parts laid out on plates the
//! size of the printer's bed, and the filament (and, where it can be estimated, time) they take.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use gridplanner_core::{
    Colours, EdgeProfile, Facing, Footprint, GridLayout, Inside, ItemKind, LIP, Piece, Pins, Plan, PlateLayout, Print,
    Printer, Turn, UNIT, WallItem, fmt_mm, shape_kind,
};

use crate::{Body, Mesh, bin_filleted, colour_bodies, piece, pin_fit_test, pin_positions};

/// Space kept between the bed's edge and any part, mm (as Printer::usable).
pub const PLATE_EDGE: f64 = 2.0;
/// Space kept between neighbouring parts on a plate, mm.
pub const PART_GAP: f64 = 5.0;

/// The bed's no-print zone, [x0, y0, x1, y1] mm: the Bambu P1 and X1 keep the front-left
/// 18 × 28 mm clear (the A1 doesn't, but the preset covers all three).
pub fn exclusion(printer: &Printer) -> Option<[f64; 4]> {
    match printer {
        Printer::BambuLarge => Some([0.0, 0.0, 18.0, 28.0]),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    Baseplate,
    PinTest,
    Bin,
}

#[derive(Clone, Debug)]
enum Source {
    Piece {
        grid: GridLayout,
        piece: Piece,
        pins: Pins,
        label: String,
    },
    PinTest(Pins),
    Bin {
        w: u32,
        d: u32,
        h: u32,
        ext: [f64; 4],
        edges: [EdgeProfile; 4],
        off: Vec<[i32; 2]>,
        inside: Inside,
        fillet: f64,
        colours: Colours,
    },
}

/// One distinct part of the kit and how many to print.
#[derive(Clone, Debug)]
pub struct PartSpec {
    /// File stem and 3MF object name, as in the parts list: "baseplate-1-2", "bin-2x1x3-tab".
    pub name: String,
    pub kind: PartKind,
    pub count: usize,
    /// The rest of its parts-list line (size, cells, insides).
    pub detail: String,
    source: Source,
}

impl PartSpec {
    /// Identifies the part's geometry, for caching its mesh statistics.
    pub fn key(&self) -> String {
        format!("{:?}", self.source)
    }

    /// Height units, for bins.
    pub fn units(&self) -> Option<u32> {
        match &self.source {
            Source::Bin { h, .. } => Some(*h),
            _ => None,
        }
    }

    /// The part as printed, standing on z = 0.
    pub fn mesh(&self) -> Mesh {
        match &self.source {
            Source::Piece { grid, piece: p, pins, label } => {
                let m = piece(grid, p, pins, label);
                let (lo, _) = m.bounds();
                m.translate([-lo[0], -lo[1], -lo[2]])
            }
            Source::PinTest(pins) => pin_fit_test(pins).0,
            Source::Bin { w, d, h, ext, edges, off, inside, fillet, .. } => {
                bin_filleted(*w, *d, *h, *ext, edges, off, inside, *fillet)
            }
        }
    }

    /// Whether some of it prints in another filament than the rest.
    pub fn is_coloured(&self) -> bool {
        matches!(&self.source, Source::Bin { colours, .. } if !colours.is_plain())
    }

    /// The filaments it prints in, lowest first.
    pub fn filaments(&self) -> Vec<u8> {
        let mut f = vec![1];
        if let Source::Bin { colours, .. } = &self.source {
            f.extend(colours.filaments().into_iter().filter(|&n| n > 1));
        }
        f
    }

    /// `mesh`, this part's, cut up by filament (see [`colour_bodies`]). None for a part of one
    /// colour, or if it can't be cut.
    pub fn bodies(&self, mesh: &Mesh) -> Option<Vec<Body>> {
        match &self.source {
            Source::Bin { w, d, h, ext, off, inside, fillet, colours, .. } if !colours.is_plain() => {
                colour_bodies(mesh, *w, *d, *h, *ext, off, inside, *fillet, colours)
            }
            _ => None,
        }
    }
}

/// Every part of the plan's kit, in parts-list order: baseplate pieces, the pin-fit test, then
/// bins (identical bins share one entry, counted).
pub fn part_specs(plan: &Plan) -> (PlateLayout, Vec<PartSpec>) {
    let layout = PlateLayout::new(&plan.drawer);
    let g = layout.grid;
    let mut out = Vec::new();
    if !plan.drawer.have_baseplate {
        for p in &layout.pieces {
            let [w, d] = p.size();
            out.push(PartSpec {
                name: layout.name(p),
                kind: PartKind::Baseplate,
                count: 1,
                detail: format!("{w:>6.1} × {d:>6.1} mm, {} × {} cells", p.cols[1] - p.cols[0], p.rows[1] - p.rows[0]),
                source: Source::Piece { grid: g, piece: p.clone(), pins: plan.drawer.pins, label: layout.label(p) },
            });
        }
        if layout.pieces.len() > 1 {
            out.push(PartSpec {
                name: "pin-fit-test".into(),
                kind: PartKind::PinTest,
                count: 1,
                detail: String::new(),
                source: Source::PinTest(plan.drawer.pins),
            });
        }
    }

    // Identical bins share a file: same size, extensions (to 0.01 mm), shape and insides (as
    // built).
    // Edge profiles count only on extended sides; their codes ("c45") key them.
    type Key = (i32, i32, u32, [i64; 4], [String; 4], Vec<[i32; 2]>);
    let mut bins: Vec<(Key, Inside, Colours, usize, [EdgeProfile; 4])> = Vec::new();
    for b in &plan.bins {
        let inside = if b.has_room_inside() { b.inside.clone() } else { Inside::default() };
        let mut inside = Inside { grid: Default::default(), ..inside };
        // A turn shows only in text.
        inside.tabs.iter_mut().filter(|t| t.text.is_empty()).for_each(|t| t.turn = Turn::default());
        let ext = plan.ext_mm(b).map(|e| (e * 100.0).round() as i64);
        let edges: [EdgeProfile; 4] =
            std::array::from_fn(|k| if ext[k] > 0 { b.edges[k] } else { EdgeProfile::Straight });
        let key = (b.w, b.d, b.h, ext, edges.map(|e| e.code()), b.off.clone());
        let mut colours = b.colours_built();
        // Text that is left off has no colour either.
        let fp = plan.footprint(b);
        if !inside.tabs.iter().any(|t| matches!(crate::label_size(&fp, &inside, t), Some(Ok(_)))) {
            colours.text = None;
        }
        match bins.iter_mut().find(|(k, i, c, ..)| *k == key && *i == inside && *c == colours) {
            Some(e) => e.3 += 1,
            None => bins.push((key, inside, colours, 1, edges)),
        }
    }
    bins.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.dividers.len().cmp(&b.1.dividers.len())));
    let mut names: HashSet<String> = HashSet::new();
    for ((w, dd, h, ext, _, off), inside, colours, n, edges) in bins {
        let ext = ext.map(|e| e as f64 / 100.0);
        let mut tags = Vec::new();
        let mut words = Vec::new();
        let kind = shape_kind(w, dd, &off);
        if let Some(k) = kind {
            let cells = w * dd - off.len() as i32;
            words.push(format!(
                "{}, {cells} of {} cells",
                if k == "shaped" { "shaped".to_string() } else { format!("{k}-shaped") },
                w * dd
            ));
        }
        let grown: Vec<String> = ["left", "front", "right", "back"]
            .iter()
            .zip(ext)
            .zip(edges)
            .filter(|((_, e), _)| *e > 0.0)
            .map(|((side, e), p)| {
                let float = if p.is_floating() { format!(" (floating, {})", p.describe()) } else { String::new() };
                format!("+{} mm {side}{float}", fmt_mm(e))
            })
            .collect();
        if !grown.is_empty() {
            words.push(format!("extended {} into the frame's partial cells", grown.join(", ")));
        }
        let k = inside.dividers.len();
        if k > 0 {
            tags.push(format!("{k}div"));
            words.push(format!("{k} divider{}", if k == 1 { "" } else { "s" }));
        }
        for kind in ItemKind::ALL {
            let items = inside.items(kind);
            let tag = if kind == ItemKind::Tab { "tab" } else { "scoop" };
            // One on the wall it always went on reads as before; others say where they are.
            let classic = if kind == ItemKind::Tab { Facing::Front } else { Facing::Back };
            match items.as_slice() {
                [] => {}
                [it] => {
                    tags.push(tag.to_string());
                    let fp = Footprint::new(w, dd, ext, &off);
                    let on = inside.run_of(&fp, it).map(|r| r.outer);
                    words.push(match on {
                        Some(true) if it.facing == classic => kind.name().to_string(),
                        Some(true) => format!("{} on the {}", kind.name(), it.facing.wall_name()),
                        _ => format!("{} on a divider", kind.name()),
                    });
                }
                _ => {
                    tags.push(format!("{}{tag}", items.len()));
                    words.push(format!("{} {}s", items.len(), kind.name()));
                }
            }
            // What they say: "tab-screws", "label tab “Screws”".
            let said: Vec<&WallItem> = items.iter().filter(|it| !it.text.is_empty()).collect();
            let texts: Vec<&str> = said.iter().map(|it| &*it.text).collect();
            if let (false, Some(w)) = (texts.is_empty(), words.last_mut()) {
                let quoted: Vec<String> = said
                    .iter()
                    .map(|it| match it.turn.degrees() {
                        0 => format!("“{}”", it.text),
                        d => format!("“{}” (turned {d}°)", it.text),
                    })
                    .collect();
                w.push_str(&format!(" {}", quoted.join(", ")));
                let slug: String = slug(&texts.join(" ")).chars().take(NAME_TEXT).collect();
                tags.extend(Some(slug.trim_end_matches('-').to_string()).filter(|s| !s.is_empty()));
            }
        }
        // Tool pockets by the tools' names: "pocket-wrench".
        for q in &inside.pockets {
            let slug = slug(&q.name);
            tags.push(if slug.is_empty() { "pocket".to_string() } else { format!("pocket-{slug}") });
            let name = if q.name.is_empty() { "a tool" } else { q.name.as_str() };
            let fingers = q.fingers.len();
            words.push(format!(
                "pocket for {name} ({} mm deep, {fingers} finger hole{})",
                fmt_mm(q.depth),
                if fingers == 1 { "" } else { "s" }
            ));
        }
        if let Some(r) = colours.rim {
            words.push(format!("top {} mm in filament {}", fmt_mm(r.height), r.filament));
        }
        if let Some(l) = colours.pocket {
            let of = if l.walls { "pocket" } else { "pocket floor" };
            words.push(format!("{of} in filament {}", l.filament));
        }
        if let Some(f) = colours.text {
            words.push(format!("label text in filament {f}"));
        }
        if !colours.is_plain() {
            tags.push("colour".to_string());
        }
        let mut stem = crate::bin_name_edges(w, dd, h, ext, &edges);
        if let Some(k) = kind {
            stem = format!("{stem}-{k}");
        }
        for t in &tags {
            stem = format!("{stem}-{t}");
        }
        // Different divider layouts with the same tags get a letter (and, past z, a number).
        let nth = |n: usize| match n {
            0 => stem.clone(),
            1..26 => format!("{stem}-{}", (b'a' + n as u8) as char),
            _ => format!("{stem}-{}", n + 1),
        };
        let stem = (0..).map(nth).find(|n| !names.contains(n)).unwrap_or_default();
        names.insert(stem.clone());
        let mut extra = if words.is_empty() { String::new() } else { format!(", {}", words.join(", ")) };
        if kind.is_some() {
            extra = format!(
                "{extra}
{}",
                shape_map(w, dd, &off)
            );
        }
        out.push(PartSpec {
            name: stem,
            kind: PartKind::Bin,
            count: n,
            detail: format!("{w} × {dd} cells, {h} units ({:.0} mm + {LIP} mm lip){extra}", h as f64 * UNIT),
            source: Source::Bin {
                w: w as u32,
                d: dd as u32,
                h,
                ext,
                edges,
                off,
                inside,
                fillet: plan.print.fillet,
                colours,
            },
        });
    }
    (layout, out)
}

/// The most of its labels' text a part's file name takes, in characters.
const NAME_TEXT: usize = 32;

/// `s` for a file name: lowercase letters and digits, with single dashes between.
fn slug(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
}

/// A shaped bin's cells as a little map, back row first: "■■" over "■·".
fn shape_map(w: i32, d: i32, off: &[[i32; 2]]) -> String {
    (0..d)
        .rev()
        .map(|j| {
            let row: String = (0..w).map(|i| if off.contains(&[i, j]) { '·' } else { '■' }).collect();
            format!("      {row}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The filament pins joining the baseplate pieces: one per hole pair, counted on the right and
/// back seams.
pub fn pins_needed(layout: &PlateLayout) -> usize {
    layout
        .pieces
        .iter()
        .map(|p| {
            let at = pin_positions(&layout.grid, p);
            at[2].len() + at[3].len()
        })
        .sum()
}

/// One layer of a part as a slicer sees it: the cross-section's area (mm²) and outline length
/// (mm) half way up the layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub area: f64,
    pub perimeter: f64,
    /// Corners in the outline that the print head slows for (see [`corners`]).
    pub corners: f64,
}

/// What the filament and time estimates need from a part's mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct PartStats {
    /// Bounding box, mm.
    pub size: [f64; 3],
    pub volume: f64,
    /// Bottom to top, Print::LAYER apart.
    pub layers: Vec<Layer>,
}

/// Plastic a part takes, mm³, by how it's laid down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extrusion {
    pub walls: f64,
    /// Solid top and bottom skin.
    pub skin: f64,
    /// Sparse infill, at the infill density.
    pub sparse: f64,
    /// Corners the walls turn, over all layers and wall loops.
    pub corners: f64,
}

impl Extrusion {
    pub fn total(&self) -> f64 {
        self.walls + self.skin + self.sparse
    }
}

impl PartStats {
    pub fn of(m: &Mesh) -> PartStats {
        let (lo, hi) = m.bounds();
        let n = ((hi[2] - lo[2]) / Print::LAYER).round().max(1.0) as usize;
        let layers = (0..n).map(|i| section(m, lo[2] + (i as f64 + 0.5) * Print::LAYER + 1e-4)).collect();
        PartStats { size: m.size(), volume: crate::check(m).volume_mm3, layers }
    }

    /// Layer by layer: the walls fill a band along the outline (all of a thin wall), skin covers
    /// what is exposed within the top and bottom skin layers, and sparse infill the rest.
    pub fn extrusion(&self, p: &Print) -> Extrusion {
        self.by_layer(p).into_iter().fold(Extrusion::default(), |t, e| Extrusion {
            walls: t.walls + e.walls,
            skin: t.skin + e.skin,
            sparse: t.sparse + e.sparse,
            corners: t.corners + e.corners,
        })
    }

    /// The same, layer by layer.
    pub fn by_layer(&self, p: &Print) -> Vec<Extrusion> {
        let a = |i: isize| if i < 0 || i as usize >= self.layers.len() { 0.0 } else { self.layers[i as usize].area };
        let mut out = Vec::with_capacity(self.layers.len());
        for (i, l) in self.layers.iter().enumerate() {
            let i = i as isize;
            let walls = l.area.min(l.perimeter * p.walls as f64 * Print::LINE_WIDTH);
            // A thin wall has room for fewer loops than asked for.
            let loops = walls / (l.perimeter * Print::LINE_WIDTH).max(1e-9);
            let top = (1..=Print::TOP_LAYERS as isize).map(|j| l.area - a(i + j)).fold(0.0, f64::max);
            let bottom = (1..=Print::BOTTOM_LAYERS as isize).map(|j| l.area - a(i - j)).fold(0.0, f64::max);
            let skin = top.max(bottom).min(l.area - walls);
            out.push(Extrusion {
                walls: walls * Print::LAYER,
                skin: skin * Print::LAYER,
                sparse: (l.area - walls - skin) * Print::LAYER * p.infill.clamp(0.0, 1.0),
                corners: l.corners * loops,
            });
        }
        out
    }

    /// Filament used, mm³.
    pub fn filament(&self, p: &Print) -> f64 {
        self.extrusion(p).total()
    }
}

/// The cross-section of a closed mesh at height z: area, outline length and corners. Each triangle
/// crossing the plane gives a segment, directed so the solid is on its left; the segments' signed
/// areas add up to the section's area, and where two triangles share an edge their segments join.
fn section(m: &Mesh, z: f64) -> Layer {
    let (mut area, mut perimeter) = (0.0, 0.0);
    let mut lines: Vec<[f64; 2]> = Vec::new();
    let mut ends: Vec<(usize, usize)> = Vec::new();
    let mut from: HashMap<(usize, usize), usize> = HashMap::new();
    for t in &m.tri {
        let p = t.map(|i| m.pos[i]);
        let s = p.map(|v| v[2] - z);
        let above = s.map(|d| d >= 0.0);
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut pts = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if above[a] != above[b] {
                let u = s[a] / (s[a] - s[b]);
                let at = [p[a][0] + u * (p[b][0] - p[a][0]), p[a][1] + u * (p[b][1] - p[a][1])];
                pts.push((at, (t[a].min(t[b]), t[a].max(t[b]))));
            }
        }
        if pts.len() != 2 {
            continue;
        }
        let (u, v) = (
            [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
            [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
        );
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2]];
        let ((mut a, mut ea), (mut b, mut eb)) = (pts[0], pts[1]);
        // The outward normal must point to the right of the segment.
        if (b[1] - a[1]) * n[0] - (b[0] - a[0]) * n[1] < 0.0 {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut ea, &mut eb);
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        area += (a[0] * b[1] - b[0] * a[1]) / 2.0;
        perimeter += d[0].hypot(d[1]);
        from.insert(ea, lines.len());
        lines.push(d);
        ends.push(eb);
    }
    Layer { area: area.max(0.0), perimeter, corners: corners(&lines, &ends, &from) }
}

/// The corners in outlines made of `lines`, each ending on the mesh edge in `ends` where the one
/// `from` there goes on. A sharp corner counts two; a rounded one more, by how far it turns and
/// how long it takes, about the same however finely it is drawn.
fn corners(lines: &[[f64; 2]], ends: &[(usize, usize)], from: &HashMap<(usize, usize), usize>) -> f64 {
    let mut seen = vec![false; lines.len()];
    let mut out = 0.0;
    for i in 0..lines.len() {
        // The straight runs of one outline.
        let mut runs: Vec<[f64; 2]> = Vec::new();
        let mut next = Some(i);
        while let Some(k) = next.filter(|k| !std::mem::replace(&mut seen[*k], true)) {
            match runs.last_mut().filter(|r| turn(**r, lines[k]) < STRAIGHT) {
                Some(r) => *r = [r[0] + lines[k][0], r[1] + lines[k][1]],
                None => runs.push(lines[k]),
            }
            next = from.get(&ends[k]).copied();
        }
        for (k, r) in runs.iter().enumerate() {
            let q = runs[(k + 1) % runs.len()];
            let len = (r[0].hypot(r[1]) + q[0].hypot(q[1])) / 2.0;
            out += 2.0 * (turn(*r, q) * len / ROUND_TURN).min(1.0);
        }
    }
    out
}

/// The angle between two lines, radians; none to or from one with no length.
fn turn(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs()
}

/// Lines turning less than this, radians, run straight on.
const STRAIGHT: f64 = 0.02;
/// A turn in radians times the length of the lines it joins, mm, from which it slows the head as
/// a sharp corner does: that of an eighth of a bin's 3.75 mm outside corners, as the time model
/// was fitted with.
const ROUND_TURN: f64 = 0.12;

/// Mesh statistics by part geometry, so the app can show totals without rebuilding meshes on
/// every change.
#[derive(Default)]
pub struct StatsCache {
    map: HashMap<String, PartStats>,
}

impl StatsCache {
    pub fn get(&mut self, spec: &PartSpec) -> PartStats {
        let key = spec.key();
        if let Some(s) = self.map.get(&key) {
            return s.clone();
        }
        if self.map.len() > 512 {
            self.map.clear();
        }
        let s = PartStats::of(&spec.mesh());
        self.map.insert(key, s.clone());
        s
    }

    pub fn insert(&mut self, spec: &PartSpec, stats: PartStats) {
        self.map.insert(spec.key(), stats);
    }
}

/// One printed copy of a part on a plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Index into the summary's parts, and which copy of it.
    pub part: usize,
    pub copy: usize,
    /// Centre of its footprint on the bed, mm from the bed's front-left corner.
    pub centre: [f64; 2],
    /// Turned a quarter turn (counter-clockwise) about z.
    pub rotated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    pub name: String,
    pub items: Vec<Placement>,
    /// The tallest part on it, mm.
    pub height: f64,
    /// It holds a part larger than the bed.
    pub oversize: bool,
    /// A part reaches into the bed's exclusion zone (it can't fit beside it).
    pub in_exclusion: bool,
    /// The filaments its parts print in, lowest first.
    pub filaments: Vec<u8>,
    /// Room kept for the slicer's prime tower, if it changes filament and there is any.
    pub tower: Option<Tower>,
    pub filament_mm3: f64,
    /// Rough print time, when the printer's speed is known.
    pub minutes: Option<f64>,
}

impl Plate {
    /// It changes filament, but its part leaves no room for a prime tower.
    pub fn lacks_tower(&self) -> bool {
        self.filaments.len() > 1 && self.tower.is_none()
    }
}

/// The square of a plate kept clear for a prime tower: the block a slicer adds beside parts of
/// several filaments, to clean and prime each nozzle on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tower {
    /// Its front-left corner on the bed, mm.
    pub min: [f64; 2],
    pub size: f64,
}

impl Tower {
    /// Its brim, at the least, mm.
    const BRIM: f64 = 5.0;

    /// The side of a square that takes the tower of a plate `height` mm tall in `filaments`
    /// filaments, after OrcaSlicer's estimate for a ribbed tower (the largest kind), brim included. A
    /// Creator 5 Pro primes with less than the others.
    fn side(filaments: usize, height: f64, printer: &Printer) -> f64 {
        let primed = match printer {
            Printer::FlashForgeCreator5Pro => 30.0 * 1.65,
            _ => 45.0 * 1.5,
        };
        let block = (primed * filaments.saturating_sub(1) as f64 / Print::LAYER).sqrt().max(0.2 * height);
        let ribs = 10.0 + 8.0 / 2f64.sqrt();
        block + ribs + 2.0 * (0.08 * height).clamp(Self::BRIM, 8.0)
    }

    /// Where a slicer is to put it (`wipe_tower_x`, `wipe_tower_y`): its corner within its brim.
    pub fn position(&self) -> [f64; 2] {
        self.min.map(|v| v + Self::BRIM)
    }
}

/// The kit as plates, with filament and time totals.
#[derive(Clone, Debug)]
pub struct PrintSummary {
    pub parts: Vec<PartSpec>,
    pub stats: Vec<PartStats>,
    pub plates: Vec<Plate>,
    /// Filament pins to cut for the baseplate seams, and how long each is, mm.
    pub pins: usize,
    pub pin_length: f64,
    pub print: Print,
    pub printer: Printer,
}

/// Grams and metres of 1.75 mm filament for mm3 of plastic.
pub fn filament_weight(mm3: f64, p: &Print) -> (f64, f64) {
    let r = Print::FILAMENT / 2.0;
    (mm3 / 1000.0 * p.material.density(), mm3 / (PI * r * r) / 1000.0)
}

impl PrintSummary {
    /// Printed parts, counting every copy.
    pub fn part_count(&self) -> usize {
        self.parts.iter().map(|p| p.count).sum()
    }

    /// Whether any of it prints in more than one filament.
    pub fn is_coloured(&self) -> bool {
        self.parts.iter().any(|p| p.is_coloured())
    }

    pub fn count_of(&self, kind: PartKind) -> usize {
        self.parts.iter().filter(|p| p.kind == kind).map(|p| p.count).sum()
    }

    /// Filament for the printed parts plus the pins, mm³.
    pub fn filament_mm3(&self) -> f64 {
        let r = Print::FILAMENT / 2.0;
        self.plates.iter().map(|p| p.filament_mm3).sum::<f64>() + self.pins as f64 * self.pin_length * PI * r * r
    }

    /// (grams, metres) for the whole kit, pins included.
    pub fn weight(&self) -> (f64, f64) {
        filament_weight(self.filament_mm3(), &self.print)
    }

    /// Total print time, if every plate's is known.
    pub fn minutes(&self) -> Option<f64> {
        self.plates.iter().map(|p| p.minutes).sum()
    }

    /// Parts on a plate, grouped: "2 × bin-1x1x3, bin-2x1x3".
    pub fn plate_contents(&self, plate: &Plate) -> String {
        let mut counts: Vec<(usize, usize)> = Vec::new();
        for it in &plate.items {
            match counts.iter_mut().find(|c| c.0 == it.part) {
                Some(c) => c.1 += 1,
                None => counts.push((it.part, 1)),
            }
        }
        let names: Vec<String> = counts
            .iter()
            .map(|(k, c)| {
                let name = &self.parts[*k].name;
                if *c > 1 { format!("{c} × {name}") } else { name.clone() }
            })
            .collect();
        names.join(", ")
    }

    /// The assumptions behind the estimates, in one sentence.
    pub fn assumptions(&self) -> String {
        let p = &self.print;
        format!(
            "{} at {:.2} g/cm³, {:.0}% infill, {} walls of {} mm, {} top and {} bottom skin layers, {} mm layers, 1.75 mm filament",
            p.material.name(),
            p.material.density(),
            p.infill * 100.0,
            p.walls,
            Print::LINE_WIDTH,
            Print::TOP_LAYERS,
            Print::BOTTOM_LAYERS,
            Print::LAYER
        )
    }

    /// The plates and totals section of parts-list.txt.
    pub fn report(&self) -> String {
        use std::fmt::Write;
        let mut s = String::new();
        let [bw, bd] = self.printer.bed();
        let n = self.plates.len();
        let _ = writeln!(
            s,
            "Plates: {n} plate{} of {bw:.0} × {bd:.0} mm (as laid out in gridplanner-kit.3mf)",
            if n == 1 { "" } else { "s" }
        );
        for (i, plate) in self.plates.iter().enumerate() {
            let (g, m) = filament_weight(plate.filament_mm3, &self.print);
            let time = plate.minutes.map_or("time unknown".to_string(), |t| format!("~{}", fmt_minutes(t)));
            let _ = writeln!(
                s,
                "  {}. {}: {:.0} g, {:.1} m, {time}, {:.1} mm tall{}",
                i + 1,
                plate.name,
                g,
                m,
                plate.height,
                if plate.oversize { " (WARNING: larger than the bed)" } else { "" }
            );
            if plate.filaments.len() > 1 {
                let f: Vec<String> = plate.filaments.iter().map(|f| f.to_string()).collect();
                let tower = if plate.lacks_tower() {
                    "WARNING: no room for a prime tower, so turn it off in the slicer"
                } else {
                    "with room kept for a prime tower"
                };
                let _ = writeln!(s, "     Filaments {}, {tower}.", f.join(", "));
            }
            if plate.in_exclusion {
                let _ = writeln!(
                    s,
                    "     Too big to clear the P1/X1 front-left exclusion zone (18 × 28 mm); fine on an A1, the slicer warns on a P1 or X1."
                );
            }
            let _ = writeln!(s, "     {}", self.plate_contents(plate));
        }
        let (g, m) = self.weight();
        let (pieces, bins) = (self.count_of(PartKind::Baseplate), self.count_of(PartKind::Bin));
        let _ = writeln!(s, "\nTotals");
        let _ = writeln!(
            s,
            "  Parts: {} printed ({pieces} baseplate piece{}, {bins} bin{}{}){}",
            self.part_count(),
            if pieces == 1 { "" } else { "s" },
            if bins == 1 { "" } else { "s" },
            if self.count_of(PartKind::PinTest) > 0 { ", the pin-fit test" } else { "" },
            if self.pins > 0 {
                format!(", plus {} pins cut from filament, {:.0} mm each", self.pins, self.pin_length)
            } else {
                String::new()
            }
        );
        let _ = writeln!(s, "  Filament: about {g:.0} g, {m:.1} m (pins included)");
        let _ = writeln!(
            s,
            "  Print time: {}",
            match self.minutes() {
                Some(t) => format!("roughly {} over {n} plate{}", fmt_minutes(t), if n == 1 { "" } else { "s" }),
                None => "unknown for a custom printer (slice the 3MF to see it)".to_string(),
            }
        );
        let _ = writeln!(s, "  Assumes {}.", self.assumptions());
        if self.is_coloured() {
            let _ = writeln!(s, "  Prime towers and filament changes aren't counted: they add to both.");
        }
        let _ = writeln!(
            s,
            "  Filament comes from slicing each part's mesh into 0.2 mm layers (walls, skin, infill); times from\n  a model fitted to OrcaSlicer's 0.20 mm Standard estimates (often within 10%). Your slicer has the real numbers."
        );
        s
    }
}

/// "3 h 05 min", "45 min".
pub fn fmt_minutes(t: f64) -> String {
    let t = t.round().max(1.0) as i64;
    if t < 60 { format!("{t} min") } else { format!("{} h {:02} min", t / 60, t % 60) }
}

/// The plan's kit as plates, with filament and time; part statistics come from (and go into)
/// the cache.
pub fn summary(plan: &Plan, cache: &mut StatsCache) -> PrintSummary {
    let (layout, parts) = part_specs(plan);
    let stats: Vec<PartStats> = parts.iter().map(|p| cache.get(p)).collect();
    summary_of(plan, &layout, parts, stats)
}

pub(crate) fn summary_of(
    plan: &Plan,
    layout: &PlateLayout,
    parts: Vec<PartSpec>,
    stats: Vec<PartStats>,
) -> PrintSummary {
    let printer = plan.drawer.printer;
    let print = plan.print;
    let bed = printer.bed();
    let mut items = Vec::new();
    for (k, p) in parts.iter().enumerate() {
        for c in 0..p.count {
            let [w, d, height] = stats[k].size;
            items.push(Item { part: k, copy: c, size: [w, d], height, coloured: p.is_coloured() });
        }
    }
    let filaments_of = |of: &mut dyn Iterator<Item = usize>| {
        let all: std::collections::BTreeSet<u8> = of.flat_map(|k| parts[k].filaments()).collect();
        all.into_iter().collect::<Vec<u8>>()
    };
    let height = items.iter().map(|i| i.height).fold(0.0, f64::max);
    let tower = Tower::side(filaments_of(&mut (0..parts.len())).len(), height, &printer);
    let mut plates: Vec<Plate> = pack(&items, bed, exclusion(&printer), tower)
        .into_iter()
        .map(|Packed { items, oversize, in_exclusion, tower }| {
            let filaments = filaments_of(&mut items.iter().map(|i| i.part));
            let height = items.iter().map(|i| stats[i.part].size[2]).fold(0.0, f64::max);
            let filament_mm3 = items.iter().map(|i| stats[i.part].filament(&print)).sum();
            let minutes = plate_minutes(&items, &stats, &print, &printer);
            Plate {
                name: String::new(),
                items,
                height,
                oversize,
                in_exclusion,
                filaments,
                tower,
                filament_mm3,
                minutes,
            }
        })
        .collect();
    // The pin-fit test's plate first (it is printed before the baseplate), then baseplate pieces
    // in parts-list order, then bins, tallest plates first.
    plates.sort_by_key(|p| {
        let has = |k: PartKind| p.items.iter().any(|i| parts[i.part].kind == k);
        let first = p.items.iter().map(|i| i.part).min().unwrap_or(0);
        (
            !has(PartKind::PinTest),
            !has(PartKind::Baseplate),
            if has(PartKind::Baseplate) { first } else { 0 },
            -(p.height * 10.0).round() as i64,
        )
    });
    for p in &mut plates {
        p.name = plate_name(p, &parts);
    }
    let pins = if plan.drawer.have_baseplate { 0 } else { pins_needed(layout) };
    PrintSummary { parts, stats, plates, pins, pin_length: (1.5 * plan.drawer.pins.depth).round(), print, printer }
}

/// "Baseplate 1/2", "Pin-fit test + 6 bins 2–3u".
fn plate_name(p: &Plate, parts: &[PartSpec]) -> String {
    let mut bits = Vec::new();
    let pieces: Vec<String> = p
        .items
        .iter()
        .filter(|i| parts[i.part].kind == PartKind::Baseplate)
        .map(|i| parts[i.part].name.trim_start_matches("baseplate-").replace('-', "/"))
        .collect();
    if !pieces.is_empty() {
        bits.push(format!("Baseplate {}", pieces.join(" + ")));
    }
    if p.items.iter().any(|i| parts[i.part].kind == PartKind::PinTest) {
        bits.push("pin-fit test".to_string());
    }
    let units: Vec<u32> = p.items.iter().filter_map(|i| parts[i.part].units()).collect();
    if let (Some(lo), Some(hi)) = (units.iter().min(), units.iter().max()) {
        let h = if lo == hi { format!("{hi}u") } else { format!("{lo}–{hi}u") };
        bits.push(format!("{} bin{} {h}", units.len(), if units.len() == 1 { "" } else { "s" }));
    }
    let s = bits.join(" + ");
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Rough minutes to print a plate, from a model fitted to OrcaSlicer's estimates for each preset
/// printer's 0.20 mm Standard profile; None for a custom printer, whose speeds are unknown.
pub fn plate_minutes(items: &[Placement], stats: &[PartStats], print: &Print, printer: &Printer) -> Option<f64> {
    let (start, scale) = match printer {
        Printer::A1Mini => (700.0, 0.94),
        Printer::BambuLarge => (400.0, 0.95),
        Printer::PrusaMk4 => (1975.0, 1.24),
        Printer::FlashForgeCreator5Pro => (0.0, 0.93),
        Printer::Custom { .. } => return None,
    };
    if items.is_empty() {
        return Some(0.0);
    }
    let line = Print::LAYER * Print::LINE_WIDTH;
    let layers = items.iter().map(|i| stats[i.part].layers.len()).max().unwrap_or(0);
    let mut per_layer = vec![LAYER_S; layers];
    for i in items {
        for (k, e) in stats[i.part].by_layer(print).iter().enumerate() {
            per_layer[k] +=
                e.skin / line * SKIN_S_PER_MM + e.sparse / line * SPARSE_S_PER_MM + e.corners * CORNER_S + PART_LAYER_S;
        }
    }
    let seconds: f64 = per_layer.iter().map(|t| t.max(0.0)).sum();
    Some((start + seconds * scale) / 60.0)
}

// The time model: each layer costs a layer change, and each part on it its skin and sparse
// infill by line length and its walls by their corners (where the head slows down; their length
// barely mattered). Fitted to OrcaSlicer 2.4's estimates for the Bambu A1 at 0.20 mm over 75
// plates and single parts (15% and 40% infill, 2 and 4 walls): RMS error 6%, worst 13%. Each
// preset printer then gets its own start-up time and speed scale, fitted the same way: A1 mini
// (51 plates, RMS 5%), X1 Carbon (15 plates, about 5% faster than the A1, so the A1/P1/X1 preset
// sits between them, within about 10% of each), Prusa MK4 (30 plates, RMS 4%), FlashForge
// Creator 5 Pro (36 plates against FlashForge's "0.20mm Standard @FF C5" profile, RMS 9%, worst
// 30% on a short plate at 40% infill; Orca counts no start-up time for its start G-code).
/// Per mm of skin and of sparse infill line, s.
const SKIN_S_PER_MM: f64 = 0.0126;
const SPARSE_S_PER_MM: f64 = 0.0143;
/// Per corner of a wall loop (see [`corners`]), s.
const CORNER_S: f64 = 0.0308;
/// Per layer change, s, and per part on a layer (negative: the fit's correction for parts sharing
/// a layer's moves).
const LAYER_S: f64 = 3.98;
const PART_LAYER_S: f64 = -2.40;

#[derive(Clone, Copy, Debug)]
struct Item {
    part: usize,
    copy: usize,
    size: [f64; 2],
    height: f64,
    /// It changes filament, so its plate needs a prime tower.
    coloured: bool,
}

/// A plate as [`pack`] lays it out.
struct Packed {
    items: Vec<Placement>,
    /// It holds a part too big for the bed (alone, centred).
    oversize: bool,
    /// It had to give up the bed's exclusion zone.
    in_exclusion: bool,
    tower: Option<Tower>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(&self, o: &Rect) -> bool {
        let e = 1e-9;
        o.x >= self.x - e && o.y >= self.y - e && o.x + o.w <= self.x + self.w + e && o.y + o.h <= self.y + self.h + e
    }

    fn overlaps(&self, o: &Rect) -> bool {
        let e = 1e-9;
        o.x < self.x + self.w - e && o.x + o.w > self.x + e && o.y < self.y + self.h - e && o.y + o.h > self.y + e
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// Best short side fit.
    ShortSide,
    /// Best area fit.
    Area,
    /// Bottom-left.
    BottomLeft,
}

type Spot = ((f64, f64), Rect, bool);
/// How good a packing is, lower better: plates, prime towers, the sum of heights, the last plate's fill.
type Score = (usize, usize, i64, i64);

/// A MaxRects sheet: the free space is kept as maximal (overlapping) rectangles.
#[derive(Clone, Debug)]
struct Sheet {
    free: Vec<Rect>,
    placed: Vec<(usize, Rect, bool)>,
}

/// Marks an obstacle among a sheet's placements, and a prime tower.
const OBSTACLE: usize = usize::MAX;
const TOWER: usize = usize::MAX - 1;

impl Sheet {
    fn new(w: f64, h: f64, obstacle: Option<Rect>) -> Sheet {
        let mut s = Sheet { free: vec![Rect { x: 0.0, y: 0.0, w, h }], placed: Vec::new() };
        if let Some(r) = obstacle {
            s.place(OBSTACLE, r, false);
        }
        s
    }

    fn parts(&self) -> impl Iterator<Item = &(usize, Rect, bool)> {
        self.placed.iter().filter(|p| p.0 != OBSTACLE && p.0 != TOWER)
    }

    fn tower(&self) -> Option<Rect> {
        self.placed.iter().find(|p| p.0 == TOWER).map(|p| p.1)
    }

    /// This sheet with a prime tower of this side on it, its own or a new one, if there's room.
    fn with_tower(&self, side: f64, rule: Rule) -> Option<Sheet> {
        let mut s = self.clone();
        if s.tower().is_none() {
            let (_, rect, _) = s.find(side, side, rule)?;
            s.place(TOWER, rect, false);
        }
        Some(s)
    }

    /// The best spot for a w × h rectangle, as is or turned, with its score (lower is better).
    fn find(&self, w: f64, h: f64, rule: Rule) -> Option<Spot> {
        let e = 1e-9;
        let mut best: Option<Spot> = None;
        for f in &self.free {
            for (rw, rh, rot) in [(w, h, false), (h, w, true)] {
                if rw > f.w + e || rh > f.h + e {
                    continue;
                }
                let (dw, dh) = (f.w - rw, f.h - rh);
                let score = match rule {
                    Rule::ShortSide => (dw.min(dh), dw.max(dh)),
                    Rule::Area => (f.w * f.h - rw * rh, dw.min(dh)),
                    Rule::BottomLeft => (f.y + rh, f.x),
                };
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, Rect { x: f.x, y: f.y, w: rw, h: rh }, rot));
                }
            }
        }
        best
    }

    fn place(&mut self, item: usize, r: Rect, rot: bool) {
        let mut next = Vec::with_capacity(self.free.len() + 4);
        for f in &self.free {
            if !f.overlaps(&r) {
                next.push(*f);
                continue;
            }
            if r.x > f.x {
                next.push(Rect { w: r.x - f.x, ..*f });
            }
            if r.x + r.w < f.x + f.w {
                next.push(Rect { x: r.x + r.w, w: f.x + f.w - (r.x + r.w), ..*f });
            }
            if r.y > f.y {
                next.push(Rect { h: r.y - f.y, ..*f });
            }
            if r.y + r.h < f.y + f.h {
                next.push(Rect { y: r.y + r.h, h: f.y + f.h - (r.y + r.h), ..*f });
            }
        }
        let mut keep = vec![true; next.len()];
        for i in 0..next.len() {
            for j in 0..next.len() {
                if i != j && keep[j] && next[j].contains(&next[i]) && (next[i] != next[j] || i > j) {
                    keep[i] = false;
                    break;
                }
            }
        }
        self.free = next.into_iter().zip(keep).filter(|(_, k)| *k).map(|(f, _)| f).collect();
        self.placed.push((item, r, rot));
    }
}

/// Packs items onto as few plates as it can: MaxRects with quarter turns, tried with several
/// orderings and rules, keeping the fewest plates, then the lowest sum of plate heights (so tall
/// parts share plates and the other plates print quickly). A plate with a coloured part on it keeps
/// a square of side `tower` clear, unless the part needs the whole bed; as few plates as can be have one.
fn pack(items: &[Item], bed: [f64; 2], exclusion: Option<[f64; 4]>, tower: f64) -> Vec<Packed> {
    // Every part carries the gap on its right and back; the sheet gets one gap more to match.
    let area = [bed[0] - 2.0 * PLATE_EDGE + PART_GAP, bed[1] - 2.0 * PLATE_EDGE + PART_GAP];
    // The exclusion zone in sheet coordinates, 1 mm larger.
    let obstacle = exclusion.map(|[x0, y0, x1, y1]| {
        let (x0, y0) = ((x0 - PLATE_EDGE - 1.0).max(0.0), (y0 - PLATE_EDGE - 1.0).max(0.0));
        Rect { x: x0, y: y0, w: x1 - PLATE_EDGE + 1.0 - x0, h: y1 - PLATE_EDGE + 1.0 - y0 }
    });
    let dims = |it: &Item| (it.size[0] + PART_GAP, it.size[1] + PART_GAP);
    let fits = |it: &Item| {
        let (w, h) = dims(it);
        let e = 1e-6;
        (w <= area[0] + e && h <= area[1] + e) || (h <= area[0] + e && w <= area[1] + e)
    };
    let (big, ok): (Vec<usize>, Vec<usize>) = (0..items.len()).partition(|&i| !fits(&items[i]));

    let r = |v: f64| (v * 100.0).round() as i64;
    let by = |key: &dyn Fn(&Item) -> (i64, i64)| {
        let mut v = ok.clone();
        v.sort_by_key(|&i| (std::cmp::Reverse(key(&items[i])), items[i].part, items[i].copy));
        v
    };
    let tower = tower + PART_GAP;
    let mut orders = vec![
        by(&|i| (r(i.size[0] * i.size[1]), 0)),
        by(&|i| (r(i.size[0].max(i.size[1])), r(i.size[0].min(i.size[1])))),
        by(&|i| (r(i.height), r(i.size[0] * i.size[1]))),
        by(&|i| (r(i.size[0] + i.size[1]), r(i.height))),
    ];
    if ok.iter().any(|&i| items[i].coloured) {
        // Coloured parts first, too, so that they share plates.
        let mut first = orders.clone();
        first.iter_mut().for_each(|o| o.sort_by_key(|&i| !items[i].coloured));
        orders.extend(first);
    }
    let mut best: Option<(Score, Vec<Sheet>)> = None;
    for order in &orders {
        for rule in [Rule::ShortSide, Rule::Area, Rule::BottomLeft] {
            for across in [false, true] {
                let mut sheets: Vec<Sheet> = Vec::new();
                for &i in order {
                    let (w, h) = dims(&items[i]);
                    // The first plate it fits on, or (across) the best spot on any plate.
                    let coloured = items[i].coloured;
                    let mut pick: Option<(usize, Spot)> = None;
                    for (k, s) in sheets.iter().enumerate() {
                        let spot = match coloured && s.tower().is_none() {
                            true => s.with_tower(tower, rule).and_then(|s| s.find(w, h, rule)),
                            false => s.find(w, h, rule),
                        };
                        if let Some(f) = spot {
                            if pick.as_ref().is_none_or(|p| f.0 < p.1.0) {
                                pick = Some((k, f));
                            }
                            if !across {
                                break;
                            }
                        }
                    }
                    match pick {
                        Some((k, (_, rect, rot))) => {
                            if coloured && let Some(s) = sheets[k].with_tower(tower, rule) {
                                sheets[k] = s;
                            }
                            sheets[k].place(i, rect, rot);
                        }
                        None => {
                            // Clear of the exclusion zone and with a tower if it can be, else of
                            // whichever it can.
                            let empty = [obstacle, None].map(|o| Sheet::new(area[0], area[1], o));
                            let towered = empty.iter().filter_map(|s| s.with_tower(tower, rule));
                            let mut s = (towered.filter(|_| coloured).chain(empty.iter().cloned()))
                                .find(|s| s.find(w, h, rule).is_some())
                                .expect("fits an empty plate");
                            let (_, rect, rot) = s.find(w, h, rule).expect("it was found");
                            s.place(i, rect, rot);
                            sheets.push(s);
                        }
                    }
                }
                let heights: i64 =
                    sheets.iter().map(|s| s.parts().map(|p| r(items[p.0].height)).max().unwrap_or(0)).sum();
                // Then the emptiest last plate.
                let last = sheets.last().map_or(0, |s| s.parts().map(|p| r(p.1.w * p.1.h / 100.0)).sum());
                let towers = sheets.iter().filter(|s| s.tower().is_some()).count();
                let score = (sheets.len(), towers, heights, last);
                if best.as_ref().is_none_or(|b| score < b.0) {
                    best = Some((score, sheets));
                }
            }
        }
    }
    let mut out = Vec::new();
    for s in best.map(|b| b.1).unwrap_or_default() {
        let blocked = s.placed.iter().any(|p| p.0 == OBSTACLE);
        let mut placed: Vec<Placement> = s
            .parts()
            .map(|&(i, r, rot)| {
                let it = &items[i];
                let (w, h) = if rot { (it.size[1], it.size[0]) } else { (it.size[0], it.size[1]) };
                Placement {
                    part: it.part,
                    copy: it.copy,
                    centre: [PLATE_EDGE + r.x + w / 2.0, PLATE_EDGE + r.y + h / 2.0],
                    rotated: rot,
                }
            })
            .collect();
        let mut tower = s.tower().map(|r| Tower { min: [PLATE_EDGE + r.x, PLATE_EDGE + r.y], size: r.w - PART_GAP });
        let in_exclusion = exclusion.is_some() && !blocked;
        if !in_exclusion {
            centre_on_bed(&mut placed, &mut tower, items, bed, exclusion);
        }
        placed.sort_by_key(|p| (p.part, p.copy));
        out.push(Packed { items: placed, oversize: false, in_exclusion, tower });
    }
    for i in big {
        let it = &items[i];
        let rotated = it.size[0] > bed[0] && it.size[1] <= bed[0];
        let centre = [bed[0] / 2.0, bed[1] / 2.0];
        let items = vec![Placement { part: it.part, copy: it.copy, centre, rotated }];
        out.push(Packed { items, oversize: true, in_exclusion: exclusion.is_some(), tower: None });
    }
    out
}

/// Moves a plate's parts (and prime tower) together so their bounding box is centred on the bed, unless that
/// would push one into the exclusion zone (then it slides only as far as it can go clear).
fn centre_on_bed(
    placed: &mut [Placement],
    tower: &mut Option<Tower>,
    items: &[Item],
    bed: [f64; 2],
    exclusion: Option<[f64; 4]>,
) {
    let boxes: Vec<[f64; 4]> = placed
        .iter()
        .map(|p| {
            let it = items.iter().find(|i| i.part == p.part && i.copy == p.copy).expect("placed item");
            let half =
                if p.rotated { [it.size[1] / 2.0, it.size[0] / 2.0] } else { [it.size[0] / 2.0, it.size[1] / 2.0] };
            [p.centre[0] - half[0], p.centre[1] - half[1], p.centre[0] + half[0], p.centre[1] + half[1]]
        })
        .chain(tower.map(|t| [t.min[0], t.min[1], t.min[0] + t.size, t.min[1] + t.size]))
        .collect();
    let lo = [boxes.iter().map(|b| b[0]).fold(f64::MAX, f64::min), boxes.iter().map(|b| b[1]).fold(f64::MAX, f64::min)];
    let hi = [boxes.iter().map(|b| b[2]).fold(f64::MIN, f64::max), boxes.iter().map(|b| b[3]).fold(f64::MIN, f64::max)];
    let full = [(bed[0] - lo[0] - hi[0]) / 2.0, (bed[1] - lo[1] - hi[1]) / 2.0];
    let clear = |t: f64| {
        let shift = [full[0] * t, full[1] * t];
        exclusion.is_none_or(|[x0, y0, x1, y1]| {
            boxes.iter().all(|b| {
                let m = 0.5;
                b[0] + shift[0] >= x1 + m
                    || b[1] + shift[1] >= y1 + m
                    || b[2] + shift[0] <= x0 - m
                    || b[3] + shift[1] <= y0 - m
            })
        })
    };
    // The largest share of the full shift that keeps every part clear (packed spots are clear).
    let t = (0..=20).rev().map(|k| k as f64 / 20.0).find(|&t| clear(t)).unwrap_or(0.0);
    for p in placed.iter_mut() {
        p.centre = [p.centre[0] + full[0] * t, p.centre[1] + full[1] * t];
    }
    if let Some(w) = tower {
        w.min = [w.min[0] + full[0] * t, w.min[1] + full[1] * t];
    }
}

/// A placed part's footprint on its plate: [x0, y0, x1, y1] mm from the bed's front-left corner.
pub fn footprint(p: &Placement, stats: &PartStats) -> [f64; 4] {
    let [w, d, _] = stats.size;
    let (w, d) = if p.rotated { (d, w) } else { (w, d) };
    [p.centre[0] - w / 2.0, p.centre[1] - d / 2.0, p.centre[0] + w / 2.0, p.centre[1] + d / 2.0]
}
