//! The space inside a bin, built height by height (see `stack`): the cavity less its dividers,
//! scoops, label tabs and raised floors (or, in a filled bin, its pockets), with every edge
//! between them rounded. Seams are rounded as a ball of the fillet's radius rolling about the
//! space leaves them: whatever meets there, the ball touches both sides, so one rule rounds a wall
//! into a floor, a scoop's end into a wall and a step's foot alike.

use std::collections::HashMap;
use std::rc::Rc;

use gridplanner_core::Facing;

use crate::region::{Region, unsnap};

/// A quarter turn of the rolling ball, or of a rounded edge's section, in this many facets.
pub(crate) const FACETS: usize = 6;
/// Rounds smaller than this are left out.
const ROUND_MIN: f64 = 0.15;

/// A finger scoop: a quarter-round of radius `r` between its wall and the floor, from `u` to
/// `u` along a wall whose face is at `face` in its own frame (reaching toward -v).
pub(crate) struct Scoop {
    pub facing: Facing,
    pub u: [f64; 2],
    pub face: f64,
    /// How far back into the wall it runs.
    pub back: f64,
    pub r: f64,
    /// Which ends stand in the open.
    pub free: [bool; 2],
}

/// A label tab in its wall's frame: flat on top, its front `edge` mm thick, its underside
/// sloping back to the wall at 45°.
pub(crate) struct Tab {
    pub facing: Facing,
    pub u: [f64; 2],
    pub face: f64,
    pub back: f64,
    pub depth: f64,
    pub edge: f64,
    pub free: [bool; 2],
}

/// A floor that rises toward one side: `path` is its section as (out from `line`, height)
/// points, rising or level all the way.
pub(crate) struct Rise {
    pub side: usize,
    pub line: f64,
    pub path: Vec<[f64; 2]>,
}

/// A pocket in a filled bin: what is cut from `floor` up, and what from each deeper floor.
pub(crate) struct Sunk {
    pub cut: Region,
    pub floor: f64,
    pub deeper: Vec<(f64, Region)>,
    /// The largest fillet for it.
    pub fillet: f64,
}

pub(crate) struct Hollow<'a> {
    /// The cavity's plan inside its walls.
    pub room: Region,
    /// Its floor, and the top of its insides, just under the stacking lip.
    pub floor: f64,
    pub top: f64,
    /// Divider walls, in plan.
    pub walls: Region,
    pub scoops: Vec<Scoop>,
    pub tabs: Vec<Tab>,
    pub rises: Vec<Rise>,
    /// Set for a bin filled solid but for its pockets; then `walls`, `scoops` and `tabs` are
    /// swallowed by the fill.
    pub pockets: Option<Vec<Sunk>>,
    /// The seams' radius and the largest a dividers' or tabs' edge is rounded; 0 for none.
    pub fillet: f64,
    pub edge: f64,
    /// The cavity's plan higher up, where the lip's support comes in, and the heights where it
    /// changes from `narrows` on.
    pub narrows: f64,
    pub narrow: &'a dyn Fn(f64) -> Region,
    /// Where an outside corner comes in over a rising floor, the plan that keeps the walls whole.
    /// It matters up to where the undersides have come out to the walls.
    pub keep: Option<(f64, &'a dyn Fn(f64) -> Region)>,
    /// The heights where undersides are level, so that it widens at once.
    pub ledges: Vec<f64>,
    /// Where a ball's centre can be by that plan, by its height and radius.
    pub kept: std::cell::RefCell<HashMap<[i64; 2], Region>>,
}

/// A point in a wall item's own frame in the bin's (see `bin::turn`).
pub(crate) fn turned(f: Facing, [u, v]: [f64; 2]) -> [f64; 2] {
    match f {
        Facing::Front => [u, v],
        Facing::Back => [-u, -v],
        Facing::Right => [-v, u],
        Facing::Left => [v, -u],
    }
}

/// The plan of an item from `u[0]` to `u[1]` along its wall, its free ends' edges rounded `r`,
/// grown all round by `by`. `reach(short)` is how far out from its face its section is where
/// it is `short` of its full size (over it, if negative), square to its surface.
fn item_plan(
    f: Facing,
    u: [f64; 2],
    free: [bool; 2],
    [face, back]: [f64; 2],
    r: f64,
    by: f64,
    reach: impl Fn(f64) -> Option<f64>,
) -> Region {
    let r = r.min((u[1] - u[0]) / 2.0 - 0.05).max(0.0);
    // Round a free end: how far in from it, and how short the section is there.
    let steps: Vec<[f64; 2]> = if r + by < ROUND_MIN {
        vec![[0.0, 0.0]]
    } else {
        (0..=FACETS)
            .map(|i| {
                let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64).sin_cos();
                [r - (r + by) * c, r - (r + by) * s]
            })
            .collect()
    };
    let mut edge: Vec<[f64; 2]> = Vec::new();
    if free[0] {
        edge.extend(steps.iter().filter_map(|&[e, short]| Some([u[0] + e, reach(short)?])));
    } else if let Some(v) = reach(-by) {
        edge.push([u[0], v]);
    }
    if free[1] {
        edge.extend(steps.iter().rev().filter_map(|&[e, short]| Some([u[1] - e, reach(short)?])));
    } else if let Some(v) = reach(-by) {
        edge.push([u[1], v]);
    }
    let (Some(a), Some(b)) = (edge.first().copied(), edge.last().copied()) else { return Region::default() };
    let back = face + back;
    let mut poly = vec![[a[0], back]];
    poly.extend(edge.iter().map(|&[u, v]| [u, face - v]));
    poly.push([b[0], back]);
    Region::ring(&poly.into_iter().map(|p| turned(f, p)).collect::<Vec<_>>())
}

impl Scoop {
    /// Its plan at height `z` over a floor at `floor`, its free ends rounded `round`, grown by `by`.
    fn plan(&self, floor: f64, z: f64, round: f64, by: f64) -> Region {
        let h = z - floor;
        if h < -1e-9 {
            return Region::default();
        }
        item_plan(self.facing, self.u, self.free, [self.face, self.back], round, by, |short| {
            // Its face is the inside of a circle; up beyond the middle it stays on the wall.
            let q = (self.r + short).powi(2) - (self.r - h).max(0.0).powi(2);
            let v = if q < 0.0 { self.r } else { self.r - q.sqrt() };
            (v > 1e-6).then_some(v)
        })
    }
}

impl Tab {
    /// The heights where its underside starts at the wall and bends into its front.
    fn heights(&self, top: f64) -> [f64; 2] {
        [top - self.edge - self.depth, top - self.edge]
    }

    /// The middle of the round between its underside and its front, `round` across.
    fn centre(&self, top: f64, round: f64) -> f64 {
        top - self.edge + round * (std::f64::consts::PI / 8.0).tan()
    }

    /// Its plan at height `z` as if it ran on up past its top at `top`, its front's lower edge
    /// and free ends rounded `round`, grown by `by`.
    fn plan(&self, top: f64, z: f64, round: f64, by: f64) -> Region {
        let under = top - self.edge;
        let down = self.centre(top, round) - z;
        item_plan(self.facing, self.u, self.free, [self.face, self.back], round, by, |short| {
            let rho = round - short;
            let v = if down <= 0.0 {
                self.depth - short
            } else if down < rho * std::f64::consts::FRAC_1_SQRT_2 {
                self.depth - round + (rho * rho - down * down).max(0.0).sqrt()
            } else {
                self.depth - (under - z) - short * std::f64::consts::SQRT_2
            };
            (v > 1e-6).then_some(v)
        })
    }
}

impl Rise {
    /// How far out its floor is when it passes height `z`, if it gets there.
    fn out(&self, z: f64) -> Option<f64> {
        let z = z + 1e-9;
        let i = self.path.iter().position(|p| p[1] > z)?;
        if i == 0 {
            return Some(self.path[0][0]);
        }
        let ([u0, z0], [u1, z1]) = (self.path[i - 1], self.path[i]);
        Some(u0 + (z - z0) / (z1 - z0) * (u1 - u0))
    }

    /// How high its floor is `u` out, where it slopes.
    fn height(&self, u: f64) -> Option<f64> {
        let w = self.path.windows(2).find(|w| w[0][0] <= u && u < w[1][0] && w[1][1] > w[0][1])?;
        Some(w[0][1] + (u - w[0][0]) / (w[1][0] - w[0][0]) * (w[1][1] - w[0][1]))
    }

    /// How steeply it slopes there.
    fn slope(&self, u: f64) -> Option<f64> {
        let w = self.path.windows(2).find(|w| w[0][0] <= u && u < w[1][0] && w[1][1] > w[0][1])?;
        Some((w[1][1] - w[0][1]) / (w[1][0] - w[0][0]))
    }

    /// The ground at height `z` its floor stands higher than, grown by `by`.
    pub fn plan(&self, z: f64, by: f64) -> Region {
        let n = if by > 0.0 { 24 } else { 0 };
        let u = (0..=n)
            .filter_map(|i| {
                let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / 24.0).sin_cos();
                Some(self.out(z - by * s)? - by * c)
            })
            .fold(f64::MAX, f64::min);
        if u == f64::MAX {
            return Region::default();
        }
        let (near, far, wide) = (self.line, 500.0, 500.0);
        match self.side {
            0 => Region::rect(near - far, -wide, near - u, wide),
            1 => Region::rect(-wide, near - far, wide, near - u),
            2 => Region::rect(near + u, -wide, near + far, wide),
            _ => Region::rect(-wide, near + u, wide, near + far),
        }
    }
}

/// One closed-off part of the space: a compartment or a pocket.
struct Part {
    plan: Region,
    /// Its flat floors and what each opens, lowest first.
    floors: Vec<(f64, Region)>,
    r: f64,
    /// Smaller balls for the slots in it that one of radius `r` can't get into, such as past the
    /// end of a divider that stops just short of a wall, and how far round those each is for.
    slots: Vec<(Part, Region)>,
}

impl Part {
    fn new(plan: Region, floors: Vec<(f64, Region)>, r: f64) -> Part {
        let all = room_for(&plan, r);
        let open = plan.open(r);
        if r < ROUND_MIN || all == r || open.area() < plan.area() / 2.0 {
            return Part { plan, floors, r: all, slots: Vec::new() };
        }
        let tight = plan.minus(&open).pieces().into_iter().filter(|p| p.area() >= CORNER * r * r);
        let tight = Region(tight.flat_map(|p| p.0).collect());
        // Down to the one that fits by steps, so the seams' rounds narrow little by little.
        let steps = [0.75, 0.5, 0.25, 0.0].map(|k| all + k * (r - all));
        let slots = steps
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                let near = tight.grow(0.1 + 0.4 * (steps.len() - i) as f64).intersect(&plan);
                (Part { plan: plan.clone(), floors: floors.clone(), r, slots: Vec::new() }, near)
            })
            .collect();
        Part { plan, floors, r, slots }
    }
}

/// What a ball of radius `r` can't reach of a plan is a corner if it is smaller than this times `r`
/// squared.
const CORNER: f64 = 0.7;

/// The largest radius up to `r` that a ball can have and still reach everywhere in `plan` but
/// its corners: smaller for a narrow part.
fn room_for(plan: &Region, r: f64) -> f64 {
    if r < ROUND_MIN {
        return 0.0;
    }
    for k in [1.0, 0.8, 0.65, 0.5, 0.35, 0.25, 0.2] {
        let s = r * k;
        if s < ROUND_MIN {
            break;
        }
        if plan.minus(&plan.open(s)).pieces().iter().all(|p| p.area() < CORNER * s * s) {
            return s;
        }
    }
    0.0
}

/// A pocket's plan with the corners of the solid round it (where a finger hole breaks into its
/// outline, an island's) rounded by up to `r`, unless that would cut through what stands there.
fn eased(plan: &Region, r: f64) -> Region {
    for k in [1.0, 0.7, 0.5, 0.35] {
        if r * k < ROUND_MIN {
            break;
        }
        let grown = plan.grow(r * k);
        if grown.0.len() == plan.0.len() {
            return grown.shrink(r * k).union(plan);
        }
    }
    plan.clone()
}

/// A ball rolling about inside a shape, given where its centre can be at each height.
pub(crate) struct Ball<'a> {
    pub r: f64,
    /// Where the centre can be at a height; and the shape itself, for a ball of no size.
    pub centre: Box<dyn Fn(f64) -> Region + 'a>,
    pub plan: Box<dyn Fn(f64) -> Region + 'a>,
    /// Heights of the centre to try: resting on each flat, and up each slope.
    pub heights: Vec<f64>,
    /// Those it touches the shape's slopes from at a given height.
    pub touching: Box<dyn Fn(f64) -> Vec<f64> + 'a>,
    /// Heights between which the centre's plan doesn't change: [from, to).
    pub steady: Vec<[f64; 2]>,
    /// Whether the shape narrows anywhere going up, so the ball may hang under something.
    pub over: bool,
    pub seen: HashMap<i64, Rc<Region>>,
}

impl Ball<'_> {
    fn centre(&mut self, z: f64) -> Rc<Region> {
        let k = match self.steady.iter().position(|s| z >= s[0] - 1e-7 && z < s[1] - 1e-7) {
            Some(i) => i64::MIN + i as i64,
            None => (z * 1e7).round() as i64,
        };
        self.seen.entry(k).or_insert_with(|| Rc::new((self.centre)(z))).clone()
    }

    /// What the ball reaches at height `z`: the shape's plan there with its seams rounded.
    pub fn reach(&mut self, z: f64) -> Region {
        if self.r < ROUND_MIN {
            return (self.plan)(z);
        }
        let r = self.r;
        let lo = if self.over { z - r } else { z };
        let mut at: Vec<f64> = self.heights.iter().copied().filter(|c| *c >= lo - 1e-7 && *c <= z + r + 1e-7).collect();
        at.push(z);
        let slid = (self.touching)(z);
        if !slid.is_empty() {
            // Along a slope, the same places at every height, so its seam runs straight up.
            let n = FACETS as i32;
            let from = if self.over { -n } else { 0 };
            at.extend((from..=n).map(|i| z + r * (std::f64::consts::FRAC_PI_2 * i as f64 / n as f64).sin()));
        }
        at.extend(slid);
        let mut need: Vec<(Rc<Region>, f64)> = Vec::new();
        for c in at {
            let rho = (r * r - (c - z) * (c - z)).max(0.0).sqrt();
            let p = self.centre(c);
            if p.is_empty() {
                continue;
            }
            match need.iter_mut().find(|n| Rc::ptr_eq(&n.0, &p)) {
                Some(n) => n.1 = n.1.max(rho),
                None => need.push((p, rho)),
            }
        }
        // Widest first, as it covers most of the rest.
        need.sort_by(|a, b| b.1.total_cmp(&a.1));
        Region::all(need.iter().map(|(c, rho)| c.grow(*rho)).collect()).simple(SMOOTH)
    }
}

/// Rounds are smoothed to within this, mm: finer than they print, coarser than the ball's steps.
const SMOOTH: f64 = 0.006;
/// This little below a level floor, the space hasn't opened onto it yet, mm.
const JUST: f64 = 3e-7;
/// How far apart the ball is tried along a slope, mm.
const STEP: f64 = 0.3;

/// Where a ball of radius `r` can be with its centre at `z`, inside a shape of flat floors
/// only (each floor's height and the plan above it): the ball sliced where the plan changes.
fn over_floors(floors: &[(f64, Region)], z: f64, r: f64) -> Region {
    let mut out: Option<Region> = None;
    for (i, (f, plan)) in floors.iter().enumerate() {
        // The widest slice between this floor and the next.
        let next = floors.get(i + 1).map_or(f64::MAX, |n| n.0);
        if z - r >= next - 1e-7 {
            continue;
        }
        if i == 0 && z - r < f - 1e-7 {
            return Region::default();
        }
        let h = if z >= next { z - next } else { (f - z).max(0.0) };
        if h >= r {
            break;
        }
        let p = plan.shrink((r * r - h * h).sqrt());
        out = Some(out.map_or(p.clone(), |o| o.intersect(&p)));
    }
    out.unwrap_or_default()
}

impl Hollow<'_> {
    /// The ball for one part of the space.
    fn ball<'a>(&'a self, part: &'a Part) -> Ball<'a> {
        let r = part.r;
        let mut heights: Vec<f64> = part.floors.iter().map(|f| f.0 + r).collect();
        let mut moves: Vec<[f64; 2]> = part.floors.iter().skip(1).map(|f| [f.0 - r, f.0 + r]).collect();
        moves.extend(part.floors.iter().map(|f| [f.0 + r, f.0 + r]));
        let mut slopes: Vec<f64> = Vec::new();
        for rise in &self.rises {
            let ends = rise.path.first().zip(rise.path.last());
            moves.extend(ends.map(|(a, b)| [a[1] - r, b[1] + r]));
            for w in rise.path.windows(2) {
                let (run, up) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                if up < 1e-9 {
                    heights.push(w[0][1] + r);
                } else if run > 1e-9 {
                    // The ball touches a slope from square above it.
                    let lift = r * run / run.hypot(up);
                    slopes.push(lift);
                    heights.extend([w[0][1] + lift, w[1][1] + lift]);
                }
            }
            // In the seam between a slope and a wall it touches both.
            let off = |p: [f64; 2]| [rise.line - p[0], rise.line - p[1], p[0] - rise.line, p[1] - rise.line][rise.side];
            let mut us: Vec<f64> = self.walls.0.iter().chain(&part.plan.0).flatten().map(|p| off(unsnap(*p))).collect();
            us.sort_by(f64::total_cmp);
            us.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            for u in us.iter().flat_map(|u| [u - r, u + r]) {
                if let Some((z, slope)) = rise.height(u).zip(rise.slope(u)) {
                    heights.push(z + r * slope.hypot(1.0));
                }
            }
        }
        let scoops: Vec<&Scoop> = self
            .scoops
            .iter()
            .filter(|s| self.pockets.is_none() && s.plan(self.floor, self.floor, 0.0, 0.0).touches(&part.plan))
            .collect();
        for s in &scoops {
            let n = ((s.r - r) * std::f64::consts::FRAC_PI_2 / STEP).ceil().max(1.0) as usize;
            heights.extend((1..n).map(|i| {
                let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
                self.floor + s.r - (s.r - r) * a.cos()
            }));
            moves.push([self.floor, self.floor + s.r + r]);
        }
        let tabs: Vec<&Tab> = self
            .tabs
            .iter()
            .filter(|t| self.pockets.is_none() && t.plan(self.top, self.top, 0.0, 0.0).touches(&part.plan))
            .collect();
        for t in &tabs {
            let [low, under] = t.heights(self.top);
            // Between it and its wall, touching both; then out along it.
            heights.push(low + r * (1.0 - std::f64::consts::SQRT_2));
            let lift = r * std::f64::consts::FRAC_1_SQRT_2;
            let n = ((under - low) * std::f64::consts::SQRT_2 / STEP).ceil() as usize;
            heights.extend((0..=n).map(|i| low + (under - low) * i as f64 / n as f64 - lift));
            let c = t.centre(self.top, self.edge);
            heights.extend(
                (0..=FACETS)
                    .map(|i| c - (self.edge + r) * (std::f64::consts::FRAC_PI_4 * i as f64 / FACETS as f64).sin()),
            );
            moves.push([low - 2.0 * r, c]);
        }
        let over = !tabs.is_empty();
        // Between moves nothing changes.
        moves.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut steady = Vec::new();
        let mut from = f64::MIN;
        for [a, b] in moves {
            if a > from + 1e-7 {
                steady.push([from, a]);
            }
            from = from.max(b);
        }
        steady.push([from, f64::MAX]);
        // Its walls and flat floors take the longest to work out, and don't change often.
        let floors: std::cell::RefCell<HashMap<i64, Region>> = Default::default();
        let single = part.floors.len() == 1;
        let (few, tabs2) = (scoops.clone(), tabs.clone());
        let centre = move |z: f64| {
            let k = if single { (z - part.floors[0].0 >= r - 1e-7) as i64 } else { (z * 1e7).round() as i64 };
            let mut seen = floors.borrow_mut();
            let p = seen.entry(k).or_insert_with(|| over_floors(&part.floors, z, r));
            if p.is_empty() {
                return Region::default();
            }
            let mut solid = Region::default();
            solid.0.extend(self.rises.iter().flat_map(|i| i.plan(z, r).0));
            solid.0.extend(few.iter().flat_map(|i| i.plan(self.floor, z, self.fillet, r).0));
            solid.0.extend(tabs2.iter().flat_map(|i| i.plan(self.top, z, self.edge, r).0));
            let mut p = p.minus(&solid);
            if let Some((_, keep)) = self.keep.filter(|k| z - r < k.0) {
                // The same for every part, and slow to work out.
                let mut kept = self.kept.borrow_mut();
                let kept = kept.entry([z, r].map(|v| (v * 1e7).round() as i64)).or_insert_with(|| {
                    let turns =
                        (0..=FACETS).map(|i| r * (std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64).sin());
                    let ledges = self.ledges.iter().map(|l| z - l + 1e-6).filter(|h| *h > 0.0 && *h < r);
                    let shrunk = |h: f64| keep(z - h).shrink((r * r - h * h).max(0.0).sqrt());
                    turns.chain(ledges).map(shrunk).reduce(|a, b| a.intersect(&b)).unwrap_or_default()
                });
                p = p.intersect(kept);
            }
            p
        };
        let bowls: Vec<f64> = scoops.iter().map(|s| s.r).collect();
        let touching = move |z: f64| {
            let mut out: Vec<f64> = slopes.iter().map(|l| z + l).collect();
            for &b in &bowls {
                let left = b - (z - self.floor);
                if left > 0.0 {
                    out.push(self.floor + b - left * (b - r) / b);
                }
            }
            if over {
                out.push(z - r * std::f64::consts::FRAC_1_SQRT_2);
            }
            out
        };
        let plan = move |z: f64| {
            let Some((_, p)) = part.floors.iter().rfind(|f| z >= f.0 - 1e-9) else { return Region::default() };
            let mut solid = Region::default();
            solid.0.extend(self.rises.iter().flat_map(|i| i.plan(z, 0.0).0));
            solid.0.extend(scoops.iter().flat_map(|i| i.plan(self.floor, z, self.fillet, 0.0).0));
            solid.0.extend(tabs.iter().flat_map(|i| i.plan(self.top, z, self.edge, 0.0).0));
            let p = p.minus(&solid);
            match self.keep {
                Some((to, keep)) if z < to => p.intersect(&keep(z)),
                _ => p,
            }
        };
        Ball {
            r,
            centre: Box::new(centre),
            plan: Box::new(plan),
            heights,
            touching: Box::new(touching),
            steady,
            over,
            seen: HashMap::new(),
        }
    }

    /// The space's plan at each height it needs, bottom to top, up to `top`: ready for
    /// `stack` once the lip's profile is put over it.
    pub fn levels(&self) -> Vec<(f64, Region)> {
        let mut parts: Vec<Part> = Vec::new();
        let mut rims: Vec<f64> = Vec::new();
        match &self.pockets {
            None => {
                for plan in self.room.minus(&self.walls).pieces() {
                    let r = self.fillet.min(self.narrows - self.floor - 0.2);
                    parts.push(Part::new(plan.clone(), vec![(self.floor, plan)], r));
                }
            }
            Some(pockets) => {
                for p in pockets {
                    let p_fillet = p.fillet;
                    let mut all = p.cut.intersect(&self.room);
                    for (_, d) in &p.deeper {
                        all = all.union(&d.intersect(&self.room));
                    }
                    for plan in all.pieces().iter().map(|p| eased(p, p_fillet)) {
                        let mut floors = vec![(p.floor, plan.clone())];
                        for (z, d) in p.deeper.iter().filter(|d| d.0 < p.floor - 1e-6) {
                            let d = eased(&d.intersect(&plan), self.fillet).intersect(&plan);
                            floors.push((*z, d.clone()));
                            // Its rim, where it breaks into the floor above, rounded over.
                            let e = self.fillet.min((p.floor - z) / 2.0);
                            if e >= ROUND_MIN {
                                floors.extend((1..FACETS).map(|i| {
                                    let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64).sin_cos();
                                    let z = p.floor - e + e * s;
                                    rims.push(z);
                                    (z, d.grow(e - e * c).intersect(&plan))
                                }));
                            }
                        }
                        floors.sort_by(|a, b| a.0.total_cmp(&b.0));
                        parts.push(Part::new(plan, floors, p.fillet.min(self.top - p.floor - 0.2)));
                    }
                }
            }
        }
        let edge = self.top_edge(&parts);
        type Slots<'a> = Vec<(Ball<'a>, &'a Region)>;
        let mut balls: Vec<(Ball, Slots)> = parts
            .iter()
            .map(|p| (self.ball(p), p.slots.iter().map(|(p, near)| (self.ball(p), near)).collect()))
            .collect();
        let every =
            balls.iter_mut().flat_map(|(b, slots)| std::iter::once(b).chain(slots.iter_mut().map(|s| &mut s.0)));
        let rests: Vec<f64> = every.flat_map(|b| self.rests(b)).collect();
        let mut at = |z: f64, below: bool| {
            let mut all = Region::default();
            for (ball, slots) in &mut balls {
                let y = if below { z - JUST } else { z };
                let mut p = ball.reach(y);
                for (ball, near) in slots {
                    p = p.union(&ball.reach(y).intersect(near));
                }
                // Ridges left between the ball's ways past something, rounded too.
                if ball.r >= ROUND_MIN && self.edge >= ROUND_MIN && !p.is_convex() {
                    // (Little over a slope, where it would close a groove all at once.)
                    let e = self.edge * if self.rises.is_empty() { 1.0 } else { 0.1 };
                    p = p.grow(e).shrink(e);
                }
                // The insides' top edges, rounded over.
                let up = z - (self.top - edge);
                if edge > 0.0 && up > 1e-9 {
                    p = p.grow(edge - (edge * edge - up * up).max(0.0).sqrt());
                    // (Not a floor's that rises on past there.)
                    p = self.rises.iter().fold(p, |p, r| p.minus(&r.plan(z, 0.0)));
                }
                all.0.extend(p.0);
            }
            let p = all.merged();
            if z <= self.narrows + 1e-9 { p.intersect(&self.room) } else { p.intersect(&(self.narrow)(z)) }
        };
        let mut out: Vec<(f64, Region)> = Vec::new();
        for (z, flat) in self.heights(&parts, &rims, &rests, edge) {
            let below = at(z, flat);
            // More between, where the space opens out or closes faster than its slopes do: down a
            // groove too narrow for the ball, say.
            let mut todo = vec![(z, below)];
            while let (Some((z0, p0)), Some((z1, p1))) = (out.last(), todo.last()) {
                let gap = z1 - z0;
                let near = 2.2 * gap + 0.25;
                let far = |a: &Region, b: &Region| {
                    let new = |p: Region| !p.touches(b);
                    (b.is_empty() || a.0.len() + b.0.len() > 2 && a.pieces().into_iter().any(new))
                        || !a.minus(&b.grow(near)).is_empty()
                };
                if gap > 0.1 && p0 != p1 && !(p0.is_empty() && p1.is_empty()) && (far(p1, p0) || far(p0, p1)) {
                    let z = z0 + gap / 2.0;
                    let p = at(z, false);
                    todo.push((z, p));
                } else {
                    out.extend(todo.pop());
                    if todo.is_empty() {
                        break;
                    }
                }
            }
            out.extend(todo);
            if flat {
                out.push((z, at(z, false)));
            }
        }
        out
    }

    /// Where a ball comes to rest over a slope with something standing on it: down in the groove
    /// between the two, short of the floor, or up under a tab. Tells it to try there, and gives the
    /// heights to take plans at round it.
    fn rests(&self, ball: &mut Ball) -> Vec<f64> {
        let mut out = Vec::new();
        if ball.r < ROUND_MIN || self.pockets.is_some() {
            return out;
        }
        let r = ball.r;
        for rise in &self.rises {
            let Some((a, b)) = rise.path.first().zip(rise.path.last()) else { continue };
            let n = ((b[1] - a[1]) / 0.5).ceil() as usize;
            let at = |i: usize| a[1] + r + (b[1] - a[1]) * i as f64 / n as f64;
            for i in 0..n {
                let (p, q) = (ball.centre(at(i)), ball.centre(at(i + 1)));
                let outer = |p: &Region| p.0.iter().filter(|r| r.len() > 2).count();
                if outer(&p) + outer(&q) < 2 && p.is_empty() == q.is_empty() || p == q {
                    continue;
                }
                let mut rest = |ball: &mut Ball, from: f64, to: f64, there: &dyn Fn(&Region) -> bool| {
                    let (mut out_of, mut into) = (from, to);
                    for _ in 0..12 {
                        let z = (out_of + into) / 2.0;
                        if there(&ball.centre(z)) { into = z } else { out_of = z }
                    }
                    ball.heights.push(into);
                    let s = if from < to { -1.0 } else { 1.0 };
                    let turn = |i: usize| (std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64).cos();
                    out.extend((0..=FACETS).map(|i| into + s * r * turn(i)));
                };
                let mut apart = false;
                for (from, to, new, old) in [(at(i), at(i + 1), &q, &p), (at(i + 1), at(i), &p, &q)] {
                    for piece in new.pieces().into_iter().filter(|p| !p.touches(old)) {
                        apart = true;
                        rest(ball, from, to, &|c| c.touches(&piece));
                    }
                }
                // Or it comes through past something's end, and what it reaches either side joins up.
                if !apart && p.0.len() != q.0.len() {
                    rest(ball, at(i), at(i + 1), &|c| c.0.len() == q.0.len());
                }
            }
        }
        out
    }

    /// How far the top edges of what stands inside are rounded: less where it is thin.
    fn top_edge(&self, parts: &[Part]) -> f64 {
        if self.edge < ROUND_MIN || parts.is_empty() {
            return 0.0;
        }
        let want = if self.pockets.is_some() { self.fillet } else { self.edge };
        for k in [1.0, 0.7, 0.5, 0.35, 0.25, 0.15] {
            let e = want * k;
            if e < ROUND_MIN {
                break;
            }
            // Nothing between two parts, or standing in one, may be rounded away.
            let mut all = Region::default();
            let mut rings = 0;
            for p in parts {
                let g = p.plan.grow(e + 0.08);
                rings += p.plan.0.len();
                all.0.extend(g.0);
            }
            let all = all.merged();
            let whole = self.pockets.is_none() || all.minus(&self.room).is_empty();
            if all.0.len() >= rings && whole {
                return e;
            }
        }
        0.0
    }

    /// The heights to take plans at: enough round every seam and edge, and up every curve.
    /// Those a floor is level at, above the lowest, are marked.
    fn heights(&self, parts: &[Part], rims: &[f64], rests: &[f64], edge: f64) -> Vec<(f64, bool)> {
        let turn = |i: usize| std::f64::consts::FRAC_PI_2 * i as f64 / FACETS as f64;
        // Heights that must be kept, then ones that may go where others are near, and last ones
        // that only break up what is left between.
        let (mut must, mut may, mut fill) = (vec![self.top], vec![self.narrows], Vec::new());
        may.extend(rims);
        may.extend(rests);
        let mut flats: Vec<f64> = Vec::new();
        let of =
            |p: &Part| [Some(p.r), p.slots.last().map(|s| s.0.r)].into_iter().flatten().filter(|r| *r >= ROUND_MIN);
        let mut radii: Vec<f64> = parts.iter().flat_map(of).collect();
        radii.sort_by(f64::total_cmp);
        radii.dedup();
        let mut flat = |z: f64, radii: &[f64], may: &mut Vec<f64>| {
            must.push(z);
            flats.push(z);
            for r in radii {
                // Right round, where a tab's underside may come down to meet it.
                let n = if self.tabs.is_empty() { FACETS } else { FACETS * 3 / 2 };
                may.extend((0..=n).map(|i| z + r - r * turn(i).cos()));
            }
        };
        for p in parts {
            for (z, _) in p.floors.iter().filter(|f| !rims.contains(&f.0)) {
                flat(*z, &of(p).collect::<Vec<_>>(), &mut may);
            }
        }
        // A seam where a slope meets a wall, turning `deg` 45° or so: the ball touches both.
        let slope = |z: f64, s: f64, may: &mut Vec<f64>| {
            for r in &radii {
                let c = r * (std::f64::consts::PI / 8.0).tan();
                may.extend((0..=FACETS / 2).map(|i| z + s * (c - r * turn(i).sin())));
            }
        };
        for r in &self.rises {
            for (i, p) in r.path.iter().enumerate() {
                let level = r.path.get(i + 1).is_some_and(|q| (q[1] - p[1]).abs() < 1e-9);
                if level {
                    flat(p[1], &radii, &mut may);
                } else {
                    may.push(p[1]);
                }
            }
            if let Some(p) = r.path.last() {
                slope(p[1], 1.0, &mut may);
            }
            // Up a slope, where it runs into the walls' rounds.
            if let Some((a, b)) = r.path.first().zip(r.path.last()) {
                let n = ((b[1] - a[1]) / (2.6 * self.fillet).clamp(2.0, 4.0)).ceil().max(1.0) as usize;
                fill.extend((1..n).map(|i| (a[1] + (b[1] - a[1]) * i as f64 / n as f64, 1.0)));
                // And where it passes the ends and corners of what stands on it.
                for v in self.walls.0.iter().flatten().filter(|_| self.pockets.is_none()) {
                    let v = unsnap(*v);
                    let u = [r.line - v[0], r.line - v[1], v[0] - r.line, v[1] - r.line][r.side];
                    let Some(z) = r.height(u) else { continue };
                    fill.extend((-6..=12).map(|i| (z + self.fillet * i as f64 / 6.0, 0.2)));
                }
            }
        }
        if self.pockets.is_none() {
            for s in &self.scoops {
                let n = FACETS * 2;
                may.extend((1..n).map(|i| {
                    let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
                    self.floor + s.r - s.r * a.cos()
                }));
                must.push(self.floor + s.r);
            }
            for t in &self.tabs {
                let [low, under] = t.heights(self.top);
                may.extend([low, under]);
                slope(low, -1.0, &mut may);
                let c = t.centre(self.top, self.edge);
                may.extend((0..=FACETS / 2).map(|i| c - self.edge * turn(i).sin()));
                // Its underside comes out as what is under it draws back: a corner that crosses.
                let rises = self.rises.iter().filter_map(|r| Some([r.path.first()?[1], r.path.last()?[1]]));
                for [a, b] in rises.chain(self.scoops.iter().map(|s| [self.floor, self.floor + s.r])) {
                    let (a, b) = (a.max(low - self.fillet), b.min(c) + self.fillet);
                    fill.extend((0..).map(|i| a + 0.5 * i as f64).take_while(|z| *z < b).map(|z| (z, 0.4)));
                }
            }
        }
        let mut round = Vec::new();
        if edge > 0.0 {
            must.push(self.top - edge);
            round.extend((1..FACETS).map(|i| self.top - edge + edge * turn(i).sin()));
        }
        let low = parts.iter().filter_map(|p| p.floors.first()).map(|f| f.0).fold(f64::MAX, f64::min);
        must.sort_by(f64::total_cmp);
        must.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        must.retain(|z| *z >= low - 1e-9 && *z <= self.top);
        may.sort_by(f64::total_cmp);
        fill.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = must.clone();
        // Smaller rounds take closer plans.
        let near = (0.06 * (self.fillet - 0.5)).clamp(0.02, 0.06);
        let picks = [
            round.into_iter().map(|z| (z, 0.0)).collect(),
            may.into_iter().map(|z| (z, near)).collect::<Vec<_>>(),
            fill,
        ];
        for (z, gap) in picks.into_iter().flatten() {
            let clear = out.iter().all(|o| (o - z).abs() > gap) && must.iter().all(|m| (m - z).abs() > 0.045);
            if z > low && z < self.top && clear {
                out.push(z);
            }
        }
        out.sort_by(f64::total_cmp);
        out.into_iter().map(|z| (z, z > low + 1e-6 && flats.iter().any(|f| (f - z).abs() < 1e-6))).collect()
    }
}
