use crate::*;

fn drawer(width: f64, depth: f64, height: f64) -> Drawer {
    Drawer { width, depth, height, ..Drawer::default() }
}

fn plan() -> Plan {
    Plan::new(drawer(5.0 * 42.0 + 10.0, 4.0 * 42.0 + 10.0, 70.0))
}

#[test]
fn grid_is_centred_and_padding_absorbs_the_leftover() {
    let g = GridLayout::new(&drawer(300.0, 220.0, 60.0));
    assert_eq!((g.cols, g.rows), (7, 5));
    assert_eq!(g.plate, [0.5, 0.5, 299.5, 219.5]);
    let [l, f, r, b] = g.padding();
    assert!((l - 2.5).abs() < 1e-9 && (r - 2.5).abs() < 1e-9, "{l} {r}");
    assert!((f - 4.5).abs() < 1e-9 && (b - 4.5).abs() < 1e-9);
    assert!((g.grid[0] - 3.0).abs() < 1e-9);

    // Padding all on one side, as KrissGrab's "Right only" / "Up only".
    let mut d = drawer(300.0, 220.0, 60.0);
    d.pad = [Pad::End, Pad::Start];
    let g = GridLayout::new(&d);
    let [l, f, r, b] = g.padding();
    assert!(l.abs() < 1e-9 && (r - 5.0).abs() < 1e-9 && (f - 9.0).abs() < 1e-9 && b.abs() < 1e-9, "{:?}", g.padding());

    let exact = GridLayout::new(&drawer(421.0, 85.0, 60.0));
    assert_eq!((exact.cols, exact.rows), (10, 2));
    assert!(exact.padding().iter().all(|p| p.abs() < 1e-9));

    let tiny = GridLayout::new(&drawer(40.0, 40.0, 60.0));
    assert_eq!((tiny.cols, tiny.rows), (0, 0));
}

fn check_layout(d: &Drawer) -> PlateLayout {
    let l = PlateLayout::new(d);
    let g = l.grid;
    assert!(l.fits, "{:?} doesn't fit {:?}", l.pieces.iter().map(Piece::size).collect::<Vec<_>>(), d.printer);
    let area: f64 = l.pieces.iter().map(|p| p.size()[0] * p.size()[1]).sum();
    let plate = (g.plate[2] - g.plate[0]) * (g.plate[3] - g.plate[1]);
    assert!((area - plate).abs() < 1e-6, "pieces tile the plate");
    let cells: i32 = l.pieces.iter().map(|p| (p.cols[1] - p.cols[0]) * (p.rows[1] - p.rows[0])).sum();
    assert_eq!(cells, g.cols * g.rows);
    let usable = d.printer.usable();
    for p in &l.pieces {
        let [w, h] = p.size();
        assert!((w <= usable[0] && h <= usable[1]) || (w <= usable[1] && h <= usable[0]));
        // Inner edges fall on cell boundaries.
        for (k, e) in p.edges.iter().enumerate() {
            if *e == Edge::Drawer {
                continue;
            }
            let v = p.rect[k];
            let o = if k % 2 == 0 { g.grid[0] } else { g.grid[1] };
            let cells = (v - o) / PITCH;
            assert!((cells - cells.round()).abs() < 1e-9, "seam at {v} is on the grid");
        }
    }
    // Neighbours share their seam.
    for a in &l.pieces {
        if a.edges[2] == Edge::Seam {
            let b = l.pieces.iter().find(|b| b.index == [a.index[0] + 1, a.index[1]]).unwrap();
            assert_eq!(b.edges[0], Edge::Seam);
            assert_eq!(a.rect[2], b.rect[0]);
        }
        if a.edges[3] == Edge::Seam {
            let b = l.pieces.iter().find(|b| b.index == [a.index[0], a.index[1] + 1]).unwrap();
            assert_eq!(b.edges[1], Edge::Seam);
            assert_eq!(a.rect[3], b.rect[1]);
        }
    }
    l
}

#[test]
fn baseplate_splits_into_as_few_pieces_as_fit_the_bed() {
    let mut d = drawer(600.0, 420.0, 60.0);
    d.printer = Printer::A1Mini;
    let l = check_layout(&d);
    // 14 × 9 cells; 170 mm usable holds 4 inner cells, or 3 beside the edge padding.
    assert_eq!((l.grid.cols, l.grid.rows), (14, 9));
    assert_eq!(l.pieces.len(), 4 * 3);

    d.printer = Printer::BambuLarge;
    let l = check_layout(&d);
    assert_eq!(l.pieces.len(), 3 * 2);

    // A small drawer is one piece with drawer edges all round.
    let small = check_layout(&drawer(200.0, 150.0, 60.0));
    assert_eq!(small.pieces.len(), 1);
    assert!(small.pieces[0].edges.iter().all(|e| *e == Edge::Drawer));

    // The MK4's 240 × 200 usable area: pieces may turn to fit.
    let mut d = drawer(480.0, 230.0, 60.0);
    d.printer = Printer::PrusaMk4;
    check_layout(&d);
    d.printer = Printer::Custom { width: 120.0, depth: 300.0 };
    check_layout(&d);
}

/// Paul's drawer through KrissGrab's generator (auto-fit 472 × 363, 0.5 mm a side, "Right only",
/// "Up only", 256 mm bed) gave four tiles: 6 + 5 columns, 6 + 2 rows, 9 mm padding on the right
/// and 26 mm at the back.
#[test]
fn pauls_drawer_splits_like_krissgrab() {
    let mut d = drawer(472.0, 363.0, 100.0);
    d.pad = [Pad::End, Pad::End];
    let l = check_layout(&d);
    assert_eq!((l.grid.cols, l.grid.rows), (11, 8));
    let pad = l.grid.padding();
    assert!(pad[0].abs() < 1e-9 && (pad[2] - 9.0).abs() < 1e-9 && pad[1].abs() < 1e-9 && (pad[3] - 26.0).abs() < 1e-9);
    let got: Vec<(String, [f64; 2])> = l.pieces.iter().map(|p| (p.label(2), p.size())).collect();
    assert_eq!(
        got,
        [
            ("1/2".to_string(), [252.0, 252.0]),
            ("2/2".to_string(), [219.0, 252.0]),
            ("1/1".to_string(), [252.0, 110.0]),
            ("2/1".to_string(), [219.0, 110.0]),
        ]
    );
}

/// Paul prints on a FlashForge Creator 5 Pro: new plans start on it, its 256 mm bed takes the same
/// KrissGrab split, and plans saved on another printer keep theirs.
#[test]
fn new_plans_default_to_the_creator_5_pro_and_saved_plans_keep_their_printer() {
    assert_eq!(Drawer::default().printer, Printer::FlashForgeCreator5Pro);
    assert_eq!(Plan::default().drawer.printer, Printer::FlashForgeCreator5Pro);
    assert_eq!(Printer::PRESETS[0], Printer::FlashForgeCreator5Pro);
    assert_eq!(Printer::FlashForgeCreator5Pro.name(), "FlashForge Creator 5 Pro");
    assert_eq!(Printer::FlashForgeCreator5Pro.bed(), [256.0, 256.0]);

    let d = Drawer {
        width: 472.0,
        depth: 363.0,
        height: 100.0,
        printer: Printer::FlashForgeCreator5Pro,
        wall_gap: 0.5,
        pad: [Pad::End, Pad::End],
        ..Drawer::default()
    };
    let l = check_layout(&d);
    let sizes: Vec<[f64; 2]> = l.pieces.iter().map(Piece::size).collect();
    assert_eq!(sizes, [[252.0, 252.0], [219.0, 252.0], [252.0, 110.0], [219.0, 110.0]]);
    assert_eq!(l.pieces, PlateLayout::new(&Drawer { printer: Printer::BambuLarge, ..d }).pieces);

    let p = Plan::new(d);
    let s = to_json(&p);
    assert!(s.contains(r#""kind": "flashforge_creator_5_pro""#), "{s}");
    assert_eq!(from_json(&s).unwrap(), p);

    for (kind, printer) in
        [("bambu_large", Printer::BambuLarge), ("a1_mini", Printer::A1Mini), ("prusa_mk4", Printer::PrusaMk4)]
    {
        let saved = format!(
            r#"{{"format":"gridplanner","version":2,"plan":{{"drawer":{{"width":472,"depth":363,"height":100,
            "clearance":2,"printer":{{"kind":"{kind}"}},"units":"mm"}},"bins":[],"next_id":1}}}}"#
        );
        assert_eq!(from_json(&saved).unwrap().drawer.printer, printer);
    }
    let custom =
        to_json(&Plan::new(Drawer { printer: Printer::Custom { width: 300.0, depth: 200.0 }, ..Drawer::default() }));
    assert_eq!(from_json(&custom).unwrap().drawer.printer, Printer::Custom { width: 300.0, depth: 200.0 });
}

#[test]
fn bins_stack_on_the_highest_top_and_fall_when_support_leaves() {
    let mut p = plan();
    let a = p.add(0, 0, 2, 1, 3, 0);
    let b = p.add(3, 0, 1, 1, 6, 0);
    let c = p.add(0, 2, 1, 2, 2, 0);
    p.place(c, 0, 0);
    assert_eq!(p.bin(c).unwrap().z, 3, "c lands on a's 3u top");
    p.place(a, 0, 0);
    assert_eq!(p.bin(c).unwrap().z, 0, "c fell when a was lifted from under it");
    assert_eq!(p.bin(a).unwrap().z, 2, "a lands on c's 2u top");
    p.place(c, 4, 2);
    p.settle(None);
    assert_eq!(p.bin(a).unwrap().z, 0, "a fell to the floor when c left");
    p.place(a, 2, 0);
    assert_eq!(p.bin(a).unwrap().z, 6, "partly over the 6u bin it rests on its top");
    assert!(!p.supported(p.bin(a).unwrap()));
    let _ = b;
}

#[test]
fn an_upper_bin_needs_the_same_top_under_its_whole_footprint() {
    let mut p = plan();
    let l = p.add(0, 0, 1, 1, 3, 0);
    let r = p.add(1, 0, 1, 1, 2, 0);
    let top = p.add(0, 0, 2, 1, 2, 0);
    assert_eq!(p.bin(top).unwrap().z, 3);
    let issues = p.issues();
    assert!(
        matches!(&issues[..], [Issue::Unsupported { id, z: 3, under }] if *id == top && under == &vec![Some(3), Some(2)]),
        "{issues:?}"
    );
    let msg = issues[0].message(&p);
    assert!(msg.contains("raise") && msg.contains("2u") && msg.contains("3u"), "{msg}");

    // Raising the shorter bin fixes it.
    p.resize(r, 1, 1, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());

    // An empty cell under the footprint is unsupported too.
    p.remove(r);
    assert_eq!(p.bin(top).unwrap().z, 3, "still rests on the left bin");
    let issues = p.issues();
    assert!(matches!(&issues[..], [Issue::Unsupported { under, .. }] if under == &vec![Some(3), None]));
    assert!(issues[0].message(&p).contains("empty"));
    let _ = l;

    // Two bins of one height side by side hold a wide bin; a 2×2 needs all four cells.
    let mut p = plan();
    p.add(0, 0, 1, 2, 2, 0);
    p.add(1, 0, 1, 1, 2, 0);
    p.add(1, 1, 1, 1, 2, 0);
    let wide = p.add(0, 0, 2, 2, 3, 0);
    assert_eq!(p.bin(wide).unwrap().z, 2);
    assert!(p.issues().is_empty());
}

#[test]
fn stacks_taller_than_the_drawer_are_flagged() {
    let mut p = plan();
    p.drawer.height = 70.0;
    p.drawer.clearance = 2.0;
    // 68 mm usable: bins stand on the floor at standard height, lip at 7u + 4.4.
    assert_eq!(p.max_units(), 9);
    let a = p.add(0, 0, 1, 1, 9, 0);
    assert!(p.issues().is_empty());
    assert!((p.top_mm(p.bin(a).unwrap()) - 67.4).abs() < 1e-9);
    p.resize(a, 1, 1, 10);
    assert!(matches!(p.issues()[..], [Issue::TooTall { .. }]));
    p.resize(a, 1, 1, 4);
    let b = p.add(0, 0, 1, 1, 6, 0);
    assert_eq!(p.bin(b).unwrap().z, 4);
    let issues = p.issues();
    assert!(
        matches!(&issues[..], [Issue::TooTall { id, limit_mm, .. }] if *id == b && (*limit_mm - 68.0).abs() < 1e-9)
    );
    assert!(issues[0].message(&p).contains("too tall"));
}

#[test]
fn shrinking_the_drawer_flags_bins_outside_until_they_are_pulled_in() {
    let mut p = plan();
    let a = p.add(4, 3, 1, 1, 3, 0);
    let mut d = p.drawer;
    d.width = 3.0 * 42.0 + 1.0;
    d.depth = 2.0 * 42.0 + 1.0;
    p.set_drawer(d);
    assert_eq!((p.bin(a).unwrap().x, p.bin(a).unwrap().y), (4, 3), "a shrink alone moves nothing");
    assert!(matches!(p.issues()[..], [Issue::OutsideGrid { .. }]));
    assert!(p.issues()[0].message(&p).contains("no longer fits"));
    // Growing back restores the plan untouched.
    d.width = 300.0;
    d.depth = 300.0;
    p.set_drawer(d);
    assert!(p.issues().is_empty());
    d.width = 3.0 * 42.0 + 1.0;
    d.depth = 2.0 * 42.0 + 1.0;
    p.set_drawer(d);
    p.fit_bins();
    let b = p.bin(a).unwrap();
    assert_eq!((b.x, b.y), (2, 1));
    assert!(p.issues().is_empty());
}

#[test]
fn undo_and_redo_walk_edits_and_whole_gestures() {
    let mut e = Editor::new(plan());
    let mut id = 0;
    e.edit(|p| id = p.add(0, 0, 1, 1, 3, 0));
    e.begin();
    for x in 0..4 {
        e.plan.place(id, x, 0);
    }
    e.end();
    e.edit(|p| p.resize(id, 2, 1, 4));
    assert_eq!(e.plan.bin(id).unwrap().w, 2);
    assert!(e.undo());
    assert_eq!(e.plan.bin(id).unwrap().w, 1);
    assert_eq!(e.plan.bin(id).unwrap().x, 3, "the whole drag is one step");
    assert!(e.undo());
    assert_eq!(e.plan.bin(id).unwrap().x, 0);
    assert!(e.undo());
    assert!(e.plan.bins.is_empty());
    assert!(!e.undo());
    assert!(e.redo() && e.redo());
    assert_eq!(e.plan.bin(id).unwrap().x, 3);

    // A new edit clears redo; a gesture that changes nothing records nothing.
    e.edit(|p| p.remove(id));
    assert!(!e.can_redo());
    e.begin();
    e.end();
    assert!(e.undo());
    assert!(e.plan.bin(id).is_some());

    // Typing into one field coalesces into one step.
    let w0 = e.plan.drawer.width;
    for w in [4.0, 40.0, 400.0] {
        e.edit_coalesced("width", |p| {
            let mut d = p.drawer;
            d.width = w;
            p.set_drawer(d)
        });
    }
    assert!(e.undo());
    assert_eq!(e.plan.drawer.width, w0);

    // Cancel restores the plan from before the gesture.
    e.begin();
    e.plan.place(id, 2, 2);
    e.cancel();
    assert_eq!(e.plan.bin(id).unwrap().x, 3);
}

#[test]
fn plans_round_trip_through_versioned_json() {
    let mut p = plan();
    p.drawer.printer = Printer::Custom { width: 200.0, depth: 190.0 };
    p.drawer.units = Units::Inch;
    p.drawer.have_baseplate = true;
    p.drawer.pins.depth = 12.0;
    p.add(0, 0, 2, 1, 3, 2);
    p.add(0, 0, 1, 1, 2, 1);
    let s = to_json(&p);
    assert!(s.contains(&format!("\"version\": {PLAN_VERSION}")));
    assert_eq!(from_json(&s).unwrap(), p);

    // Plans written before the baseplate options existed still load, with the defaults.
    let old = s.replace("\"have_baseplate\": true,", "").replace(
        &format!("\"pins\": {}", serde_json::to_string_pretty(&p.drawer.pins).unwrap().replace('\n', "\n      ")),
        "\"x\": 0",
    );
    let loaded = from_json(&old).unwrap();
    assert!(!loaded.drawer.have_baseplate);
    assert_eq!(loaded.drawer.pins, Pins::default());

    assert!(matches!(from_json("{}"), Err(FileError::NotAPlan)));
    let newer = s.replace(&format!("\"version\": {PLAN_VERSION}"), "\"version\": 99");
    assert!(matches!(from_json(&newer), Err(FileError::NewerVersion(99))));
    assert!(matches!(from_json("nope"), Err(FileError::Json(_))));
}

#[test]
fn free_spot_and_add_clamp_into_the_grid() {
    let mut p = plan();
    assert_eq!(p.free_spot(2, 2), Some((0, 0)));
    p.add(0, 0, 2, 2, 3, 0);
    assert_eq!(p.free_spot(2, 2), Some((2, 0)));
    let id = p.add(9, 9, 9, 1, 3, 0);
    let b = p.bin(id).unwrap();
    assert_eq!((b.x, b.w), (0, 5));
    assert_eq!(b.y, 3);
}

#[test]
fn dividers_snap_to_the_sub_cell_grid_and_reach_the_walls() {
    let mut inside = Inside::default();
    let span = &Footprint::rect([84.0, 42.0]);
    // A stroke across a 2 × 1 bin on the ½-cell grid: the line snaps to 21 mm, the ends to the walls.
    let d = inside.stroke(span, [3.0, 19.0], [80.0, 22.0]);
    assert_eq!(d, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 84.0 });
    inside.add(span, d).unwrap();
    // A mostly-vertical stroke runs front to back.
    inside.grid = DividerGrid::Quarter;
    let d = inside.stroke(span, [40.0, 1.0], [43.0, 20.0]);
    assert_eq!(d, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 21.0 });
    inside.add(span, d).unwrap();
    // On the 1 mm grid a free end stays where it is drawn.
    inside.grid = DividerGrid::Mm;
    let d = inside.stroke(span, [62.4, 21.0], [62.4, 31.6]);
    assert_eq!(d, Divider { axis: Axis::Y, at: 62.0, from: 21.0, to: 32.0 });
    assert!(DividerGrid::ALL.iter().map(|g| g.step()).eq([21.0, 10.5, 1.0]));
}

#[test]
fn divider_rules_keep_walls_apart_and_merge_lines() {
    let span = &Footprint::rect([42.0, 84.0]);
    let mut inside = Inside::default();
    let line = |at, from, to| Divider { axis: Axis::X, at, from, to };
    assert_eq!(inside.add(span, line(3.0, 0.0, 42.0)), Err(DividerError::AtWall));
    assert_eq!(inside.add(span, line(80.0, 0.0, 42.0)), Err(DividerError::AtWall));
    assert_eq!(inside.add(span, line(20.0, 10.0, 10.5)), Err(DividerError::TooShort));
    inside.add(span, line(42.0, 0.0, 21.0)).unwrap();
    // Touching on the same line: one divider.
    inside.add(span, line(42.0, 21.0, 42.0)).unwrap();
    assert_eq!(inside.dividers, [line(42.0, 0.0, 42.0)]);
    // A parallel wall 2 mm away is refused, 10.5 mm is fine.
    assert_eq!(inside.add(span, line(44.0, 0.0, 42.0)), Err(DividerError::TooClose));
    inside.add(span, line(52.5, 0.0, 42.0)).unwrap();
    // Crossing walls are fine at any distance.
    inside.add(span, Divider { axis: Axis::Y, at: 21.0, from: 0.0, to: 84.0 }).unwrap();
    assert_eq!(inside.dividers.len(), 3);

    // Hit-testing, moving, deleting.
    let i = inside.near([30.0, 52.0], 2.0).unwrap();
    assert_eq!(inside.dividers[i].at, 52.5);
    assert_eq!(inside.move_to(span, i, 43.0), Err(DividerError::TooClose));
    inside.move_to(span, i, 63.0).unwrap();
    assert!(inside.dividers.iter().any(|d| d.axis == Axis::X && d.at == 63.0));
    assert_eq!(inside.near([30.0, 52.0], 2.0), None);
    let i = inside.near([21.4, 70.0], 2.0).unwrap();
    inside.remove(i);
    assert!(inside.dividers.iter().all(|d| d.axis == Axis::X));
}

#[test]
fn shrinking_a_bin_drops_dividers_that_no_longer_fit() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 2, 3, 0);
    p.edit_inside(id, |inside, span| {
        inside.add(span, Divider { axis: Axis::Y, at: 63.0, from: 0.0, to: 84.0 }).unwrap();
        inside.add(span, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 84.0 }).unwrap();
        inside.add_anywhere(span, ItemKind::Tab).unwrap();
    });
    p.resize(id, 1, 2, 3);
    let b = p.bin(id).unwrap();
    assert_eq!(b.inside.dividers, [Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 42.0 }]);
    assert_eq!(b.inside.tabs, [WallItem::new(Facing::Front, 84.0, 0.0, 42.0)], "the tab follows the back wall");
    p.resize(id, 1, 2, 1);
    assert!(!p.bin(id).unwrap().has_room_inside(), "a 1u bin keeps its insides but can't build them");
}

#[test]
fn plans_round_trip_insides_and_version_1_plans_still_load() {
    let mut p = plan();
    let id = p.add(1, 1, 1, 1, 3, 2);
    p.edit_inside(id, |inside, span| {
        inside.grid = DividerGrid::Quarter;
        inside.add(span, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 42.0 }).unwrap();
        inside.add_anywhere(span, ItemKind::Scoop).unwrap();
    });
    let json = to_json(&p);
    assert!(json.contains(&format!("\"version\": {PLAN_VERSION}")) && json.contains("\"scoops\""), "{json}");
    assert!(!json.contains("\"scoop\":") && !json.contains("\"label\":"), "no old switches written: {json}");
    assert_eq!(from_json(&json).unwrap(), p);

    let v1 = r#"{"format":"gridplanner","version":1,"plan":{"drawer":{"width":220,"depth":178,"height":70,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},"bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1}],"next_id":2}}"#;
    let old = from_json(v1).expect("version 1 plans load");
    assert_eq!(old.bins.len(), 1);
    assert!(old.bins[0].inside.is_plain());
    let next = PLAN_VERSION + 1;
    let newer = to_json(&p).replace(&format!("\"version\": {PLAN_VERSION}"), &format!("\"version\": {next}"));
    assert!(matches!(from_json(&newer), Err(FileError::NewerVersion(v)) if v == next));
}

/// Paul's drawer: 11 × 8 cells with 9 mm of padding on the right and 26 mm at the back.
fn pauls_plan() -> Plan {
    let mut d = drawer(472.0, 363.0, 100.0);
    d.pad = [Pad::End, Pad::End];
    Plan::new(d)
}

#[test]
fn partial_cells_are_the_padding_wide_enough_to_extend_into() {
    let g = pauls_plan().grid();
    assert_eq!(g.partial(0), None);
    assert_eq!(g.partial(1), None);
    assert!((g.partial(2).unwrap() - 9.0).abs() < 1e-9);
    assert!((g.partial(3).unwrap() - 26.0).abs() < 1e-9);
    assert_eq!(g.line_range(0), (0, 12));
    assert_eq!(g.line_range(1), (0, 9));
    assert!((g.line_mm(0, 12) - 471.5).abs() < 1e-9 && (g.line_mm(1, 9) - 362.5).abs() < 1e-9);
    assert!((g.line_mm(0, 11) - 462.5).abs() < 1e-9);
    assert_eq!(g.nearest_line(0, 470.0), 12);
    assert_eq!(g.nearest_line(0, 465.0), 11);
    assert_eq!(g.nearest_line(0, 600.0), 12);

    // Padding under 1 mm is no partial cell; even padding gives one on both sides.
    let g = GridLayout::new(&drawer(5.0 * 42.0 + 1.5, 4.0 * 42.0 + 10.0, 60.0));
    assert_eq!(g.partial(0), None);
    assert!(g.partial(1).is_some() && g.partial(3).is_some());
}

#[test]
fn dragging_past_the_edge_extends_a_bin_into_the_partial_cell() {
    let mut p = pauls_plan();
    let id = p.add(0, 0, 2, 1, 3, 0);
    // One cell past the last whole position: the bin keeps its 2 whole cells and grows 9 mm.
    p.place(id, 10, 0);
    let b = p.bin(id).unwrap().clone();
    assert_eq!((b.x, b.w, b.ext), (9, 2, [false, false, true, false]));
    assert_eq!(b.cells(), [9, 0, 12, 1]);
    assert_eq!(b.corner(), (10, 0));
    assert_eq!(p.ext_mm(&b), [0.0, 0.0, 9.0, 0.0]);
    let f = p.footprint_mm(&b);
    assert!((f[0] - 378.5).abs() < 1e-9 && (f[2] - 471.5).abs() < 1e-9, "{f:?}");
    assert_eq!(p.label(&b), "2×1×3 +9R");
    assert!(p.issues().is_empty());

    // Further out it is clamped to the same spot; into the back corner it extends both ways.
    p.place(id, 40, 40);
    let b = p.bin(id).unwrap().clone();
    assert_eq!((b.x, b.y, b.ext), (9, 7, [false, false, true, true]));
    assert_eq!(p.label(&b), "2×1×3 +9R +26B");

    // Back onto whole cells the extension goes; the left has no padding to push into.
    p.place(id, 9, 7);
    assert_eq!(p.bin(id).unwrap().ext, [false; 4]);
    p.place(id, -3, 0);
    let b = p.bin(id).unwrap();
    assert_eq!((b.x, b.ext), (0, [false; 4]));

    // A bin as wide as the grid can still extend.
    let wide = p.add(0, 3, 11, 1, 2, 0);
    p.place(wide, 1, 3);
    let b = p.bin(wide).unwrap();
    assert_eq!((b.x, b.w, b.ext[2]), (0, 11, true));
}

#[test]
fn steppers_and_side_drags_resize_into_partial_cells() {
    let mut p = pauls_plan();
    let id = p.add(10, 0, 1, 1, 3, 0);
    p.grow(id, 0, 1);
    assert_eq!(p.bin(id).unwrap().cells(), [10, 0, 12, 1], "the partial cell first, at the edge");
    p.grow(id, 0, 1);
    assert_eq!(p.bin(id).unwrap().cells(), [9, 0, 12, 1], "then a whole cell on the left");
    p.grow(id, 0, -1);
    assert_eq!(p.bin(id).unwrap().cells(), [9, 0, 11, 1], "shrinking gives the partial cell back first");
    p.grow(id, 0, -1);
    p.grow(id, 0, -1);
    assert_eq!(p.bin(id).unwrap().cells(), [9, 0, 10, 1], "never below one whole cell");

    // Dragging the back side out to the plate's edge.
    p.set_side(id, 3, 9);
    let b = p.bin(id).unwrap().clone();
    assert_eq!((b.y, b.d, b.ext), (0, 8, [false, false, false, true]));
    // A side can't cross the other one, or leave only a partial cell.
    p.set_side(id, 1, 20);
    assert_eq!(p.bin(id).unwrap().cells(), [9, 7, 10, 9]);
    p.set_side(id, 2, 12);
    p.set_side(id, 0, 50);
    assert_eq!(p.bin(id).unwrap().cells(), [10, 7, 12, 9]);
    p.set_side(id, 0, -5);
    assert_eq!(p.bin(id).unwrap().cells(), [0, 7, 12, 9], "no partial cell on the left");

    // Resizing away from the edge drops the extension that no longer touches it.
    p.resize(id, 2, 1, 3);
    let b = p.bin(id).unwrap();
    assert_eq!((b.x, b.w, b.ext), (0, 2, [false, false, false, true]));
    p.set_height(id, 5);
    assert_eq!(p.bin(id).unwrap().h, 5);
}

#[test]
fn extended_bins_stack_only_where_their_partial_cells_are_held() {
    let mut p = pauls_plan();
    let low = p.add(10, 0, 1, 1, 3, 0);
    p.place(low, 11, 0);
    assert!(p.bin(low).unwrap().ext[2]);

    // A whole-cell bin on top of an extended one is held: its cell is.
    let plain = p.add(10, 0, 1, 1, 2, 0);
    assert_eq!(p.bin(plain).unwrap().z, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());

    // An extended bin on an extended one of the same footprint is held too.
    p.remove(plain);
    let same = p.add(10, 0, 1, 1, 2, 0);
    p.place(same, 11, 0);
    assert_eq!(p.bin(same).unwrap().z, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());

    // An extended bin over a whole-cell bin overhangs its partial cell.
    let mut p = pauls_plan();
    p.add(10, 0, 1, 1, 3, 0);
    let top = p.add(10, 0, 1, 1, 2, 0);
    p.place(top, 11, 0);
    let b = p.bin(top).unwrap().clone();
    assert_eq!((b.z, b.ext[2]), (3, true));
    let issues = p.issues();
    assert!(
        matches!(&issues[..], [Issue::Unsupported { id, under, .. }] if *id == top && under == &vec![Some(3), None]),
        "{issues:?}"
    );

    // A bin beside the grid's edge lands on an extended bin's partial cell only through overlap:
    // a whole-cell bin in the last column rests on the extended bin under it.
    let mut p = pauls_plan();
    let wide = p.add(9, 0, 2, 1, 2, 0);
    p.place(wide, 10, 0);
    let small = p.add(10, 0, 1, 1, 2, 0);
    assert_eq!(p.bin(small).unwrap().z, 2);
    let _ = wide;
}

#[test]
fn extensions_into_padding_that_went_away_are_flagged_then_dropped() {
    let mut p = pauls_plan();
    let id = p.add(10, 7, 1, 1, 3, 0);
    p.place(id, 11, 8);
    assert_eq!(p.bin(id).unwrap().ext, [false, false, true, true]);
    // Moving the padding to the left: the bin still touches the right edge, but there is no
    // partial cell there now.
    let mut d = p.drawer;
    d.pad = [Pad::Start, Pad::End];
    p.set_drawer(d);
    assert_eq!(p.bin(id).unwrap().ext, [false, false, true, true], "a drawer edit alone changes no bin");
    assert!(matches!(p.issues()[..], [Issue::OutsideGrid { .. }]));
    p.fit_bins();
    assert_eq!(p.bin(id).unwrap().ext, [false, false, false, true]);
    assert!(p.issues().is_empty());
}

#[test]
fn extended_bins_round_trip_and_version_1_plans_still_load() {
    let mut p = pauls_plan();
    let id = p.add(10, 7, 1, 1, 3, 0);
    p.place(id, 11, 8);
    p.add(0, 0, 2, 1, 3, 1);
    let s = to_json(&p);
    assert!(s.contains("\"ext\""));
    assert_eq!(from_json(&s).unwrap(), p);
    // Bins without extensions write no `ext`, as version 1 did.
    assert_eq!(s.matches("\"ext\"").count(), 1);

    let v1 = r#"{
  "format": "gridplanner",
  "version": 1,
  "plan": {
    "drawer": { "width": 472.0, "depth": 363.0, "height": 100.0, "clearance": 2.0,
      "printer": { "kind": "bambu_large" }, "units": "mm", "have_baseplate": false,
      "pins": { "mouth": 2.25, "end": 1.75, "depth": 14.6 }, "wall_gap": 0.5, "pad": ["end", "end"] },
    "bins": [ { "id": 1, "x": 10, "y": 7, "w": 1, "d": 1, "h": 3, "z": 0, "color": 2 } ],
    "next_id": 2
  }
}"#;
    let old = from_json(v1).unwrap();
    assert_eq!(old.bins[0].ext, [false; 4]);
    assert_eq!(old.bins[0].cells(), [10, 7, 11, 8]);
    assert!(old.issues().is_empty());
}

#[test]
fn version_2_plans_load_with_their_insides_and_no_extensions() {
    let v2 = r#"{"format":"gridplanner","version":2,"plan":{"drawer":{"width":472,"depth":363,"height":100,
        "clearance":2,"printer":{"kind":"bambu_large"},"units":"mm","pad":["end","end"]},
        "bins":[{"id":1,"x":10,"y":7,"w":1,"d":1,"h":3,"z":0,"color":1,
        "inside":{"dividers":[{"axis":"y","at":21.0,"from":0.0,"to":42.0}],"grid":"half","label":true,"scoop":false}}],
        "next_id":2}}"#;
    let p = from_json(v2).expect("version 2 plans load");
    let b = &p.bins[0];
    assert_eq!(b.ext, [false; 4]);
    assert_eq!(b.inside.tabs, [WallItem::new(Facing::Front, 42.0, 0.0, 42.0)], "on the back wall");
    assert!(b.inside.scoops.is_empty() && b.inside.dividers.len() == 1);
    assert_eq!(p.inside_span(b), [42.0, 42.0]);
    assert!(p.issues().is_empty());
}

#[test]
fn dividers_stay_put_and_follow_the_walls_into_partial_cells() {
    let mut p = pauls_plan();
    let id = p.add(9, 7, 2, 1, 3, 0);
    p.edit_inside(id, |inside, span| {
        // One wall across the bin, front to back at 42 mm; one along it, wall to wall.
        inside.add(span, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 42.0 }).unwrap();
        inside.add(span, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 84.0 }).unwrap();
    });
    // Extending right and back: the span grows by 9 and 26 mm, the corner stays, and the walls that
    // met the right and back walls follow them.
    p.place(id, 10, 8);
    let b = p.bin(id).unwrap().clone();
    assert_eq!(b.ext, [false, false, true, true]);
    assert_eq!(p.inside_span(&b), [93.0, 68.0]);
    let ds = &b.inside.dividers;
    assert!(ds.contains(&Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 68.0 }), "{ds:?}");
    assert!(ds.contains(&Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 93.0 }), "{ds:?}");
    // A divider can be drawn across the extension itself.
    p.edit_inside(id, |inside, span| inside.add(span, Divider { axis: Axis::Y, at: 86.0, from: 0.0, to: 68.0 }))
        .unwrap()
        .unwrap();
    // Back off the edge: the extension's divider has no room left and goes; the rest shrink back.
    p.place(id, 9, 7);
    let b = p.bin(id).unwrap().clone();
    assert_eq!(p.inside_span(&b), [84.0, 42.0]);
    let ds = &b.inside.dividers;
    assert_eq!(ds.len(), 2, "{ds:?}");
    assert!(ds.contains(&Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 42.0 }), "{ds:?}");

    // On a left/front extension the corner moves out, so dividers shift to stay in place.
    let mut d = p.drawer;
    d.pad = [Pad::Start, Pad::Start];
    let mut p = Plan::new(d);
    let id = p.add(0, 0, 1, 1, 3, 0);
    p.edit_inside(id, |inside, span| inside.add(span, Divider { axis: Axis::Y, at: 21.0, from: 0.0, to: 42.0 }))
        .unwrap()
        .unwrap();
    p.place(id, -1, 0);
    let b = p.bin(id).unwrap().clone();
    assert_eq!(b.ext, [true, false, false, false]);
    assert_eq!(b.inside.dividers, [Divider { axis: Axis::Y, at: 30.0, from: 0.0, to: 42.0 }]);
}

#[test]
fn sessions_round_trip_plan_and_camera() {
    let mut p = plan();
    p.drawer.units = Units::Inch;
    p.add(0, 0, 2, 1, 3, 2);
    p.add(0, 0, 1, 1, 2, 1);
    let view = View { yaw: 0.7, pitch: 0.5, dist: 640.0, target: [100.0, 12.0, -80.0] };
    let s = Session { plan: p.clone(), view: Some(view) };
    let json = session_to_json(&s);
    assert!(json.contains("\"format\": \"gridplanner-session\""));
    assert_eq!(session_from_json(&json).unwrap(), s);

    // Without a camera the plan still restores.
    let bare = Session { plan: p.clone(), view: None };
    assert_eq!(session_from_json(&session_to_json(&bare)).unwrap(), bare);

    // A broken camera is dropped, not fatal.
    let bad_view = json.replace("\"dist\": 640.0", "\"dist\": -1.0");
    assert_eq!(session_from_json(&bad_view).unwrap(), bare);
    let odd_view = json.replace("\"dist\": 640.0", "\"dist\": \"far\"");
    assert_eq!(session_from_json(&odd_view).unwrap(), bare);

    // The plan inside goes through the plan loader, so older plan formats migrate.
    let v1 = r#"{"format":"gridplanner-session","version":1,"plan":{"format":"gridplanner","version":1,"plan":{
        "drawer":{"width":220,"depth":178,"height":70,"clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},
        "bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1}],"next_id":2}}}"#;
    let old = session_from_json(v1).expect("sessions holding version 1 plans load");
    assert_eq!(old.plan.bins.len(), 1);
    assert!(old.plan.bins[0].inside.is_plain());
    assert_eq!(old.view, None);
}

#[test]
fn unreadable_sessions_are_errors() {
    let s = session_to_json(&Session { plan: plan(), view: None });
    let base: serde_json::Value = serde_json::from_str(&s).unwrap();
    let edit = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut v = base.clone();
        f(&mut v);
        session_from_json(&v.to_string())
    };
    assert!(matches!(session_from_json(""), Err(FileError::Json(_))));
    assert!(matches!(session_from_json(&s[..s.len() / 2]), Err(FileError::Json(_))));
    assert!(matches!(session_from_json("{}"), Err(FileError::NotAPlan)));
    // A bare plan file is not a session.
    assert!(matches!(session_from_json(&to_json(&plan())), Err(FileError::NotAPlan)));
    assert!(matches!(edit(&|v| v["version"] = 99.into()), Err(FileError::NewerVersion(99))));
    assert!(matches!(edit(&|v| v["plan"]["version"] = 98.into()), Err(FileError::NewerVersion(98))));
    assert!(matches!(edit(&|v| v["version"] = "one".into()), Err(FileError::NotAPlan)));
    assert!(matches!(edit(&|v| v["plan"] = serde_json::Value::Null), Err(FileError::NotAPlan)));
    assert!(matches!(edit(&|v| v["plan"]["plan"]["bins"] = 7.into()), Err(FileError::Json(_))));
    assert!(matches!(edit(&|v| v["plan"]["plan"]["drawer"]["width"] = 0.0.into()), Err(FileError::NotAPlan)));
}

#[test]
fn sessions_keep_extended_bins_and_migrate_version_2_plans() {
    let mut p = pauls_plan();
    let id = p.add(10, 7, 1, 1, 4, 0);
    p.place(id, 11, 8);
    p.edit_inside(id, |i, s| i.add(s, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: s[1] })).unwrap().unwrap();
    let s = Session { plan: p, view: None };
    let json = session_to_json(&s);
    assert!(json.contains(&format!("\"version\": {PLAN_VERSION}")) && json.contains("\"ext\""), "{json}");
    assert_eq!(session_from_json(&json).unwrap(), s);

    let v2 = r#"{"format":"gridplanner-session","version":1,"plan":{"format":"gridplanner","version":2,"plan":{
        "drawer":{"width":472,"depth":363,"height":100,"clearance":2,"printer":{"kind":"bambu_large"},"units":"mm",
        "pad":["end","end"]},"bins":[{"id":1,"x":10,"y":7,"w":1,"d":1,"h":3,"z":0,"color":1,
        "inside":{"dividers":[],"grid":"half","label":true,"scoop":false}}],"next_id":2}}}"#;
    let old = session_from_json(v2).expect("sessions holding version 2 plans load");
    assert_eq!(old.plan.bins[0].ext, [false; 4]);
    assert_eq!(old.plan.bins[0].inside.tabs.len(), 1, "the old label switch is a tab in autosaves too");
}

/// The L: a 2 × 2 box without its back-right cell.
const L: [[i32; 2]; 1] = [[1, 1]];
/// The U: a 3 × 2 box without the middle of its back row.
const U: [[i32; 2]; 1] = [[1, 1]];

#[test]
fn shapes_stay_in_one_piece_without_holes_and_have_names() {
    assert_eq!(check_shape(2, 2, &L), Ok(()));
    assert_eq!(shape_kind(2, 2, &L), Some("L"));
    assert_eq!(shape_kind(3, 2, &U), Some("U"));
    assert_eq!(shape_kind(3, 2, &[[0, 1], [2, 1]]), Some("T"));
    assert_eq!(shape_kind(3, 2, &[[2, 1], [0, 0]]), Some("Z"));
    assert_eq!(shape_kind(3, 2, &[[0, 1], [2, 0]]), Some("S"));
    assert_eq!(shape_kind(2, 2, &[]), None);
    // Turned any way round, an L is still an L.
    let mut off = L.to_vec();
    for _ in 0..4 {
        off = rotate_cw(2, 2, &off);
        assert_eq!(shape_kind(2, 2, &off), Some("L"));
    }
    assert_eq!(rotate_cw(3, 2, &U), [[1, 1]].to_vec(), "a U turned is open to the right: 2 × 3, missing [1, 1]");
    assert_eq!(shape_kind(2, 3, &rotate_cw(3, 2, &U)), Some("U"));
    // A staircase is just "shaped".
    assert_eq!(shape_kind(3, 3, &[[1, 2], [2, 2], [2, 1]]), Some("shaped"));

    assert_eq!(check_shape(2, 2, &[[0, 0], [1, 0], [0, 1], [1, 1]]), Err(ShapeError::Empty));
    assert_eq!(check_shape(3, 1, &[[1, 0]]), Err(ShapeError::Split));
    // Cells meeting only at a corner are two pieces.
    assert_eq!(check_shape(2, 2, &[[1, 0], [0, 1]]), Err(ShapeError::Split));
    assert_eq!(check_shape(3, 3, &[[1, 1]]), Err(ShapeError::Hole));
}

#[test]
fn shaped_bins_place_and_stack_cell_by_cell() {
    let mut p = plan();
    let l = p.add_shaped(0, 0, 2, 2, &L, 3, 0);
    assert_eq!(p.bin(l).unwrap().cell_list(), [(0, 0), (1, 0), (0, 1)]);
    assert_eq!(p.label(p.bin(l).unwrap()), "2×2×3 L");

    // The notch is free floor: a bin dropped there rests on the baseplate, and nothing overhangs.
    let notch = p.add(1, 1, 1, 1, 6, 1);
    assert_eq!(p.bin(notch).unwrap().z, 0);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    assert_eq!(p.free_spot(1, 1), Some((2, 0)));
    // Moving the L slides it under nothing else: it is still on the floor beside the tall bin.
    p.place(l, 0, 0);
    assert_eq!(p.bin(l).unwrap().z, 0);

    // A bin on the L's cells is held; one reaching over its notch onto the tall bin is not.
    let on_l = p.add(0, 0, 1, 2, 2, 2);
    assert_eq!(p.bin(on_l).unwrap().z, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    p.remove(on_l);
    let over = p.add(0, 1, 2, 1, 2, 2);
    assert_eq!(p.bin(over).unwrap().z, 6, "it rests on the tallest thing under it");
    let issues = p.issues();
    assert!(
        matches!(&issues[..], [Issue::Unsupported { id, under, .. }] if *id == over && under == &vec![Some(3), Some(6)]),
        "{issues:?}"
    );
    p.remove(over);
    p.remove(notch);

    // An L on an L is held cell for cell, and its empty corner over the floor needs nothing.
    let top = p.add_shaped(0, 0, 2, 2, &L, 2, 3);
    assert_eq!(p.bin(top).unwrap().z, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    // Over a full 2 × 2 an L is held too; a 2 × 2 over an L overhangs the notch.
    let mut q = plan();
    q.add(0, 0, 2, 2, 3, 0);
    q.add_shaped(0, 0, 2, 2, &L, 2, 1);
    assert!(q.issues().is_empty());
    let mut q = plan();
    q.add_shaped(0, 0, 2, 2, &L, 3, 0);
    let full = q.add(0, 0, 2, 2, 2, 1);
    assert!(matches!(&q.issues()[..], [Issue::Unsupported { id, under, .. }] if *id == full && under.contains(&None)));

    // The height check reads the shaped bin's own height.
    let mut q = plan();
    q.add_shaped(0, 0, 3, 2, &U, 10, 0);
    assert!(matches!(&q.issues()[..], [Issue::TooTall { .. }]), "{:?}", q.issues());
    // A shaped bin fits around another in a free-spot search.
    let mut q = plan();
    q.add(1, 1, 1, 1, 3, 0);
    assert_eq!(q.free_spot_shaped(3, 2, &U), Some((0, 0)), "the U wraps the bin in its notch");
}

#[test]
fn painting_cells_keeps_bins_whole_and_shrinks_the_box() {
    let mut p = plan();
    let id = p.add(1, 0, 3, 2, 3, 0);
    // Off and back on.
    assert_eq!(p.paint(id, 2, 1, false), Ok(true));
    assert_eq!(p.bin(id).unwrap().off, [[1, 1]]);
    assert_eq!(p.paint(id, 2, 1, false), Ok(false), "already off");
    assert_eq!(p.paint(id, 2, 1, true), Ok(true));
    assert!(!p.bin(id).unwrap().is_shaped());
    // Splitting it, or a cell outside its box, is refused.
    assert_eq!(p.paint(id, 2, 0, false), Ok(true));
    assert_eq!(p.paint(id, 2, 1, false), Err(ShapeError::Split));
    assert_eq!(p.paint(id, 4, 0, false), Err(ShapeError::Outside));
    p.paint(id, 2, 0, true).unwrap();
    // Turning off a whole edge column shrinks the box and moves its corner.
    p.paint(id, 1, 0, false).unwrap();
    p.paint(id, 1, 1, false).unwrap();
    let b = p.bin(id).unwrap();
    assert_eq!((b.x, b.y, b.w, b.d, b.off.len()), (2, 0, 2, 2, 0));
    // Holes are refused.
    let big = p.add(0, 2, 3, 2, 3, 0);
    p.resize(big, 3, 2, 3);
    let mut q = plan();
    let ring = q.add(0, 0, 3, 3, 3, 0);
    assert_eq!(q.paint(ring, 1, 1, false), Err(ShapeError::Hole));
    q.paint(ring, 1, 2, false).unwrap();
    assert_eq!(q.paint(ring, 1, 1, false), Ok(true), "open to the back it's a U");
    assert_eq!(q.label(q.bin(ring).unwrap()), "3×3×3 U");
}

#[test]
fn dividers_clip_to_the_cells_that_are_on() {
    let mut p = plan();
    let id = p.add(0, 0, 3, 2, 3, 0);
    // Front to back at 63 mm, and left to right across the back row.
    p.edit_inside(id, |i, fp| {
        i.add(fp, Divider { axis: Axis::Y, at: 63.0, from: 0.0, to: 84.0 }).unwrap();
        i.add(fp, Divider { axis: Axis::X, at: 63.0, from: 0.0, to: 126.0 }).unwrap();
    });
    // Making it a U: the first divider stops at the notch's wall, the second splits round it.
    p.paint(id, 1, 1, false).unwrap();
    let ds = &p.bin(id).unwrap().inside.dividers;
    assert!(ds.contains(&Divider { axis: Axis::Y, at: 63.0, from: 0.0, to: 42.0 }), "{ds:?}");
    assert!(ds.contains(&Divider { axis: Axis::X, at: 63.0, from: 0.0, to: 42.0 }), "{ds:?}");
    assert!(ds.contains(&Divider { axis: Axis::X, at: 63.0, from: 84.0, to: 126.0 }), "{ds:?}");
    assert_eq!(ds.len(), 3);

    // Drawn across the notch, a wall becomes two; one along the notch's wall is refused.
    p.edit_inside(id, |i, fp| {
        i.dividers.clear();
        i.add(fp, Divider { axis: Axis::X, at: 70.0, from: 0.0, to: 126.0 }).unwrap();
        assert_eq!(i.dividers.len(), 2);
        assert_eq!(i.add(fp, Divider { axis: Axis::Y, at: 43.0, from: 45.0, to: 84.0 }), Err(DividerError::AtWall));
        // Ending within 5 mm of the notch's wall, it runs to it.
        i.dividers.clear();
        i.add(fp, Divider { axis: Axis::X, at: 21.0, from: 0.0, to: 126.0 }).unwrap();
        i.add(fp, Divider { axis: Axis::X, at: 63.0, from: 0.0, to: 40.0 }).unwrap();
        assert!(i.dividers.contains(&Divider { axis: Axis::X, at: 63.0, from: 0.0, to: 42.0 }), "{:?}", i.dividers);
        i.add(fp, Divider { axis: Axis::Y, at: 105.0, from: 0.0, to: 39.0 }).unwrap();
        assert!(
            i.dividers.contains(&Divider { axis: Axis::Y, at: 105.0, from: 0.0, to: 39.0 }),
            "the far wall is the box's"
        );
    });
    let fp = p.footprint(p.bin(id).unwrap());
    assert_eq!(
        fp.outline(),
        [[0.0, 0.0], [126.0, 0.0], [126.0, 84.0], [84.0, 84.0], [84.0, 42.0], [42.0, 42.0], [42.0, 84.0], [0.0, 84.0]]
    );
}

#[test]
fn shaped_bins_extend_along_their_edge_cells_only() {
    let mut p = pauls_plan();
    // An L at the back-right: its two cells along the right edge, and the back edge's one cell,
    // grow into the partial cells there.
    let id = p.add_shaped(9, 6, 2, 2, &[[0, 1]], 3, 0);
    p.place(id, 10, 7);
    let b = p.bin(id).unwrap().clone();
    assert_eq!(b.ext, [false, false, true, true]);
    assert_eq!(b.cell_list(), [(9, 6), (10, 6), (11, 6), (10, 7), (11, 7), (10, 8), (11, 8)]);
    let fp = p.footprint(&b);
    assert_eq!(fp.span, [93.0, 110.0]);
    assert_eq!(fp.on, [true, true, true, false, true, true, false, true, true]);
    assert!(p.issues().is_empty());

    // A bin over its partial cells needs them held: a 1 × 1 extended right on the corner is.
    let cap = p.add(10, 6, 1, 1, 2, 1);
    p.place(cap, 11, 6);
    assert_eq!(p.bin(cap).unwrap().z, 3);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
}

#[test]
fn rotating_turns_the_shape_extensions_and_dividers() {
    let mut p = plan();
    let id = p.add_shaped(1, 1, 3, 2, &U, 3, 0);
    p.edit_inside(id, |i, fp| {
        i.add(fp, Divider { axis: Axis::Y, at: 21.0, from: 0.0, to: 84.0 }).unwrap();
    });
    p.rotate(id);
    let b = p.bin(id).unwrap().clone();
    // 3 × 2 about (2.5, 2) turns to 2 × 3 at (1.5, 0.5) → (1, 0) after rounding down.
    assert_eq!((b.x, b.y, b.w, b.d), (1, 0, 2, 3));
    assert_eq!(b.off, [[1, 1]]);
    assert_eq!(p.label(&b), "2×3×3 U");
    // The wall 21 mm in from the left now runs left to right 21 mm in from the back.
    assert_eq!(b.inside.dividers, [Divider { axis: Axis::X, at: 105.0, from: 0.0, to: 84.0 }]);
    for _ in 0..3 {
        p.rotate(id);
    }
    let b = p.bin(id).unwrap();
    assert_eq!((b.w, b.d, &b.off), (3, 2, &U.to_vec()));
    assert_eq!(b.inside.dividers, [Divider { axis: Axis::Y, at: 21.0, from: 0.0, to: 84.0 }]);

    // Extensions turn with it while the turned side still meets a partial cell.
    let mut p = pauls_plan();
    let id = p.add(9, 7, 2, 1, 3, 0);
    p.place(id, 10, 8);
    assert_eq!(p.bin(id).unwrap().ext, [false, false, true, true]);
    p.rotate(id);
    let b = p.bin(id).unwrap();
    // It stays in the corner: the back's extension turns to the right; the right's turns to the
    // front, where there is no padding, and goes.
    assert_eq!((b.x, b.y, b.w, b.d), (10, 6, 1, 2));
    assert_eq!(b.ext, [false, false, true, false]);
}

#[test]
fn shaped_bins_round_trip_and_version_3_plans_still_load() {
    let mut p = plan();
    p.add_shaped(0, 0, 3, 2, &U, 3, 0);
    p.add(3, 0, 1, 1, 3, 1);
    let s = to_json(&p);
    assert_eq!(s.matches("\"off\"").count(), 1, "rectangles write no `off`");
    assert_eq!(from_json(&s).unwrap(), p);

    let v3 = r#"{"format":"gridplanner","version":3,"plan":{"drawer":{"width":472,"depth":363,"height":100,
        "clearance":2,"printer":{"kind":"bambu_large"},"units":"mm","pad":["end","end"]},
        "bins":[{"id":1,"x":10,"y":7,"w":1,"d":1,"h":3,"z":0,"color":1,"ext":[false,false,true,true]}],"next_id":2}}"#;
    let old = from_json(v3).expect("version 3 plans load");
    assert!(old.bins[0].off.is_empty() && old.bins[0].ext[2]);
    // Shaped bins survive the autosave too.
    let session = Session { plan: p.clone(), view: None };
    assert_eq!(session_from_json(&session_to_json(&session)).unwrap().plan, p);
}

#[test]
fn print_settings_round_trip_and_version_1_to_4_plans_get_defaults() {
    let mut p = plan();
    p.print = Print { material: Material::Petg, infill: 0.25, walls: 3, export: ExportFormat::ThreeMf, fillet: 2.5 };
    let json = to_json(&p);
    assert!(json.contains("\"material\": \"petg\"") && json.contains("\"export\": \"three_mf\""), "{json}");
    assert_eq!(from_json(&json).unwrap(), p);

    let v3 = r#"{"format":"gridplanner","version":3,"plan":{"drawer":{"width":220,"depth":178,"height":70,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},"bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1}],"next_id":2}}"#;
    let old = from_json(v3).expect("version 3 plans load");
    assert_eq!(old.print, Print::default());
    assert_eq!(old.print.export, ExportFormat::Both);
    // A partial print block fills in the rest.
    for v in 1..=2 {
        let old = from_json(&v3.replace("\"version\":3", &format!("\"version\":{v}"))).expect("old plans load");
        assert_eq!(old.print, Print::default());
    }
    // A version 4 plan with a shaped bin keeps its shape and gets the default print settings,
    // from a file and from an autosave.
    let mut shaped = plan();
    shaped.add_shaped(0, 0, 2, 2, &L, 3, 0);
    let v4 = to_json(&shaped).replace(&format!("\"version\": {PLAN_VERSION}"), "\"version\": 4");
    let v4: String = {
        let mut v: serde_json::Value = serde_json::from_str(&v4).unwrap();
        v["plan"].as_object_mut().unwrap().remove("print");
        serde_json::to_string(&v).unwrap()
    };
    assert!(v4.contains("\"version\":4") && v4.contains("\"off\"") && !v4.contains("\"print\""), "{v4}");
    let old = from_json(&v4).expect("version 4 plans load");
    assert_eq!(old.bins[0].off, shaped.bins[0].off);
    assert_eq!(old.print, Print::default());
    let session = format!("{{\"format\":\"gridplanner-session\",\"version\":{SESSION_VERSION},\"plan\":{v4}}}");
    let restored = session_from_json(&session).expect("autosaves holding a v4 plan load");
    assert_eq!(
        (restored.plan.bins[0].off.clone(), restored.plan.print),
        (shaped.bins[0].off.clone(), Print::default())
    );
    // A partial print block fills in the rest.
    let partial = v3
        .replace("\"next_id\":2}", "\"next_id\":2,\"print\":{\"infill\":0.4}}")
        .replace("\"version\":3", &format!("\"version\":{PLAN_VERSION}"));
    let p = from_json(&partial).unwrap();
    assert_eq!((p.print.infill, p.print.walls), (0.4, 2));
}

#[test]
fn the_corner_fillet_round_trips_and_version_5_and_6_plans_get_the_default() {
    let mut p = plan();
    p.print.fillet = 1.0;
    let json = to_json(&p);
    assert!(json.contains("\"fillet\": 1.0"), "{json}");
    assert_eq!(from_json(&json).unwrap().print.fillet, 1.0);
    // A version 5 or 6 plan (print block without a fillet; a v6 bin with an edge profile), from a
    // file and from an autosave; share links go through the same loader.
    let mut edged = plan();
    let id = edged.add(0, 0, 1, 1, 3, 0);
    edged.bins.iter_mut().find(|b| b.id == id).unwrap().edges[2] = EdgeProfile::Chamfer { angle: 45.0 };
    for version in [5, 6] {
        let old: String = {
            let mut v: serde_json::Value = serde_json::from_str(&to_json(&edged)).unwrap();
            v["version"] = version.into();
            v["plan"]["print"].as_object_mut().unwrap().remove("fillet");
            v["plan"]["print"]["infill"] = 0.25.into();
            serde_json::to_string(&v).unwrap()
        };
        assert!(old.contains(&format!("\"version\":{version}")) && !old.contains("fillet"), "{old}");
        let loaded = from_json(&old).expect("older plans load");
        assert_eq!((loaded.print.infill, loaded.print.fillet), (0.25, Print::FILLET));
        if version == 6 {
            assert_eq!(loaded.bins[0].edges, edged.bins[0].edges);
        }
        let session = format!("{{\"format\":\"gridplanner-session\",\"version\":{SESSION_VERSION},\"plan\":{old}}}");
        assert_eq!(
            session_from_json(&session).expect("autosaves holding older plans load").plan.print.fillet,
            Print::FILLET
        );
    }
    assert_eq!(from_link(&share_link(WEB_URL, &p)).unwrap().print.fillet, 1.0);
}

#[test]
fn plans_saved_with_the_fillet_off_load_with_the_default_from_files_links_autosaves_and_projects() {
    let mut off = plan();
    off.add(0, 0, 2, 1, 4, 0);
    off.print = Print { material: Material::Petg, walls: 3, fillet: 0.0, ..Print::default() };
    let mut want = off.clone();
    want.print.fillet = 1.5;

    // Format 7 brought the fillet; 13 was the last to offer Off.
    for version in 7..=13 {
        let file = to_json(&off).replace(&format!("\"version\": {PLAN_VERSION}"), &format!("\"version\": {version}"));
        assert!(file.contains(&format!("\"version\": {version},")) && file.contains("\"fillet\": 0.0"), "{file}");
        assert_eq!(from_json(&file).unwrap(), want, "a format {version} file");
        assert_eq!(from_link(&raw_link(1, &file)).unwrap(), want, "a format {version} link");
    }

    let session = Session { plan: off, view: None };
    let saved = session_to_json(&session);
    assert!(saved.contains("\"fillet\": 0.0"), "{saved}");
    assert_eq!(session_from_json(&saved).unwrap().plan, want, "an autosave");

    let mut store = MemStore::default();
    let (mut lib, _) = Library::open(&mut store, None, plan, 1000);
    let id = lib.create(&mut store, "Square", &session, 2000);
    assert!(store.get(&project_key(&id)).unwrap().contains("\"fillet\": 0.0"));
    assert_eq!(lib.load(&store, &id).unwrap().plan, want, "a saved project");

    // The sizes on offer load as they are.
    assert_eq!(Print::FILLETS, [1.0, 1.5, 2.5]);
    for f in Print::FILLETS {
        want.print.fillet = f;
        assert_eq!(from_json(&to_json(&want)).unwrap(), want);
    }
}

/// A busy drawer: shaped, extended and stacked bins with dividers, tabs and scoops.
fn busy_plan() -> Plan {
    let mut p = pauls_plan();
    p.print =
        Print { material: Material::Petg, infill: 0.2, walls: 3, export: ExportFormat::ThreeMf, ..Print::default() };
    for i in 0..10 {
        let id = p.add(i, 0, 1, 2, 3 + (i as u32 % 3), i as u8);
        p.edit_inside(id, |inside, span| {
            *inside = std::mem::take(inside).with_classic(span, true, i % 2 == 0);
            inside.add(span, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: span[0] }).unwrap();
        });
    }
    p.add_shaped(0, 3, 3, 2, &U, 3, 1);
    p.add_shaped(4, 3, 2, 2, &L, 4, 2);
    let r = p.add(9, 3, 2, 1, 3, 3);
    p.place(r, 10, 3);
    p.add(0, 3, 2, 1, 2, 4);
    p
}

/// A link to the plan file `json` as some build wrote it, encoded the way links are.
fn raw_link(version: u32, json: &str) -> String {
    use base64::Engine as _;
    let packed = miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 6);
    format!(
        "https://example.org/gp/#plan={version}.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(packed)
    )
}

#[test]
fn share_links_round_trip_the_whole_plan() {
    let p = busy_plan();
    let url = share_link("https://paul-sachs.github.io/gridplanner/?x=1#old", &p);
    assert!(url.starts_with(&format!("https://paul-sachs.github.io/gridplanner/?x=1#plan={LINK_VERSION}.")), "{url}");
    assert!(url.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:/?=#&".contains(&b)), "URL-safe: {url}");
    assert!(is_link(&url));
    assert_eq!(from_link(&url).unwrap(), p);
    // A link about as long as a tweet for a busy drawer, well under the warning length.
    assert!(url.len() < 2000 && url.len() < LONG_LINK, "{} chars", url.len());

    // The bare fragment, with or without '#', a link wrapped over lines by a chat app, and
    // other fragment keys around it all open too.
    let frag = url.split_once('#').unwrap().1;
    assert_eq!(from_link(frag).unwrap(), p);
    assert_eq!(from_link(&format!("#{frag}")).unwrap(), p);
    let (a, b) = url.split_at(url.len() / 2);
    assert_eq!(from_link(&format!("  {a}\n  {b}\n")).unwrap(), p);
    assert_eq!(from_link(&format!("https://x.org/#view=top&{frag}&zoom=2")).unwrap(), p);
}

#[test]
fn old_plans_in_share_links_migrate_and_bad_links_are_errors() {
    // A link made when plans were format 1 opens through the normal migration.
    let v1 = r#"{"format":"gridplanner","version":1,"plan":{"drawer":{"width":220,"depth":178,"height":70,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},"bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1}],"next_id":2}}"#;
    let old = from_link(&raw_link(1, v1)).expect("format 1 plans in links load");
    assert_eq!((old.bins.len(), old.print), (1, Print::default()));
    assert!(old.bins[0].inside.is_plain() && old.bins[0].off.is_empty());

    // Newer links and newer plans say to update.
    let url = share_link("https://x.org/", &plan());
    let newer = url.replace(&format!("plan={LINK_VERSION}."), &format!("plan={}.", LINK_VERSION + 1));
    assert!(matches!(from_link(&newer), Err(ShareError::NewerLink(v)) if v == LINK_VERSION + 1));
    let next = PLAN_VERSION + 1;
    let newer_plan = to_json(&plan()).replace(&format!("\"version\": {PLAN_VERSION}"), &format!("\"version\": {next}"));
    assert!(
        matches!(from_link(&raw_link(1, &newer_plan)), Err(ShareError::Plan(FileError::NewerVersion(v))) if v == next)
    );

    // Cut short, damaged, not a link, or not a plan.
    let short = &url[..url.len() - 12];
    assert!(matches!(from_link(short), Err(ShareError::Damaged)), "{:?}", from_link(short));
    assert!(matches!(from_link(&url.replace("plan=1.", "plan=1.!!")), Err(ShareError::Damaged)));
    assert!(matches!(from_link("https://x.org/#plan=one.abc"), Err(ShareError::Damaged)));
    assert!(matches!(from_link("https://paul-sachs.github.io/gridplanner/"), Err(ShareError::NotALink)));
    assert!(matches!(from_link("hello"), Err(ShareError::NotALink)));
    assert!(!is_link("https://x.org/#view=top"));
    assert!(matches!(from_link(&raw_link(1, r#"{"format":"other"}"#)), Err(ShareError::Plan(FileError::NotAPlan))));
    // A link that inflates past the cap is refused rather than filling memory.
    let bomb = format!(r#"{{"format":"gridplanner","pad":"{}"}}"#, " ".repeat(5 << 20));
    assert!(matches!(from_link(&raw_link(1, &bomb)), Err(ShareError::Damaged)));
}

#[test]
fn edge_profiles_rise_outward_and_stay_printable() {
    // A 45° chamfer rises as far as it reaches out; the cove leaves the body vertically, never
    // gets shallower than 45°, and rises further by r(√2 - 1).
    let c45 = EdgeProfile::Chamfer { angle: 45.0 };
    assert!((c45.rise(26.0) - 26.0).abs() < 1e-9);
    let cove = EdgeProfile::Cove { radius: 10.0 };
    assert!((cove.rise(26.0) - (26.0 + 10.0 * (2f64.sqrt() - 1.0))).abs() < 1e-9, "{}", cove.rise(26.0));
    for (p, w) in [(cove, 26.0), (cove, 2.0), (EdgeProfile::Cove { radius: 41.0 }, 9.0), (c45, 9.0)] {
        let pts = p.underside(w, 1e9);
        assert_eq!(pts[0], [0.0, 0.0]);
        assert!((pts.last().unwrap()[0] - w).abs() < 1e-9, "{p:?} reaches the outer face");
        for s in pts.windows(2) {
            let (du, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            assert!(dz >= du - 1e-9, "{p:?} {w}: segment {s:?} is shallower than 45°");
        }
        assert!(p.check(w, 12).printable(), "{p:?} {w}");
    }
    // Paul's padding: a 45° back edge over 26 mm takes a 5u bin, the 9 mm right edge 3u.
    assert_eq!(c45.units_needed(26.0), 5);
    assert_eq!(c45.units_needed(9.0), 3);
    assert!(c45.check(26.0, 5).printable() && !c45.check(26.0, 5).capped);
    // On a 3u bin the back edge is capped flat 4 mm under the top, and that needs supports.
    let short = c45.check(26.0, 3);
    assert!(short.capped && !short.printable(), "{short:?}");
    let cap = edge_cap(3);
    assert!((cap - (21.0 - EDGE_TOP_MARGIN - EDGE_BASE)).abs() < 1e-9);
    assert!((short.flat_mm - (26.0 - cap)).abs() < 1e-9, "{short:?}");
    let pts = c45.underside(26.0, cap);
    assert!(pts.iter().all(|p| p[1] <= cap + 1e-9) && (pts.last().unwrap()[1] - cap).abs() < 1e-9);
    // Shallow chamfers and wide steps need supports; a narrow step doesn't.
    assert!(EdgeProfile::Chamfer { angle: 30.0 }.check(9.0, 6).shallow);
    assert!(!EdgeProfile::Step { height: 3.0 }.check(9.0, 6).printable());
    assert!(EdgeProfile::Step { height: 3.0 }.check(4.5, 6).printable());
    assert!(EdgeProfile::Straight.check(26.0, 1).printable());
    // Values stay within limits.
    assert_eq!(EdgeProfile::Chamfer { angle: 90.0 }.clamped(), EdgeProfile::Chamfer { angle: 75.0 });
    assert_eq!(EdgeProfile::Cove { radius: 0.2 }.clamped(), EdgeProfile::Cove { radius: 2.0 });
    assert_eq!(c45.nudged(2), EdgeProfile::Chamfer { angle: 55.0 });
    assert_eq!(EdgeProfile::Step { height: 1.0 }.nudged(-5), EdgeProfile::Step { height: 0.0 });
}

#[test]
fn floating_edges_round_trip_and_older_plans_load_straight() {
    let mut p = pauls_plan();
    let id = p.add(10, 6, 1, 2, 5, 0);
    p.place(id, 11, 7);
    let json = to_json(&p);
    assert!(!json.contains("\"edges\""), "straight edges aren't written: {json}");
    assert!(p.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 }));
    assert!(!p.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 }), "no change");
    p.set_edge(id, 2, EdgeProfile::Cove { radius: 6.0 });
    let json = to_json(&p);
    assert!(json.contains(&format!("\"version\": {PLAN_VERSION}")) && json.contains("\"kind\": \"chamfer\""), "{json}");
    assert_eq!(from_json(&json).unwrap(), p);
    let link = share_link(WEB_URL, &p);
    assert_eq!(from_link(&link).unwrap(), p, "share links carry edges");
    assert_eq!(p.edge_summary(p.bin(id).unwrap()), "right cove r6, back chamfer 45°");

    // A version 5 plan with an extended bin loads with straight edges.
    let v5 = r#"{"format":"gridplanner","version":5,"plan":{"drawer":{"width":472,"depth":363,"height":100,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm","pad":["end","end"]},
        "bins":[{"id":1,"x":10,"y":7,"w":1,"d":1,"h":3,"z":0,"color":1,"ext":[false,false,true,true]}],"next_id":2}}"#;
    let old = from_json(v5).expect("version 5 plans load");
    assert_eq!(old.bins[0].ext, [false, false, true, true]);
    assert_eq!(old.bins[0].edges, [EdgeProfile::Straight; 4]);
    assert!(old.bins[0].floating().iter().all(Option::is_none));
}

#[test]
fn floating_edges_hang_over_what_is_beneath_them() {
    // A bin extended over a whole-cell bin overhangs its partial cell when straight, but a
    // floating edge needs nothing under it.
    let mut p = pauls_plan();
    p.add(10, 0, 1, 1, 3, 0);
    let top = p.add(10, 0, 1, 1, 4, 0);
    p.place(top, 11, 0);
    assert!(matches!(&p.issues()[..], [Issue::Unsupported { .. }]));
    p.set_edge(top, 2, EdgeProfile::Chamfer { angle: 45.0 });
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    assert!(p.bin(top).unwrap().floats_over(11, 0) && !p.bin(top).unwrap().floats_over(10, 0));
    // Whole cells still need holding.
    let mut q = p.clone();
    q.bins.retain(|b| b.id == top);
    q.bins[0].z = 3;
    assert!(matches!(&q.issues()[..], [Issue::Unsupported { .. }]));
    // A profile on a side that isn't extended is kept, but does nothing.
    let plain = p.add(0, 0, 1, 1, 3, 0);
    p.set_edge(plain, 0, EdgeProfile::Cove { radius: 8.0 });
    assert!(p.bin(plain).unwrap().floating().iter().all(Option::is_none));
}

#[test]
fn edge_notes_say_when_a_floating_edge_needs_supports() {
    let mut p = pauls_plan();
    let id = p.add(10, 7, 1, 1, 3, 0);
    p.place(id, 11, 8);
    p.set_edge(id, 2, EdgeProfile::Chamfer { angle: 45.0 });
    p.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 });
    let notes = p.edge_notes(p.bin(id).unwrap());
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("Back edge (chamfer 45°)") && notes[0].contains("5u or taller"), "{notes:?}");
    p.resize(id, 1, 1, 5);
    assert!(p.edge_notes(p.bin(id).unwrap()).is_empty());
}

#[test]
fn rotating_a_bin_turns_its_edges_with_it() {
    let mut p = pauls_plan();
    let id = p.add(9, 6, 2, 2, 5, 0);
    p.place(id, 10, 7);
    assert_eq!(p.bin(id).unwrap().ext, [false, false, true, true]);
    p.set_edge(id, 2, EdgeProfile::Cove { radius: 6.0 });
    p.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 });
    p.rotate(id);
    let b = p.bin(id).unwrap();
    // Clockwise: the back turns to the right, the right to the front.
    assert_eq!(b.edges[2], EdgeProfile::Chamfer { angle: 45.0 });
    assert_eq!(b.edges[1], EdgeProfile::Cove { radius: 6.0 });
}

fn item(facing: Facing, at: f64, from: f64, to: f64) -> WallItem {
    WallItem::new(facing, at, from, to)
}

#[test]
fn every_straight_wall_is_a_place_for_tabs_and_scoops() {
    // A 2 × 2 (84 mm) with a wall front to back at 42 mm, and one across its left half at 42.
    let fp = Footprint::rect([84.0, 84.0]);
    let mut inside = Inside::default();
    inside.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    inside.add(&fp, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: 42.0 }).unwrap();
    let walls = inside.walls(&fp);
    assert_eq!(walls.iter().filter(|w| w.outer).count(), 4);
    assert_eq!(walls.len(), 4 + 2 * 2, "both faces of each divider");
    let back = walls.iter().find(|w| w.outer && w.facing == Facing::Front).unwrap();
    assert_eq!((back.at, back.from, back.to), (84.0, 0.0, 84.0));
    let stops: Vec<(f64, StopKind)> = back.stops.iter().map(|s| (s.at, s.kind)).collect();
    assert_eq!(stops, [(0.0, StopKind::Corner), (42.0, StopKind::Divider), (84.0, StopKind::Corner)]);
    // The across wall ends on the outer wall and on the long divider.
    let across = walls.iter().find(|w| !w.outer && w.facing == Facing::Back).unwrap();
    assert_eq!(across.stops.iter().map(|s| s.kind).collect::<Vec<_>>(), [StopKind::Corner, StopKind::Divider]);

    // A click near a wall takes that compartment's width.
    assert_eq!(inside.item_at(&fp, ItemKind::Tab, [60.0, 80.0]), Some(item(Facing::Front, 84.0, 42.0, 84.0)));
    assert_eq!(inside.item_at(&fp, ItemKind::Tab, [20.0, 80.0]), Some(item(Facing::Front, 84.0, 0.0, 42.0)));
    // In front of the across divider's back face: a tab on the divider, facing back.
    assert_eq!(inside.item_at(&fp, ItemKind::Tab, [20.0, 48.0]), Some(item(Facing::Back, 42.0, 0.0, 42.0)));
    // On the long divider's right face: the whole face, as nothing meets it from the right.
    assert_eq!(inside.item_at(&fp, ItemKind::Tab, [50.0, 60.0]), Some(item(Facing::Right, 42.0, 0.0, 84.0)));
    // Scoops find the same walls, a divider's faces among them.
    assert_eq!(inside.item_at(&fp, ItemKind::Scoop, [50.0, 60.0]), Some(item(Facing::Right, 42.0, 0.0, 84.0)));
    assert_eq!(inside.item_at(&fp, ItemKind::Scoop, [20.0, 48.0]), Some(item(Facing::Back, 42.0, 0.0, 42.0)));
    assert_eq!(inside.item_at(&fp, ItemKind::Scoop, [60.0, 4.0]), Some(item(Facing::Back, 0.0, 42.0, 84.0)));
    assert_eq!(inside.item_at(&fp, ItemKind::Scoop, [80.0, 30.0]), Some(item(Facing::Left, 84.0, 0.0, 84.0)));
    assert_eq!(inside.item_at(&fp, ItemKind::Tab, [42.0, 1000.0]), None);
}

#[test]
fn bins_take_many_tabs_and_scoops_and_reject_bad_spots() {
    let fp = Footprint::rect([84.0, 84.0]);
    let mut inside = Inside::default();
    inside.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    // One tab per compartment on the back wall, one on the left wall, a scoop on each half of
    // the front wall and one on the right wall's front half.
    let t = ItemKind::Tab;
    let s = ItemKind::Scoop;
    inside.add_item(&fp, t, item(Facing::Front, 84.0, 0.0, 42.0)).unwrap();
    inside.add_item(&fp, t, item(Facing::Front, 84.0, 42.0, 84.0)).unwrap();
    inside.add_item(&fp, t, item(Facing::Right, 0.0, 20.0, 60.0)).unwrap();
    inside.add_item(&fp, s, item(Facing::Back, 0.0, 0.0, 42.0)).unwrap();
    inside.add_item(&fp, s, item(Facing::Back, 0.0, 42.0, 84.0)).unwrap();
    inside.add_item(&fp, s, item(Facing::Left, 84.0, 20.0, 50.0)).unwrap();
    assert_eq!((inside.tabs.len(), inside.scoops.len()), (3, 3));
    // A tab on the long divider's left face, facing the left compartment.
    assert_eq!(inside.add_item(&fp, t, item(Facing::Left, 42.0, 22.0, 66.0)), Ok(3));
    // Ends within 5 mm of a corner snap onto it.
    let mut free = Inside::default();
    let i = free.add_item(&fp, t, item(Facing::Front, 84.0, 3.0, 50.0)).unwrap();
    assert_eq!(free.tabs[i], item(Facing::Front, 84.0, 0.0, 50.0), "snapped into the corner");

    let check = |it: WallItem, k: ItemKind| inside.check_item(&fp, k, &it, None);
    assert_eq!(check(item(Facing::Front, 84.0, 10.0, 30.0), t), Err(ItemError::Overlap));
    assert_eq!(check(item(Facing::Front, 80.0, 10.0, 30.0), t), Err(ItemError::NotOnWall));
    assert_eq!(check(item(Facing::Left, 42.0, 30.0, 70.0), s), Ok(()), "a scoop on a divider");
    assert_eq!(check(item(Facing::Left, 42.0, 30.0, 36.0), t), Err(ItemError::TooNarrow));
    assert_eq!(free.check_item(&fp, t, &item(Facing::Back, 0.0, 2.0, 40.0), None), Err(ItemError::NearCorner));
    assert_eq!(free.check_item(&fp, t, &item(Facing::Back, 0.0, 6.0, 40.0), None), Ok(()));
    // A wall standing in front of a tab, and a compartment too shallow for one.
    let mut shelf = Inside::default();
    shelf.add(&fp, Divider { axis: Axis::X, at: 76.0, from: 0.0, to: 84.0 }).unwrap();
    assert_eq!(shelf.check_item(&fp, t, &item(Facing::Front, 84.0, 0.0, 84.0), None), Err(ItemError::Divider));
    assert_eq!(shelf.check_item(&fp, t, &item(Facing::Front, 76.0, 0.0, 84.0), None), Ok(()), "on the shelf's face");
    let mut narrow = Inside::default();
    narrow.add(&fp, Divider { axis: Axis::X, at: 10.5, from: 0.0, to: 84.0 }).unwrap();
    assert_eq!(narrow.check_item(&fp, t, &item(Facing::Front, 10.5, 0.0, 84.0), None), Err(ItemError::NoRoom));
    // A divider can't be drawn into a tab, and deleting one takes its tabs.
    let before = inside.clone();
    let blocked = inside.add(&fp, Divider { axis: Axis::X, at: 76.0, from: 0.0, to: 42.0 });
    assert_eq!(blocked, Err(DividerError::Blocked));
    assert_eq!(inside, before);
    let mut on_div = Inside::default();
    on_div.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    on_div.add_item(&fp, t, item(Facing::Left, 42.0, 0.0, 84.0)).unwrap();
    on_div.move_to(&fp, 0, 52.5).unwrap();
    assert_eq!(on_div.tabs, [item(Facing::Left, 52.5, 0.0, 84.0)], "the tab moves with its divider");
    on_div.remove(0);
    assert!(on_div.tabs.is_empty());
}

#[test]
fn shaped_bins_take_tabs_and_scoops_on_any_straight_outer_wall() {
    // The L: its lower right arm's back wall stops where the left arm's right wall goes on up.
    let mut p = plan();
    let id = p.add_shaped(0, 0, 2, 2, &L, 3, 0);
    let fp = p.footprint(p.bin(id).unwrap());
    let inside = Inside::default();
    let walls = inside.walls(&fp);
    assert_eq!(walls.len(), 6, "an L has six straight walls");
    let inner = walls.iter().find(|w| w.facing == Facing::Front && w.at == 42.0).unwrap();
    assert_eq!((inner.from, inner.to), (42.0, 84.0));
    assert_eq!(inner.stops.iter().map(|s| s.kind).collect::<Vec<_>>(), [StopKind::Open, StopKind::Corner]);
    p.edit_inside(id, |i, fp| {
        i.add_item(fp, ItemKind::Tab, i.item_at(fp, ItemKind::Tab, [60.0, 38.0]).unwrap()).unwrap();
        i.add_item(fp, ItemKind::Tab, i.item_at(fp, ItemKind::Tab, [20.0, 80.0]).unwrap()).unwrap();
        // The right arm's right wall meets the inner tab in the corner: a scoop there runs under
        // it, and so does one on the front wall.
        let side = i.item_at(fp, ItemKind::Scoop, [80.0, 20.0]).unwrap();
        assert_eq!(side, item(Facing::Left, 84.0, 0.0, 42.0));
        assert_eq!(i.add_item(fp, ItemKind::Scoop, side), Ok(0));
        i.add_item(fp, ItemKind::Scoop, i.item_at(fp, ItemKind::Scoop, [60.0, 4.0]).unwrap()).unwrap();
        // A tab there would still overlap the inner tab.
        assert_eq!(i.add_item(fp, ItemKind::Tab, side), Err(ItemError::Overlap));
    });
    let b = p.bin(id).unwrap();
    assert_eq!(b.inside.tabs, [item(Facing::Front, 42.0, 42.0, 84.0), item(Facing::Front, 84.0, 0.0, 42.0)]);
    assert_eq!(b.inside.scoops, [item(Facing::Left, 84.0, 0.0, 42.0), item(Facing::Back, 0.0, 0.0, 84.0)]);

    // A plan saved before tabs could go anywhere puts its tab on the L's farthest-back wall and
    // its scoop on the front.
    let mut old: serde_json::Value = serde_json::from_str(&to_json(&p)).unwrap();
    old["version"] = 5.into();
    old["plan"]["bins"][0]["inside"] =
        serde_json::json!({ "dividers": [], "grid": "half", "label": true, "scoop": true });
    let q = from_json(&old.to_string()).unwrap();
    let b = &q.bins[0];
    assert_eq!(b.inside.tabs, [item(Facing::Front, 84.0, 0.0, 42.0)]);
    assert_eq!(b.inside.scoops, [item(Facing::Back, 0.0, 0.0, 84.0)]);
    assert_eq!(from_json(&to_json(&q)).unwrap(), q, "migrated plans save in the new format");
}

#[test]
fn tabs_and_scoops_follow_resizes_and_rotation_and_slide_along_their_walls() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 1, 3, 0);
    p.edit_inside(id, |i, fp| {
        i.add_anywhere(fp, ItemKind::Tab).unwrap();
        i.add_anywhere(fp, ItemKind::Scoop).unwrap();
        i.add_item(fp, ItemKind::Tab, item(Facing::Left, 84.0, 0.0, 42.0)).unwrap_err();
    });
    assert_eq!(p.bin(id).unwrap().inside.tabs, [item(Facing::Front, 42.0, 0.0, 84.0)]);
    // Deeper: the tab stays on the back wall, now at 84.
    p.resize(id, 2, 2, 3);
    let b = p.bin(id).unwrap();
    assert_eq!(b.inside.tabs, [item(Facing::Front, 84.0, 0.0, 84.0)]);
    assert_eq!(b.inside.scoops, [item(Facing::Back, 0.0, 0.0, 84.0)]);
    // Turned a quarter clockwise, the back wall becomes the right wall and the front the left.
    p.resize(id, 3, 2, 3);
    p.rotate(id);
    let b = p.bin(id).unwrap();
    assert_eq!((b.w, b.d), (2, 3));
    assert_eq!(b.inside.tabs, [item(Facing::Left, 84.0, 0.0, 126.0)]);
    assert_eq!(b.inside.scoops, [item(Facing::Right, 0.0, 0.0, 126.0)]);
    // Narrower and slid: ends pull onto a corner within 5 mm of it.
    p.edit_inside(id, |i, fp| {
        let it = i.stretched(fp, ItemKind::Tab, 0, true, 60.0).unwrap();
        assert_eq!(it, item(Facing::Left, 84.0, 0.0, 60.0));
        i.set_item(fp, ItemKind::Tab, 0, it).unwrap();
        assert_eq!(i.slid(fp, ItemKind::Tab, 0, 30.0).unwrap(), item(Facing::Left, 84.0, 30.0, 90.0));
        assert_eq!(
            i.slid(fp, ItemKind::Tab, 0, 63.0).unwrap(),
            item(Facing::Left, 84.0, 66.0, 126.0),
            "kept on the wall"
        );
        assert_eq!(
            i.slid(fp, ItemKind::Tab, 0, 3.0).unwrap(),
            item(Facing::Left, 84.0, 0.0, 60.0),
            "pulled back into the corner"
        );
        assert_eq!(i.stretched(fp, ItemKind::Tab, 0, true, 2.0).unwrap().width(), ITEM_MIN);
    });
    // Shrinking it into one cell keeps them, trimmed.
    p.resize(id, 1, 1, 3);
    let b = p.bin(id).unwrap();
    assert_eq!(b.inside.tabs, [item(Facing::Left, 42.0, 0.0, 42.0)]);
}

#[test]
fn version_7_plans_with_floating_edges_and_fillets_move_their_tab_and_scoop_onto_walls() {
    // A bin extended over the right and back padding, chamfered over the back, in a plan with
    // a 2.5 mm fillet, saved with the label and scoop switches of format 7.
    let mut p = pauls_plan();
    let id = p.add(10, 7, 1, 1, 4, 0);
    p.place(id, 11, 8);
    p.set_edge(id, 3, EdgeProfile::Chamfer { angle: 45.0 });
    p.print.fillet = 2.5;
    let mut old: serde_json::Value = serde_json::from_str(&to_json(&p)).unwrap();
    old["version"] = 7.into();
    old["plan"]["bins"][0]["inside"] =
        serde_json::json!({ "dividers": [], "grid": "half", "label": true, "scoop": true });
    let q = from_json(&old.to_string()).expect("version 7 plans load");
    let b = &q.bins[0];
    assert_eq!(b.edges, p.bins[0].edges);
    assert_eq!(q.print.fillet, 2.5);
    // The tab spans the extended back wall, over the floating side; the scoop the front.
    let span = q.footprint(b).span;
    assert!(span[0] > 42.0 && span[1] > 42.0, "{span:?}");
    assert_eq!(b.inside.tabs, [item(Facing::Front, span[1], 0.0, span[0])]);
    assert_eq!(b.inside.scoops, [item(Facing::Back, 0.0, 0.0, span[0])]);
    let json = to_json(&q);
    assert!(json.contains(&format!("\"version\": {PLAN_VERSION}")) && !json.contains("\"label\""), "{json}");
    assert_eq!(from_json(&json).unwrap(), q);
    let link = from_link(&raw_link(1, &old.to_string())).expect("version 7 plans in links load");
    assert_eq!(link.bins[0].inside, b.inside);
}

#[test]
fn scoops_overlap_each_other_and_run_under_tabs_but_tabs_dont_overlap() {
    let fp = Footprint::rect([84.0, 84.0]);
    let (t, s) = (ItemKind::Tab, ItemKind::Scoop);
    let mut inside = Inside::default();
    // Two scoops overlapping along the front wall, one up the left wall meeting them in the
    // corner, and a tab on the front wall over them.
    assert_eq!(inside.add_item(&fp, s, item(Facing::Back, 0.0, 0.0, 50.0)), Ok(0));
    assert_eq!(inside.add_item(&fp, s, item(Facing::Back, 0.0, 30.0, 84.0)), Ok(1));
    assert_eq!(inside.add_item(&fp, s, item(Facing::Right, 0.0, 0.0, 84.0)), Ok(2));
    assert_eq!(inside.add_item(&fp, t, item(Facing::Back, 0.0, 10.0, 60.0)), Ok(0));
    // A tab on the back wall running into the corner over the left scoop.
    assert_eq!(inside.add_item(&fp, t, item(Facing::Front, 84.0, 0.0, 84.0)), Ok(1));
    // Tabs still may not overlap: along a wall, or meeting in a corner.
    let check = |it: WallItem| inside.check_item(&fp, t, &it, None);
    assert_eq!(check(item(Facing::Back, 0.0, 50.0, 84.0)), Err(ItemError::Overlap));
    assert_eq!(check(item(Facing::Right, 0.0, 0.0, 84.0)), Err(ItemError::Overlap));
    assert_eq!(check(item(Facing::Right, 0.0, 20.0, 60.0)), Ok(()), "clear of both tabs' corners");
    // Moving a scoop onto another is fine too; moving a tab onto another isn't.
    assert_eq!(inside.set_item(&fp, s, 1, item(Facing::Back, 0.0, 0.0, 84.0)), Ok(()));
    assert_eq!(inside.set_item(&fp, t, 0, item(Facing::Back, 0.0, 0.0, 84.0)), Ok(()), "over the scoops");
    assert!(inside.set_item(&fp, t, 1, item(Facing::Front, 84.0, 0.0, 84.0)).is_ok());
    assert!(inside.items_ok(&fp).iter().all(|ok| *ok));
    assert_eq!(ItemError::Overlap.message(), "That overlaps another label tab.");
}

#[test]
fn overlapping_scoops_survive_resizes_and_dividers() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 2, 6, 0);
    p.edit_inside(id, |i, fp| {
        i.add_item(fp, ItemKind::Scoop, item(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
        i.add_item(fp, ItemKind::Scoop, item(Facing::Back, 0.0, 20.0, 60.0)).unwrap();
        i.add_item(fp, ItemKind::Scoop, item(Facing::Right, 0.0, 0.0, 84.0)).unwrap();
        i.add_item(fp, ItemKind::Tab, item(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
    });
    // Wider: the items that met the right wall follow it, and none is dropped for overlapping.
    p.resize(id, 3, 2, 6);
    let b = p.bin(id).unwrap();
    assert_eq!(
        b.inside.scoops,
        [item(Facing::Back, 0.0, 0.0, 126.0), item(Facing::Back, 0.0, 20.0, 60.0), item(Facing::Right, 0.0, 0.0, 84.0)]
    );
    assert_eq!(b.inside.tabs, [item(Facing::Back, 0.0, 0.0, 126.0)]);
    // A divider across the front wall leaves them all standing (it reaches the wall).
    p.edit_inside(id, |i, fp| i.add(fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap());
    assert_eq!(p.bin(id).unwrap().inside.scoops.len(), 3);
    let json = to_json(&p);
    assert_eq!(from_json(&json).unwrap(), p, "round trip, no new fields");
    assert!(
        json.contains(&format!("\"version\": {PLAN_VERSION}")) || json.contains(&format!("\"version\":{PLAN_VERSION}"))
    );
}

#[test]
fn scoops_stand_on_either_face_of_a_divider() {
    let fp = Footprint::rect([84.0, 84.0]);
    let (t, s) = (ItemKind::Tab, ItemKind::Scoop);
    let line = |axis, at, from, to| Divider { axis, at, from, to };
    let mut inside = Inside::default();
    inside.add(&fp, line(Axis::Y, 42.0, 0.0, 84.0)).unwrap();
    // One on each face, overlapping another along it, round the corner onto the front wall, and
    // under a tab.
    assert_eq!(inside.add_item(&fp, s, item(Facing::Left, 42.0, 0.0, 84.0)), Ok(0));
    assert_eq!(inside.add_item(&fp, s, item(Facing::Right, 42.0, 0.0, 50.0)), Ok(1));
    assert_eq!(inside.add_item(&fp, s, item(Facing::Right, 42.0, 30.0, 84.0)), Ok(2));
    assert_eq!(inside.add_item(&fp, s, item(Facing::Back, 0.0, 42.0, 84.0)), Ok(3));
    assert_eq!(inside.add_item(&fp, t, item(Facing::Right, 42.0, 20.0, 60.0)), Ok(0));
    // It slides, stretches and is nudged along the divider as along any wall.
    assert_eq!(inside.slid(&fp, s, 1, 20.0), Some(item(Facing::Right, 42.0, 20.0, 70.0)));
    assert_eq!(inside.stretched(&fp, s, 2, false, 3.0), Some(item(Facing::Right, 42.0, 0.0, 84.0)), "to the corner");
    assert_eq!(inside.nudged(&fp, s, 2, 1.0, false), None, "at the back wall already");
    assert_eq!(inside.nudged(&fp, s, 2, -5.0, false), Some(item(Facing::Right, 42.0, 25.0, 79.0)));

    // They move with the divider and go with it; the front wall's stays.
    inside.move_to(&fp, 0, 50.0).unwrap();
    assert_eq!(
        inside.scoops[..3],
        [
            item(Facing::Left, 50.0, 0.0, 84.0),
            item(Facing::Right, 50.0, 0.0, 50.0),
            item(Facing::Right, 50.0, 30.0, 84.0)
        ]
    );
    // Not so near the right wall that they no longer fit.
    assert_eq!(inside.move_to(&fp, 0, 74.0), Err(DividerError::Blocked));
    // Nor may another wall be drawn through their reach.
    assert_eq!(inside.add(&fp, line(Axis::Y, 40.0, 0.0, 84.0)), Err(DividerError::Blocked));
    let mut gone = inside.clone();
    gone.remove(0);
    assert_eq!((gone.scoops.as_slice(), gone.tabs.len()), ([item(Facing::Back, 0.0, 42.0, 84.0)].as_slice(), 0));
    let mut cleared = inside.clone();
    cleared.clear_dividers();
    assert_eq!(cleared, gone);

    // Where one can't go, and why.
    let why = |i: &Inside, it: WallItem| i.check_item(&fp, s, &it, None).map_err(ItemError::message);
    let mut one = Inside::default();
    one.add(&fp, line(Axis::X, 13.0, 0.0, 84.0)).unwrap();
    assert_eq!(why(&one, item(Facing::Front, 13.0, 0.0, 84.0)), Err("There isn't room in front of that wall."));
    assert_eq!(why(&one, item(Facing::Back, 13.0, 0.0, 84.0)), Ok(()), "there is behind it");
    one.add(&fp, line(Axis::X, 27.0, 0.0, 84.0)).unwrap();
    assert_eq!(why(&one, item(Facing::Back, 13.0, 0.0, 84.0)), Err("A divider stands in the way there."));
    let mut one = Inside::default();
    one.add(&fp, line(Axis::X, 42.0, 0.0, 60.0)).unwrap();
    assert_eq!(why(&one, item(Facing::Back, 42.0, 0.0, 60.0)), Ok(()), "right to its free end");
    assert_eq!(why(&one, item(Facing::Back, 42.0, 20.0, 70.0)), Err("Put it on a straight stretch of wall."));
    assert_eq!(
        why(&one, item(Facing::Back, 42.0, 3.0, 60.0)),
        Err("Run it right into the corner, or leave at least 5 mm.")
    );
    one.add(&fp, line(Axis::Y, 30.0, 50.0, 84.0)).unwrap();
    assert_eq!(why(&one, item(Facing::Back, 42.0, 0.0, 60.0)), Err("A divider stands in the way there."));
    assert_eq!(why(&one, item(Facing::Front, 42.0, 0.0, 60.0)), Ok(()));
    let mut stub = Inside::default();
    stub.add(&fp, line(Axis::X, 42.0, 20.0, 28.0)).unwrap();
    let small = "That's too narrow: tabs and scoops need at least 10 mm.";
    assert_eq!(why(&stub, item(Facing::Back, 42.0, 20.0, 28.0)), Err(small));
}

#[test]
fn scoops_on_dividers_follow_the_bin_and_load_in_this_format() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 2, 4, 0);
    p.edit_inside(id, |i, fp| {
        i.add(fp, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
        i.add_item(fp, ItemKind::Scoop, item(Facing::Back, 42.0, 0.0, 84.0)).unwrap();
        i.add_item(fp, ItemKind::Scoop, item(Facing::Front, 42.0, 10.0, 50.0)).unwrap();
    });
    let json = to_json(&p);
    assert_eq!(from_json(&json).unwrap(), p);
    assert_eq!(from_link(&share_link("https://x/", &p)).unwrap(), p);
    // Wider: the divider keeps its length, and they their places on it. Then turned.
    p.resize(id, 3, 2, 4);
    let i = |p: &Plan| p.bin(id).unwrap().inside.clone();
    assert_eq!(i(&p).scoops, [item(Facing::Back, 42.0, 0.0, 84.0), item(Facing::Front, 42.0, 10.0, 50.0)]);
    p.rotate(id);
    assert_eq!(i(&p).scoops, [item(Facing::Right, 42.0, 42.0, 126.0), item(Facing::Left, 42.0, 76.0, 116.0)]);
    assert!(i(&p).items_ok(&p.footprint(p.bin(id).unwrap())).iter().all(|ok| *ok));
    // Narrowed till the right wall is where the divider was: the one on that side is the wall's
    // now, and the other goes, as tabs do.
    p.resize(id, 1, 3, 4);
    assert!(i(&p).dividers.is_empty());
    assert_eq!(i(&p).scoops, [item(Facing::Left, 42.0, 76.0, 116.0)]);
}

#[test]
fn add_scoop_takes_outer_walls_first_then_dividers() {
    // A 2 x 1 with a wall across its middle: each compartment 42 mm square.
    let fp = Footprint::rect([84.0, 42.0]);
    let mut i = Inside::default();
    i.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 42.0 }).unwrap();
    i.add_item(&fp, ItemKind::Tab, item(Facing::Front, 42.0, 0.0, 84.0)).unwrap();
    let at = |i: &Inside, k: usize| (i.scoops[k].facing, i.scoops[k].at);
    i.add_anywhere(&fp, ItemKind::Scoop).unwrap();
    assert_eq!(at(&i, 0), (Facing::Back, 0.0), "the front wall");
    let front = i.scoops[0];
    assert_eq!((front.from, front.to), (0.0, 84.0));
    // Each half of the back wall, though under a tab, and the side walls, though they meet the
    // others in the corners, before either face of the divider.
    let mut walls = Vec::new();
    for k in 1..7 {
        i.add_anywhere(&fp, ItemKind::Scoop).unwrap();
        walls.push(at(&i, k));
    }
    let back = (Facing::Front, 42.0);
    let (left, right) = ((Facing::Right, 0.0), (Facing::Left, 84.0));
    assert_eq!(walls, [back, back, left, right, (Facing::Right, 42.0), (Facing::Left, 42.0)]);
}

#[test]
fn a_click_never_adds_a_scoop_over_one_already_there() {
    let fp = Footprint::rect([84.0, 84.0]);
    let s = ItemKind::Scoop;
    let mut i = Inside::default();
    i.add_item(&fp, s, item(Facing::Back, 0.0, 0.0, 50.0)).unwrap();
    // On the free wall beside it: just that, up to it.
    let pl = i.place_near(&fp, s, [70.0, 4.0], 0.0).unwrap();
    assert_eq!((pl.item, pl.result), (item(Facing::Back, 0.0, 50.0, 84.0), Ok(())));
    // Dragged over it, it is let be.
    i.add_item(&fp, s, pl.item).unwrap();
    assert_eq!(i.set_item(&fp, s, 1, item(Facing::Back, 0.0, 30.0, 84.0)), Ok(()));
    // With no wall left there, none.
    let pl = i.place_near(&fp, s, [40.0, 4.0], 0.0).unwrap();
    assert_eq!(pl.result, Err(ItemError::Taken));
    // The wall round the corner is still free, to join them there.
    let pl = i.place_near(&fp, s, [3.0, 40.0], 0.0).unwrap();
    assert_eq!((pl.item, pl.result), (item(Facing::Right, 0.0, 0.0, 84.0), Ok(())));
}

#[test]
fn placing_snaps_to_the_nearest_wall_within_reach_and_prefers_one_that_fits() {
    // A 2 × 2 with a wall front to back at 42 mm and a scoop along the front wall.
    let fp = Footprint::rect([84.0, 84.0]);
    let (t, s) = (ItemKind::Tab, ItemKind::Scoop);
    let mut inside = Inside::default();
    inside.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    inside.add_item(&fp, s, item(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
    let place = |kind, p: [f64; 2], slop: f64| inside.place_near(&fp, kind, p, slop);
    // In front of a wall it acts as before: the compartment's wall.
    let pl = place(t, [20.0, 80.0], 0.0).unwrap();
    assert_eq!((pl.item, pl.result), (item(Facing::Front, 84.0, 0.0, 42.0), Ok(())));
    // Over the scoop on the front wall, a tab goes over it.
    let pl = place(t, [60.0, 3.0], 0.0).unwrap();
    assert_eq!((pl.item, pl.result), (item(Facing::Back, 0.0, 42.0, 84.0), Ok(())));
    // Outside the bin, past the rim: nothing without slop, the wall with it.
    assert_eq!(place(t, [60.0, -6.0], 0.0), None);
    assert_eq!(place(t, [60.0, -6.0], 5.0).map(|p| p.item), Some(item(Facing::Back, 0.0, 42.0, 84.0)));
    assert_eq!(place(t, [60.0, 89.0], 5.0).map(|p| p.item), Some(item(Facing::Front, 84.0, 42.0, 84.0)));
    // Mid-compartment, out of every wall's reach: the nearest wall within the slop.
    assert_eq!(place(t, [21.0, 42.0], 4.0), None);
    let pl = place(t, [6.0, 50.0], 10.0).unwrap();
    assert_eq!(pl.item, item(Facing::Right, 0.0, 0.0, 84.0));
    // Off a wall's end, beside the bin: still that wall.
    assert_eq!(place(s, [-4.0, -4.0], 8.0).map(|p| p.item.facing), Some(Facing::Back));
    // A tab where one already is takes the rest of the compartment's wall.
    let mut half = inside.clone();
    half.add_item(&fp, t, item(Facing::Front, 84.0, 0.0, 20.0)).unwrap();
    let pl = half.place_near(&fp, t, [30.0, 80.0], 0.0).unwrap();
    assert_eq!((pl.item, pl.result), (item(Facing::Front, 84.0, 20.0, 42.0), Ok(())));
    // A spot that can't take one says why, unless a wall within the slop can.
    let mut shelf = Inside::default();
    shelf.add(&fp, Divider { axis: Axis::X, at: 76.0, from: 0.0, to: 84.0 }).unwrap();
    let pl = shelf.place_near(&fp, t, [40.0, 82.0], 0.0).unwrap();
    assert_eq!(pl.result, Err(ItemError::Divider), "the shelf stands in front of the back wall");
    let pl = shelf.place_near(&fp, t, [40.0, 82.0], 8.0).unwrap();
    assert_eq!(pl.result, Err(ItemError::Divider), "what the pointer is on comes first");
    let pl = shelf.place_near(&fp, t, [40.0, 87.0], 12.0).unwrap();
    assert_eq!((pl.item.at, pl.result), (76.0, Ok(())), "past the rim: the shelf's face fits");
    // Each tool grabs its own kind: the scoop under a tab is left for the Scoop tool.
    let mut both = Inside::default();
    both.add_item(&fp, s, item(Facing::Back, 0.0, 0.0, 84.0)).unwrap();
    both.add_item(&fp, t, item(Facing::Back, 0.0, 0.0, 40.0)).unwrap();
    assert_eq!(both.item_near_of(&[t], [60.0, 5.0]), None);
    assert_eq!(both.item_near_of(&[s], [20.0, 5.0]), Some((s, 0)));
    assert_eq!(both.item_near_of(&[t], [20.0, 5.0]), Some((t, 0)));
}

#[test]
fn keyboard_nudges_slide_and_resize_and_step_off_corners() {
    let fp = Footprint::rect([84.0, 84.0]);
    let (t, s) = (ItemKind::Tab, ItemKind::Scoop);
    let mut inside = Inside::default();
    inside.add(&fp, Divider { axis: Axis::Y, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    inside.add_item(&fp, t, item(Facing::Front, 84.0, 0.0, 30.0)).unwrap();
    inside.add_item(&fp, s, item(Facing::Back, 0.0, 10.0, 30.0)).unwrap();
    // Off the corner a 1 mm step jumps the 5 mm margin; then 1 mm steps.
    assert_eq!(inside.nudged(&fp, t, 0, 1.0, false), Some(item(Facing::Front, 84.0, 5.0, 35.0)));
    inside.tabs[0] = item(Facing::Front, 84.0, 5.0, 35.0);
    assert_eq!(inside.nudged(&fp, t, 0, 1.0, false), Some(item(Facing::Front, 84.0, 6.0, 36.0)));
    // Back toward the corner, inside the margin: onto it.
    assert_eq!(inside.nudged(&fp, t, 0, -1.0, false), Some(item(Facing::Front, 84.0, 0.0, 30.0)));
    // Toward the divider: its leading end lands on it once within the margin.
    inside.tabs[0] = item(Facing::Front, 84.0, 6.0, 36.0);
    assert_eq!(inside.nudged(&fp, t, 0, 1.0, false), Some(item(Facing::Front, 84.0, 7.0, 37.0)));
    inside.tabs[0] = item(Facing::Front, 84.0, 7.0, 37.0);
    assert_eq!(inside.nudged(&fp, t, 0, 1.0, false), Some(item(Facing::Front, 84.0, 12.0, 42.0)));
    // Resizing moves the far end, down to the narrowest width and no further.
    assert_eq!(inside.nudged(&fp, s, 0, 2.0, true), Some(item(Facing::Back, 0.0, 10.0, 32.0)));
    inside.scoops[0] = item(Facing::Back, 0.0, 10.0, 20.0);
    assert_eq!(inside.nudged(&fp, s, 0, -1.0, true), None);
    // At the far corner a slide can't go further.
    inside.scoops[0] = item(Facing::Back, 0.0, 64.0, 84.0);
    assert_eq!(inside.nudged(&fp, s, 0, 1.0, false), None);
    // Dragging an end lines it up with another item's end within 2 mm.
    inside.tabs[0] = item(Facing::Back, 0.0, 50.0, 80.0);
    assert_eq!(inside.stretched(&fp, t, 0, false, 65.5), Some(item(Facing::Back, 0.0, 64.0, 80.0)));
    assert_eq!(inside.stretched(&fp, t, 0, false, 61.5), Some(item(Facing::Back, 0.0, 61.5, 80.0)));
}

/// Tracefinity's tool.svg: mm viewBox, an outer polygon in black and a hole ring in white.
const TOOL_SVG: &str = r#"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="62mm" height="22mm" viewBox="0 0 62 22">
  <!-- a 60 × 20 tool with a 10 × 6 loop through it -->
  <polygon fill="black" points="1,1 61,1 61,21 1,21"/>
  <polygon fill="white" points="40,8 50,8 50,14 40,14"/>
</svg>"#;

#[test]
fn svg_outlines_load_in_mm_with_y_back() {
    let rings = svg_rings(TOOL_SVG).unwrap();
    assert_eq!(rings.len(), 2);
    assert!(rings[0].contains(&[1.0, -1.0]) && rings[0].contains(&[61.0, -21.0]), "{:?}", rings[0]);

    // Inkscape-style: px units scaled by width/viewBox, a group transform, relative path commands,
    // an arc and a curve.
    let ink = r#"<svg width="100mm" height="50mm" viewBox="0 0 200 100"><g transform="translate(10,0)">
        <path d="m 0,0 h 40 v 20 a 10 10 0 0 1 -10 10 c -10,0 -20,0 -30,0 z"/></g>
        <defs><rect width="500" height="500"/></defs></svg>"#;
    let r = &svg_rings(ink).unwrap();
    assert_eq!(r.len(), 1, "defs aren't drawn");
    let xs: Vec<f64> = r[0].iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = r[0].iter().map(|p| p[1]).collect();
    let (x0, x1) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
    let y0 = ys.iter().cloned().fold(f64::MAX, f64::min);
    assert!((x0 - 5.0).abs() < 1e-6 && (x1 - 25.0).abs() < 1e-6, "{x0} {x1}");
    assert!((y0 + 15.0).abs() < 1e-6, "{y0}");

    // Overlapping shapes are one tool; a white one is a hole through it.
    let parts = svg_parts(r##"<svg viewBox="0 0 100 100"><rect x="0" y="0" width="60" height="10"/>
        <circle cx="60" cy="5" r="10" style="stroke:none;fill:#000"/><circle cx="60" cy="5" r="4" fill="#FFFFFF"/></svg>"##)
    .unwrap();
    assert_eq!(parts.iter().map(|p| p.white).collect::<Vec<_>>(), [false, false, true]);
    let p = Pocket::from_parts("spanner", &parts, [0.0, 0.0]).unwrap();
    assert_eq!(p.rings.len(), 2, "one outline and its hole: {:?}", p.rings.len());
    let a: f64 = p.rings.iter().map(|r| crate::svg::area(r)).sum();
    // The bar and the round head less where they overlap (95.7 mm²), less the hole; the circles
    // are 48-gons.
    let want = 600.0 + std::f64::consts::PI * 100.0 - 95.66 - std::f64::consts::PI * 16.0;
    assert!((a - want).abs() < 2.0, "{a} vs {want}");

    // Open outlines and several tools in one file are turned away, with a reason.
    let open = r#"<svg viewBox="0 0 50 50"><path d="M 0,0 L 40,0 L 40,20 L 0,20" fill="none"/></svg>"#;
    assert_eq!(svg_rings(open), Err(SvgError::OpenPath));
    let line = r#"<svg viewBox="0 0 50 50"><polyline points="0,0 40,0 40,20"/></svg>"#;
    assert_eq!(svg_rings(line), Err(SvgError::OpenPath));
    let back = r#"<svg viewBox="0 0 50 50"><path d="M 0,0 L 40,0 L 40,20 L 0,0"/></svg>"#;
    assert!(svg_rings(back).is_ok(), "ends that meet are closed");
    let two = r#"<svg viewBox="0 0 100 50"><rect width="30" height="20"/><rect x="50" width="30" height="20"/></svg>"#;
    assert_eq!(Pocket::from_svg("two", two, [0.0, 0.0]), Err(SvgError::ManyOutlines));
    assert!(SvgError::ManyOutlines.message().contains("one tool"));

    assert_eq!(svg_rings("<html></html>"), Err(SvgError::NotSvg));
    assert_eq!(
        svg_rings(r#"<svg viewBox="0 0 10 10"><line x1="0" y1="0" x2="5" y2="5"/></svg>"#),
        Err(SvgError::NoShapes)
    );
}

#[test]
fn pockets_come_with_a_finger_hole_on_their_edge_and_keep_one() {
    let mut p = Pocket::from_svg("wrench", TOOL_SVG, [60.0, 40.0]).unwrap();
    assert_eq!(p.size(), [60.0, 20.0]);
    assert_eq!(p.rings.len(), 2, "outline and its loop");
    assert!(crate::svg::area(&p.rings[0]) > 0.0 && crate::svg::area(&p.rings[1]) < 0.0, "outer ccw, hole cw");
    assert_eq!((p.depth, p.clearance), (POCKET_DEPTH, POCKET_CLEARANCE));

    // One finger hole, by default on a long side's middle (the edge nearest the tool's middle),
    // centred on the pocket's edge: the outline grown by the clearance.
    assert_eq!(p.fingers.len(), 1);
    assert_eq!(p.fingers[0].d, FINGER_D);
    let c = p.finger_centre(&p.fingers[0]);
    assert!((c[0] - 60.0).abs() < 1e-6, "{c:?}");
    assert!(((c[1] - 40.0).abs() - (10.0 + POCKET_CLEARANCE)).abs() < 1e-6, "{c:?}");

    // Dragged elsewhere it stays on the edge: here the right end.
    p.fingers[0].at = p.finger_at_near([200.0, 41.0]);
    let c = p.finger_centre(&p.fingers[0]);
    assert!((c[0] - (90.0 + POCKET_CLEARANCE)).abs() < 1e-6 && (c[1] - 41.0).abs() < 1e-6, "{c:?}");

    // Turned, everything turns with it.
    p.angle = 90.0;
    let c = p.finger_centre(&p.fingers[0]);
    assert!((c[0] - 59.0).abs() < 1e-6 && (c[1] - (70.0 + POCKET_CLEARANCE)).abs() < 1e-6, "{c:?}");
    p.angle = 0.0;

    // The last one can't go.
    assert_eq!(p.remove_finger(0), Err(PocketError::LastFinger));
    p.add_finger([0.0, 40.0]);
    assert_eq!(p.fingers.len(), 2);
    assert_eq!(p.remove_finger(0), Ok(()));
    assert_eq!(p.fingers.len(), 1);
    assert!(p.finger_centre(&p.fingers[0])[0] < 30.0);
}

#[test]
fn pocket_cuts_grow_by_the_clearance_and_islands_shrink() {
    let mut p = Pocket::from_svg("wrench", TOOL_SVG, [50.0, 30.0]).unwrap();
    p.clearance = 1.0;
    let cut = p.cut();
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].len(), 2, "the loop stays an island");
    let outer: f64 = crate::svg::area(&cut[0][0]);
    let hole: f64 = -crate::svg::area(&cut[0][1]);
    // 62 × 22 with rounded corners; the island 8 × 4.
    assert!(outer > 62.0 * 22.0 - 1.0 && outer < 62.0 * 22.0, "{outer}");
    assert!((hole - 32.0).abs() < 0.1, "{hole}");
    assert!(p.hit([50.0, 30.0]) && p.hit([19.5, 30.0]) && !p.hit([18.5, 30.0]));
    assert!(!p.hit([65.0, 31.0]), "the island isn't cut");
    let f = p.finger_centre(&p.fingers[0]);
    assert!(p.hit([f[0], f[1] - FINGER_D / 2.0 + 0.5]), "the finger hole is cut");
}

#[test]
fn pocket_depths_stop_at_the_floor_and_finger_holes_go_deeper_where_they_can() {
    let mut p = Pocket::from_svg("wrench", TOOL_SVG, [0.0, 0.0]).unwrap();
    let [top, floor, finger] = p.levels(4);
    assert_eq!(top, 27.0);
    assert!((floor - 15.0).abs() < 1e-9 && (finger - 12.0).abs() < 1e-9);
    p.depth = 19.5;
    let [_, floor, finger] = p.levels(4);
    assert!((floor - 7.5).abs() < 1e-9 && (finger - POCKET_FLOOR).abs() < 1e-9, "only 1.55 mm deeper");
    p.depth = 40.0;
    let [_, floor, finger] = p.levels(4);
    assert!(floor == POCKET_FLOOR && finger == POCKET_FLOOR, "both stop at the floor");
    assert!((Pocket::max_depth(4) - 21.05).abs() < 1e-9);
}

#[test]
fn pockets_fit_inside_the_walls_and_move_with_their_bin() {
    let mut plan = plan();
    let id = plan.add(0, 0, 2, 1, 4, 0);
    let p = Pocket::from_svg("wrench", TOOL_SVG, [0.0, 0.0]).unwrap();
    let i = plan.add_pocket(id, p.clone()).unwrap();
    let b = plan.bin(id).unwrap();
    let fp = plan.footprint(b);
    let q = &b.inside.pockets[i];
    // In the middle, nudged back so the finger hole on its front clears the front wall.
    assert_eq!(q.pos, [42.0, 22.5]);
    assert!(q.fits(&fp));
    assert!(!b.inside.is_plain());
    // Pushed against a wall it no longer fits.
    let mut near = q.clone();
    near.pos[1] = 12.0;
    assert!(!near.fits(&fp));
    near.keep_in(fp.span);
    assert!(near.fits(&fp), "{:?}", near.pos);
    // Too long for one cell.
    let mut small = super::tests::plan();
    let one = small.add(0, 0, 1, 1, 4, 0);
    let i = small.add_pocket(one, p.clone()).unwrap();
    let b = small.bin(one).unwrap();
    assert!(!b.inside.pockets[i].fits(&small.footprint(b)));

    // A quarter turn turns it about the bin's middle.
    plan.rotate(id);
    let b = plan.bin(id).unwrap();
    let q = &b.inside.pockets[0];
    assert_eq!((b.w, b.d), (1, 2));
    assert!((q.pos[0] - 22.5).abs() < 1e-9 && (q.pos[1] - 42.0).abs() < 1e-9, "{:?}", q.pos);
    assert_eq!(q.angle, 270.0);
    assert!(q.fits(&plan.footprint(b)));

    // The bin a pocket needs: 2 × 1 for a 60 × 20 tool and its finger hole, tall enough for
    // 12 mm and the finger hole's extra 3.
    assert_eq!(plan.pocket_bin_size(&p), [2, 1, 4, 0]);
}

#[test]
fn pockets_save_in_plan_format_9_and_always_load_with_a_finger_hole() {
    let mut plan = plan();
    let id = plan.add(0, 0, 2, 1, 4, 0);
    plan.add_pocket(id, Pocket::from_svg("wrench", TOOL_SVG, [0.0, 0.0]).unwrap());
    let json = to_json(&plan);
    assert!(PLAN_VERSION >= 9 && json.contains("\"pockets\""));
    assert_eq!(from_json(&json).unwrap().bin(id).unwrap().inside, plan.bin(id).unwrap().inside);
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["plan"]["bins"][0]["inside"]["pockets"][0]["fingers"] = serde_json::json!([]);
    let loaded = from_json(&v.to_string()).unwrap();
    let q = &loaded.bin(id).unwrap().inside.pockets[0];
    assert_eq!(q.fingers.len(), 1);
    assert_eq!(q.fingers[0].d, FINGER_D);
}

#[test]
fn dragged_pockets_snap_to_the_middle_and_the_walls_and_say_why_they_cant_go() {
    let mut plan = plan();
    let id = plan.add(0, 0, 3, 2, 4, 0);
    plan.add_pocket(id, Pocket::from_svg("a", TOOL_SVG, [0.0, 0.0]).unwrap());
    let b = plan.bin(id).unwrap();
    let fp = plan.footprint(b);
    let q = b.inside.pockets[0].clone();
    // Half-millimetre steps; the middle lines (63, 42) pull within 2 mm.
    assert_eq!(q.snapped(fp.span, [40.26, 60.4]), [40.5, 60.5]);
    assert_eq!(q.snapped(fp.span, [61.3, 43.9]), [63.0, 42.0]);
    // An edge pulls onto the closest it may come to the left wall: the cut's left edge 2 mm in.
    let e = {
        let mut z = q.clone();
        z.pos = [0.0, 0.0];
        z.extent()
    };
    let flush = POCKET_WALL - e[0];
    assert_eq!(q.snapped(fp.span, [flush + 1.6, 70.0])[0], flush);
    let mut at = q.clone();
    at.pos = [flush, 60.0];
    assert!(at.fits(&fp));
    assert_eq!(b.inside.pocket_problem(&fp, Some(0), &at), None);

    // Past the wall, or on top of another pocket, with the reason.
    at.pos[0] = flush - 1.0;
    assert_eq!(b.inside.pocket_problem(&fp, Some(0), &at), Some(PocketError::Walls));
    let i = plan.add_pocket(id, Pocket::from_svg("b", TOOL_SVG, [0.0, 0.0]).unwrap()).unwrap();
    let b = plan.bin(id).unwrap();
    let second = &b.inside.pockets[i];
    assert_eq!(b.inside.pocket_problem(&fp, Some(i), second), Some(PocketError::Overlap));
    let mut apart = second.clone();
    apart.pos[1] = 70.0;
    let mut first = b.inside.pockets[0].clone();
    first.pos[1] = 16.0;
    assert!(!first.overlaps(&apart));
    assert!(
        PocketError::Walls.message().contains("walls") && PocketError::Overlap.message().contains("another pocket")
    );
}

#[test]
fn format_8_plans_links_and_saved_projects_still_load_and_pockets_travel_in_all_three() {
    // A format 8 file (no pockets key) loads as before.
    let mut p8 = plan();
    let id = p8.add(0, 0, 2, 1, 4, 0);
    let v8 = to_json(&p8).replace(&format!("\"version\": {PLAN_VERSION}"), "\"version\": 8");
    assert!(!v8.contains("pockets"));
    assert_eq!(from_json(&v8).unwrap().bins, p8.bins);

    // Pockets round-trip through a share link and the saved-projects library.
    let mut p9 = p8.clone();
    p9.add_pocket(id, Pocket::from_svg("wrench", TOOL_SVG, [0.0, 0.0]).unwrap());
    let link = share_link(WEB_URL, &p9);
    assert_eq!(from_link(&link).unwrap().bin(id).unwrap().inside, p9.bin(id).unwrap().inside);
    assert_eq!(from_link(&share_link(WEB_URL, &p8)).unwrap().bins, p8.bins);
    let mut store = MemStore::default();
    let session = Session { plan: p9.clone(), view: None };
    let (mut lib, _) = Library::open(&mut store, None, || p8.clone(), 1000);
    let pid = lib.create(&mut store, "Tools", &session, 2000);
    assert_eq!(lib.load(&store, &pid).unwrap().plan.bin(id).unwrap().inside, p9.bin(id).unwrap().inside);
    // An autosaved session too.
    assert_eq!(session_from_json(&session_to_json(&session)).unwrap().plan, session.plan);
}

#[test]
fn a_tabs_text_stays_with_it() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 2, 3, 0);
    let text = LabelText::new("  Vis à bois\n3 × 20 ");
    assert_eq!(&*text, "Vis à bois 3 × 20");
    p.edit_inside(id, |i, fp| {
        let k = i.add_item(fp, ItemKind::Tab, item(Facing::Front, 84.0, 0.0, 84.0)).unwrap();
        i.tabs[k].text = text;
    });
    let says = |p: &Plan, id: u32| p.bin(id).unwrap().inside.tabs.iter().map(|t| t.text).collect::<Vec<_>>();
    // Slid, resized, turned, trimmed by a smaller bin, copied.
    p.edit_inside(id, |i, fp| {
        let it = i.stretched(fp, ItemKind::Tab, 0, true, 60.0).unwrap();
        i.set_item(fp, ItemKind::Tab, 0, it).unwrap();
        let it = i.slid(fp, ItemKind::Tab, 0, 10.0).unwrap();
        i.set_item(fp, ItemKind::Tab, 0, it).unwrap();
    });
    p.rotate(id);
    p.resize(id, 1, 2, 3);
    assert_eq!(says(&p, id), [text]);
    // Files and links keep it; a plain tab writes nothing of it.
    let json = to_json(&p);
    assert!(json.contains("Vis à bois"), "{json}");
    assert_eq!(from_json(&json).unwrap(), p);
    assert_eq!(from_link(&share_link(WEB_URL, &p)).unwrap(), p);
    p.edit_inside(id, |i, _| i.tabs[0].text = LabelText::default());
    assert!(!to_json(&p).contains("\"text\""));
}

#[test]
fn version_9_plans_load_with_plain_tabs() {
    let v9 = r#"{"format":"gridplanner","version":9,"plan":{"drawer":{"width":220,"depth":178,"height":70,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},"bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1,
        "inside":{"dividers":[],"tabs":[{"facing":"front","at":42,"from":0,"to":84}]}}],"next_id":2}}"#;
    let p = from_json(v9).unwrap();
    assert_eq!(p.bins[0].inside.tabs, [item(Facing::Front, 42.0, 0.0, 84.0)]);
}

#[test]
fn a_labels_text_is_cut_to_what_it_holds() {
    let long = "é".repeat(LABEL_MAX + 5);
    assert_eq!(LabelText::new(&long).chars().count(), LABEL_MAX);
    assert!(LabelText::new(" \t ").is_empty());
    // Wider characters are cut whole.
    assert!(LabelText::new(&"漢".repeat(LABEL_MAX)).chars().all(|c| c == '漢'));
}

#[test]
fn a_labels_turn_stays_with_its_tab() {
    let mut p = plan();
    let id = p.add(0, 0, 2, 2, 3, 0);
    p.edit_inside(id, |i, fp| {
        for ((facing, at), turn) in
            [(Facing::Front, 84.0), (Facing::Left, 84.0), (Facing::Back, 0.0), (Facing::Right, 0.0)]
                .into_iter()
                .zip(Turn::ALL)
        {
            let it = WallItem { text: LabelText::new("M3"), turn, ..item(facing, at, 20.0, 60.0) };
            i.add_item(fp, ItemKind::Tab, it).unwrap();
        }
    });
    let turns = |p: &Plan, id: u32| -> Vec<(Facing, u32)> {
        p.bin(id).unwrap().inside.tabs.iter().map(|t| (t.facing, t.turn.degrees())).collect()
    };
    let as_made = [(Facing::Front, 0), (Facing::Left, 90), (Facing::Back, 180), (Facing::Right, 270)];
    assert_eq!(turns(&p, id), as_made);
    // Slid and resized.
    p.edit_inside(id, |i, fp| {
        for k in 0..4 {
            let it = i.slid(fp, ItemKind::Tab, k, 1.0).unwrap();
            i.set_item(fp, ItemKind::Tab, k, it).unwrap();
            let it = i.stretched(fp, ItemKind::Tab, k, true, 64.0).unwrap();
            i.set_item(fp, ItemKind::Tab, k, it).unwrap();
        }
    });
    assert_eq!(turns(&p, id), as_made);

    // Files, links, autosaves and saved projects keep them; text not turned writes nothing of it.
    let json = to_json(&p);
    assert_eq!(json.matches("\"turn\"").count(), 3, "{json}");
    assert!(json.contains("\"turn\": 270"));
    assert_eq!(from_json(&json).unwrap(), p);
    assert_eq!(from_link(&share_link(WEB_URL, &p)).unwrap(), p);
    let session = Session { plan: p.clone(), view: None };
    assert_eq!(session_from_json(&session_to_json(&session)).unwrap().plan, p);
    let mut store = MemStore::default();
    let (mut lib, _) = Library::open(&mut store, None, plan, 1000);
    let pid = lib.create(&mut store, "Turned", &session, 2000);
    assert_eq!(lib.load(&store, &pid).unwrap().plan, p);

    // Turning the bin takes the tabs round with their text turned on them as it was.
    p.rotate(id);
    let round: Vec<(Facing, u32)> = as_made.iter().map(|(f, d)| (f.turned_cw(), *d)).collect();
    assert_eq!(turns(&p, id), round);
}

#[test]
fn four_turns_come_full_circle() {
    let mut t = Turn::default();
    let mut p = [2.0, 1.0];
    for (k, want) in Turn::ALL.into_iter().enumerate() {
        assert_eq!((t, t.degrees()), (want, 90 * k as u32));
        assert_eq!(t.apply([2.0, 1.0]), p);
        assert_eq!(t.is_sideways(), k % 2 == 1);
        // A quarter clockwise.
        p = [p[1], -p[0]];
        t = t.next();
    }
    assert_eq!(t, Turn::default());
}

/// That plan's share link, as the build that wrote format 10 made it.
const LINK_10: &str = "https://paul-sachs.github.io/gridplanner/#plan=1.PVHRjoMgEPyXfSZGvfba-Bv32DQGFXVzCAap9s747zdLm3sBFoaZ2dmdeh8mHamiIXA3W-2cCaRITlTt1LBbqLrt1HrrA1WFoi6tI1UfivhVAMSdEXzHK05B_txV4gT1qG0PzqibF5foncosV9Trlt0ASB-8i8Bgn6jK5S2ap_j6aoPZFvnuqbqesvy4H4o2qkpFT0AV_aT1F-sBzS7oDS3AS2uNDtq1MJbEOjNH2C4uV6lGvZq60YtBqxGQXtvF4NrwMEL3kjzMGv5vZFbj4CBtkJhTKPs_4Sn7xKOTLLLLWdHkH3JfZuUZVufALr4cfbOASBf1xI4Jjw_HEVw0TeDftLX1oGcJADQbd4mmhBVAHfKoJc_yzSmM5jn7IDE1Hljkx9aaKEbOMhYpha0QV2gzsEYt033LQbs8QL5iZuwx8iI__gA";

#[test]
fn version_10_plans_links_autosaves_and_projects_load_with_their_text_as_it_was() {
    let v10 = r#"{"format":"gridplanner","version":10,"plan":{"drawer":{"width":220,"depth":178,"height":70,
        "clearance":2,"printer":{"kind":"a1_mini"},"units":"mm"},"bins":[{"id":1,"x":0,"y":0,"w":2,"d":1,"h":3,"z":0,"color":1,
        "inside":{"dividers":[],"tabs":[{"facing":"front","at":42,"from":0,"to":84,"text":"Screws"}]}}],"next_id":2}}"#;
    let want = [WallItem { text: LabelText::new("Screws"), ..item(Facing::Front, 42.0, 0.0, 84.0) }];
    let p = from_json(v10).unwrap();
    assert_eq!(p.bins[0].inside.tabs, want);
    assert_eq!(p.bins[0].inside.tabs[0].turn, Turn::default());

    let session = format!(r#"{{"format":"gridplanner-session","version":1,"plan":{v10}}}"#);
    assert_eq!(session_from_json(&session).unwrap().plan, p);
    // What that build wrote for a plan is what this one writes, but for the version.
    let old = |s: String| s.replace(&format!("\"version\": {PLAN_VERSION}"), "\"version\": 10");
    let was = old(to_json(&p));
    assert!(was.contains("\"version\": 10") && !was.contains("turn"), "{was}");
    assert_eq!(from_json(&was).unwrap(), p);
    // A link made by the build before this one, as published.
    assert_eq!(from_link(LINK_10).unwrap().bins[0].inside.tabs, want);
    // Its saved projects.
    let mut store = MemStore::default();
    let (mut lib, _) = Library::open(&mut store, None, plan, 1000);
    let pid = lib.create(&mut store, "Old", &Session { plan: p.clone(), view: None }, 2000);
    for v in store.0.values_mut() {
        *v = old(std::mem::take(v));
    }
    assert_eq!(lib.load(&store, &pid).unwrap().plan, p);
}
