//! What of a bin's insides a line of sight falls on: the label tab or scoop whose surface shows
//! where the pointer is, rather than one whose footprint happens to lie under some plane there.

use gridplanner_core::{DIVIDER_T, Footprint, INSIDE_MIN_UNITS, Inside, ItemKind, LIP, UNIT, WallItem};

use crate::bin::{BIN_CLEARANCE, CAVITY_FLOOR, TAB_EDGE, WALL, face_of, inside_top, scoop_r};

/// A label tab or scoop in sight, and where: [x, y] mm from the footprint's front-left corner and
/// the height above the bin's feet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub kind: ItemKind,
    pub index: usize,
    pub at: [f64; 3],
}

/// The line of sight is followed this finely, mm.
const STEP: f64 = 0.2;

/// The first thing met from `eye` along `dir` (a unit vector; both as `Seen::at`) in a bin `units`
/// tall, if it is a tab or scoop: not if a wall, the lip or the floor is met first. Where scoops
/// overlap on a wall it is the narrowest, as the others show past it. (The floor is taken as flat:
/// one that rises over a floating side hides nothing.)
pub fn item_seen(fp: &Footprint, inside: &Inside, units: u32, eye: [f64; 3], dir: [f64; 3]) -> Option<Seen> {
    if units < INSIDE_MIN_UNITS || !inside.pockets.is_empty() {
        return None;
    }
    let body = units as f64 * UNIT;
    let hi = [fp.span[0], fp.span[1], body + LIP];
    let (mut t, mut end) = (0.0f64, f64::MAX);
    for k in 0..3 {
        if dir[k].abs() < 1e-9 {
            if eye[k] < 0.0 || eye[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = (-eye[k] / dir[k], (hi[k] - eye[k]) / dir[k]);
        t = t.max(a.min(b));
        end = end.min(a.max(b));
    }
    let faces = |kind: ItemKind| {
        let items = inside.items(kind).iter().enumerate();
        items.map(|(i, it)| (i, *it, face_of(inside.run_of(fp, it).as_ref()))).collect::<Vec<_>>()
    };
    let items = ItemKind::ALL.map(|k| (k, faces(k)));
    while t <= end {
        let p = [0, 1, 2].map(|k| eye[k] + dir[k] * t);
        if walled(fp, inside, body, units, p) {
            return None;
        }
        for (kind, items) in &items {
            let here = items.iter().filter(|(_, it, face)| covers(*kind, it, *face, units, p));
            if let Some((index, ..)) = here.min_by(|a, b| a.1.width().total_cmp(&b.1.width())) {
                return Some(Seen { kind: *kind, index: *index, at: p });
            }
        }
        if p[2] <= CAVITY_FLOOR {
            return None;
        }
        t += STEP;
    }
    None
}

/// Whether `p` is in a bin's outer wall, its stacking lip or a divider.
fn walled(fp: &Footprint, inside: &Inside, body: f64, units: u32, p: [f64; 3]) -> bool {
    let within =
        |by: f64| [[-by, -by], [by, -by], [by, by], [-by, by]].iter().all(|d| fp.contains([p[0] + d[0], p[1] + d[1]]));
    // How far in the wall's face is: past the lip's support and up the lip's own profile.
    let up = p[2] - body;
    let face = if up < -1.9 {
        WALL
    } else if up < 0.0 {
        3.1 + up
    } else if up < 0.7 {
        3.1 - up
    } else {
        2.4 - (up - 2.5).max(0.0)
    };
    let gap = BIN_CLEARANCE / 2.0;
    if within(gap) && !within(gap + face) {
        return true;
    }
    p[2] < inside_top(units)
        && inside.dividers.iter().any(|d| {
            let it = WallItem { facing: gridplanner_core::Facing::Front, at: 0.0, from: d.from, to: d.to };
            let (u, v) = if d.axis == it.facing.axis() { (p[0], p[1]) } else { (p[1], p[0]) };
            (v - d.at).abs() < DIVIDER_T / 2.0 && u > d.from && u < d.to
        })
}

/// Whether `p` is in a tab or scoop on a wall whose face is `face` from its line (or under a scoop,
/// in the floor).
fn covers(kind: ItemKind, it: &WallItem, face: f64, units: u32, p: [f64; 3]) -> bool {
    let (u, v) = WallItem::local(it.facing, it.at, [p[0], p[1]]);
    if u < it.from || u > it.to || v < 0.0 {
        return false;
    }
    let out = v - face;
    match kind {
        ItemKind::Tab => {
            let under = (inside_top(units) - TAB_EDGE - p[2]).max(0.0);
            p[2] < inside_top(units) && out < kind.reach() - under
        }
        ItemKind::Scoop => {
            let r = scoop_r(units);
            let up = (p[2] - CAVITY_FLOOR).max(0.0);
            out < r && up < r && (r - out).hypot(r - up) > r
        }
    }
}
