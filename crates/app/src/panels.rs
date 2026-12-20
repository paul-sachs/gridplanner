//! The toolbar, the drawer-setup and palette panel, and the inspector panel.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};

#[cfg(not(target_arch = "wasm32"))]
use gridplanner_core::from_json;
use gridplanner_core::{
    Bin, DividerGrid, ExportFormat, Issue, Material, PITCH, Pad, Plan, PlateLayout, Print, Printer, UNIT, Units,
    to_json,
};
use gridplanner_geom::{PartKind, Plate, PrintSummary, filament_weight, fmt_minutes, footprint};
use gridplanner_render3d::Preset;
use rune::tok::{self, Theme, radius, type_};
use rune::{
    Color, Drag, El, FileDialogOptions, FileHandleResult, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};

use crate::{COLORS, Field, PRESETS, State, fmt_len};

const PANEL_W: f32 = 272.0;

fn red() -> Color {
    Color { r: 0.94, g: 0.33, b: 0.31, a: 1.0 }
}

fn green() -> Color {
    Color { r: 0.36, g: 0.78, b: 0.45, a: 1.0 }
}

fn swatch(i: u8) -> Color {
    let [r, g, b] = COLORS[i as usize % COLORS.len()];
    // The 3D view shades in linear light; show the swatch roughly as it appears there.
    Color { r: r.powf(1.0 / 2.2) * 0.85, g: g.powf(1.0 / 2.2) * 0.85, b: b.powf(1.0 / 2.2) * 0.85, a: 1.0 }
}

pub fn button(t: Theme, key: &str, label: &str, enabled: bool) -> El {
    let b = row()
        .key(key.to_string())
        .h(28.0)
        .px(10.0)
        .center()
        .radius(radius::SM)
        .fill(t.card)
        .border(1.0, t.card_border)
        .label(label)
        .child(text(label).font(type_::LABEL).color(if enabled { t.text } else { t.text_secondary }).a11y_hidden());
    if enabled { b.hover(t.hover).press(t.press).focusable(true) } else { b.disabled(true).opacity(0.55) }
}

fn chip(t: Theme, key: &str, label: &str, on: bool) -> El {
    row()
        .key(key.to_string())
        .h(26.0)
        .px(10.0)
        .center()
        .radius(radius::SM)
        .fill(if on { tok::accent(0, true) } else { t.control_off })
        .hover(t.hover)
        .press(t.press)
        .focusable(true)
        .label(label)
        .checked(on)
        .child(text(label).font(type_::LABEL).color(if on { Color::WHITE } else { t.text }).a11y_hidden())
}

fn section(t: Theme, key: &str, title: &str) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .child(text(title.to_uppercase()).key("title").font(type_::SECTION).color(t.text_secondary))
}

fn field_edit(s: &mut State, i: usize) -> &mut TextEdit {
    &mut s.fields[i]
}

fn field(s: &State, t: Theme, f: Field, label: &str) -> El {
    let i = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
    let bad = s.bad_fields[i];
    let input = text_input(&s.fields[i], type_::BODY)
        .key(format!("field-{i}"))
        .label(label)
        .color(t.text)
        .w(92.0)
        .h(28.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(radius::SM)
        .fill(t.bg)
        .border(1.0, if bad { red() } else { t.card_border })
        .focus_border(if bad { red() } else { tok::accent(0, true) })
        .on_edit(move |s: &mut State| field_edit(s, i))
        .on_input_change(move |s: &mut State, _: &mut Tx| s.apply_field(f));
    row()
        .key(format!("row-{i}"))
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(label).font(type_::BODY).color(t.text).grow(1.0))
        .child(input)
        .child(text(f.units(s.plan().drawer.units).suffix()).font(type_::LABEL).color(t.text_secondary).w(20.0))
}

/// The top bar; `inset` is the room the macOS window buttons need at its left (0 elsewhere).
pub fn toolbar(s: &State, inset: f32) -> El {
    let t = tok::theme(true);
    let ed = &s.ed;
    let status = s.status.clone().unwrap_or_default();
    // The camera buttons: the drawer's presets, or in the bin editor top-down / 3D and Done.
    let views = if s.editing.is_some() {
        let top = s.top_down();
        row()
            .key("bin-views")
            .gap(8.0)
            .child(
                chip(t, "view-top", "Top-down", top)
                    .h(28.0)
                    .help("Look straight down to draw walls")
                    .on_press(|s: &mut State| s.bin_view(true)),
            )
            .child(
                chip(t, "view-3d", "3D", !top)
                    .h(28.0)
                    .help("Look at the bin from an angle; drag around it to orbit")
                    .on_press(|s: &mut State| s.bin_view(false)),
            )
            .child(
                button(t, "editor-done", "Done", true)
                    .fill(tok::accent(0, true))
                    .help("Back to the drawer (Esc)")
                    .on_press(|s: &mut State| s.stop_editing()),
            )
    } else {
        row()
            .key("views")
            .gap(8.0)
            .child(button(t, "cam-iso", "3D", true).on_press(|s: &mut State| s.camera(Preset::Iso)))
            .child(button(t, "cam-top", "Top", true).on_press(|s: &mut State| s.camera(Preset::Top)))
            .child(button(t, "cam-side", "Side", true).on_press(|s: &mut State| s.camera(Preset::Side)))
    };
    row()
        .key("toolbar")
        .w_full()
        .h(48.0)
        .pl(if inset > 0.0 { inset + 14.0 } else { 14.0 })
        .pr(14.0)
        .gap(8.0)
        .center_y()
        .fill(t.card)
        .window_drag()
        .child(text("GridPlanner").font(type_::TITLE).color(t.text).mr(10.0))
        .child(button(t, "undo", "Undo", ed.can_undo()).help("Undo (⌘Z)").on_press(|s: &mut State| s.undo()))
        .child(button(t, "redo", "Redo", ed.can_redo()).help("Redo (⇧⌘Z)").on_press(|s: &mut State| s.redo()))
        .child(el().w(12.0))
        .child(views)
        .child(match &s.link {
            Some(field) => link_field(t, field),
            None => text(status)
                .key("status")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .max_lines(2)
                .w(0.0)
                .grow(1.0)
                .ml(12.0),
        })
        .child(
            button(t, "share", "Copy link", true)
                .help("Copy a link that opens this plan in the web version of GridPlanner")
                .on_press(|s: &mut State, tx: &mut Tx| s.copy_share_link(tx)),
        )
        .child(
            button(t, "open-link", "Open link…", true)
                .fill(if s.link.is_some() { t.control_off } else { t.card })
                .help("Paste a GridPlanner share link to open its plan")
                .on_press(|s: &mut State| {
                    s.link = if s.link.is_some() { None } else { Some(TextEdit::new(String::new())) };
                }),
        )
        .child(button(t, "open", "Open…", true).on_press(open_plan))
        .child(button(t, "save", "Save…", true).on_press(save_plan))
        .child(
            button(t, "export", "Export kit…", true)
                .fill(tok::accent(0, true))
                .help(export_help(s.plan().print.export))
                .on_press(export_kit),
        )
}

/// Where a share link is pasted, with Open and Cancel.
fn link_field(t: Theme, field: &TextEdit) -> El {
    let input = text_input(field, type_::BODY)
        .key("link-input")
        .label("Share link")
        .placeholder("Paste a GridPlanner share link", t.text_secondary)
        .color(t.text)
        .single_line()
        .w(0.0)
        .grow(1.0)
        .h(28.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(radius::SM)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .focus_border(tok::accent(0, true))
        .on_edit(|s: &mut State| s.link.get_or_insert_with(|| TextEdit::new(String::new())))
        .on_submit(|s: &mut State, _: &mut Tx| s.open_link_field());
    row()
        .key("link-row")
        .w(0.0)
        .grow(1.0)
        .ml(12.0)
        .gap(6.0)
        .center_y()
        .child(input)
        .child(button(t, "link-open", "Open", true).on_press(|s: &mut State| s.open_link_field()))
        .child(button(t, "link-cancel", "Cancel", true).on_press(|s: &mut State| s.link = None))
}

pub fn left(s: &State, viewport: Option<[f32; 4]>) -> El {
    let t = tok::theme(true);
    if let Some(b) = s.editing.and_then(|id| s.plan().bin(id)) {
        return bin_editor(s, t, b);
    }
    let d = s.plan().drawer;
    let units = row()
        .key("units")
        .gap(6.0)
        .child(
            chip(t, "mm", "mm", d.units == Units::Mm).on_press(|s: &mut State| s.set_drawer(|d| d.units = Units::Mm)),
        )
        .child(
            chip(t, "in", "in", d.units == Units::Inch)
                .on_press(|s: &mut State| s.set_drawer(|d| d.units = Units::Inch)),
        );
    let drawer = section(t, "drawer", "Drawer (inside)")
        .child(units)
        .child(field(s, t, Field::Width, "Width"))
        .child(field(s, t, Field::Depth, "Depth"))
        .child(field(s, t, Field::Height, "Height"))
        .child(field(s, t, Field::Clearance, "Headroom"));

    let mut printers = section(t, "printer", "Printer");
    let mut options: Vec<(&str, Printer)> = Printer::PRESETS.iter().map(|p| (p.name(), *p)).collect();
    let [bw, bd] = d.printer.bed();
    options.push(("Custom", Printer::Custom { width: bw, depth: bd }));
    for (i, (name, p)) in options.into_iter().enumerate() {
        let on = std::mem::discriminant(&d.printer) == std::mem::discriminant(&p);
        let [w, dd] = p.bed();
        let label =
            if matches!(p, Printer::Custom { .. }) { name.to_string() } else { format!("{name}  ·  {w:.0}×{dd:.0}") };
        printers = printers.child(
            chip(t, &format!("printer-{i}"), &label, on)
                .w_full()
                .on_press(move |s: &mut State| s.set_drawer(|d| d.printer = p)),
        );
    }
    if matches!(d.printer, Printer::Custom { .. }) {
        printers =
            printers.child(field(s, t, Field::BedWidth, "Bed width")).child(field(s, t, Field::BedDepth, "Bed depth"));
    }

    let pad_row = |axis: usize, labels: [&'static str; 3]| {
        let mut r = row().key(format!("pad-{axis}")).gap(6.0);
        for (k, (pad, label)) in [Pad::Start, Pad::Even, Pad::End].into_iter().zip(labels).enumerate() {
            r = r.child(
                chip(t, &format!("pad-{axis}-{k}"), label, d.pad[axis] == pad)
                    .on_press(move |s: &mut State| s.set_drawer(|d| d.pad[axis] = pad)),
            );
        }
        r
    };
    let mut baseplate = section(t, "baseplate", "Baseplate")
        .child(note(t, "Padding (where the leftover beside whole cells goes)"))
        .child(pad_row(0, ["Left", "Even", "Right"]))
        .child(pad_row(1, ["Front", "Even", "Back"]))
        .child(field(s, t, Field::WallGap, "Wall gap"))
        .child(
            row()
                .key("have")
                .gap(6.0)
                .child(
                    chip(t, "print-plate", "Print one", !d.have_baseplate)
                        .on_press(|s: &mut State| s.set_drawer(|d| d.have_baseplate = false)),
                )
                .child(
                    chip(t, "have-plate", "I already have one", d.have_baseplate)
                        .on_press(|s: &mut State| s.set_drawer(|d| d.have_baseplate = true)),
                ),
        );
    if d.have_baseplate {
        baseplate = baseplate.child(note(t, "Bins are laid out on your plate's grid; the kit exports bins only."));
    } else {
        baseplate = baseplate
            .child(note(t, "Pieces join with 1.75 mm filament pins in tapered holes across each seam."))
            .child(field(s, t, Field::PinMouth, "Hole mouth"))
            .child(field(s, t, Field::PinEnd, "Hole end"))
            .child(field(s, t, Field::PinDepth, "Hole depth"));
    }

    let layout = PlateLayout::new(&d);
    let g = layout.grid;
    let [pl, pf, pr, pb] = g.padding();
    let cols = layout.pieces.iter().map(|p| p.index[0]).max().map_or(0, |m| m + 1);
    let rows = layout.pieces.iter().map(|p| p.index[1]).max().map_or(0, |m| m + 1);
    let mut summary = col()
        .key("summary")
        .w_full()
        .gap(4.0)
        .padding(10.0)
        .radius(radius::MD)
        .fill(t.card)
        .child(text(format!("{} × {} cells", g.cols, g.rows)).font(type_::TITLE).color(t.text))
        .child(note(
            t,
            &format!(
                "Padding {} / {} {} (sides), {} / {} {} (front/back)",
                fmt_len(pl, d.units),
                fmt_len(pr, d.units),
                d.units.suffix(),
                fmt_len(pf, d.units),
                fmt_len(pb, d.units),
                d.units.suffix()
            ),
        ))
        .child(note(
            t,
            &if d.have_baseplate {
                "Baseplate: yours (not exported)".to_string()
            } else {
                format!(
                    "Baseplate: {} piece{} ({cols} × {rows})",
                    layout.pieces.len(),
                    if layout.pieces.len() == 1 { "" } else { "s" }
                )
            },
        ))
        .child(note(
            t,
            &format!(
                "Fits {}u on the floor ({} {} usable)",
                s.plan().max_units(),
                fmt_len(d.usable_height(), d.units),
                d.units.suffix()
            ),
        ));
    if g.cols == 0 || g.rows == 0 {
        summary = summary.child(
            text(format!("The drawer is smaller than one {PITCH:.0} mm cell.")).font(type_::LABEL).color(red()).wrap(),
        );
    } else if !layout.fits {
        summary = summary.child(text("Some pieces are larger than the bed.").font(type_::LABEL).color(red()).wrap());
    }

    let mut palette = section(t, "palette", "Add bins").child(note(t, "Drag into the drawer, or click to add."));
    let mut grid = row().key("tiles").w_full().gap(6.0).flex_wrap();
    for (i, &p) in PRESETS.iter().enumerate() {
        let color = swatch(i as u8);
        let (w, dd, h) = (p.w, p.d, p.h);
        let key = match gridplanner_core::shape_kind(w, dd, p.off) {
            Some(k) => format!("preset-{k}-{w}x{dd}x{h}"),
            None => format!("preset-{w}x{dd}x{h}"),
        };
        let what = match gridplanner_core::shape_kind(w, dd, p.off) {
            Some(k) => format!("{k}-shaped bin "),
            None => "Bin ".to_string(),
        };
        let tile = row()
            .key(key)
            .w(119.0)
            .h(34.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(radius::SM)
            .fill(t.card)
            .border(1.0, t.card_border)
            .hover(t.hover)
            .press(t.press)
            .label(format!("{what}{w} by {dd} by {h}"))
            .child(el().size(14.0, 14.0).radius(3.0).fill(color))
            .child(text(p.name()).font(type_::LABEL).color(t.text))
            .on_drag(move |s: &mut State, drag: &mut Drag, _: &mut Tx| {
                crate::input::palette_drag(s, drag, p, viewport)
            });
        grid = grid.child(tile);
    }
    palette = palette.child(grid);

    col().key("left").w(PANEL_W).h_full().fill(t.bg).child(
        col()
            .key("left-scroll")
            .w_full()
            .padding(14.0)
            .gap(18.0)
            .child(drawer)
            .child(printers)
            .child(baseplate)
            .child(summary)
            .child(palette)
            .scroll(ScrollSpec::default())
            .grow(1.0)
            .min_h(0.0),
    )
}

fn plural(n: i32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn note(t: Theme, s: &str) -> El {
    text(s.to_string()).font(type_::LABEL).color(t.text_secondary).wrap()
}

fn stepper(t: Theme, key: &str, label: &str, value: String, dec: fn(&mut State), inc: fn(&mut State)) -> El {
    let small = |k: &str, l: &str| {
        el().key(k.to_string())
            .size(26.0, 26.0)
            .center()
            .radius(radius::SM)
            .fill(t.control_off)
            .hover(t.hover)
            .press(t.press)
            .focusable(true)
            .label(format!("{l} {label}"))
            .child(text(l.to_string()).font(type_::TITLE).color(t.text).a11y_hidden())
    };
    row()
        .key(key.to_string())
        .w_full()
        .center_y()
        .gap(6.0)
        .child(text(label.to_string()).font(type_::BODY).color(t.text).grow(1.0))
        .child(small("dec", "−").on_press(dec))
        .child(text(value).font(type_::TITLE).color(t.text).w(100.0).align(rune::Align::Center))
        .child(small("inc", "+").on_press(inc))
}

pub fn right(s: &State) -> El {
    let t = tok::theme(true);
    let plan = s.plan();
    let issues = plan.issues();
    let editing = s.editing.is_some();
    let mut inspector = section(t, "inspector", if editing { "Editing bin" } else { "Selected bin" });
    match s.selected.and_then(|id| plan.bin(id)) {
        None => inspector = inspector.child(note(t, "Click a bin to select it. Drag bins to move them; they drop onto whatever is below. Hold ⌥ and drag a bin's side or top to resize it. Push a bin against a padded edge to grow it into the partial cell there. Press R to turn the selected bin a quarter. Camera controls are under View, below.")),
        Some(b) => {
            let d = plan.drawer;
            let top = plan.top_mm(b);
            let id = b.id;
            inspector = inspector.child(bin_title(t, plan, b));
            if editing && s.paint {
                inspector = inspector.child(note(t, "Click a cell to turn it off, or an off cell to turn it back on; drag to paint several. Cells that would split the bin or close a hole in it stay as they are. Drag beside the bin to orbit around it."));
            } else if editing {
                inspector = inspector.child(note(t, "Drag across the bin to draw a wall; it snaps to the grid and runs to a wall when it ends near one. Drag a wall to move it; click it, or drag it off the bin, to delete it. Drag beside the bin to orbit around it."));
            } else {
                inspector = inspector
                    .child(stepper(t, "w", "Width", size_text(plan, b, 0), |s| s.resize_selected(-1, 0, 0), |s| s.resize_selected(1, 0, 0)))
                    .child(stepper(t, "d", "Depth", size_text(plan, b, 1), |s| s.resize_selected(0, -1, 0), |s| s.resize_selected(0, 1, 0)))
                    .child(stepper(t, "h", "Height", format!("{}u", b.h), |s| s.resize_selected(0, 0, -1), |s| s.resize_selected(0, 0, 1)))
                    .child(note(t, &body_text(plan, b)));
            }
            inspector = inspector
                .child(note(t, &if b.z == 0 { "Rests on the baseplate.".to_string() } else { format!("Stacked at level {}u.", b.z) }))
                .child(note(t, &format!("Lip top {} of {} {} usable.", fmt_len(top, d.units), fmt_len(d.usable_height(), d.units), d.units.suffix())));
            let mine: Vec<&Issue> = issues.iter().filter(|i| i.id() == b.id).collect();
            if mine.is_empty() {
                inspector = inspector.child(text("Supported and under the lid.").key("ok").font(type_::LABEL).color(green()));
            }
            for (k, i) in mine.iter().enumerate() {
                inspector = inspector.child(text(i.message(plan)).key(format!("issue-{k}")).font(type_::LABEL).color(red()).wrap());
            }
            if !editing {
                inspector = inspector.child(note(t, &inside_summary(b))).child(
                    button(t, "edit-bin", "Edit bin", true)
                        .fill(tok::accent(0, true))
                        .help("Zoom in on the bin to draw dividers and set its tab and scoop (or double-click it)")
                        .on_press(move |s: &mut State| s.edit_bin(id)),
                );
            }
            inspector = inspector.child(
                button(t, "delete", "Delete bin", true).border(1.0, red()).help("Delete (⌫)").on_press(|s: &mut State| s.delete_selected()),
            );
        }
    }

    let mut checks = section(t, "checks", "Checks");
    if issues.is_empty() {
        let msg = if plan.bins.is_empty() { "No bins yet." } else { "Every bin is supported and fits under the lid." };
        checks = checks.child(text(msg).font(type_::LABEL).color(green()).wrap());
    }
    if issues.iter().any(|i| matches!(i, Issue::OutsideGrid { .. })) {
        checks =
            checks.child(button(t, "fit", "Pull bins inside the drawer", true).w_full().on_press(|s: &mut State| {
                s.ed.edit(|p| p.fit_bins());
                s.bump();
            }));
    }
    for (k, i) in issues.iter().enumerate() {
        let id = i.id();
        checks = checks.child(
            row()
                .key(format!("check-{k}"))
                .w_full()
                .padding(8.0)
                .gap(8.0)
                .radius(radius::SM)
                .fill(Color { a: 0.12, ..red() })
                .hover(t.hover)
                .focusable(true)
                .on_press(move |s: &mut State| {
                    s.selected = Some(id);
                    s.bump();
                })
                .child(text(i.message(plan)).font(type_::LABEL).color(t.text).wrap().grow(1.0)),
        );
    }
    let bins = kit_section(s, t);
    let controls = view_controls(t);

    col().key("right").w(PANEL_W).h_full().fill(t.bg).child(
        col()
            .key("right-scroll")
            .w_full()
            .padding(14.0)
            .gap(18.0)
            .child(inspector)
            .child(checks)
            .child(bins)
            .child(controls)
            .scroll(ScrollSpec::default())
            .grow(1.0)
            .min_h(0.0),
    )
}

/// The camera controls, one line each.
fn view_controls(t: Theme) -> El {
    let rows = [
        ("Orbit", "Drag empty space, or right-drag"),
        ("Pan", "Middle-drag or ⇧-drag · two-finger scroll · arrows or WASD"),
        ("Zoom", "Mouse wheel, pinch or ⌘-scroll · + and −"),
        ("Frame", "F: the selected bin, or the drawer"),
        ("Reset", "0 or Home"),
    ];
    rows.into_iter().fold(section(t, "view-controls", "View"), |sec, (what, how)| {
        sec.child(
            row()
                .key(format!("ctl-{}", what.to_lowercase()))
                .w_full()
                .gap(8.0)
                .child(text(what).font(type_::LABEL).color(t.text).w(44.0))
                .child(note(t, how).grow(1.0)),
        )
    })
}

fn bin_title(t: Theme, plan: &Plan, b: &Bin) -> El {
    row()
        .key("bin-title")
        .gap(8.0)
        .center_y()
        .child(el().size(14.0, 14.0).radius(3.0).fill(swatch(b.color)))
        .child(text(format!("Bin {} · {}", b.id, plan.label(b))).font(type_::TITLE).color(t.text))
}

/// One line saying what is inside a bin.
fn inside_summary(b: &Bin) -> String {
    let i = &b.inside;
    let mut parts = Vec::new();
    if !i.dividers.is_empty() {
        parts.push(plural(i.dividers.len() as i32, "divider"));
    }
    if i.label {
        parts.push("label tab".to_string());
    }
    if i.scoop {
        parts.push("scoop".to_string());
    }
    let mut out = if parts.is_empty() { "Empty inside.".to_string() } else { format!("Inside: {}.", parts.join(", ")) };
    if !b.has_room_inside() && !i.is_plain() {
        out.push_str(" Built plain until it's 2u or taller.");
    }
    out
}

/// A bin's width (axis 0) or depth in cells, with any extensions: "2 cells +9".
fn size_text(plan: &Plan, b: &Bin, axis: usize) -> String {
    let ext = plan.ext_mm(b);
    let mut v = plural(if axis == 0 { b.w } else { b.d }, "cell");
    for e in [ext[axis], ext[axis + 2]] {
        if e > 0.0 {
            v.push_str(&format!(" +{}", gridplanner_core::fmt_mm(plan.drawer.units.from_mm(e))));
        }
    }
    v
}

/// A bin's outer size line: "92.5 × 41.5 × 21 mm body + 4.4 lip".
fn body_text(plan: &Plan, b: &Bin) -> String {
    let u = plan.drawer.units;
    let [w, d] = plan.inside_span(b);
    format!(
        "{} × {} × {} {} body + {} lip",
        fmt_len(w - 0.5, u),
        fmt_len(d - 0.5, u),
        fmt_len(b.h as f64 * UNIT, u),
        u.suffix(),
        fmt_len(gridplanner_core::LIP, u)
    )
}

/// The left panel in the bin editor: the bin's size and what's inside it.
fn bin_editor(s: &State, t: Theme, b: &Bin) -> El {
    let size = section(t, "bin-size", "Bin")
        .child(bin_title(t, s.plan(), b))
        .child(stepper(
            t,
            "w",
            "Width",
            size_text(s.plan(), b, 0),
            |s| s.resize_edited(-1, 0, 0),
            |s| s.resize_edited(1, 0, 0),
        ))
        .child(stepper(
            t,
            "d",
            "Depth",
            size_text(s.plan(), b, 1),
            |s| s.resize_edited(0, -1, 0),
            |s| s.resize_edited(0, 1, 0),
        ))
        .child(stepper(
            t,
            "h",
            "Height",
            format!("{}u", b.h),
            |s| s.resize_edited(0, 0, -1),
            |s| s.resize_edited(0, 0, 1),
        ))
        .child(note(t, &body_text(s.plan(), b)));
    let cells = b.cell_list().len();
    let shape_note = if s.paint {
        "Click or drag over the bin's cells to turn them off, or back on. The bin stays in one piece; turning off a whole edge row shrinks it."
    } else {
        "Paint cells to make an L, U or any shape inside the bin's box."
    };
    let shape = section(t, "shape", "Shape")
        .child(
            row()
                .key("edit-mode")
                .gap(6.0)
                .child(chip(t, "mode-walls", "Draw walls", !s.paint).on_press(|s: &mut State| {
                    s.paint = false;
                    s.bump();
                }))
                .child(chip(t, "mode-cells", "Paint cells", s.paint).on_press(|s: &mut State| {
                    s.paint = true;
                    s.bump();
                })),
        )
        .child(text(plural(cells as i32, "cell")).key("cell-count").font(type_::LABEL).color(t.text_secondary))
        .child(note(t, shape_note));
    let mut inside = section(t, "inside", "Inside");
    if !b.has_room_inside() {
        let mut msg = "Dividers, a label tab and a scoop need a bin 2u or taller.".to_string();
        if !b.inside.is_plain() {
            msg.push_str(" This bin keeps its settings, but is built plain until it's taller.");
        }
        inside = inside.child(note(t, &msg));
    } else {
        let i = &b.inside;
        let n = i.dividers.len() as i32;
        let mut grid = row().key("divider-grid").gap(6.0);
        for g in DividerGrid::ALL {
            grid = grid.child(
                chip(t, &format!("grid-{}", g.step()), g.name(), i.grid == g)
                    .on_press(move |s: &mut State| s.edit_inside(|i, _| i.grid = g)),
            );
        }
        inside = inside
            .child(
                row()
                    .key("features")
                    .gap(6.0)
                    .child(
                        chip(t, "label-tab", "Label tab", i.label)
                            .help("A Gridfinity-style tab along the back wall")
                            .on_press(|s: &mut State| s.edit_inside(|i, _| i.label = !i.label)),
                    )
                    .child(
                        chip(t, "scoop", "Scoop", i.scoop)
                            .help("A finger scoop along the front wall")
                            .on_press(|s: &mut State| s.edit_inside(|i, _| i.scoop = !i.scoop)),
                    ),
            )
            .child(text("Divider snap").font(type_::BODY).color(t.text))
            .child(grid)
            .child(
                row()
                    .key("divider-actions")
                    .gap(8.0)
                    .center_y()
                    .child(
                        button(t, "dividers-clear", "Clear dividers", n > 0)
                            .on_press(|s: &mut State| s.edit_inside(|i, _| i.dividers.clear())),
                    )
                    .child(text(plural(n, "divider")).key("divider-count").font(type_::LABEL).color(t.text_secondary)),
            )
            .child(note(t, "Walls keep 5 mm from the outer walls and 4 mm from parallel walls; dividers and the tab stop 1 mm under the stacking lip."));
    }
    col().key("left").w(PANEL_W).h_full().fill(t.bg).child(
        col()
            .key("left-scroll")
            .w_full()
            .padding(14.0)
            .gap(18.0)
            .child(size)
            .child(shape)
            .child(inside)
            .scroll(ScrollSpec::default())
            .grow(1.0)
            .min_h(0.0),
    )
}

fn options(title: &str, name: &str, kind: &str, ext: &str) -> FileDialogOptions {
    let mut o = FileDialogOptions::new().filter(kind, &[ext]);
    o.title = title.to_string();
    o.file_name = Some(name.to_string());
    o
}

#[cfg(not(target_arch = "wasm32"))]
fn write_all(r: FileHandleResult, bytes: impl FnOnce() -> Vec<u8>) -> Result<Option<String>, String> {
    let Some(h) = r.map_err(|e| format!("{e:?}"))? else { return Ok(None) };
    let mut w = h.writer().map_err(|e| e.to_string())?;
    w.write_all(&bytes()).and_then(|_| w.flush()).map_err(|e| e.to_string())?;
    Ok(Some(h.name().to_string()))
}

fn export_help(f: ExportFormat) -> &'static str {
    match f {
        ExportFormat::Stl => "Save a zip of STLs for every baseplate piece and bin, with a parts list",
        ExportFormat::ThreeMf => "Save a Bambu Studio / OrcaSlicer project with every part laid out on plates",
        ExportFormat::Both => {
            "Save a zip of STLs, the parts list and a Bambu Studio / OrcaSlicer project with every part on plates"
        }
    }
}

/// The file an export writes, and what it holds in words.
fn kit_file(plan: &Plan, format: ExportFormat) -> (Vec<u8>, String) {
    let kit = gridplanner_geom::kit(plan);
    let stls = kit.files.len() - 1;
    let plates = kit.summary.plates.len();
    let on = format!("{plates} plate{}", if plates == 1 { "" } else { "s" });
    match format {
        ExportFormat::Stl => (kit.zip(), format!("{stls} STLs + parts list")),
        ExportFormat::ThreeMf => (kit.three_mf(), format!("a 3MF project on {on}")),
        ExportFormat::Both => (kit.zip_with_project(), format!("{stls} STLs, parts list and a 3MF project on {on}")),
    }
}

/// The export's file name and type: a zip, or the 3MF project alone.
fn kit_name(format: ExportFormat) -> (&'static str, &'static str, &'static str) {
    match format {
        ExportFormat::ThreeMf => (gridplanner_geom::PROJECT_NAME, "3MF project", "3mf"),
        _ => ("gridplanner-kit.zip", "Zip archive", "zip"),
    }
}

/// On the web the kit downloads.
#[cfg(target_arch = "wasm32")]
pub fn export_kit(s: &mut State, _: &mut Tx) {
    let format = s.plan().print.export;
    let (name, _, ext) = kit_name(format);
    let (bytes, what) = kit_file(s.plan(), format);
    let mime = if ext == "3mf" { "model/3mf" } else { "application/zip" };
    s.status = Some(match crate::web::download(name, mime, &bytes) {
        Ok(()) => format!("Downloaded {what} as {name}"),
        Err(e) => format!("Export failed: {e}"),
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_kit(s: &mut State, tx: &mut Tx) {
    let format = s.plan().print.export;
    let (name, kind, ext) = kit_name(format);
    let title = if format == ExportFormat::ThreeMf { "Export print project" } else { "Export printable kit" };
    tx.pick_save_file(options(title, name, kind, ext), move |s: &mut State, r: FileHandleResult, _: &mut Tx| {
        let plan = s.plan().clone();
        let mut what = String::new();
        let result = write_all(r, || {
            let (bytes, w) = kit_file(&plan, format);
            what = w;
            bytes
        });
        s.status = match result {
            Ok(Some(name)) => Some(format!("Exported {what} to {name}")),
            Ok(None) => None,
            Err(e) => Some(format!("Export failed: {e}")),
        };
    });
}

/// The kit: what an export writes, the plates it lays out with their filament and time, and the
/// print settings behind the estimates.
fn kit_section(s: &State, t: Theme) -> El {
    let plan = s.plan();
    let print = plan.print;
    let mut formats = row().key("export-format").gap(6.0);
    for f in ExportFormat::ALL {
        formats = formats.child(
            chip(t, &format!("export-{}", f.name()), f.name(), print.export == f)
                .help(export_help(f))
                .on_press(move |s: &mut State| s.set_print(|p| p.export = f)),
        );
    }
    let mut sec = section(t, "kit", "Kit").child(formats);
    sec = match &s.estimate.summary {
        None => sec.child(note(t, "Laying out plates…")),
        Some(sum) => {
            let mut sec = sec.child(totals_card(t, sum, s.estimate.stale(plan)));
            for (i, plate) in sum.plates.iter().enumerate() {
                sec = sec.child(plate_row(t, sum, i, plate));
            }
            sec
        }
    };
    let pick = |key: &str, label: &str, on: bool| chip(t, key, label, on).h(24.0).px(8.0);
    let mut materials = row().key("material").gap(4.0);
    for m in Material::ALL {
        materials = materials.child(
            pick(&format!("material-{}", m.name()), m.name(), print.material == m)
                .help(format!("{} at {:.2} g/cm³", m.name(), m.density()))
                .on_press(move |s: &mut State| s.set_print(|p| p.material = m)),
        );
    }
    let mut infills = row().key("infill").gap(4.0);
    for v in Print::INFILLS {
        let on = (print.infill - v).abs() < 1e-6;
        infills = infills.child(
            pick(&format!("infill-{}", (v * 100.0).round()), &format!("{:.0}%", v * 100.0), on)
                .on_press(move |s: &mut State| s.set_print(|p| p.infill = v)),
        );
    }
    let mut walls = row().key("walls").gap(4.0);
    for w in Print::WALLS {
        walls = walls.child(
            pick(&format!("walls-{w}"), &w.to_string(), print.walls == w)
                .on_press(move |s: &mut State| s.set_print(|p| p.walls = w)),
        );
    }
    let labelled = |key: &str, label: &str, control: El| {
        row()
            .key(key.to_string())
            .w_full()
            .center_y()
            .gap(8.0)
            .child(text(label.to_string()).font(type_::LABEL).color(t.text).w(52.0))
            .child(control)
    };
    sec.child(labelled("row-material", "Material", materials))
        .child(labelled("row-infill", "Infill", infills))
        .child(labelled("row-walls", "Walls", walls))
        .child(note(
            t,
            &format!(
                "Estimates assume {:.2} mm lines and {} mm layers with {} top and {} bottom skin layers, and are fitted to OrcaSlicer's 0.20 mm Standard profiles. Your slicer has the real numbers.",
                Print::LINE_WIDTH,
                Print::LAYER,
                Print::TOP_LAYERS,
                Print::BOTTOM_LAYERS
            ),
        ))
}

/// Parts, plates, filament and time in one card.
fn totals_card(t: Theme, sum: &PrintSummary, stale: bool) -> El {
    let n = sum.plates.len();
    let (g, m) = sum.weight();
    let time = match sum.minutes() {
        Some(t) => format!("~{}", fmt_minutes(t)),
        None => "time unknown (custom printer)".to_string(),
    };
    let mut card = col()
        .key("totals")
        .w_full()
        .gap(4.0)
        .padding(10.0)
        .radius(radius::MD)
        .fill(t.card)
        .child(
            text(format!(
                "{} part{} on {n} plate{}",
                sum.part_count(),
                if sum.part_count() == 1 { "" } else { "s" },
                if n == 1 { "" } else { "s" }
            ))
            .key("totals-title")
            .font(type_::TITLE)
            .color(t.text),
        )
        .child(note(t, &format!("{g:.0} g · {m:.1} m of {} · {time}", sum.print.material.name())));
    let pieces = sum.count_of(PartKind::Baseplate);
    let bins = sum.count_of(PartKind::Bin);
    let mut counts = format!("{bins} bin{}", if bins == 1 { "" } else { "s" });
    if pieces > 0 {
        counts.push_str(&format!(", {pieces} baseplate piece{}", if pieces == 1 { "" } else { "s" }));
    }
    if sum.count_of(PartKind::PinTest) > 0 {
        counts.push_str(", pin-fit test");
    }
    card = card.child(note(t, &counts));
    if sum.pins > 0 {
        card =
            card.child(note(t, &format!("Plus {} pins cut from filament, {:.0} mm each.", sum.pins, sum.pin_length)));
    }
    if stale {
        card = card.child(text("Updating…").key("updating").font(type_::LABEL).color(t.text_secondary));
    }
    card
}

/// One plate: a small top view of the bed with its parts, its name, what's on it, and its
/// filament and time.
fn plate_row(t: Theme, sum: &PrintSummary, i: usize, plate: &Plate) -> El {
    const SIZE: f32 = 56.0;
    let bed = sum.printer.bed();
    let k = SIZE / bed[0].max(bed[1]) as f32;
    let (bw, bh) = (bed[0] as f32 * k, bed[1] as f32 * k);
    let mut thumb = el().key("thumb").size(bw, bh).radius(3.0).fill(t.bg).border(1.0, t.card_border);
    for (j, it) in plate.items.iter().enumerate() {
        let [x0, y0, x1, y1] = footprint(it, &sum.stats[it.part]);
        let colour = match sum.parts[it.part].kind {
            PartKind::Baseplate => Color { r: 0.62, g: 0.65, b: 0.70, a: 1.0 },
            PartKind::PinTest => Color { r: 0.93, g: 0.55, b: 0.20, a: 1.0 },
            PartKind::Bin => swatch((it.part % crate::COLORS.len()) as u8),
        };
        // The bed's front edge is at the bottom of the thumbnail.
        thumb = thumb.child(
            el().key(format!("part-{j}"))
                .absolute(x0 as f32 * k, bh - y1 as f32 * k)
                .size(((x1 - x0) as f32 * k).max(1.0), ((y1 - y0) as f32 * k).max(1.0))
                .radius(1.0)
                .fill(colour),
        );
    }
    let (g, _) = filament_weight(plate.filament_mm3, &sum.print);
    let time = plate.minutes.map_or("time unknown".to_string(), |m| format!("~{}", fmt_minutes(m)));
    let mut info = col()
        .key("info")
        .gap(2.0)
        .grow(1.0)
        .child(text(format!("{}. {}", i + 1, plate.name)).key("name").font(type_::LABEL).color(t.text).wrap())
        .child(note(t, &sum.plate_contents(plate)))
        .child(note(t, &format!("{g:.0} g · {time} · {} mm tall", gridplanner_core::fmt_mm(plate.height))));
    if plate.oversize {
        info = info.child(text("A part is larger than the bed.").font(type_::LABEL).color(red()).wrap());
    } else if plate.in_exclusion {
        info = info.child(note(t, "Can't clear the P1/X1 front-left exclusion zone; fine on an A1."));
    }
    row().key(format!("plate-{i}")).w_full().gap(10.0).child(thumb).child(info)
}

/// On the web the plan file downloads.
#[cfg(target_arch = "wasm32")]
pub fn save_plan(s: &mut State, _: &mut Tx) {
    let name = "drawer.gridplan.json";
    s.status = Some(match crate::web::download(name, "application/json", to_json(s.plan()).as_bytes()) {
        Ok(()) => format!("Downloaded {name}"),
        Err(e) => format!("Save failed: {e}"),
    });
}

#[cfg(target_arch = "wasm32")]
pub fn open_plan(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Open plan", "", "GridPlanner plan", "json"),
        |_: &mut State, r: FileHandleResult, _: &mut Tx| crate::web::open_picked(r),
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_plan(_: &mut State, tx: &mut Tx) {
    tx.pick_save_file(
        options("Save plan", "drawer.gridplan.json", "GridPlanner plan", "json"),
        |s: &mut State, r: FileHandleResult, _: &mut Tx| {
            let json = to_json(s.plan());
            s.status = match write_all(r, || json.into_bytes()) {
                Ok(Some(name)) => Some(format!("Saved {name}")),
                Ok(None) => None,
                Err(e) => Some(format!("Save failed: {e}")),
            };
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_plan(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Open plan", "", "GridPlanner plan", "json"),
        |s: &mut State, r: FileHandleResult, _: &mut Tx| {
            let read = |r: FileHandleResult| -> Result<Option<(String, Plan)>, String> {
                let Some(h) = r.map_err(|e| format!("{e:?}"))? else { return Ok(None) };
                let mut text = String::new();
                h.reader().map_err(|e| e.to_string())?.read_to_string(&mut text).map_err(|e| e.to_string())?;
                Ok(Some((h.name().to_string(), from_json(&text).map_err(|e| e.to_string())?)))
            };
            match read(r) {
                Ok(Some((name, plan))) => {
                    s.replace_plan(plan);
                    s.status = Some(format!("Opened {name}"));
                }
                Ok(None) => {}
                Err(e) => s.status = Some(format!("Open failed: {e}")),
            }
        },
    );
}
