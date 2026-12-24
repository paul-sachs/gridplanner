//! Pointer input on the 3D viewport and from the bin palette.

use gridplanner_core::{BIN_REST_Z, LIP, PITCH, UNIT};
use gridplanner_render3d::{Camera, MAX_PITCH, MIN_PITCH, Vec3, ray_plane_y};
use rune::{Cursor, Drag, El, GesturePhase, MagnifyEvent, Phase, PointerButton, PointerEvent, Tx, WheelEvent};

use gridplanner_core::{ItemKind, WallItem};

use crate::{
    Aim, BinPreset, DIVIDER_GRAB, Gesture, Grab, Handle, MAX_UNITS, SLOT, State, bin_point, handle_at, pick, seen_at,
};

/// How near (mm along its wall) a press must be to a tab's or scoop's end to resize it.
const END_GRAB: f64 = 4.0;

/// Where a ray meets the plane n · p = w (`plane` = [n.x, n.y, n.z, w]), if in front of it.
fn ray_plane(o: Vec3, d: Vec3, plane: [f32; 4]) -> Option<Vec3> {
    let n = Vec3::new(plane[0], plane[1], plane[2]);
    let den = n.dot(d);
    if den.abs() < 1e-5 {
        return None;
    }
    let t = (plane[3] - n.dot(o)) / den;
    (t > 0.0).then(|| o + d * t)
}

/// Starts an ⌥-drag resize of bin `id` from the point `p` on it.
fn begin_resize(s: &mut State, id: u32, p: Vec3) -> Gesture {
    let plan = s.plan();
    let b = plan.bin(id).cloned().unwrap();
    let handle = handle_at(plan, &b, p);
    let (_, hi) = crate::bin_box(plan, &b);
    let (plane, grab, at) = match handle {
        Handle::Side(k) => {
            let f = plan.footprint_mm(&b);
            let along = if k % 2 == 0 { p.x } else { p.z };
            ([0.0, 1.0, 0.0, p.y], along - f[k] as f32, b.cells()[k])
        }
        Handle::Top => {
            // A vertical plane through the grab point, facing the camera.
            let e = s.cam.eye() - s.cam.target;
            let n = Vec3::new(e.x, 0.0, -e.z).normalize_or(Vec3::Z);
            ([n.x, 0.0, n.z, n.dot(p)], p.y - hi.y, b.h as i32)
        }
    };
    s.selected = Some(id);
    s.hover = None;
    s.ed.begin();
    Gesture::Resize { id, handle, plane, grab, at }
}

/// The corner on the extended grid (see `Bin::corner`) whose footprint (w × d) centres nearest
/// a world point: past the grid's edge it reaches into the partial cell.
fn cell_at(s: &State, p: Vec3, w: i32, d: i32) -> (i32, i32) {
    let g = s.plan().grid();
    let fx = (p.x as f64 - g.grid[0]) / PITCH - w as f64 / 2.0;
    let fy = (p.z as f64 - g.grid[1]) / PITCH - d as f64 / 2.0;
    (fx.round() as i32, fy.round() as i32)
}

fn on_drag(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    s.bump();
    match d.phase {
        Phase::Down if tx.button() == PointerButton::Middle || (d.press_mods.shift && !d.press_mods.alt) => {
            s.gesture = Gesture::Pan { from: s.cam };
        }
        Phase::Down
            if open_editor(s, d, tx)
                || open_label(s, d, tx)
                || paint_down(s, d, tx)
                || pocket_down(s, d, tx)
                || item_down(s, d, tx)
                || divider_down(s, d, tx) => {}
        Phase::Down => {
            let primary = tx.button() == PointerButton::Primary;
            // While drawing dividers, drags off the bin only orbit.
            let hit = if primary && s.editing.is_none() { pick(s, d.x, d.y, d.w, d.h, None) } else { None };
            s.gesture = match hit {
                Some((id, p)) if d.press_mods.alt => begin_resize(s, id, p),
                Some((id, p)) => {
                    let b = s.plan().bin(id).cloned().unwrap();
                    let g = s.plan().grid();
                    let cell = b.corner();
                    let corner = [g.grid[0] + cell.0 as f64 * PITCH, g.grid[1] + cell.1 as f64 * PITCH];
                    s.held = Some(id);
                    s.selected = Some(id);
                    s.hover = None;
                    s.ed.begin();
                    Gesture::Move { id, plane_y: p.y, grab: [p.x - corner[0] as f32, p.z - corner[1] as f32], cell }
                }
                None => {
                    let menu = (tx.button() == PointerButton::Secondary)
                        .then(|| pick(s, d.x, d.y, d.w, d.h, None))
                        .flatten()
                        .map(|(id, _)| id)
                        .filter(|id| s.editing.is_none_or(|e| e == *id));
                    Gesture::Orbit { yaw: s.cam.yaw, pitch: s.cam.pitch, moved: false, menu }
                }
            };
        }
        Phase::Move => match s.gesture {
            Gesture::Pan { from } => {
                let h = d.h.max(1.0);
                s.cam = s.clamped(Camera { target: from.target, ..s.cam }.panned(-d.dx / h, d.dy / h));
            }
            Gesture::Orbit { yaw, pitch, moved, menu } => {
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                if moved {
                    s.cam.yaw = yaw - d.dx * 0.008;
                    s.cam.pitch = (pitch + d.dy * 0.008).clamp(MIN_PITCH, MAX_PITCH);
                }
                s.gesture = Gesture::Orbit { yaw, pitch, moved, menu };
            }
            Gesture::Move { id, plane_y, grab, cell } => {
                let (o, dir) = crate::ray(s, d.x, d.y, d.w, d.h);
                if let Some(p) = ray_plane_y(o, dir, plane_y) {
                    let g = s.plan().grid();
                    let x = ((p.x - grab[0]) as f64 - g.grid[0]) / PITCH;
                    let y = ((p.z - grab[1]) as f64 - g.grid[1]) / PITCH;
                    let c = (x.round() as i32, y.round() as i32);
                    if c != cell {
                        s.ed.plan.place(id, c.0, c.1);
                        s.gesture = Gesture::Move { id, plane_y, grab, cell: c };
                    }
                }
            }
            Gesture::Paint { id, on, last } => {
                let cell = s.plan().bin(id).cloned().and_then(|b| paint_cell_at(s, &b, d));
                if let Some(c) = cell
                    && cell != last
                {
                    s.paint_cell(id, c, on);
                    s.gesture = Gesture::Paint { id, on, last: cell };
                }
            }
            Gesture::DividerDraw { id, a, moved, pick, .. } => {
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                if moved
                    && let Some(b) = s.plan().bin(id).cloned()
                    && let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h)
                {
                    s.gesture = Gesture::DividerDraw { id, a, b: p, moved, pick };
                }
            }
            Gesture::DividerMove { id, index, at, moved, pick, .. } => {
                let Some(b) = s.plan().bin(id).cloned() else { return };
                let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h) else { return };
                let Some(div) = b.inside.dividers.get(index).copied() else { return };
                let fp = s.plan().footprint(&b);
                let span = fp.span;
                let snapped = b.inside.snap(&fp, p);
                let (k, across) = match div.axis {
                    gridplanner_core::Axis::X => (1, span[1]),
                    gridplanner_core::Axis::Y => (0, span[0]),
                };
                let off = p[0] < -4.0 || p[1] < -4.0 || p[0] > span[0] + 4.0 || p[1] > span[1] + 4.0;
                let to = snapped[k].clamp(gridplanner_core::DIVIDER_MARGIN, across - gridplanner_core::DIVIDER_MARGIN);
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                s.gesture = Gesture::DividerMove { id, index, at: if moved { to } else { at }, moved, off, pick };
            }
            Gesture::ItemDrag { id, kind, index, grab, u0, y, moved, .. } => {
                let Some(b) = s.plan().bin(id).cloned() else { return };
                let Some(p) = crate::bin_point_at(s, &b, y, d.x, d.y, d.w, d.h) else { return };
                let Some(it) = b.inside.items(kind).get(index).copied() else { return };
                let fp = s.plan().footprint(&b);
                // Half-millimetre steps, so widths and positions read cleanly.
                let u = (WallItem::local(it.facing, it.at, p).0 * 2.0).round() / 2.0;
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                let item = match grab {
                    Grab::Slide => b.inside.slid(&fp, kind, index, u - u0),
                    Grab::From => b.inside.stretched(&fp, kind, index, false, u),
                    Grab::To => b.inside.stretched(&fp, kind, index, true, u),
                }
                .unwrap_or(it);
                s.gesture = Gesture::ItemDrag { id, kind, index, grab, u0, y, item, moved };
            }
            Gesture::PocketMove { id, index, grab, moved, .. } => {
                let Some(b) = s.plan().bin(id).cloned() else { return };
                let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h) else { return };
                let Some(q) = b.inside.pockets.get(index) else { return };
                let span = s.plan().footprint(&b).span;
                let pos = q.snapped(span, [p[0] - grab[0], p[1] - grab[1]]);
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                s.gesture = Gesture::PocketMove { id, index, grab, pos, moved };
            }
            Gesture::FingerDrag { id, index, finger, moved, .. } => {
                let Some(b) = s.plan().bin(id).cloned() else { return };
                let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h) else { return };
                let Some(q) = b.inside.pockets.get(index) else { return };
                let moved = moved || d.dx.abs() + d.dy.abs() > 3.0;
                s.gesture = Gesture::FingerDrag { id, index, finger, at: q.finger_at_near(p), moved };
            }
            Gesture::Resize { id, handle, plane, grab, at } => {
                let (o, dir) = crate::ray(s, d.x, d.y, d.w, d.h);
                let Some(p) = ray_plane(o, dir, plane) else { return };
                let Some(b) = s.plan().bin(id).cloned() else { return };
                let to = match handle {
                    Handle::Side(k) => {
                        let mm = (if k % 2 == 0 { p.x } else { p.z }) - grab;
                        s.plan().grid().nearest_line(k % 2, mm as f64)
                    }
                    Handle::Top => {
                        let bottom = BIN_REST_Z + b.z as f64 * UNIT;
                        let units = ((p.y - grab) as f64 - bottom - LIP) / UNIT;
                        (units.round() as i32).clamp(1, MAX_UNITS as i32)
                    }
                };
                if to != at {
                    match handle {
                        Handle::Side(k) => s.ed.plan.set_side(id, k, to),
                        Handle::Top => s.ed.plan.set_height(id, to as u32),
                    }
                    s.gesture = Gesture::Resize { id, handle, plane, grab, at: to };
                }
            }
            _ => {}
        },
        Phase::Up => {
            match s.gesture {
                Gesture::DividerDraw { moved: false, pick, .. } if !d.cancelled => s.item = pick,
                Gesture::DividerMove { moved: false, pick: pick @ Some(_), .. } if !d.cancelled => s.item = pick,
                Gesture::DividerDraw { id, a, b, .. } if !d.cancelled => {
                    let mut result = Ok(());
                    let mut drawn = false;
                    s.ed.edit(|p| {
                        p.edit_inside(id, |inside, fp| {
                            let div = inside.stroke(fp, a, b);
                            if div.to - div.from >= 1.0 && inside.snap(fp, a) != inside.snap(fp, b) {
                                drawn = true;
                                result = inside.add(fp, div);
                            }
                        });
                    });
                    s.status = match result {
                        Err(e) if drawn => Some(e.message().to_string()),
                        _ => None,
                    };
                }
                Gesture::DividerMove { id, index, at, moved, off, .. } if !d.cancelled => {
                    let mut result = Ok(());
                    if !moved || off {
                        // What is on it goes with it.
                        s.item = None;
                    }
                    s.ed.edit(|p| {
                        p.edit_inside(id, |inside, fp| {
                            if !moved || off {
                                inside.remove(index);
                            } else {
                                result = inside.move_to(fp, index, at);
                            }
                        });
                    });
                    s.status = result.err().map(|e| e.message().to_string());
                }
                Gesture::ItemPlace { id, kind, item } if !d.cancelled => {
                    let mut result = Ok(0);
                    s.ed.edit(|p| {
                        p.edit_inside(id, |inside, fp| result = inside.add_item(fp, kind, item));
                    });
                    match result {
                        Ok(i) => {
                            s.item = Some((kind, i));
                            s.status = None;
                        }
                        Err(e) => s.status = Some(e.message().to_string()),
                    }
                }
                Gesture::ItemDrag { id, kind, index, item, moved: true, .. } if !d.cancelled => {
                    let mut result = Ok(());
                    s.ed.edit(|p| {
                        p.edit_inside(id, |inside, fp| result = inside.set_item(fp, kind, index, item));
                    });
                    s.status = result.err().map(|e| e.message().to_string());
                }
                Gesture::PocketMove { id, index, pos, moved: true, .. } if !d.cancelled => {
                    drop_pocket(s, id, index, |q| q.pos = pos);
                }
                Gesture::FingerDrag { id, index, finger, at, moved: true } if !d.cancelled => {
                    drop_pocket(s, id, index, |q| {
                        if let Some(f) = q.fingers.get_mut(finger) {
                            f.at = at;
                        }
                    });
                }
                Gesture::Paint { .. } if d.cancelled => s.ed.cancel(),
                Gesture::Paint { .. } => s.ed.end(),
                Gesture::Resize { .. } if d.cancelled => s.ed.cancel(),
                Gesture::Resize { .. } => s.ed.end(),
                Gesture::Move { .. } => {
                    s.held = None;
                    s.ed.plan.settle(None);
                    s.ed.end();
                }
                Gesture::Orbit { moved: false, menu: Some(id), .. } if !d.cancelled => {
                    if s.editing == Some(id) {
                        let b = s.plan().bin(id).cloned();
                        s.item = b.and_then(|b| seen_at(s, &b, d.x, d.y, d.w, d.h)).map(|(kind, i, _)| (kind, i));
                    }
                    s.selected = Some(id);
                    s.overlay = crate::Overlay::Context { id, x: d.x, y: d.y };
                }
                // A click beside the bin in the editor does nothing; Done or Esc leaves it.
                Gesture::Orbit { moved: false, .. } if !d.cancelled && s.editing.is_none() => s.selected = None,
                _ => {}
            }
            s.gesture = Gesture::Idle;
            look(s, d.x, d.y, d.w, d.h);
        }
    }
}

/// A double-click on a bin opens the bin editor on it.
fn open_editor(s: &mut State, d: &Drag, tx: &Tx) -> bool {
    if d.clicks < 2 || s.editing.is_some() || tx.button() != PointerButton::Primary {
        return false;
    }
    let Some((id, _)) = pick(s, d.x, d.y, d.w, d.h, None) else { return false };
    s.gesture = Gesture::Idle;
    s.edit_bin(id);
    true
}

/// A double-click on a label tab in the bin editor goes to typing its text. (With the Scoop tool
/// a click there is for the wall under it.)
fn open_label(s: &mut State, d: &Drag, tx: &mut Tx) -> bool {
    if d.clicks < 2 || tx.button() != PointerButton::Primary || !matches!(s.tool, crate::Tool::Walls | crate::Tool::Tab)
    {
        return false;
    }
    let Some(b) = s.editing.and_then(|id| s.plan().bin(id)) else { return false };
    let Some((ItemKind::Tab, i, _)) = seen_at(s, b, d.x, d.y, d.w, d.h) else { return false };
    s.item = Some((ItemKind::Tab, i));
    s.gesture = Gesture::Idle;
    s.type_label(tx);
    true
}

/// The cell of the extended grid under the pointer, if it is in the bin's box.
fn paint_cell_at(s: &State, b: &gridplanner_core::Bin, d: &Drag) -> Option<(i32, i32)> {
    let p = bin_point(s, b, d.x, d.y, d.w, d.h)?;
    let (i, j) = s.plan().footprint(b).cell_at(p)?;
    let c = b.cells();
    Some((c[0] + i as i32, c[1] + j as i32))
}

/// A press while painting cells: turns the cell under it off (or back on, if it is off), and the
/// drag carries on doing the same. Returns false when the press is off the bin's box.
fn paint_down(s: &mut State, d: &Drag, tx: &Tx) -> bool {
    if tx.button() != PointerButton::Primary || s.tool != crate::Tool::Paint {
        return false;
    }
    let Some(b) = s.editing.and_then(|id| s.plan().bin(id)).cloned() else { return false };
    let Some(cell) = paint_cell_at(s, &b, d) else { return false };
    let on = !b.has(cell.0, cell.1);
    s.ed.begin();
    s.paint_cell(b.id, cell, on);
    s.gesture = Gesture::Paint { id: b.id, on, last: Some(cell) };
    true
}

/// A press while drawing dividers: on a divider it grabs it (drag to move, click or drag off the
/// bin to delete), elsewhere on the bin it starts a new one. A click where a tab or scoop shows
/// picks that instead; a drag from there still draws, or moves the divider right beside it.
/// Returns false when the press is off the bin, so it orbits instead.
fn divider_down(s: &mut State, d: &Drag, tx: &Tx) -> bool {
    if tx.button() != PointerButton::Primary || s.tool != crate::Tool::Walls {
        return false;
    }
    let Some(b) = s.editing.and_then(|id| s.plan().bin(id)).filter(|b| b.has_room_inside()).cloned() else {
        return false;
    };
    let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h) else { return false };
    let fp = s.plan().footprint(&b);
    let span = fp.span;
    if p[0] < -2.0 || p[1] < -2.0 || p[0] > span[0] + 2.0 || p[1] > span[1] + 2.0 {
        return false;
    }
    // Over a cell that is turned off, the press orbits.
    if !fp.contains([p[0].clamp(0.0, span[0] - 1e-6), p[1].clamp(0.0, span[1] - 1e-6)]) {
        return false;
    }
    let pick = seen_at(s, &b, d.x, d.y, d.w, d.h).map(|(kind, i, _)| (kind, i));
    s.gesture = match b.inside.near(p, DIVIDER_GRAB) {
        Some(index) => {
            Gesture::DividerMove { id: b.id, index, at: b.inside.dividers[index].at, moved: false, off: false, pick }
        }
        None => Gesture::DividerDraw { id: b.id, a: p, b: p, moved: false, pick },
    };
    true
}

/// Lets go of a dragged pocket or finger hole: the change `f` lands, unless it would leave a
/// pocket that was fine running into the walls or another pocket, which is refused with the
/// reason (like a tab or scoop dropped where it can't go).
fn drop_pocket(s: &mut State, id: u32, index: usize, f: impl FnOnce(&mut gridplanner_core::Pocket)) {
    let Some(b) = s.plan().bin(id).cloned() else { return };
    let Some(old) = b.inside.pockets.get(index) else { return };
    let fp = s.plan().footprint(&b);
    let mut new = old.clone();
    f(&mut new);
    let was = b.inside.pocket_problem(&fp, Some(index), old);
    let now = b.inside.pocket_problem(&fp, Some(index), &new);
    if let (None, Some(e)) = (was, now) {
        s.status = Some(format!("Can't put the pocket there: {}", e.message()));
        return;
    }
    s.ed.edit(|p| {
        p.edit_inside(id, |inside, _| {
            if let Some(q) = inside.pockets.get_mut(index) {
                *q = new;
            }
        });
    });
    s.status = now.map(|e| format!("This pocket is cut short: {}", e.message()));
}

/// A press on a pocket in the bin editor (any tool but Paint): on a finger hole it picks it and
/// slides it round the pocket's edge; elsewhere on the pocket it picks the pocket and drags it.
/// Returns false off the pockets.
fn pocket_down(s: &mut State, d: &Drag, tx: &Tx) -> bool {
    if tx.button() != PointerButton::Primary || s.tool == crate::Tool::Paint {
        return false;
    }
    let Some(b) = s.editing.and_then(|id| s.plan().bin(id)).cloned() else { return false };
    if b.inside.pockets.is_empty() {
        return false;
    }
    let Some(p) = bin_point(s, &b, d.x, d.y, d.w, d.h) else { return false };
    let at = crate::pocket_at(s, &b, d.x, d.y, d.w, d.h);
    s.item = None;
    if let Some((index, Some(finger))) = at {
        let at = b.inside.pockets[index].fingers[finger].at;
        (s.pocket, s.finger) = (Some(index), finger);
        s.gesture = Gesture::FingerDrag { id: b.id, index, finger, at, moved: false };
        s.bump();
        return true;
    }
    let Some((index, _)) = at else { return false };
    let q = &b.inside.pockets[index];
    if s.pocket != Some(index) {
        s.finger = 0;
    }
    s.pocket = Some(index);
    s.gesture =
        Gesture::PocketMove { id: b.id, index, grab: [p[0] - q.pos[0], p[1] - q.pos[1]], pos: q.pos, moved: false };
    s.bump();
    true
}

/// A press with the Label or Scoop tool: where it would pick a tab or scoop (see `crate::aim`) it
/// does, and grabs its middle (to slide it) or an end (to resize it); in front of a wall it starts
/// placing one across that compartment's wall, added on release. Returns false off the bin's
/// walls, so it orbits.
fn item_down(s: &mut State, d: &Drag, tx: &Tx) -> bool {
    let Some(tool) = s.tool.item() else { return false };
    if tx.button() != PointerButton::Primary {
        return false;
    }
    let Some(b) = s.editing.and_then(|id| s.plan().bin(id)).cloned() else { return false };
    match crate::aim(s, &b, d.x, d.y, d.w, d.h) {
        Some(Aim::Item { kind, index, y }) => {
            let Some(p) = crate::bin_point_at(s, &b, y, d.x, d.y, d.w, d.h) else { return false };
            let it = b.inside.items(kind)[index];
            let u = (WallItem::local(it.facing, it.at, p).0 * 2.0).round() / 2.0;
            let reach = END_GRAB.min(it.width() / 4.0);
            let grab = if u - it.from < reach {
                Grab::From
            } else if it.to - u < reach {
                Grab::To
            } else {
                Grab::Slide
            };
            s.item = Some((kind, index));
            s.gesture = Gesture::ItemDrag { id: b.id, kind, index, grab, u0: u, y, item: it, moved: false };
            s.bump();
        }
        Some(Aim::Place(place)) => {
            s.item = None;
            s.gesture = Gesture::ItemPlace { id: b.id, kind: tool, item: place.item };
        }
        None => return false,
    }
    true
}

/// Takes in what is under the pointer at rest: in the drawer the bin, in the bin editor the tab,
/// scoop or pocket a click picks, or with the Label or Scoop tool the wall it uses.
fn look(s: &mut State, x: f32, y: f32, w: f32, h: f32) {
    let idle = s.gesture == Gesture::Idle;
    let b = s.editing.and_then(|id| s.plan().bin(id)).filter(|_| idle);
    let over_pocket = b.and_then(|b| crate::pocket_at(s, b, x, y, w, h)).map(|(i, _)| i);
    let over_bin = if idle && s.editing.is_none() { pick(s, x, y, w, h, None).map(|(id, _)| id) } else { None };
    let (over, ghost) = match b.and_then(|b| crate::aim(s, b, x, y, w, h)) {
        Some(Aim::Item { kind, index, .. }) => (Some((kind, index)), None),
        Some(Aim::Place(place)) => (None, Some(place)),
        None => (None, None),
    };
    if (over, over_pocket, over_bin, ghost) != (s.over, s.over_pocket, s.over_bin, s.ghost) {
        (s.over, s.over_pocket, s.over_bin, s.ghost) = (over, over_pocket, over_bin, ghost);
        s.bump();
    }
}

/// The pointer left the view: nothing in it is under it.
fn on_hover(s: &mut State, over: bool, _: &mut Tx) {
    if !over && s.gesture == Gesture::Idle {
        s.look_away();
        s.bump();
    }
}

/// With ⌥ held, marks the side or top of the bin under the pointer that an ⌥-drag would resize.
/// Follows the pointer to show what a click picks or adds (see [`look`]).
fn on_pointer_move(s: &mut State, e: PointerEvent, tx: &mut Tx) {
    look(s, e.x, e.y, e.w, e.h);
    let hover = if tx.mods().alt && s.gesture == Gesture::Idle {
        pick(s, e.x, e.y, e.w, e.h, None).and_then(|(id, p)| s.plan().bin(id).map(|b| (id, handle_at(s.plan(), b, p))))
    } else {
        None
    };
    if hover != s.hover {
        s.hover = hover;
        s.bump();
    }
}

fn cursor(s: &State) -> Cursor {
    let handle = match s.gesture {
        Gesture::Resize { handle, .. } => Some(handle),
        Gesture::Move { .. }
        | Gesture::ItemDrag { grab: Grab::Slide, .. }
        | Gesture::PocketMove { .. }
        | Gesture::FingerDrag { .. } => return Cursor::Grabbing,
        Gesture::ItemDrag { .. } => return Cursor::ResizeEw,
        _ => s.hover.map(|(_, h)| h),
    };
    match handle {
        Some(Handle::Side(k)) if k % 2 == 0 => Cursor::ResizeEw,
        Some(_) => Cursor::ResizeNs,
        None if s.gesture == Gesture::Idle && (s.over.is_some() || s.over_pocket.is_some() || s.over_bin.is_some()) => {
            Cursor::Pointer
        }
        None => Cursor::Default,
    }
}

/// The 3D viewport: drag a bin to move it, ⌥-drag a side or the top of a bin to resize it, drag
/// empty space (or right-drag) to orbit, middle-drag or Shift-drag to pan. A mouse wheel,
/// ⌘-scroll, Ctrl-scroll or a pinch zooms; two-finger trackpad scrolling pans, and Shift-wheel
/// pans sideways. `rect` is the viewport's layout rect.
pub fn viewport(s: &State, rect: Option<[f32; 4]>) -> El {
    let h = rect.map_or(600.0, |r| r[3]).max(1.0);
    rune::effect(SLOT)
        .key("viewport")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .effect_data([s.epoch as f32, 0.0, 0.0, 0.0])
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .touch_drags_at_once()
        .on_drag(on_drag)
        .on_drop_file_handles(|s: &mut State, files: &[rune::FileHandle], _: &mut Tx| {
            crate::panels::drop_pockets(s, files);
            s.bump();
        })
        .accepts_extensions(&["svg"])
        .on_pointer_move_local(on_pointer_move)
        .on_hover_change(on_hover)
        .cursor(cursor(s))
        .on_wheel(move |s: &mut State, e: WheelEvent, _: &mut Tx| {
            match wheel_kind(s, &e) {
                Wheel::Pan => s.pan(-e.dx / h, e.dy / h),
                Wheel::PanSideways => s.pan(-(e.dx + e.dy) / h, 0.0),
                Wheel::Zoom => s.zoom((-e.unrouted_dy.unwrap_or(e.dy) * 0.003).exp()),
            }
            true
        })
        .on_magnify(|s: &mut State, e: MagnifyEvent, _: &mut Tx| {
            s.zoom(1.0 / (1.0 + e.delta).max(0.1));
            true
        })
}

enum Wheel {
    Pan,
    PanSideways,
    Zoom,
}

/// What a scroll does. Rune doesn't say which device sent it, so: a trackpad's two-finger scroll
/// arrives point-precise and opens with a `Began` phase (then coasts as momentum), while a
/// notched mouse wheel sends line steps with no phases. A free-spinning wheel sends precise
/// deltas without phases, so it zooms like a wheel. ⌘ (or Ctrl, which Rune turns into a pinch)
/// makes any scroll zoom.
///
/// Browsers send no phases, but they do tell a notched wheel apart: its events come in line
/// units, or as pixels matching the legacy `wheelDelta` notch steps, which Rune reports as not
/// precise (or a notch). So on the web every precise scroll is taken as a trackpad and pans, a
/// free-spinning wheel included; a trackpad pinch arrives as Ctrl-scroll, which Rune turns into a
/// pinch that zooms.
fn wheel_kind(s: &mut State, e: &WheelEvent) -> Wheel {
    if !e.precise || e.notch || e.ticks.is_some() {
        s.trackpad = false;
    } else if cfg!(target_arch = "wasm32") || (e.phase == GesturePhase::Began && !e.momentum) {
        s.trackpad = true;
    }
    let fingers = e.touch || (e.precise && (s.trackpad || e.momentum));
    if e.phase == GesturePhase::Ended && !e.momentum {
        s.trackpad = false;
    }
    match (e.mods.cmd, fingers, e.mods.shift) {
        (true, _, _) => Wheel::Zoom,
        (false, true, _) => Wheel::Pan,
        (false, false, true) => Wheel::PanSideways,
        (false, false, false) => Wheel::Zoom,
    }
}

/// Dragging a palette tile: a new bin follows the pointer over the viewport and drops on release;
/// a click without dragging adds it at the first free spot.
pub fn palette_drag(s: &mut State, d: &mut Drag, preset: BinPreset, viewport: Option<[f32; 4]>) {
    s.bump();
    let (w, dd, h) = (preset.w, preset.d, preset.h);
    match d.phase {
        Phase::Down => {
            s.ed.begin();
            s.gesture = Gesture::New { id: None, preset, moved: false };
        }
        Phase::Move => {
            let Gesture::New { id, moved, .. } = s.gesture else { return };
            let moved = moved || d.dx.abs() + d.dy.abs() > 4.0;
            let over = viewport.and_then(|[vx, vy, vw, vh]| {
                let (x, y) = (d.window[0] - vx, d.window[1] - vy);
                (x >= 0.0 && y >= 0.0 && x <= vw && y <= vh).then_some((x, y, vw, vh))
            });
            let target = over.and_then(|(x, y, vw, vh)| {
                let hit = pick(s, x, y, vw, vh, id).map(|(_, p)| p);
                hit.or_else(|| {
                    let (o, dir) = crate::ray(s, x, y, vw, vh);
                    ray_plane_y(o, dir, BIN_REST_Z as f32)
                })
            });
            let id = match (id, target) {
                (None, Some(p)) => {
                    let (cx, cy) = cell_at(s, p, w, dd);
                    let color = s.take_color();
                    let new = s.ed.plan.add_shaped(cx, cy, w, dd, preset.off, h, color);
                    s.ed.plan.place(new, cx, cy);
                    s.held = Some(new);
                    s.selected = Some(new);
                    Some(new)
                }
                (Some(id), Some(p)) => {
                    let (cx, cy) = cell_at(s, p, w, dd);
                    s.ed.plan.place(id, cx, cy);
                    Some(id)
                }
                (Some(id), None) => {
                    s.ed.plan.remove(id);
                    s.held = None;
                    s.selected = None;
                    None
                }
                (None, None) => None,
            };
            s.gesture = Gesture::New { id, preset, moved };
        }
        Phase::Up => {
            match s.gesture {
                Gesture::New { id: Some(_), .. } => {
                    s.held = None;
                    s.ed.plan.settle(None);
                    s.ed.end();
                }
                Gesture::New { id: None, moved: false, .. } if !d.cancelled => {
                    s.ed.cancel();
                    s.add_preset(preset);
                }
                _ => s.ed.cancel(),
            }
            s.gesture = Gesture::Idle;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pocket_dropped_into_the_wall_stays_put_with_the_reason() {
        let svg = include_str!("../scenes/combination-wrench.svg");
        let mut s = State::new(gridplanner_core::Plan::default());
        s.add_pocket_svg("wrench.svg", svg);
        let id = s.editing.unwrap();
        let before = s.plan().bin(id).unwrap().inside.pockets[0].pos;
        drop_pocket(&mut s, id, 0, |q| q.pos[1] -= 8.0);
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets[0].pos, before);
        assert!(s.status.as_deref().unwrap_or("").contains("runs into the bin's walls"), "{:?}", s.status);
        drop_pocket(&mut s, id, 0, |q| q.pos[0] += 1.5);
        assert_eq!(s.plan().bin(id).unwrap().inside.pockets[0].pos[0], before[0] + 1.5);
        assert_eq!(s.status, None);
    }
}
