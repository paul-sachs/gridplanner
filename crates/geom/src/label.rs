//! The text on label tabs: sized to fit its tab, and engraved in the tab's flat top.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gridplanner_core::{DIVIDER_T, Footprint, Inside, LabelText, Plan, StopKind, TAB_DEPTH, Turn, WallItem, WallRun};
use ttf_parser::{Face, OutlineBuilder};

use crate::bin::{FACE, face_of};
use crate::hollow::turned;
use crate::region::Region;

/// How deep the letters are, mm: three 0.2 mm layers, so they read clearly in one colour. Under
/// them a tab, thinnest near its front edge, is still 1.6 mm thick or more.
pub const LABEL_DEPTH: f64 = 0.6;
/// Capitals are this tall at most and at least, mm. At the least, the font's strokes and the
/// gaps in and between its letters are about as wide as a 0.4 mm nozzle's line.
pub const LABEL_CAP: [f64; 2] = [3.5, 6.0];
/// Flat left round the text, mm, clear of the tab's rounded edges: at the ends of a line along
/// the wall; and over and under it, and all round one turned sideways, which is short of room.
const MARGIN: f64 = 1.5;
const TIGHT: f64 = 1.0;
/// The support under the stacking lip hangs this far over a tab from the outer walls.
const LIP_OVER: f64 = 1.9;
/// The least room between two letters, for capitals 1 tall.
const GAP: f64 = 0.12;
/// Each of a letter's curves in this many lines, less those that move its outline under `SMOOTH` mm.
const CURVE: usize = 4;
const SMOOTH: f64 = 0.015;

static FONT: &[u8] = include_bytes!("../font/BarlowSemiCondensed-Bold-Latin.ttf");

/// Why a tab's text isn't engraved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelProblem {
    /// The font lacks these characters.
    Missing(String),
    /// It would be too small to print legibly.
    TooLong,
    /// The same, for being turned to run across the tab; `along` if it would fit turned back.
    Sideways { along: bool },
    /// Turned so, its letters are taller than the tab is wide.
    Narrow,
}

impl LabelProblem {
    pub fn message(&self) -> String {
        match self {
            LabelProblem::Missing(c) => {
                let list: Vec<String> = c.chars().map(|c| format!("“{c}”")).collect();
                format!("Labels can't show {}.", list.join(", "))
            }
            LabelProblem::TooLong => "Too long to print legibly on this tab. Shorten it or widen the tab.".into(),
            LabelProblem::Sideways { along } => {
                let or = if *along { " or turn it back" } else { "" };
                format!("Too long to print legibly sideways on this tab. Shorten it{or}.")
            }
            LabelProblem::Narrow => "The tab is too narrow for text turned sideways. Widen the tab.".into(),
        }
    }
}

type Ring = Vec<[f64; 2]>;

/// A line of text with its capitals 1 tall, standing on y = 0 from x = 0, and how far it goes
/// down and up from the middle of its capitals.
struct Line {
    letters: Vec<Vec<Ring>>,
    width: f64,
    down: f64,
    up: f64,
}

#[derive(Default)]
struct Rings(Vec<Ring>);

impl Rings {
    fn curve(&mut self, at: impl Fn(f64) -> [f64; 2]) {
        if let Some(r) = self.0.last_mut() {
            r.extend((1..=CURVE).map(|i| at(i as f64 / CURVE as f64)));
        }
    }

    fn from(&self) -> [f64; 2] {
        self.0.last().and_then(|r| r.last()).copied().unwrap_or_default()
    }
}

impl OutlineBuilder for Rings {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![[x as f64, y as f64]]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if let Some(r) = self.0.last_mut() {
            r.push([x as f64, y as f64]);
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.from(), [x1 as f64, y1 as f64], [x as f64, y as f64]);
        self.curve(|t| [0, 1].map(|k| (1.0 - t).powi(2) * a[k] + 2.0 * t * (1.0 - t) * b[k] + t * t * c[k]));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b) = (self.from(), [x1 as f64, y1 as f64]);
        let (c, d) = ([x2 as f64, y2 as f64], [x as f64, y as f64]);
        self.curve(|t| {
            let u = 1.0 - t;
            [0, 1].map(|k| u.powi(3) * a[k] + 3.0 * t * u * (u * b[k] + t * c[k]) + t.powi(3) * d[k])
        });
    }

    fn close(&mut self) {}
}

/// How near two letters come.
fn apart(a: &[Ring], b: &[Ring]) -> f64 {
    let near = |a: &[Ring], b: &[Ring]| {
        let mut out = f64::MAX;
        for (r, p) in b.iter().flat_map(|r| a.iter().flatten().map(move |p| (r, p))) {
            for (s, e) in r.iter().zip(r.iter().cycle().skip(1)) {
                let d = [e[0] - s[0], e[1] - s[1]];
                let u = [p[0] - s[0], p[1] - s[1]];
                let t = ((u[0] * d[0] + u[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
                out = out.min((u[0] - t * d[0]).hypot(u[1] - t * d[1]));
            }
        }
        out
    };
    near(a, b).min(near(b, a))
}

fn moved(letter: &[Ring], by: f64) -> Vec<Ring> {
    letter.iter().map(|r| r.iter().map(|p| [p[0] + by, p[1]]).collect()).collect()
}

/// `text` set in the label font, kept for the next time: a panel asks for it on every change.
fn line(text: &str) -> Result<Rc<Line>, LabelProblem> {
    type Seen = HashMap<String, Result<Rc<Line>, LabelProblem>>;
    thread_local!(static SEEN: RefCell<Seen> = RefCell::default());
    if let Some(l) = SEEN.with_borrow(|s| s.get(text).cloned()) {
        return l;
    }
    let l = set(text).map(Rc::new);
    SEEN.with_borrow_mut(|s| {
        if s.len() >= 256 {
            s.clear();
        }
        s.insert(text.to_string(), l.clone());
    });
    l
}

fn set(text: &str) -> Result<Line, LabelProblem> {
    let face = Face::parse(FONT, 0).expect("the label font is sound");
    let mut missing = String::new();
    for c in text.chars().filter(|c| face.glyph_index(*c).is_none()) {
        if !missing.contains(c) {
            missing.push(c);
        }
    }
    if !missing.is_empty() {
        return Err(LabelProblem::Missing(missing));
    }
    let cap = face.capital_height().expect("the label font has a capital height") as f64;
    let mut letters: Vec<Vec<Ring>> = Vec::new();
    let mut x = 0.0;
    let mut spaced = true;
    for g in text.chars().filter_map(|c| face.glyph_index(c)) {
        let mut rings = Rings::default();
        face.outline_glyph(g, &mut rings);
        let wide = face.glyph_hor_advance(g).unwrap_or(0) as f64 / cap;
        if rings.0.is_empty() {
            (x, spaced) = (x + wide, true);
            continue;
        }
        let rings: Vec<Ring> = rings.0.iter().map(|r| r.iter().map(|p| p.map(|v| v / cap)).collect()).collect();
        if let Some(last) = letters.last().filter(|_| !spaced) {
            for _ in 0..8 {
                let short = GAP - apart(last, &moved(&rings, x));
                if short < 1e-3 {
                    break;
                }
                x += short;
            }
        }
        letters.push(moved(&rings, x));
        (x, spaced) = (x + wide, false);
    }
    // From its first letter's edge to its last one's.
    let xs = || letters.iter().flatten().flatten().map(|p| p[0]);
    let (lo, hi) = (xs().fold(f64::MAX, f64::min), xs().fold(f64::MIN, f64::max));
    let reach = |sign: f64| letters.iter().flatten().flatten().map(|p| sign * (p[1] - 0.5)).fold(0.5, f64::max);
    let (down, up) = (reach(-1.0), reach(1.0));
    let letters: Vec<Vec<Ring>> = letters.iter().map(|l| moved(l, -lo)).collect();
    Ok(Line { width: if letters.is_empty() { 0.0 } else { hi - lo }, letters, down, up })
}

/// The flat of a tab that shows from above: from, to along its wall, and out from the wall's face.
fn room(run: Option<&WallRun>, it: &WallItem) -> ([f64; 2], [f64; 2]) {
    let by = |u: f64| match run.and_then(|r| r.stop_at(u)) {
        Some(StopKind::Corner) => FACE + LIP_OVER,
        Some(StopKind::Divider | StopKind::Free) => DIVIDER_T / 2.0,
        _ => 0.0,
    };
    let back = if run.is_none_or(|r| r.outer) { LIP_OVER } else { 0.0 };
    ([it.from + by(it.from), it.to - by(it.to)], [back, TAB_DEPTH])
}

fn sized(run: Option<&WallRun>, it: &WallItem) -> Result<(Rc<Line>, f64), LabelProblem> {
    let line = line(&it.text)?;
    let ([from, to], [back, front]) = room(run, it);
    let (wide, deep) = (to - from, front - back);
    let along = (wide - 2.0 * MARGIN) / line.width.max(1e-9);
    if it.turn.is_sideways() {
        let long = (deep - 2.0 * TIGHT) / line.width.max(1e-9);
        let tall = (wide / 2.0 - TIGHT) / line.up.max(line.down);
        let cap = LABEL_CAP[1].min(long).min(tall);
        return if cap >= LABEL_CAP[0] {
            Ok((line, cap))
        } else if long < LABEL_CAP[0] {
            Err(LabelProblem::Sideways { along: along >= LABEL_CAP[0] })
        } else {
            Err(LabelProblem::Narrow)
        };
    }
    // Upside down, an accent on a capital comes nearer the tab's front edge than a tail does.
    let near = if it.turn == Turn::default() { line.down } else { line.up };
    let cap = LABEL_CAP[1].min(along).min((deep / 2.0 - TIGHT) / near);
    if cap < LABEL_CAP[0] { Err(LabelProblem::TooLong) } else { Ok((line, cap)) }
}

/// How tall the capitals of a tab's text are, mm, as it is engraved; or why it isn't. None for a
/// tab with no text.
pub fn label_size(fp: &Footprint, inside: &Inside, it: &WallItem) -> Option<Result<f64, LabelProblem>> {
    (!it.text.is_empty()).then(|| sized(inside.run_of(fp, it).as_ref(), it).map(|s| s.1))
}

/// The tabs of a plan whose text isn't engraved: each one's bin, its text and why.
pub fn label_problems(plan: &Plan) -> Vec<(u32, LabelText, LabelProblem)> {
    let mut out = Vec::new();
    for b in plan.bins.iter().filter(|b| b.has_room_inside() && b.inside.pockets.is_empty()) {
        let fp = plan.footprint(b);
        for it in &b.inside.tabs {
            if let Some(Err(e)) = label_size(&fp, &b.inside, it) {
                out.push((b.id, it.text, e));
            }
        }
    }
    out
}

/// Every tab's lettering in plan, where the bin is built (`off` moves the footprint's mm there). It
/// reads the right way up from the side the tab faces, less its `turn` about its middle.
pub(crate) fn lettering(fp: &Footprint, inside: &Inside, off: [f64; 2]) -> Region {
    let mut out = Region::default();
    for it in inside.tabs.iter().filter(|it| !it.text.is_empty()) {
        let run = inside.run_of(fp, it);
        let Ok((line, cap)) = sized(run.as_ref(), it) else { continue };
        let ([from, to], [back, front]) = room(run.as_ref(), it);
        let c = it.point((from + to) / 2.0, face_of(run.as_ref()) + (back + front) / 2.0);
        for letter in &line.letters {
            // (The font's outlines run clockwise.)
            let place = |p: &[f64; 2]| {
                let p = it.turn.apply([(p[0] - line.width / 2.0) * cap, (p[1] - 0.5) * cap]);
                let [x, y] = turned(it.facing, p);
                crate::region::snap([c[0] + off[0] + x, c[1] + off[1] + y])
            };
            let rings = letter.iter().map(|r| r.iter().rev().map(place).collect()).collect();
            out.0.extend(Region(rings).merged().simple(SMOOTH).0);
        }
    }
    out
}
