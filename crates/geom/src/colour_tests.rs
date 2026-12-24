//! Bins cut up by filament.

use gridplanner_core::{
    Colours, Drawer, EdgeProfile, Facing, Footprint, Inside, ItemKind, LIP, LabelText, Lining, Plan, Pocket, Print,
    Printer, Rim, Turn, WallItem,
};

use crate::{Body, LABEL_DEPTH, LINING, Mesh, bin_filleted, check, colour_bodies, inside_top, kit};

const ST: [EdgeProfile; 4] = [EdgeProfile::Straight; 4];

fn rim(filament: u8, height: f64) -> Option<Rim> {
    Some(Rim { filament, height })
}

fn lined(filament: u8, walls: bool) -> Option<Lining> {
    Some(Lining { filament, walls })
}

fn wrench() -> Pocket {
    let tool = [[-30.0, -6.0], [10.0, -6.0], [10.0, -14.0], [30.0, -14.0], [30.0, 14.0], [10.0, 14.0], [10.0, 6.0]];
    let ring = tool.into_iter().chain([[-30.0, 6.0]]).collect();
    Pocket::from_rings("wrench", &[ring], [42.0, 21.0]).unwrap()
}

/// A bin 2 × 1 × 4 with a pocket.
fn pocketed() -> Inside {
    Inside { pockets: vec![wrench()], ..Inside::default() }
}

/// One with a label tab along its back.
fn labelled() -> Inside {
    let fp = Footprint::new(2, 1, [0.0; 4], &[]);
    let mut i = Inside::default();
    let tab = WallItem { text: LabelText::new("Bits"), ..WallItem::new(Facing::Front, 42.0, 0.0, 84.0) };
    i.add_item(&fp, ItemKind::Tab, tab).unwrap();
    i
}

fn cut(inside: &Inside, colours: Colours) -> (Mesh, Vec<Body>) {
    let whole = bin_filleted(2, 1, 4, [0.0; 4], &ST, &[], inside, Print::FILLET);
    let bodies = colour_bodies(&whole, 2, 1, 4, [0.0; 4], &[], inside, Print::FILLET, &colours).expect("it cuts");
    (whole, bodies)
}

fn volume(m: &Mesh) -> f64 {
    check(m).volume_mm3
}

/// The bodies are sound, and put together they are the bin.
fn whole_again(name: &str, whole: &Mesh, bodies: &[Body]) {
    let mut sum = 0.0;
    for b in bodies {
        let c = check(&b.mesh);
        assert!(c.watertight(), "{name}: {} {c:?}", b.name);
        sum += c.volume_mm3;
    }
    assert!((sum - volume(whole)).abs() < 0.05, "{name}: {sum} of {}", volume(whole));
    let (lo, hi) = whole.bounds();
    let ends = bodies.iter().map(|b| b.mesh.bounds()).fold(([f64::MAX; 3], [f64::MIN; 3]), |a, b| {
        ([0, 1, 2].map(|k| a.0[k].min(b.0[k])), [0, 1, 2].map(|k| a.1[k].max(b.1[k])))
    });
    assert!((0..3).all(|k| (ends.0[k] - lo[k]).abs() < 1e-3 && (ends.1[k] - hi[k]).abs() < 1e-3), "{name}");
}

#[test]
fn a_coloured_top_is_the_bins_last_layers() {
    for height in Rim::HEIGHTS {
        let (whole, bodies) = cut(&Inside::default(), Colours { rim: rim(2, height), ..Colours::default() });
        whole_again("rim", &whole, &bodies);
        let [body, top] = &bodies[..] else { panic!("{} bodies", bodies.len()) };
        assert_eq!((body.filament, top.filament), (1, 2));
        let ((lo, hi), at) = (top.mesh.bounds(), 28.0 + LIP - height);
        // Well within a layer of where it should start, and the body ends there.
        assert!((lo[2] - at).abs() < 0.05 && (hi[2] - 28.0 - LIP).abs() < 1e-3, "{height}: {lo:?} {hi:?}");
        assert!((body.mesh.bounds().1[2] - at).abs() < 0.05);
    }
}

#[test]
fn a_pockets_lining_covers_its_floor_and_walls() {
    let inside = pocketed();
    let [top, floor, finger] = inside.pockets[0].levels(4);
    let mut volumes = Vec::new();
    for walls in [false, true] {
        let (whole, bodies) = cut(&inside, Colours { pocket: lined(3, walls), ..Colours::default() });
        whole_again("pocket", &whole, &bodies);
        let lining = &bodies[1];
        assert_eq!(lining.filament, 3);
        let (lo, hi) = lining.mesh.bounds();
        assert!((lo[2] - (finger - LINING)).abs() < 0.05, "{lo:?}, finger hole's floor at {finger}");
        let to = if walls { top } else { floor + 1.0 };
        // (The pocket's edge is rounded, so its walls end a little under the fill's top.)
        assert!(hi[2] < to + 0.05 && hi[2] > to - 0.2, "{hi:?}, up to {to}");
        // Everything that shows of the floor is the lining's: none of the body faces up there.
        let shows = |m: &Mesh| {
            m.tri
                .iter()
                .any(|t| t.iter().all(|&i| (m.pos[i][2] - floor).abs() < 1e-6 || (m.pos[i][2] - finger).abs() < 1e-6))
        };
        assert!(shows(&lining.mesh) && !shows(&bodies[0].mesh));
        volumes.push(volume(&lining.mesh));
    }
    assert!(volumes[1] > 1.5 * volumes[0], "{volumes:?}");
}

#[test]
fn colours_combine() {
    let all = Colours { rim: rim(2, LIP), pocket: lined(3, true), text: None };
    let names = |b: &[Body]| b.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    let (whole, bodies) = cut(&pocketed(), all);
    whole_again("pocket and top", &whole, &bodies);
    assert_eq!(names(&bodies), ["Bin", "Pocket", "Top 4.4 mm"]);
    // A top deep enough takes in the label tabs, whose text is still cut in them.
    let (whole, bodies) = cut(&labelled(), Colours { rim: rim(2, 8.0), ..all });
    whole_again("tab and top", &whole, &bodies);
    assert_eq!(names(&bodies), ["Bin", "Top 8 mm"]);
    // So is text turned on its tab.
    let mut turned = labelled();
    turned.tabs[0].turn = Turn::ALL[1];
    turned.tabs[0].text = LabelText::new("M3");
    let (whole, bodies) = cut(&turned, Colours { rim: rim(2, 8.0), ..all });
    whole_again("turned text and top", &whole, &bodies);
}

#[test]
fn a_kit_gives_each_colour_a_part_with_its_filament() {
    let mut plan =
        Plan::new(Drawer { width: 260.0, depth: 180.0, printer: Printer::FlashForgeCreator5Pro, ..Drawer::default() });
    let a = plan.add(0, 0, 2, 1, 4, 0);
    let b = plan.add(2, 0, 2, 1, 4, 0);
    plan.add(4, 0, 2, 1, 4, 0);
    for (id, filament) in [(a, 2), (b, 3)] {
        plan.bins.iter_mut().find(|x| x.id == id).unwrap().colours.rim = rim(filament, 1.0);
    }
    let k = kit(&plan);
    let coloured: Vec<usize> = (0..k.bodies.len()).filter(|&i| !k.bodies[i].is_empty()).collect();
    assert_eq!(coloured.len(), 2, "each colouring is a part of the kit");
    let files = crate::three_mf_files(&k.summary, &k.meshes, &k.bodies, "kit");
    let text = |name: &str| String::from_utf8(files.iter().find(|f| f.0 == name).unwrap().1.clone()).unwrap();
    let settings = text("Metadata/model_settings.config");
    let model = text("3D/3dmodel.model");
    for (filament, name) in [(2, "Top 1 mm"), (3, "Top 1 mm")] {
        let own = format!("<metadata key=\"extruder\" value=\"{filament}\"/>");
        assert_eq!(settings.matches(&own).count(), 1, "{name}");
    }
    assert_eq!(settings.matches("value=\"Top 1 mm\"").count(), 2);
    // Every part is a component of its object, by an id of its own.
    let ids: Vec<&str> = settings.split("<part id=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
    assert_eq!(ids.len(), k.bodies.iter().map(|b| b.len().max(1)).sum::<usize>());
    assert!(ids.iter().all(|id| model.matches(&format!("objectid=\"{id}\" p:UUID")).count() >= 1));
    assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
    let list = k.parts_list();
    assert!(list.contains("top 1 mm in filament 3") && list.contains("Colours are in the 3MF project only"), "{list}");
}

/// Cuts bins of many sizes, pockets and tops: every one closes, and adds up to its bin.
#[test]
fn any_bin_cuts_up() {
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) % n
    };
    for i in 0..60 {
        let [w, d, h] = [2 + any(2) as u32, 1 + any(2) as u32, 2 + any(5) as u32];
        let ext = [0, 1, 2, 3].map(|_| if any(3) == 0 { 3.0 + any(80) as f64 / 4.0 } else { 0.0 });
        let edges = ext.map(|_| if any(2) == 0 { EdgeProfile::Chamfer { angle: 45.0 } } else { EdgeProfile::Straight });
        let fp = Footprint::new(w as i32, d as i32, ext, &[]);
        let mut inside = Inside::default();
        for _ in 0..any(3) {
            let mut q = wrench();
            q.pos = [any(fp.span[0] as u64) as f64, any(fp.span[1] as u64) as f64];
            q.angle = any(24) as f64 * 15.0;
            q.depth = 2.0 + any(40) as f64 / 2.0;
            q.clearance = any(7) as f64 / 4.0;
            q.keep_in(fp.span);
            if inside.pocket_problem(&fp, None, &q).is_none() {
                inside.pockets.push(q);
            }
        }
        if inside.pockets.is_empty() {
            let _ = inside.add_anywhere(&fp, ItemKind::Scoop);
            let _ = inside.add_anywhere(&fp, ItemKind::Tab);
        }
        let colours = Colours {
            rim: if any(3) > 0 { rim(2, (1 + any(50)) as f64 * 0.2) } else { None },
            pocket: lined(3, any(2) == 0),
            text: None,
        };
        let fillet = [0.0, 1.0, 1.5, 2.5][any(4) as usize];
        let whole = bin_filleted(w, d, h, ext, &edges, &[], &inside, fillet);
        let name =
            format!("{i}: {w}x{d}x{h} {ext:?} {edges:?} {colours:?} fillet {fillet}, {} pockets", inside.pockets.len());
        let bodies =
            colour_bodies(&whole, w, d, h, ext, &[], &inside, fillet, &colours).unwrap_or_else(|| panic!("{name}"));
        whole_again(&name, &whole, &bodies);
    }
}

/// A kit of `n` bins `w` cells square, every third with a coloured top, for a printer.
fn part_coloured(n: i32, w: i32, printer: Printer) -> Plan {
    let mut plan = Plan::new(Drawer { width: 600.0, depth: 600.0, printer, have_baseplate: true, ..Drawer::default() });
    let across = 14 / w;
    for i in 0..n {
        let id = plan.add(i % across * w, i / across * w, w, w, 3, 0);
        if i % 3 == 0 {
            plan.bins.iter_mut().find(|b| b.id == id).unwrap().colours.rim = rim(2 + (i % 2) as u8, 1.0);
        }
    }
    plan
}

#[test]
fn plates_that_change_filament_keep_room_for_a_prime_tower() {
    for printer in Printer::PRESETS {
        for (n, w) in [(1, 1), (20, 1), (60, 1), (12, 2), (5, 3)] {
            let k = kit(&part_coloured(n, w, printer));
            let (s, bed) = (&k.summary, printer.bed());
            assert_eq!(s.plates.iter().map(|p| p.items.len()).sum::<usize>(), n as usize);
            for plate in &s.plates {
                let coloured = plate.items.iter().any(|i| s.parts[i.part].is_coloured());
                assert_eq!(plate.filaments.len() > 1, coloured);
                // (A 3 × 3 bin leaves too little of an A1 mini's bed.)
                let room = printer != Printer::A1Mini || w < 3;
                assert_eq!(plate.tower.is_some(), coloured && room, "{printer:?} {n}: {}", plate.name);
                assert_eq!(plate.lacks_tower(), coloured && !room);
                let Some(t) = plate.tower else { continue };
                let [x0, y0, x1, y1] = [t.min[0], t.min[1], t.min[0] + t.size, t.min[1] + t.size];
                assert!(x0 >= 2.0 - 1e-6 && y0 >= 2.0 - 1e-6 && x1 <= bed[0] - 2.0 + 1e-6 && y1 <= bed[1] - 2.0 + 1e-6);
                for i in &plate.items {
                    let b = crate::footprint(i, &s.stats[i.part]);
                    let gap = crate::PART_GAP - 1e-6;
                    assert!(
                        b[0] >= x1 + gap || b[2] <= x0 - gap || b[1] >= y1 + gap || b[3] <= y0 - gap,
                        "{printer:?} {n}: {b:?} by the tower {t:?}"
                    );
                }
            }
        }
    }
    // The coloured bins share a plate, so the rest print without a tower.
    let s = kit(&part_coloured(60, 1, Printer::FlashForgeCreator5Pro)).summary;
    assert_eq!(s.plates.iter().filter(|p| p.tower.is_some()).count(), 1);
    // A bin as big as the bed still prints, and the kit says what to do about the tower.
    let k = kit(&part_coloured(1, 6, Printer::FlashForgeCreator5Pro));
    assert!(k.summary.plates[0].lacks_tower() && !k.summary.plates[0].oversize);
    assert!(k.parts_list().contains("no room for a prime tower"));
}

#[test]
fn a_project_names_its_printer_filaments_and_towers() {
    let settings = |plan: &Plan| {
        let k = kit(plan);
        let files = crate::three_mf_files(&k.summary, &k.meshes, &k.bodies, "kit");
        let file = files.into_iter().find(|f| f.0 == "Metadata/project_settings.config");
        (k.summary, file.map(|f| serde_json::from_slice::<serde_json::Value>(&f.1).expect("it is JSON")))
    };
    let len = |j: &serde_json::Value, key: &str| j[key].as_array().unwrap_or_else(|| panic!("{key}")).len();
    for (printer, filaments) in [(Printer::FlashForgeCreator5Pro, 4), (Printer::A1Mini, 3), (Printer::PrusaMk4, 3)] {
        let (s, j) = settings(&part_coloured(20, 1, printer));
        let j = j.expect("its profiles are known");
        // Slicers take the number of filaments from each of these, so all must agree.
        for key in ["filament_colour", "filament_diameter", "filament_settings_id"] {
            assert_eq!(len(&j, key), filaments, "{printer:?} {key}");
        }
        for key in ["different_settings_to_system", "inherits_group"] {
            assert_eq!(len(&j, key), filaments + 2, "{printer:?} {key}");
        }
        assert_eq!((len(&j, "wipe_tower_x"), len(&j, "wipe_tower_y")), (s.plates.len(), s.plates.len()));
        for (i, t) in s.plates.iter().enumerate().filter_map(|(i, p)| Some((i, p.tower?))) {
            let x: f64 = j["wipe_tower_x"][i].as_str().unwrap().parse().unwrap();
            assert!(x > t.min[0] && x < t.min[0] + t.size);
        }
    }
    // A bed that several printers have: which one can't be told, so the slicer's own choice stays.
    assert!(settings(&part_coloured(3, 1, Printer::BambuLarge)).1.is_none());
}

/// The bin's text, filled: its body is the engraved bin, and the letters fill it up to a bin with
/// no text at all, flush with the tabs' tops.
fn fills(name: &str, size: [u32; 3], ext: [f64; 4], off: &[[i32; 2]], inside: &Inside) {
    let [w, d, h] = size;
    let built = |i: &Inside| bin_filleted(w, d, h, ext, &ST, off, i, Print::FILLET);
    let (whole, mut plain) = (built(inside), inside.clone());
    plain.tabs.iter_mut().for_each(|t| t.text = LabelText::default());
    let colours = Colours { text: Some(4), ..Colours::default() };
    let bodies = colour_bodies(&whole, w, d, h, ext, off, inside, Print::FILLET, &colours).expect(name);
    let [body, text] = &bodies[..] else { panic!("{name}: {} bodies", bodies.len()) };
    assert_eq!((body.filament, text.filament, &*text.name), (1, 4, "Label text"), "{name}");
    whole_again(name, &whole, std::slice::from_ref(body));
    assert!(check(&text.mesh).watertight(), "{name}");
    let ((lo, hi), top) = (text.mesh.bounds(), inside_top(h));
    assert!((lo[2] - (top - LABEL_DEPTH)).abs() < 1e-6 && (hi[2] - top).abs() < 1e-6, "{name}: {lo:?} {hi:?}");
    let short = volume(&built(&plain)) - volume(&whole) - volume(&text.mesh);
    assert!(volume(&text.mesh) > 1.0 && short.abs() < 0.05, "{name}: {short} left");
}

#[test]
fn coloured_text_fills_its_engraving_flush() {
    fills("along a wall", [2, 1, 4], [0.0; 4], &[], &labelled());
    let fp = Footprint::new(2, 1, [0.0; 4], &[]);
    for turn in Turn::ALL {
        let mut i = Inside::default();
        for (facing, at, to) in [(Facing::Front, 42.0, 84.0), (Facing::Right, 0.0, 42.0)] {
            let from = if facing == Facing::Right { 0.0 } else { 40.0 };
            let tab = WallItem { text: LabelText::new("M3"), turn, ..WallItem::new(facing, at, from, to) };
            i.add_item(&fp, ItemKind::Tab, tab).unwrap();
        }
        fills(&format!("turned {}", turn.degrees()), [2, 1, 4], [0.0; 4], &[], &i);
    }
    // On the walls of a shaped bin, extended.
    let (ext, off) = ([9.0, 0.0, 0.0, 5.5], [[1, 1]]);
    let fp = Footprint::new(2, 2, ext, &off);
    let mut i = Inside::default();
    i.add_anywhere(&fp, ItemKind::Tab).unwrap();
    i.add_anywhere(&fp, ItemKind::Tab).unwrap();
    i.tabs.iter_mut().zip(["Ø4 & \u{bd}\"", "gjpq"]).for_each(|(t, s)| t.text = LabelText::new(s));
    fills("shaped", [2, 2, 3], ext, &off, &i);
}

#[test]
fn a_top_deep_enough_to_take_in_the_tabs_leaves_room_for_their_text() {
    let alone = cut(&labelled(), Colours { text: Some(4), ..Colours::default() }).1.pop().unwrap();
    for height in [LIP, 5.0, Rim::MAX] {
        let colours = Colours { rim: rim(2, height), text: Some(4), ..Colours::default() };
        let (whole, bodies) = cut(&labelled(), colours);
        let [body, top, text] = &bodies[..] else { panic!("{height}: {} bodies", bodies.len()) };
        assert_eq!((body.filament, top.filament, text.filament), (1, 2, 4));
        whole_again("deep top", &whole, &[body.clone(), top.clone()]);
        assert_eq!(text.mesh.bounds(), alone.mesh.bounds(), "{height}");
        assert!((volume(&text.mesh) - volume(&alone.mesh)).abs() < 1e-9, "{height}");
    }
}

#[test]
fn a_kit_names_its_coloured_text_and_skips_what_is_left_off() {
    let plan_of = |text: &str| {
        let mut plan = Plan::new(Drawer { have_baseplate: true, ..Drawer::default() });
        let id = plan.add(0, 0, 2, 1, 4, 0);
        let b = plan.bins.iter_mut().find(|b| b.id == id).unwrap();
        b.inside = labelled();
        b.inside.tabs[0].text = LabelText::new(text);
        b.colours.text = Some(3);
        plan
    };
    let k = kit(&plan_of("Bits"));
    let names: Vec<(&str, u8)> = k.bodies[0].iter().map(|b| (&*b.name, b.filament)).collect();
    assert_eq!(names, [("Bin", 1), ("Label text", 3)]);
    assert_eq!(k.summary.plates[0].filaments, [1, 3]);
    assert!(k.parts_list().contains("label text in filament 3"), "{}", k.parts_list());
    // Too long to engrave: one colour, with no prime tower for it.
    let k = kit(&plan_of("Countersunk screws 3.5 × 40, assorted"));
    assert!(k.bodies[0].is_empty() && !k.summary.is_coloured() && k.summary.plates[0].tower.is_none());
}
