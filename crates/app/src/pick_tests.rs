//! How easily scoops and tabs are picked in the bin editor: a scripted pointer clicks its way over
//! every part of them that shows, with each tool, from above and in 3D.

use gridplanner_core::{Drawer, Facing, Inside};
use gridplanner_geom::Mesh;
use rune::{Env, Runtime};

use super::*;

const VIEW: (f32, f32) = (1280.0, 800.0);

/// A plan with one 2 x 2 bin `units` tall, a wall down its middle and scoops on the back wall, on
/// part of the right wall and on both faces of the middle wall; and, with `tabs`, label tabs over
/// parts of two of them.
fn bin(units: u32, tabs: bool) -> (Plan, u32) {
    let it = |facing, at, from, to| WallItem::new(facing, at, from, to);
    let mut p = Plan::new(Drawer { width: 260.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = p.add(1, 1, 2, 2, units, 0);
    p.edit_inside(id, |i, fp| {
        i.add(fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
        i.scoops = vec![
            it(Facing::Front, 84.0, 0.0, 42.0),
            it(Facing::Left, 84.0, 20.0, 64.0),
            it(Facing::Left, 42.0, 10.0, 55.0),
            it(Facing::Right, 42.0, 0.0, 84.0),
        ];
        if tabs {
            i.tabs = vec![it(Facing::Front, 84.0, 0.0, 25.0), it(Facing::Right, 42.0, 20.0, 60.0)];
        }
    });
    (p, id)
}

/// How far along a ray a mesh is first met.
fn met(m: &Mesh, o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross =
        |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    m.tri
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(|i| m.pos[i]);
            let (e, f) = (sub(b, a), sub(c, a));
            let h = cross(d, f);
            let det = dot(e, h);
            if det.abs() < 1e-12 {
                return None;
            }
            let s = sub(o, a);
            let u = dot(s, h) / det;
            let q = cross(s, e);
            let v = dot(d, q) / det;
            let t = dot(f, q) / det;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
        })
        .min_by(f64::total_cmp)
}

/// A point of the view, and the scoop or tab that shows there.
type Showing = ([f32; 2], ItemKind, usize);

/// Every point of the view, `step` apart, where a scoop or tab of bin `id` shows, and which: where
/// the bin as it is built looks different without it.
fn showing(s: &State, id: u32, step: f32) -> Vec<Showing> {
    let b = s.plan().bin(id).unwrap();
    let build = |i: &Inside| {
        let straight = [gridplanner_core::EdgeProfile::Straight; 4];
        gridplanner_geom::bin_filleted(b.w as u32, b.d as u32, b.h, [0.0; 4], &straight, &[], i, s.plan().print.fillet)
    };
    let whole = build(&b.inside);
    let mut less = Vec::new();
    for kind in ItemKind::ALL {
        for k in 0..b.inside.items(kind).len() {
            let mut i = b.inside.clone();
            i.remove_item(kind, k);
            less.push((kind, k, build(&i)));
        }
    }
    let at = mesh_origin(s.plan(), b);
    let mut out = Vec::new();
    let (nx, ny) = ((VIEW.0 / step) as i32, (VIEW.1 / step) as i32);
    for (i, j) in (0..nx).flat_map(|i| (0..ny).map(move |j| (i, j))) {
        let p = [(i as f32 + 0.5) * step, (j as f32 + 0.5) * step];
        let (o, d) = ray(s, p[0], p[1], VIEW.0, VIEW.1);
        let o = o - at;
        let (o, d) = ([o.x as f64, o.z as f64, o.y as f64], [d.x as f64, d.z as f64, d.y as f64]);
        let Some(t) = met(&whole, o, d) else { continue };
        // (Only what is its own: not the seams' rounds beside it, and nothing two share.)
        let mut of = less.iter().filter(|(_, _, m)| met(m, o, d).is_none_or(|u| u > t + 0.3));
        if let (Some((kind, k, _)), None) = (of.next(), of.next()) {
            out.push((p, *kind, *k));
        }
    }
    out
}

/// What a click did.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Did {
    /// Picked the scoop or tab under it and changed nothing.
    Picked,
    /// Put another scoop, or a label tab, in.
    Scoop,
    Tab,
    /// Took a wall out.
    Wall,
    /// Picked the scoop under the tab, or the tab over the scoop.
    Other,
    Nothing,
}

fn click(rt: &mut Runtime<State>, plan: &Plan, id: u32, tool: Tool, p: [f32; 2], want: (ItemKind, usize)) -> Did {
    rt.state.ed.plan = plan.clone();
    rt.state.set_tool(tool);
    rt.pointer_move(p[0], p[1]);
    rt.frame(0.016);
    rt.pointer_down(p[0], p[1]);
    rt.pointer_up(p[0], p[1]);
    // Out of the way, so that the next isn't taken for its second click.
    rt.pointer_move(5.0, VIEW.1 - 5.0);
    rt.frame(1.0);
    let (was, now) = (&plan.bin(id).unwrap().inside, &rt.state.plan().bin(id).unwrap().inside);
    if now.scoops.len() > was.scoops.len() {
        Did::Scoop
    } else if now.tabs.len() > was.tabs.len() {
        Did::Tab
    } else if now.dividers != was.dividers {
        Did::Wall
    } else if rt.state.item == Some(want) && now == was {
        Did::Picked
    } else if rt.state.item.is_some() && now == was {
        Did::Other
    } else {
        Did::Nothing
    }
}

/// Sweeps every case and prints, for each, how many of the points where a scoop shows did what.
/// `cargo test --profile dev-release -p gridplanner -- --ignored --nocapture sweep`
#[test]
#[ignore]
fn sweep() {
    println!(
        "{:<34} {:>5} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "", "n", "picked", "+scoop", "+label", "-wall", "other", "nothing"
    );
    for units in [3, 6] {
        for top in [true, false] {
            for tabs in [false, true] {
                let (plan, id) = bin(units, tabs);
                let mut s = State::new(plan.clone());
                s.edit_bin(id);
                s.bin_view(top);
                let seen = showing(&s, id, 10.0);
                let mut rt = Runtime::new(s, view, VIEW, Env::new(true, 1.0));
                rt.frame(0.0);
                for tool in [Tool::Walls, Tool::Tab, Tool::Scoop] {
                    for (what, kind, inner) in [
                        ("outer", ItemKind::Scoop, false),
                        ("inner", ItemKind::Scoop, true),
                        ("tabs", ItemKind::Tab, false),
                    ] {
                        let did: Vec<Did> = seen
                            .iter()
                            .filter(|(_, k, i)| *k == kind && (kind == ItemKind::Tab || (*i > 1) == inner))
                            .map(|&(p, k, i)| click(&mut rt, &plan, id, tool, p, (k, i)))
                            .collect();
                        if did.is_empty() {
                            continue;
                        }
                        let name = format!(
                            "{units}u {} {}{tool:?}: {what}",
                            if top { "top" } else { "3d" },
                            if tabs { "tabs " } else { "" }
                        );
                        let share = |d: Did| {
                            format!("{:.0}%", 100.0 * did.iter().filter(|x| **x == d).count() as f64 / did.len() as f64)
                        };
                        println!(
                            "{name:<34} {:>5} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}",
                            did.len(),
                            share(Did::Picked),
                            share(Did::Scoop),
                            share(Did::Tab),
                            share(Did::Wall),
                            share(Did::Other),
                            share(Did::Nothing)
                        );
                    }
                }
            }
        }
    }
}

/// The editor on [`bin`], from above or in 3D, and the points where its scoops and tabs show.
fn editor(units: u32, tabs: bool, top: bool, step: f32) -> (Runtime<State>, Plan, u32, Vec<Showing>) {
    let (plan, id) = bin(units, tabs);
    let mut s = State::new(plan.clone());
    s.edit_bin(id);
    s.bin_view(top);
    let seen = showing(&s, id, step);
    let mut rt = Runtime::new(s, view, VIEW, Env::new(true, 1.0));
    rt.frame(0.0);
    (rt, plan, id, seen)
}

/// Whether a tab stands over scoop `i` of `b` where it shows at the point `p` of the view.
fn labelled(s: &State, b: &Bin, p: [f32; 2], i: usize) -> bool {
    let it = b.inside.scoops[i];
    let Some((.., at)) = seen_at(s, b, p[0], p[1], VIEW.0, VIEW.1) else { return false };
    let o = bin_origin(s.plan(), b);
    let u = WallItem::local(it.facing, it.at, [at.x as f64 - o[0], at.z as f64 - o[1]]).0;
    let over = |t: &&WallItem| t.facing == it.facing && t.at == it.at && t.from - 0.5 <= u && u <= t.to + 0.5;
    b.inside.tabs.iter().any(|t| over(&t))
}

#[test]
fn a_click_where_a_scoop_shows_picks_it() {
    for (units, tabs, top) in [(6, false, true), (6, true, true), (6, false, false), (3, true, false)] {
        let (mut rt, plan, id, seen) = editor(units, tabs, top, 24.0);
        let name = format!("{units}u {} tabs {tabs}", if top { "top" } else { "3d" });
        assert!(seen.iter().filter(|(_, k, _)| *k == ItemKind::Scoop).count() > 10, "{name}: {}", seen.len());
        for tool in [Tool::Walls, Tool::Tab, Tool::Scoop] {
            let (mut picked, mut n) = (0, 0);
            for &(p, k, i) in &seen {
                let did = click(&mut rt, &plan, id, tool, p, (k, i));
                let at = format!("{name} {tool:?} on {k:?} {i} at {p:?}: {did:?}");
                if tool == Tool::Scoop && k == ItemKind::Tab {
                    // The Scoop tool reaches the scoop under it, or in a corner the bare wall there.
                    assert!(matches!(did, Did::Other | Did::Scoop), "{at}");
                    continue;
                }
                // Whatever the tool, a click there never adds a scoop over one, nor takes a wall out.
                assert!(did != Did::Wall && did != Did::Scoop, "{at}");
                if tool == Tool::Tab && k == ItemKind::Scoop {
                    // The Label tool puts a label over it, but where one already stands over it.
                    let labelled = labelled(&rt.state, plan.bin(id).unwrap(), p, i);
                    assert!(did == Did::Tab || labelled && did == Did::Picked, "{at}");
                    continue;
                }
                n += 1;
                picked += (did == Did::Picked) as usize;
            }
            // But for a point or two on their very edges.
            assert!(picked * 100 >= n * 95, "{name} {tool:?}: {picked} of {n}");
        }
    }
}

#[test]
fn hovering_a_scoop_shows_it_can_be_picked_and_no_ghost() {
    let (mut rt, _, _, seen) = editor(6, false, false, 24.0);
    rt.state.set_tool(Tool::Scoop);
    for &(p, k, i) in &seen {
        rt.pointer_move(p[0], p[1]);
        rt.frame(0.016);
        assert_eq!((rt.state.over, rt.state.ghost), (Some((k, i)), None), "{p:?}");
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
    }
    rt.pointer_move(330.0, 650.0);
    rt.frame(0.016);
    assert_eq!((rt.state.over, rt.state.ghost), (None, None), "off the bin");
}

#[test]
fn hovering_lights_up_the_bin_or_pocket_a_click_picks() {
    let mut rt = Runtime::new(State::new(sample_plan()), view, VIEW, Env::new(true, 1.0));
    rt.frame(0.0);
    let mut over = 0;
    for (i, j) in (0..12).flat_map(|i| (0..8).map(move |j| (i, j))) {
        let p = [320.0 + i as f32 * 55.0, 110.0 + j as f32 * 75.0];
        rt.state.selected = None;
        rt.pointer_move(p[0], p[1]);
        rt.frame(0.016);
        let id = rt.state.over_bin;
        rt.pointer_down(p[0], p[1]);
        rt.pointer_up(p[0], p[1]);
        rt.pointer_move(5.0, VIEW.1 - 5.0);
        rt.frame(1.0);
        assert_eq!(rt.state.selected, id, "{p:?}");
        over += id.is_some() as usize;
    }
    assert!(over > 10, "{over}");

    let mut s = State::new(Plan::new(Drawer { width: 320.0, depth: 200.0, height: 60.0, ..Drawer::default() }));
    s.add_pocket_svg("combination-wrench.svg", WRENCH_SVG);
    s.pocket = None;
    let mut rt = Runtime::new(s, view, VIEW, Env::new(true, 1.0));
    rt.frame(0.0);
    let b = rt.state.plan().bins[0].clone();
    let mut on = 0;
    for i in 0..60 {
        let p = [320.0 + i as f32 * 11.0, 400.0];
        rt.pointer_move(p[0], p[1]);
        rt.frame(0.016);
        let want = pocket_at(&rt.state, &b, p[0], p[1], VIEW.0, VIEW.1).map(|h| h.0);
        assert_eq!(rt.state.over_pocket, want, "{p:?}");
        on += want.is_some() as usize;
    }
    assert!(on > 10, "{on}");
    // Over a panel nothing in the view is under the pointer.
    rt.pointer_move(640.0, 20.0);
    rt.frame(0.016);
    assert_eq!((rt.state.over_pocket, rt.state.over_bin), (None, None));
}

#[test]
fn a_drag_from_a_scoop_draws_a_wall_with_the_wall_tool_and_slides_it_with_its_own() {
    let (mut rt, plan, id, seen) = editor(3, false, true, 12.0);
    // The scoop on the right wall: from the middle of it, left across the compartment.
    let on: Vec<[f32; 2]> = seen.iter().filter(|s| s.2 == 1).map(|s| s.0).collect();
    let mid = [0, 1].map(|k| on.iter().map(|p| p[k]).sum::<f32>() / on.len() as f32);
    let drag = |rt: &mut Runtime<State>, d: [f32; 2]| {
        rt.pointer_down(mid[0], mid[1]);
        for k in 1..=4 {
            rt.pointer_move(mid[0] + d[0] * k as f32 / 4.0, mid[1] + d[1] * k as f32 / 4.0);
            rt.frame(0.016);
        }
        rt.pointer_up(mid[0] + d[0], mid[1] + d[1]);
        rt.frame(1.0);
        rt.state.plan().bin(id).unwrap().inside.clone()
    };
    rt.state.set_tool(Tool::Walls);
    let i = drag(&mut rt, [-110.0, 0.0]);
    assert_eq!(i.dividers.len(), 2, "{:?}", rt.state.status);
    assert_eq!(i.scoops.len(), 4);
    rt.state.ed.plan = plan.clone();
    rt.state.set_tool(Tool::Scoop);
    let i = drag(&mut rt, [0.0, -40.0]);
    let was = plan.bin(id).unwrap().inside.scoops[1];
    assert_eq!(i.dividers.len(), 1);
    assert!(i.scoops[1].from > was.from + 5.0 && i.scoops[1].width() == was.width(), "{:?}", i.scoops[1]);
    assert_eq!(rt.state.item, Some((ItemKind::Scoop, 1)));
}

#[test]
fn deleting_a_wall_takes_its_scoops_and_forgets_the_one_picked() {
    let (plan, id) = bin(4, true);
    let mut s = State::new(plan);
    s.edit_bin(id);
    s.item = Some((ItemKind::Scoop, 3));
    s.delete_item();
    let i = |s: &State| s.plan().bin(id).unwrap().inside.clone();
    assert_eq!(i(&s).scoops.len(), 3);
    s.edit_inside(|i, _| i.clear_dividers());
    assert_eq!((i(&s).scoops.len(), i(&s).tabs.len()), (2, 1), "what stood on the outer walls stays");
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Default::default() });
    rt.frame(0.05);
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        press(rt, Key::Text(c.to_string()));
    }
}

fn labels(rt: &Runtime<State>, id: u32) -> Vec<String> {
    rt.state.plan().bin(id).unwrap().inside.tabs.iter().map(|t| t.text.to_string()).collect()
}

#[test]
fn a_double_click_or_return_goes_to_typing_a_tabs_label() {
    let (mut rt, _, id, seen) = editor(4, true, true, 24.0);
    rt.hooks.on_key_capture = Some(on_key);
    // The middle of where a tab shows.
    let middle = |tab: usize| {
        let on: Vec<[f32; 2]> = seen.iter().filter(|s| (s.1, s.2) == (ItemKind::Tab, tab)).map(|s| s.0).collect();
        on[on.len() / 2]
    };
    let twice = |rt: &mut Runtime<State>, p: [f32; 2]| {
        rt.pointer_move(p[0], p[1]);
        for _ in 0..2 {
            rt.pointer_down(p[0], p[1]);
            rt.pointer_up(p[0], p[1]);
            rt.frame(0.05);
        }
        rt.frame(0.05);
    };
    let before = rt.state.plan().clone();
    twice(&mut rt, middle(0));
    assert_eq!(rt.state.item, Some((ItemKind::Tab, 0)));
    assert!(rt.state.label.focused);
    typed(&mut rt, "Wd 4 ");
    assert_eq!(labels(&rt, id), ["Wd 4", ""], "letters go to the field, not to the camera or the tab");
    assert_eq!(rt.state.label.text, "Wd 4 ", "a space being typed stays");
    press(&mut rt, Key::Escape);
    assert_eq!((rt.state.label.focused, rt.state.editing), (false, Some(id)), "Esc stops typing, not editing");

    // Another tab's text is a step of its own, and Return goes back to it with it all selected.
    twice(&mut rt, middle(1));
    typed(&mut rt, "Hex");
    press(&mut rt, Key::Enter);
    assert!(!rt.state.label.focused);
    press(&mut rt, Key::Enter);
    assert!(rt.state.label.focused);
    typed(&mut rt, "Nuts");
    press(&mut rt, Key::Escape);
    assert_eq!(labels(&rt, id), ["Wd 4", "Nuts"]);
    rt.state.undo();
    rt.frame(0.05);
    assert_eq!(labels(&rt, id), ["Wd 4", ""]);
    assert_eq!(rt.state.label_edit().text, "", "the field follows an undo");
    rt.state.undo();
    assert_eq!(rt.state.plan(), &before);
    rt.state.redo();
    assert_eq!(labels(&rt, id), ["Wd 4", ""]);
}

#[test]
fn r_or_the_button_beside_its_text_turns_a_picked_tabs_label() {
    let (mut rt, _, id, _) = editor(4, true, true, 24.0);
    rt.hooks.on_key_capture = Some(on_key);
    let turns = |s: &State| s.plan().bin(id).unwrap().inside.tabs.iter().map(|t| t.turn.degrees()).collect::<Vec<_>>();
    let r = || Key::Text("r".into());
    let start = rt.state.plan().clone();
    let offered = |s: &State| {
        commands::palette_items(s, "rotate").into_iter().map(|i| (i.title, i.keys)).collect::<Vec<(String, &str)>>()
    };
    // With no tab picked R does nothing in the editor, and there is nothing to turn.
    press(&mut rt, r());
    rt.state.item = Some((ItemKind::Scoop, 0));
    press(&mut rt, r());
    assert_eq!((rt.state.plan(), offered(&rt.state)), (&start, vec![]));

    rt.state.item = Some((ItemKind::Tab, 0));
    rt.state.label_edit().replace_text("M3");
    rt.state.apply_label();
    let plain = rt.state.plan().clone();
    assert_eq!(offered(&rt.state), [("Rotate Label Text".to_string(), "R")]);
    for want in [90, 180, 270, 0, 90] {
        press(&mut rt, r());
        assert_eq!(turns(&rt.state), [want, 0]);
    }
    let bin = |s: &State| s.plan().bin(id).unwrap().clone();
    assert_eq!(bin(&rt.state).inside.dividers, start.bin(id).unwrap().inside.dividers, "the bin itself stays");

    // The button says how it is turned and turns it on.
    rt.frame(0.05);
    rt.click("label-turn");
    rt.frame(0.05);
    assert_eq!(turns(&rt.state), [180, 0]);

    // A turn is one step to undo.
    for want in [90, 0, 270, 180, 90] {
        rt.state.undo();
        assert_eq!(turns(&rt.state), [want, 0]);
    }
    rt.state.undo();
    assert_eq!(rt.state.plan(), &plain);
    rt.state.redo();
    assert_eq!(turns(&rt.state), [90, 0]);

    // While its text is typed, R is a letter.
    press(&mut rt, Key::Enter);
    typed(&mut rt, "R r");
    assert_eq!((labels(&rt, id)[0].as_str(), turns(&rt.state)), ("R r", vec![90, 0]));

    // A copy of the bin has it too.
    rt.state.duplicate_selected();
    let copy = rt.state.plan().bins.last().unwrap();
    assert!(copy.id != id && copy.inside == bin(&rt.state).inside);
}

#[test]
fn a_label_that_cannot_be_engraved_is_a_problem_until_it_fits() {
    let (plan, id) = bin(4, true);
    let mut s = State::new(plan);
    s.edit_bin(id);
    s.item = Some((ItemKind::Tab, 0));
    let mut says = |text: &str| {
        s.label_edit().replace_text(text);
        s.apply_label();
        gridplanner_geom::label_problems(s.plan()).len()
    };
    assert_eq!([says("Far too much for this tab"), says("Wд"), says("Wd"), says("")], [1, 1, 0, 0]);
}
