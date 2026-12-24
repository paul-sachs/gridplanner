use gridplanner_core::*;

use crate::TAB_DEPTH;
use crate::label::lettering;
use crate::region::{Region, unsnap};
use crate::*;

fn rect(w: i32, d: i32) -> Footprint {
    Footprint::new(w, d, [0.0; 4], &[])
}

fn tab(facing: Facing, at: f64, from: f64, to: f64, text: &str) -> WallItem {
    WallItem { text: LabelText::new(text), ..WallItem::new(facing, at, from, to) }
}

fn with(fp: &Footprint, tabs: &[WallItem]) -> Inside {
    let mut i = Inside::default();
    for t in tabs {
        i.add_item(fp, ItemKind::Tab, *t).unwrap();
    }
    i
}

/// [x0, y0, x1, y1] mm.
fn bounds(r: &Region) -> [f64; 4] {
    r.0.iter().flatten().map(|p| unsnap(*p)).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    })
}

/// How much of the bin's section at `z` is solid within `r` mm of `p` (footprint mm).
fn solid(m: &Mesh, z: f64, p: [f64; 2]) -> bool {
    crate::tests::section(m, z, true, p[1] - 42.0).iter().any(|s| s[0] <= p[0] - 42.0 && p[0] - 42.0 <= s[1])
}

#[test]
fn text_reads_the_right_way_up_from_the_side_its_tab_faces() {
    // An L: its upright on the reader's left, its foot toward the reader.
    let fp = rect(2, 2);
    let mut inside = Inside::default();
    inside.add(&fp, Divider { axis: Axis::X, at: 42.0, from: 0.0, to: 84.0 }).unwrap();
    // (Facing, its wall's line, the reader's right, and away from the reader.)
    for (facing, at, right, up) in [
        (Facing::Front, 84.0, [1.0, 0.0], [0.0, 1.0]),
        (Facing::Back, 0.0, [-1.0, 0.0], [0.0, -1.0]),
        (Facing::Left, 84.0, [0.0, -1.0], [1.0, 0.0]),
        (Facing::Right, 0.0, [0.0, 1.0], [-1.0, 0.0]),
        (Facing::Front, 42.0, [1.0, 0.0], [0.0, 1.0]),
        (Facing::Back, 42.0, [-1.0, 0.0], [0.0, -1.0]),
    ] {
        let on_wall = facing.axis() == Axis::Y;
        let mut i = if on_wall { Inside::default() } else { inside.clone() };
        i.add_item(&fp, ItemKind::Tab, tab(facing, at, 20.0, 60.0, "L")).unwrap();
        let b = bounds(&lettering(&fp, &i, [0.0; 2]));
        let (c, half) = ([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], [(b[2] - b[0]) / 2.0, (b[3] - b[1]) / 2.0]);
        let place = |x: f64, y: f64| [0, 1].map(|k| c[k] + (half[k] - 0.4) * (x * right[k] + y * up[k]));
        let m = bin_with(2, 2, 4, &i);
        let z = inside_top(4) - LABEL_DEPTH / 2.0;
        let cut = [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)].map(|(x, y)| !solid(&m, z, place(x, y)));
        assert_eq!(cut, [true, true, true, false], "{facing:?} at {at}: {b:?}");
    }
}

#[test]
fn text_is_centred_on_the_flat_that_shows_and_as_deep_as_it_says() {
    let fp = rect(2, 2);
    let i = with(&fp, &[tab(Facing::Front, 84.0, 0.0, 84.0, "HOH")]);
    let b = bounds(&lettering(&fp, &i, [0.0; 2]));
    assert!((b[0] + b[2] - 84.0).abs() < 0.01, "along the wall: {b:?}");
    assert!((b[3] - b[1] - LABEL_CAP[1]).abs() < 0.2, "as large as they come: {b:?}");
    // Between the tab's front edge and where the lip's support hangs over it.
    let (front, lip) = (84.0 - 1.45 - TAB_DEPTH, 84.0 - 1.45 - 1.9);
    assert!((b[1] + b[3] - front - lip).abs() < 0.05, "{b:?}");
    let (m, top) = (bin_with(2, 2, 4, &i), inside_top(4));
    let stroke = [b[0] + 0.4, (b[1] + b[3]) / 2.0 + 2.0];
    assert!(!solid(&m, top - LABEL_DEPTH + 0.02, stroke) && solid(&m, top - LABEL_DEPTH - 0.02, stroke));
    // Even its lowest letters leave solid tab under them.
    let i = with(&fp, &[tab(Facing::Front, 84.0, 0.0, 84.0, "gjpqy")]);
    let low = bounds(&lettering(&fp, &i, [0.0; 2]))[1];
    assert!(low - front >= 1.0, "clear of the front edge: {low} from {front}");
    let m = bin_with(2, 2, 4, &i);
    assert!((0..18).all(|k| solid(&m, top - LABEL_DEPTH - 0.05 - 0.1 * k as f64, [42.0, low + 0.05])));
}

#[test]
fn text_only_cuts_into_its_tab() {
    let fp = rect(2, 1);
    let i = with(&fp, &[tab(Facing::Front, 42.0, 0.0, 84.0, "Screws")]);
    let plain = with(&fp, &[tab(Facing::Front, 42.0, 0.0, 84.0, "")]);
    let (m, p) = (bin_with(2, 1, 3, &i), bin_with(2, 1, 3, &plain));
    let (a, b) = (check(&m), check(&p));
    assert!(a.watertight() && a.degenerate == 0, "{a:?}");
    assert_eq!(m.bounds(), p.bounds());
    let cut = lettering(&fp, &i, [0.0; 2]).area() * LABEL_DEPTH;
    assert!((b.volume_mm3 - a.volume_mm3 - cut).abs() < 0.01 * cut, "{} less, {cut} cut", b.volume_mm3 - a.volume_mm3);
}

#[test]
fn text_shrinks_to_fit_and_says_when_it_cannot() {
    let fp = rect(2, 2);
    let size = |to: f64, text: &str| {
        let i = with(&fp, &[tab(Facing::Front, 84.0, 0.0, to, text)]);
        label_size(&fp, &i, &i.tabs[0])
    };
    assert_eq!(size(84.0, ""), None);
    assert_eq!(size(84.0, "Bits"), Some(Ok(LABEL_CAP[1])));
    let long = size(42.0, "Bits & drills").unwrap().unwrap();
    assert!(long > LABEL_CAP[0] && long < LABEL_CAP[1], "{long}");
    assert!(size(60.0, "Bits & drills").unwrap().unwrap() > long, "a wider tab takes larger letters");
    assert_eq!(size(20.0, "Bits & drills"), Some(Err(LabelProblem::TooLong)));
    assert_eq!(size(84.0, "Ωmega β β"), Some(Err(LabelProblem::Missing("Ωβ".into()))));
    // What can't be engraved leaves the tab plain, and the parts list says so.
    let mut plan = Plan::new(Drawer { width: 300.0, depth: 200.0, height: 80.0, ..Drawer::default() });
    let id = plan.add(0, 0, 1, 1, 3, 0);
    plan.edit_inside(id, |i, fp| *i = with(fp, &[tab(Facing::Front, 42.0, 0.0, 20.0, "Bits & drills")]));
    assert_eq!(label_problems(&plan), [(id, LabelText::new("Bits & drills"), LabelProblem::TooLong)]);
    assert!(kit(&plan).parts_list().contains("the label “Bits & drills” is left off"));
}

#[test]
fn letters_stay_apart_and_within_their_tab() {
    let fp = rect(2, 2);
    for text in ["jjqj)(rt", "WAVVY LT", "ff77\"\"//", "..::il1|", "ÅÉÑÇçgÿ@"] {
        let i = with(&fp, &[tab(Facing::Front, 84.0, 0.0, 60.0, text)]);
        let cap = label_size(&fp, &i, &i.tabs[0]).unwrap().unwrap();
        let r = lettering(&fp, &i, [0.0; 2]);
        // (A letter's own dot or accent may sit closer than two letters do.)
        let near = 0.1 * cap;
        let joined = |g: f64| r.grow(g).pieces().len();
        assert!(joined(near / 2.0) >= text.chars().filter(|c| *c != ' ').count(), "{text}: letters run together");
        let b = bounds(&r);
        assert!(b[0] > 1.45 + 1.9 && b[2] < 60.0 - 1.0, "{text}: {b:?}");
        assert!(b[1] > 84.0 - 1.45 - TAB_DEPTH + 0.9 && b[3] < 84.0 - 1.45 - 1.9, "{text}: {b:?}");
    }
}

#[test]
fn bins_that_say_different_things_are_different_parts() {
    let mut plan = Plan::new(Drawer { width: 472.0, depth: 363.0, height: 80.0, ..Drawer::default() });
    let texts =
        ["Hex M3/M4", "Hex M3/M4", "hex: m3 m4", "", "b", "Ø", "../..", "a label as long as a label may be, all"];
    for (k, text) in texts.iter().enumerate() {
        let id = plan.add(2 * (k as i32 % 5), 2 * (k as i32 / 5), 2, 1, 3, 0);
        plan.edit_inside(id, |i, fp| *i = with(fp, &[tab(Facing::Front, 42.0, 0.0, 84.0, text)]));
    }
    // One more plain but for a divider: it would be lettered b too.
    let id = plan.add(0, 4, 2, 1, 3, 0);
    plan.edit_inside(id, |i, fp| *i = with(fp, &[tab(Facing::Front, 42.0, 0.0, 40.0, "")]));
    let (_, parts) = part_specs(&plan);
    let bins: Vec<(&str, usize)> =
        parts.iter().filter(|p| p.kind == PartKind::Bin).map(|p| (p.name.as_str(), p.count)).collect();
    let names: std::collections::HashSet<&str> = bins.iter().map(|b| b.0).collect();
    assert_eq!((names.len(), bins.len()), (8, 8), "{bins:?}");
    assert!(bins.contains(&("bin-2x1x3-tab-hex-m3-m4", 2)) && bins.contains(&("bin-2x1x3-tab-hex-m3-m4-b", 1)));
    assert!(names.iter().all(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')), "{names:?}");
    assert!(names.iter().all(|n| n.len() < 60));
    assert!(kit(&plan).parts_list().contains("label tab “Hex M3/M4”"));
}
