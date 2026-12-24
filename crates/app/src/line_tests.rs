//! What the line work leaves on the bins, from the pixels: the view is drawn on the GPU, without a
//! window, and a software depth buffer of the same triangles says which pixels show a level floor.

use std::cell::Cell;
use std::rc::Rc;

use gridplanner_render3d::{MAX_PITCH, Preset, Soft, Vertex};
use rune::tooling::HeadlessScopeGuard;
use rune::tooling::headless::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, AppSpec, Cx};

use super::super::{scene_labels, scene_pocket};
use super::tests::settled;
use super::*;

const VIEW: (f32, f32) = (1280.0, 800.0);
const SCALE: f32 = 2.0;
const W: usize = 2560;
const H: usize = 1600;
/// How far, in pixels, a line round a floor may reach over it.
const NEAR: usize = 5;

/// The view, and whether it was still moving when last drawn.
struct Watched(View3d, Rc<Cell<bool>>);

impl Compositor<State> for Watched {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        self.0.render(f);
        self.1.set(self.0.moving);
    }

    fn release_gpu(&mut self) {
        self.0.release_gpu();
    }
}

/// A state's view as it is drawn, once at rest (sRGB, 4 bytes a pixel).
fn drawn(s: &State) -> Vec<u8> {
    let _headless = HeadlessScopeGuard::enter();
    let slot = |_: &State, _: &mut Cx<State>| {
        rune::effect(SLOT).key("viewport").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    };
    let mut start = State::new(s.plan().clone());
    (start.cam, start.editing) = (s.cam, s.editing);
    let moving = Rc::new(Cell::new(true));
    let app = App::new(AppSpec::new("lines", VIEW, State::default, slot)).init(move || start);
    let app = app.compositor(Watched(View3d::default(), moving.clone()));
    let config = HeadlessStepperConfig::default().scale(SCALE).fps(10.0);
    let mut view = HeadlessStepper::new(app, config).expect("a GPU to draw with");
    view.step_frame().unwrap();
    for _ in 0..1000 {
        view.step_frame().unwrap();
        if !moving.get() {
            let f = view.read_rgba_buffer().unwrap();
            assert_eq!((f.width as usize, f.height as usize), (W, H));
            return f.bytes;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never at rest");
}

/// The colour each pixel should have that shows a bin's level floor, clear of what is round it.
fn floors(s: &State) -> Vec<Option<[f32; 3]>> {
    let st = crate::theme::current().scene;
    let [x, y, z] = st.light;
    let up = st.shade + (1.0 - st.shade) * (Vec3::new(x, y, z).normalize().y * st.gain).min(1.0);
    let (live, still) = (settled(s), fixed(s.plan(), &st));
    let mut near = vec![f32::INFINITY; W * H];
    let mut seen: Vec<Option<[f32; 3]>> = vec![None; W * H];
    // (A soft shadow covers what it falls on.)
    let bare = |v: &Soft| Vertex { pos: v.pos, nrm: [0.0; 3], col: [v.ghost * 2.0; 4] };
    let soft: Vec<Vertex> = live.soft.iter().map(bare).collect();
    for (tris, bins) in [(&still.tris, false), (&soft, false), (&live.tris, true)] {
        for t in tris.as_chunks::<3>().0 {
            // (Other bins leave the bin editor.)
            if s.editing.is_some() && t[0].col[3] > 3.5 {
                continue;
            }
            let p = t.map(|v| Vec3::from(v.pos));
            let [Some(a), Some(b), Some(c)] = p.map(|p| s.cam.project(p, W as f32, H as f32)) else { continue };
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-6 {
                continue;
            }
            // One over the distance runs evenly over the screen.
            let eye = s.cam.eye();
            let fwd = (s.cam.target - eye).normalize();
            let inv = p.map(|p| 1.0 / (p - eye).dot(fwd));
            let level = bins && t.iter().all(|v| v.nrm[1] > 0.9999 * Vec3::from(v.nrm).length());
            let col = level.then(|| [0, 1, 2].map(|k| (t[0].col[k] * up).min(1.0) * 255.0));
            let (lo, hi) = (a.min(b).min(c).max(Vec2::ZERO), a.max(b).max(c));
            for y in lo.y as usize..(hi.y.max(0.0) as usize + 1).min(H) {
                for x in lo.x as usize..(hi.x.max(0.0) as usize + 1).min(W) {
                    let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let w =
                        [(b - q).perp_dot(c - q), (c - q).perp_dot(a - q), (a - q).perp_dot(b - q)].map(|v| v / area);
                    if w.iter().any(|v| *v < 0.0) {
                        continue;
                    }
                    let d = 1.0 / (w[0] * inv[0] + w[1] * inv[1] + w[2] * inv[2]);
                    if d < near[y * W + x] {
                        (near[y * W + x], seen[y * W + x]) = (d, col);
                    }
                }
            }
        }
    }
    // The drawer's own lines run over the bins, as they should.
    let d = s.plan().drawer;
    let top = [0.0, d.height as f32, d.usable_height() as f32];
    let at = |x: f32, y: f32, z: f32| Vec3::new(x * d.width as f32, y, -z * d.depth as f32);
    let rings = top.into_iter().flat_map(|y| {
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]
            .windows(2)
            .map(|c| [at(c[0][0], y, c[0][1]), at(c[1][0], y, c[1][1])])
            .collect::<Vec<_>>()
    });
    let posts = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|[x, z]| [at(x, 0.0, z), at(x, top[1], z)]);
    for [a, b] in rings.chain(posts) {
        for p in (0..=4000).filter_map(|k| s.cam.project(a.lerp(b, k as f32 / 4000.0), W as f32, H as f32)) {
            if p.x >= 0.0 && p.y >= 0.0 && p.x < W as f32 && p.y < H as f32 {
                seen[p.y as usize * W + p.x as usize] = None;
            }
        }
    }
    // Only what has the same floor all round it.
    let row = |v: &[Option<[f32; 3]>], step: usize| -> Vec<Option<[f32; 3]>> {
        let at = |i: usize| {
            (i >= NEAR * step && i + NEAR * step < v.len())
                .then(|| (0..=2 * NEAR).map(move |k| i + k * step - NEAR * step))
        };
        (0..v.len()).map(|i| v[i].filter(|_| at(i).is_some_and(|mut n| n.all(|j| v[j] == v[i])))).collect()
    };
    row(&row(&seen, 1), W)
}

/// Pixels of bin floors with some line on them, and how many there are to look at. (Where another
/// face shares the pixel it is a shade of the bin's colour. The bin editor's snap grid is pale.)
fn marked(s: &State) -> (usize, usize) {
    let (px, floors) = (drawn(s), floors(s));
    let line = |i: usize, c: [f32; 3]| {
        let of = [0, 1, 2].map(|k| px[i * 4 + k] as f32 / c[k]);
        let [lo, hi] = [of.iter().copied().fold(f32::MAX, f32::min), of.iter().copied().fold(0.0, f32::max)];
        hi - lo > 0.025 && !(s.editing.is_some() && lo > 0.99)
    };
    let ink = px.as_chunks::<4>().0.iter().filter(|p| p[0] < 20 && p[1] < 35 && p[2] < 60).count();
    assert!(ink > 300, "the bins' own lines are drawn: {ink} pixels of them");
    let shows: Vec<_> = floors.iter().enumerate().filter_map(|(i, c)| c.map(|c| (i, c))).collect();
    (shows.iter().filter(|(i, c)| line(*i, *c)).count(), shows.len())
}

/// Low bins over the joints and pins of the baseplate's pieces, one stacked on another, and one
/// whose floor steps up over the padding.
fn low_plan() -> Plan {
    let mut p = Plan::new(crate::sample_plan().drawer);
    p.add(4, 3, 4, 2, 1, 5);
    p.add(4, 5, 4, 2, 2, 1);
    p.add(0, 0, 3, 3, 2, 0);
    p.add(0, 0, 3, 3, 2, 3);
    p.add(4, 0, 4, 3, 3, 6);
    let e = p.add(8, 2, 2, 3, 5, 4);
    p.place(e, 9, 2);
    p.set_edge(e, 2, EdgeProfile::Step { height: 7.0 });
    p
}

#[test]
fn nothing_under_a_bins_floor_shows_through_it_at_any_distance() {
    let mut pocket = State::new(crate::sample_plan());
    scene_pocket(&mut pocket);
    let mut labels = State::new(crate::sample_plan());
    scene_labels(&mut labels);
    let plans = [
        ("sample", crate::sample_plan()),
        ("shaped", crate::shaped_plan()),
        ("pocket", pocket.plan().clone()),
        ("low", low_plan()),
        ("labels", labels.plan().clone()),
    ];
    let mut bad = Vec::new();
    let mut look = |name: &str, s: &State| {
        let (n, of) = marked(s);
        if n > 0 {
            bad.push(format!("{name} at {} mm, pitch {}: {n} of {of} floor pixels", s.cam.dist, s.cam.pitch));
        }
        of
    };
    for (name, plan) in plans {
        let mut of = 0;
        for pitch in [0.6, 1.1, MAX_PITCH] {
            for dist in [1500.0, 3000.0, crate::MAX_DIST] {
                let mut s = State::new(plan.clone());
                s.camera(Preset::Iso);
                s.cam = Camera { yaw: 0.35, pitch, dist, ..s.cam };
                of += look(name, &s);
            }
        }
        assert!(of > 1_000, "{name}: floors to look at");
    }
    // In the bin editor.
    for (id, plan) in [(5, crate::sample_plan()), (5, low_plan())] {
        for pitch in [0.72, MAX_PITCH] {
            for k in [4.0, 12.0] {
                let mut s = State::new(plan.clone());
                s.edit_bin(id);
                s.cam = Camera { yaw: 0.35, pitch, dist: s.cam.dist * k, ..s.cam };
                look("editor", &s);
            }
        }
    }
    assert!(bad.is_empty(), "lines on bin floors:\n{}", bad.join("\n"));
}
