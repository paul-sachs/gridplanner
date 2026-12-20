//! Pointer input on the 3D viewport and from the bin palette.

use gridplanner_core::{BIN_REST_Z, PITCH};
use gridplanner_render3d::{MAX_PITCH, MIN_PITCH, Vec3, ray_plane_y};
use rune::{Drag, El, MagnifyEvent, Phase, PointerButton, Tx, WheelEvent};

use crate::{Gesture, SLOT, State, pick};

/// The cell whose footprint (w × d) centres nearest a world point.
fn cell_at(s: &State, p: Vec3, w: i32, d: i32) -> (i32, i32) {
    let g = s.plan().grid();
    let fx = (p.x as f64 - g.grid[0]) / PITCH - w as f64 / 2.0;
    let fy = (p.z as f64 - g.grid[1]) / PITCH - d as f64 / 2.0;
    (fx.round() as i32, fy.round() as i32)
}

fn on_drag(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    s.bump();
    match d.phase {
        Phase::Down => {
            let hit = if tx.button() == PointerButton::Primary { pick(s, d.x, d.y, d.w, d.h, None) } else { None };
            s.gesture = match hit {
                Some((id, p)) => {
                    let b = s.plan().bin(id).cloned().unwrap();
                    let (lo, _) = crate::bin_box(s.plan(), &b);
                    s.held = Some(id);
                    s.selected = Some(id);
                    s.ed.begin();
                    Gesture::Move { id, plane_y: p.y, grab: [p.x - lo.x, p.z - lo.z], cell: (b.x, b.y) }
                }
                None => Gesture::Orbit { yaw: s.cam.yaw, pitch: s.cam.pitch, moved: false },
            };
        }
        Phase::Move => match s.gesture {
            Gesture::Orbit { yaw, pitch, .. } => {
                s.cam.yaw = yaw - d.dx * 0.008;
                s.cam.pitch = (pitch + d.dy * 0.008).clamp(MIN_PITCH, MAX_PITCH);
                s.gesture = Gesture::Orbit { yaw, pitch, moved: d.dx.abs() + d.dy.abs() > 3.0 };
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
            _ => {}
        },
        Phase::Up => {
            match s.gesture {
                Gesture::Move { .. } => {
                    s.held = None;
                    s.ed.plan.settle(None);
                    s.ed.end();
                }
                Gesture::Orbit { moved: false, .. } if !d.cancelled => s.selected = None,
                _ => {}
            }
            s.gesture = Gesture::Idle;
        }
    }
}

/// The 3D viewport: drag a bin to move it, drag empty space (or right-drag) to orbit, scroll or
/// pinch to zoom.
pub fn viewport(s: &State) -> El {
    rune::effect(SLOT)
        .key("viewport")
        .grow(1.0)
        .h_full()
        .min_w(200.0)
        .effect_data([s.epoch as f32, 0.0, 0.0, 0.0])
        .pointer_buttons([PointerButton::Secondary])
        .touch_drags_at_once()
        .on_drag(on_drag)
        .on_wheel(|s: &mut State, e: WheelEvent, _: &mut Tx| {
            s.cam.dist = (s.cam.dist * (-e.dy * 0.003).exp()).clamp(80.0, 6000.0);
            s.bump();
            true
        })
        .on_magnify(|s: &mut State, e: MagnifyEvent, _: &mut Tx| {
            s.cam.dist = (s.cam.dist / (1.0 + e.delta)).clamp(80.0, 6000.0);
            s.bump();
            true
        })
}

/// Dragging a palette tile: a new bin follows the pointer over the viewport and drops on release;
/// a click without dragging adds it at the first free spot.
pub fn palette_drag(s: &mut State, d: &mut Drag, preset: (i32, i32, u32), viewport: Option<[f32; 4]>) {
    s.bump();
    let (w, dd, h) = preset;
    match d.phase {
        Phase::Down => {
            s.ed.begin();
            s.gesture = Gesture::New { id: None, w, d: dd, h, moved: false };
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
                    let new = s.ed.plan.add(cx, cy, w, dd, h, color);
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
            s.gesture = Gesture::New { id, w, d: dd, h, moved };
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
                    s.add_preset(w, dd, h);
                }
                _ => s.ed.cancel(),
            }
            s.gesture = Gesture::Idle;
        }
    }
}
