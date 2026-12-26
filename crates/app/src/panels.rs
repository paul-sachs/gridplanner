//! The UI over the full-bleed 3D view: the titlebar, the bins tray, the contextual inspector,
//! the bin editor's tool strip, the hint line, the title block, and the popovers and menus
//! (drawer setup, ≡ menu, ⌘K palette, context menu, export, shortcuts, checks).

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};

#[cfg(not(target_arch = "wasm32"))]
use gridplanner_core::from_json;
use gridplanner_core::{
    Bin, Colours, DividerGrid, EDGE_KINDS, EdgeProfile, ExportFormat, FILAMENTS, Issue, ItemKind, LABEL_MAX, Material,
    PITCH, Pad, Plan, PlateLayout, Print, Printer, Thumb, UNIT, Units, WallItem, to_json,
};
use gridplanner_geom::{PartKind, Plate, PrintSummary, filament_weight, fmt_minutes, footprint};
use rune::tok::type_;
use rune::{
    Color, Drag, El, FileDialogOptions, FileHandleResult, LineCap, Path, ScrollSpec, Shape, TextEdit, TextStyle, Tx,
    col, el, row, text, text_input,
};

use crate::commands::{Cmd, palette_items, run_item};
use crate::theme::UiTheme;
use crate::{COLORS, Field, Overlay, PRESETS, State, Tool, fmt_len};

/// The titlebar's height; floating panels start below it.
pub const BAR_H: f32 = 52.0;
const GAP: f32 = 14.0;
const TOP: f32 = BAR_H + GAP;
const TRAY_W: f32 = 212.0;
const INSPECTOR_W: f32 = 280.0;

const SMALL: TextStyle = TextStyle::new(11.5, 500.0);
const CAPS: TextStyle = TextStyle::new(11.0, 600.0).tracking(0.6);
const MONO: TextStyle = TextStyle::new(12.0, 500.0).mono();
const MONO_SMALL: TextStyle = TextStyle::new(11.0, 500.0).mono();

fn ui() -> UiTheme {
    crate::theme::current().ui
}

fn swatch(i: u8) -> Color {
    crate::theme::from_srgb(COLORS[i as usize % COLORS.len()])
}

/// The app's mark, `size` points square: the icon's small art (assets/icon/gridplanner-small.svg),
/// a drawer of five bins on the blueprint sheet, drawn with elements so it stays sharp at any size.
pub fn mark(size: f32) -> El {
    use crate::theme::hex;
    let k = size / 1024.0;
    let at = |x: f32, y: f32, w: f32, h: f32| el().pin(Some(x * k), Some(y * k), None, None).size(w * k, h * k);
    // Outlines in the SVG straddle their paths; a border sits inside its box, so each box grows
    // by half the stroke.
    let mut tile = el()
        .size(size, size)
        .radius(230.0 * k)
        .fill(hex(0x145394, 1.0))
        .child(at(108.0, 108.0, 808.0, 808.0).radius(62.0 * k).border(24.0 * k, hex(0xF0F8FF, 1.0)));
    let bins = [
        (0, 0, 2, 1, 0xFF5E57),
        (2, 0, 1, 2, 0x22D6B0),
        (0, 1, 1, 2, 0xA98BFF),
        (1, 1, 1, 1, 0xFF8A3D),
        (1, 2, 2, 1, 0x5BD46A),
    ];
    for (c, r, w, h, color) in bins {
        let (x, y) = (146.0 + 244.0 * c as f32 + 10.0, 146.0 + 244.0 * r as f32 + 10.0);
        tile = tile.child(
            at(x, y, 244.0 * w as f32 - 20.0, 244.0 * h as f32 - 20.0)
                .radius(46.0 * k)
                .fill(hex(color, 1.0))
                .border(16.0 * k, hex(0x07162E, 1.0)),
        );
    }
    tile.a11y_hidden()
}

/// A magnifying glass filling a box `size` points square, handle to the lower right. Drawn, since
/// the bundled fonts have no ⌕ and each system's fallback draws its own.
fn search_icon(size: f32, color: Color) -> El {
    const LINE: f32 = 1.5;
    let lens = (size * 0.75).round();
    let rim = lens / 2.0 + (lens - LINE) / 2.0 * std::f32::consts::FRAC_1_SQRT_2;
    let end = size - LINE / 2.0;
    el().size(size, size)
        .shape(Shape::new().line([rim, rim], [end, end], LINE, LineCap::Round, color))
        .child(el().absolute(0.0, 0.0).size(lens, lens).radius(lens / 2.0).border(LINE, color))
        .a11y_hidden()
}

/// The bin editor's tool icons, 14 points square: a wall meeting another, a paintbrush, a tag and
/// a shovel. Drawn for the same reason as [`search_icon`].
fn tool_icon(tool: Tool, color: Color) -> El {
    const LINE: f32 = 1.4;
    let shape = Shape::new();
    let shape = match tool {
        Tool::Walls => shape.stroke_svg("M2.2 1.2 V12.8 M2.2 7 H12.4", LINE, LineCap::Round, color),
        Tool::Paint => shape.line([12.6, 1.4], [7.4, 7.4], 2.0, LineCap::Round, color).fill_svg(
            "M5.6 7.2 C7.2 7.4 8 8.6 7.8 10 C7.5 12.4 4.8 13.6 .8 13 C2.2 12.2 2 11 2.4 9.6 C2.8 8 4 7 5.6 7.2 Z",
            color,
        ),
        Tool::Tab => shape
            .stroke_svg(
                "M1.7 .7 H6.5 L12.9 7.1 A1.1 1.1 0 0 1 12.9 8.6 L8.6 12.9 A1.1 1.1 0 0 1 7.1 12.9 L.7 6.5 V1.7 A1 1 0 0 1 1.7 .7 Z",
                LINE,
                LineCap::Round,
                color,
            )
            .rounded_rect([3.0, 3.0, 2.0, 2.0], 1.0, color),
        Tool::Scoop => {
            // Drawn upright, then leant so the blade is at the lower right, away from the brush's.
            let lean = |d: &str| Path::from_svg(d).rotated(-std::f32::consts::FRAC_PI_4, [7.0, 7.0]);
            shape
                .fill_path(&lean("M3.4 8 H10.6 V11.4 C10.6 13.6 9 15 7 16 C5 15 3.4 13.6 3.4 11.4 Z"), color)
                .stroke_path(&lean("M7 8.5 V1.6 M7 1.6 L4.9 -1.3 H9.1 Z"), 1.3, LineCap::Round, color)
        }
    };
    el().size(14.0, 14.0).shape(shape).a11y_hidden()
}

/// A floating frosted-graphite card.
fn card(u: UiTheme, key: &str) -> El {
    col()
        .key(key.to_string())
        .padding(GAP)
        .radius(u.radius)
        .fill(if u.blur > 0.0 { u.panel } else { u.panel_solid })
        .border(1.0, u.panel_line)
        .shadow(12.0, 32.0, u.shadow)
        .backdrop_blur(u.blur)
}

/// A card that floats over other panels: solid, so what's under it doesn't show through.
fn popover(u: UiTheme, key: &str) -> El {
    card(u, key).fill(u.panel_solid).backdrop_blur(0.0)
}

pub fn button(u: UiTheme, key: &str, label: &str, enabled: bool) -> El {
    let b = row()
        .key(key.to_string())
        .h(28.0)
        .px(11.0)
        .gap(6.0)
        .center()
        .radius(u.radius_small)
        .fill(u.chip)
        .border(1.0, u.chip_line)
        .label(label)
        .child(text(label).font(type_::LABEL).color(if enabled { u.text } else { u.muted }).a11y_hidden());
    if enabled { b.hover(u.hover).press(u.press).focusable(true) } else { b.disabled(true).opacity(0.5) }
}

/// The one filled button style: the accent.
fn primary(u: UiTheme, key: &str, label: &str) -> El {
    row()
        .key(key.to_string())
        .h(30.0)
        .px(14.0)
        .center()
        .radius(u.radius_small)
        .fill(u.accent)
        .hover(Color { a: 0.12, ..Color::WHITE })
        .press(Color { a: 0.2, ..Color::BLACK })
        .focusable(true)
        .label(label)
        .child(text(label).font(type_::TITLE).color(u.accent_text).a11y_hidden())
}

fn kbd(u: UiTheme, keys: &str) -> El {
    row()
        .px(5.0)
        .h(18.0)
        .center()
        .radius(4.0)
        .border(1.0, u.chip_line)
        .child(text(keys.to_string()).font(SMALL).color(u.muted))
}

/// A segmented control's segment; the active one carries the accent.
fn segment(u: UiTheme, key: &str, label: &str, on: bool) -> El {
    row()
        .key(key.to_string())
        .h(24.0)
        .px(10.0)
        .center()
        .radius(u.radius_small - 2.0)
        .fill(if on { u.accent } else { Color::TRANSPARENT })
        .hover(u.hover)
        .press(u.press)
        .focusable(true)
        .label(label)
        .checked(on)
        .child(text(label).font(type_::LABEL).color(if on { u.accent_text } else { u.muted }).a11y_hidden())
}

fn segmented(u: UiTheme, key: &str, segments: Vec<El>) -> El {
    segments.into_iter().fold(
        row().key(key.to_string()).padding(2.0).gap(2.0).radius(u.radius_small).fill(u.chip).border(1.0, u.chip_line),
        |r, s| r.child(s),
    )
}

/// A tool that toggles: neutral grey when on, keeping the accent for the active segment.
fn toggle(u: UiTheme, key: &str, icon: Option<Tool>, label: &str, on: bool) -> El {
    let color = if on { u.text } else { u.muted };
    let b = row()
        .key(key.to_string())
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center()
        .radius(u.radius_small)
        .fill(if on { u.toggled } else { Color::TRANSPARENT })
        .hover(u.hover)
        .press(u.press)
        .focusable(true)
        .label(label)
        .checked(on);
    let b = match icon {
        Some(tool) => b.child(tool_icon(tool, color)),
        None => b,
    };
    b.child(text(label).font(type_::LABEL).color(color).a11y_hidden())
}

fn caps(u: UiTheme, s: &str) -> El {
    text(s.to_uppercase()).font(CAPS).color(u.muted)
}

fn note(u: UiTheme, s: &str) -> El {
    text(s.to_string()).font(SMALL).color(u.muted).wrap()
}

fn sep(u: UiTheme) -> El {
    el().w_full().h(1.0).fill(u.line)
}

fn plural(n: i32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn field_edit(s: &mut State, i: usize) -> &mut TextEdit {
    &mut s.fields[i]
}

/// A drawer-setup text field: `prefix` inside it on the left, its unit after it.
fn field_input(s: &State, u: UiTheme, f: Field, label: &str, w: f32) -> El {
    let i = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
    let bad = s.bad_fields[i];
    text_input(&s.fields[i], MONO)
        .key(format!("field-{i}"))
        .label(label)
        .color(u.text)
        .w(w)
        .h(28.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(u.radius_small)
        .fill(u.field)
        .border(1.0, if bad { u.bad } else { u.chip_line })
        .focus_border(if bad { u.bad } else { u.accent })
        .on_edit(move |s: &mut State| field_edit(s, i))
        .on_input_change(move |s: &mut State, _: &mut Tx| s.apply_field(f))
}

/// A labelled field row: the label grows, the field and its unit sit right.
fn field(s: &State, u: UiTheme, f: Field, label: &str) -> El {
    let i = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
    row()
        .key(format!("row-{i}"))
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(label).font(type_::BODY).color(u.muted).grow(1.0))
        .child(field_input(s, u, f, label, 78.0))
        .child(text(f.units(s.plan().drawer.units).suffix()).font(SMALL).color(u.muted).w(20.0))
}

/// What is wrong with the plan, bin by bin: where they sit, and labels that can't be engraved.
fn problems(plan: &Plan) -> Vec<(u32, String)> {
    let issues = plan.issues().into_iter().map(|i| (i.id(), i.message(plan)));
    let labels = gridplanner_geom::label_problems(plan)
        .into_iter()
        .map(|(id, text, why)| (id, format!("Bin {id}: the label “{text}” is left off. {}", why.message())));
    issues.chain(labels).collect()
}

/// What the status pill says, and whether all is well.
fn checks_line(s: &State) -> (String, bool) {
    let plan = s.plan();
    let issues = problems(plan);
    if let Some(b) = s.editing.and_then(|id| plan.bin(id)) {
        let d = plan.drawer;
        let mine = issues.iter().filter(|i| i.0 == b.id).count();
        let lip = format!(
            "lip {} / {} {}",
            fmt_len(plan.top_mm(b), d.units),
            fmt_len(d.usable_height(), d.units),
            d.units.suffix()
        );
        return if mine == 0 {
            (format!("✓ Fits · {lip}"), true)
        } else {
            (format!("✕ {} · {lip}", plural(mine as i32, "problem")), false)
        };
    }
    if !issues.is_empty() {
        return (format!("✕ {}", plural(issues.len() as i32, "problem")), false);
    }
    match plan.bins.len() {
        0 => ("No bins yet".to_string(), true),
        1 => ("✓ The bin fits".to_string(), true),
        n => (format!("✓ All {n} bins fit"), true),
    }
}

/// The printer's short name for the title.
fn printer_short(p: &Printer) -> String {
    match p {
        Printer::FlashForgeCreator5Pro => "Creator 5 Pro".into(),
        Printer::A1Mini => "A1 mini".into(),
        Printer::BambuLarge => "A1/P1/X1".into(),
        Printer::PrusaMk4 => "MK4".into(),
        Printer::Custom { width, depth } => format!("Custom {width:.0}×{depth:.0}"),
    }
}

fn drawer_line(plan: &Plan) -> String {
    let d = plan.drawer;
    let u = d.units;
    format!(
        "{} × {} × {} {} · {}",
        fmt_len(d.width, u),
        fmt_len(d.depth, u),
        fmt_len(d.height, u),
        u.suffix(),
        printer_short(&d.printer)
    )
}

/// The camera preset nearest the view, for the 3D / Top / Side control.
fn view_preset(s: &State) -> usize {
    if s.cam.pitch > 1.4 {
        1
    } else if s.cam.pitch < 0.3 {
        2
    } else {
        0
    }
}

/// The top bar; `inset` is the room the macOS window buttons need at its left (0 elsewhere).
pub fn titlebar(s: &State, inset: f32) -> El {
    let u = ui();
    let mut bar = row()
        .key("toolbar")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(BAR_H)
        .pl(if inset > 0.0 { inset + 14.0 } else { 12.0 })
        .pr(12.0)
        .gap(10.0)
        .center_y()
        .fill(u.bar)
        .border_sides([0.0, 0.0, 1.0, 0.0], u.line)
        .window_drag();
    if crate::IN_WINDOW_MENU {
        bar =
            bar.child(button(u, "app-menu", "≡", true).help("Menu").on_press(|s: &mut State| s.toggle(Overlay::Menu)));
    }
    let plan = s.plan();
    bar = match s.editing.and_then(|id| plan.bin(id)) {
        Some(b) => bar.child(
            row()
                .key("crumb")
                .gap(8.0)
                .center_y()
                .child(
                    button(u, "editor-back", "‹  Drawer", true)
                        .help("Back to the drawer (Esc)")
                        .on_press(|s: &mut State| s.stop_editing()),
                )
                .child(text("/").font(type_::BODY).color(u.muted))
                .child(el().size(12.0, 12.0).radius(3.0).fill(swatch(b.color)))
                .child(text(format!("Bin {}", b.id)).font(type_::TITLE).color(u.text))
                .child(chip_value(u, &plan.label(b))),
        ),
        None => {
            // The project's name opens the projects popover; the drawer line under it opens the
            // drawer setup.
            let name = row()
                .key("project-title")
                .px(6.0)
                .py(1.0)
                .gap(6.0)
                .center_y()
                .radius(u.radius_small)
                .fill(if s.overlay == Overlay::Projects { u.hover } else { Color::TRANSPARENT })
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("Projects")
                .help("Projects: open, new, rename, duplicate (⌘O)")
                .on_press(|s: &mut State| s.open_projects())
                .child(
                    text(s.project_name())
                        .key("project-name")
                        .font(TextStyle::new(13.5, 600.0))
                        .color(u.text)
                        .max_w(260.0)
                        .max_lines(1),
                )
                .child(text("⌄").font(TextStyle::new(13.5, 600.0)).color(u.muted).a11y_hidden());
            let drawer = row()
                .key("doc-title")
                .px(6.0)
                .py(1.0)
                .radius(u.radius_small)
                .fill(if s.overlay == Overlay::Setup { u.hover } else { Color::TRANSPARENT })
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("Drawer setup")
                .help("Drawer, printer and baseplate setup (⌘,)")
                .on_press(|s: &mut State| s.toggle(Overlay::Setup))
                .child(text(drawer_line(plan)).font(MONO_SMALL).color(u.muted));
            bar.child(
                col().key("doc").px(4.0).child(row().key("doc-name").child(name).child(el().grow(1.0))).child(drawer),
            )
        }
    };
    let views = if s.editing.is_some() {
        let top = s.top_down();
        segmented(
            u,
            "bin-views",
            vec![
                segment(u, "view-3d", "3D", !top && !s.side_on())
                    .help("Look at the bin from an angle; drag beside it to orbit")
                    .on_press(|s: &mut State| s.bin_view(false)),
                segment(u, "view-top", "Top", top)
                    .help("Look straight down to draw walls")
                    .on_press(|s: &mut State| s.bin_view(true)),
            ]
            .into_iter()
            .chain(s.editing.and_then(|id| s.plan().bin(id)).and_then(|b| (0..4).find(|&k| b.ext[k])).map(|side| {
                segment(u, "view-side", "Side", s.side_on())
                    .help("Look from beside the bin at its edge profiles")
                    .on_press(move |s: &mut State| s.bin_side_view(side))
            }))
            .collect(),
        )
    } else {
        let v = view_preset(s);
        segmented(
            u,
            "views",
            vec![
                segment(u, "cam-iso", "3D", v == 0)
                    .help("⌘1")
                    .on_press(|s: &mut State, tx: &mut Tx| Cmd::View3d.run(s, tx)),
                segment(u, "cam-top", "Top", v == 1)
                    .help("⌘2")
                    .on_press(|s: &mut State, tx: &mut Tx| Cmd::ViewTop.run(s, tx)),
                segment(u, "cam-side", "Side", v == 2)
                    .help("⌘3")
                    .on_press(|s: &mut State, tx: &mut Tx| Cmd::ViewSide.run(s, tx)),
            ],
        )
    };
    let (line, ok) = checks_line(s);
    let pill = row()
        .key("checks")
        .h(28.0)
        .px(11.0)
        .center()
        .radius(14.0)
        .border(1.0, if ok { u.chip_line } else { u.bad })
        .hover(u.hover)
        .press(u.press)
        .focusable(true)
        .label(line.clone())
        .help("Checks: support and the drawer's height")
        .on_press(|s: &mut State| s.toggle(Overlay::Checks))
        .child(text(line).font(type_::LABEL).color(if ok { u.ok } else { u.bad }).a11y_hidden());
    let end = if s.editing.is_some() {
        row()
            .key("editor-done")
            .h(28.0)
            .px(11.0)
            .gap(8.0)
            .center()
            .radius(u.radius_small)
            .fill(u.chip)
            .border(1.0, u.chip_line)
            .hover(u.hover)
            .press(u.press)
            .focusable(true)
            .label("Done")
            .help("Back to the drawer (Esc)")
            .on_press(|s: &mut State| s.stop_editing())
            .child(text("Done").font(type_::LABEL).color(u.text).a11y_hidden())
            .child(kbd(u, "esc"))
    } else {
        primary(u, "export", "Export kit")
            .help(export_help(s.plan().print.export))
            .on_press(|s: &mut State| s.toggle(Overlay::Export))
    };
    bar.child(el().grow(1.0))
        .child(views)
        .child(el().grow(1.0))
        .child(
            row()
                .key("palette-open")
                .h(28.0)
                .px(8.0)
                .gap(6.0)
                .center()
                .radius(u.radius_small)
                .fill(u.chip)
                .border(1.0, u.chip_line)
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("Command palette")
                .help("Commands and quick add (⌘K)")
                .on_press(|s: &mut State, tx: &mut Tx| Cmd::Palette.run(s, tx))
                .child(search_icon(12.0, u.muted))
                .child(kbd(u, "⌘K")),
        )
        .child(pill)
        .child(end)
}

fn chip_value(u: UiTheme, s: &str) -> El {
    row()
        .px(7.0)
        .h(20.0)
        .center()
        .radius(10.0)
        .fill(u.chip)
        .border(1.0, u.chip_line)
        .child(text(s.to_string()).font(MONO_SMALL).color(u.muted))
}

/// A small top view of a preset: its cells in its colour.
fn tile_icon(p: crate::BinPreset, color: Color, u: UiTheme) -> El {
    let cell = if p.w.max(p.d) > 2 { 13.0 } else { 16.0 };
    let mut icon = el().key("icon").size(p.w as f32 * cell, p.d as f32 * cell);
    for j in 0..p.d {
        for i in 0..p.w {
            if p.off.contains(&[i, j]) {
                continue;
            }
            // Row 0 is the front, at the bottom.
            icon = icon.child(
                el().absolute(i as f32 * cell, (p.d - 1 - j) as f32 * cell)
                    .size(cell - 1.0, cell - 1.0)
                    .radius(2.0)
                    .fill(color)
                    .border(1.0, Color { a: 0.75, ..crate::theme::hex(0x07162E, 1.0) }),
            );
        }
    }
    let _ = u;
    icon
}

/// The bins tray: drag a preset into the drawer, or click to add it.
fn tray(s: &State, u: UiTheme, viewport: Option<[f32; 4]>) -> El {
    let _ = s;
    // Rows of two rather than a grid: the web build's layout has no grid tracks.
    let tile_w = (TRAY_W - 2.0 * GAP - 8.0) / 2.0;
    let mut grid = col().key("tiles").w_full().gap(8.0);
    let mut line = row().gap(8.0);
    for (i, &p) in PRESETS.iter().enumerate() {
        let (w, dd, h) = (p.w, p.d, p.h);
        let kind = gridplanner_core::shape_kind(w, dd, p.off);
        let key = match kind {
            Some(k) => format!("preset-{k}-{w}x{dd}x{h}"),
            None => format!("preset-{w}x{dd}x{h}"),
        };
        let what = match kind {
            Some(k) => format!("{k}-shaped bin "),
            None => "Bin ".to_string(),
        };
        let tile = col()
            .key(key)
            .w(tile_w)
            .h(66.0)
            .gap(5.0)
            .center()
            .radius(u.radius_small)
            .fill(u.field)
            .border(1.0, u.chip_line)
            .hover(u.hover)
            .press(u.press)
            .label(format!("{what}{w} by {dd} by {h}"))
            .help("Drag into the drawer, or click to add")
            .child(tile_icon(p, swatch(i as u8), u))
            .child(text(p.name()).font(MONO_SMALL).color(u.muted))
            .on_drag(move |s: &mut State, drag: &mut Drag, _: &mut Tx| {
                crate::input::palette_drag(s, drag, p, viewport)
            });
        line = line.child(tile);
        if i % 2 == 1 || i + 1 == PRESETS.len() {
            grid = grid.child(std::mem::replace(&mut line, row().gap(8.0)));
        }
    }
    card(u, "tray")
        .pin(Some(GAP), Some(TOP), None, None)
        .w(TRAY_W)
        .gap(10.0)
        .child(caps(u, "Bins"))
        .child(grid)
        .child(note(u, "Drag into the drawer · click to add · ⌥-drag a side to resize"))
}

fn stepper(u: UiTheme, key: &str, label: &str, value: String, dec: fn(&mut State), inc: fn(&mut State)) -> El {
    let small = |k: &str, l: &str| {
        el().key(k.to_string())
            .size(26.0, 26.0)
            .center()
            .radius(u.radius_small - 2.0)
            .hover(u.hover)
            .press(u.press)
            .focusable(true)
            .label(format!("{l} {label}"))
            .child(text(l.to_string()).font(type_::TITLE).color(u.muted).a11y_hidden())
    };
    row()
        .key(key.to_string())
        .w_full()
        .h(34.0)
        .center_y()
        .child(text(label.to_string()).font(type_::BODY).color(u.muted).grow(1.0))
        .child(
            row()
                .key("box")
                .h(28.0)
                .center_y()
                .radius(u.radius_small)
                .fill(u.field)
                .border(1.0, u.chip_line)
                .child(small("dec", "−").on_press(dec))
                .child(text(value).font(MONO).color(u.text).w(92.0).align(rune::Align::Center))
                .child(small("inc", "+").on_press(inc)),
        )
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

/// A bin's outer size line: "92.5 × 41.5 × 21 mm + 4.4 lip".
fn body_text(plan: &Plan, b: &Bin) -> String {
    let u = plan.drawer.units;
    let [w, d] = plan.inside_span(b);
    format!(
        "{} × {} × {} {} + {} lip",
        fmt_len(w - 0.5, u),
        fmt_len(d - 0.5, u),
        fmt_len(b.h as f64 * UNIT, u),
        u.suffix(),
        fmt_len(gridplanner_core::LIP, u)
    )
}

/// One line saying what is inside a bin.
fn inside_summary(b: &Bin) -> String {
    let i = &b.inside;
    let mut parts = Vec::new();
    if !i.dividers.is_empty() {
        parts.push(plural(i.dividers.len() as i32, "divider"));
    }
    for kind in ItemKind::ALL {
        let n = i.items(kind).len();
        if n > 0 {
            parts.push(plural(n as i32, kind.name()));
        }
    }
    for q in &i.pockets {
        parts.push(if q.name.is_empty() { "a tool pocket".to_string() } else { format!("a pocket for {}", q.name) });
    }
    let mut out = if parts.is_empty() { "Empty inside".to_string() } else { format!("Inside: {}", parts.join(", ")) };
    if !b.has_room_inside() && !i.is_plain() {
        out.push_str(" · built plain until it's 2u or taller");
    }
    out
}

/// "✓ On the baseplate · lip 39.4 of 98 mm", or the bin's problems.
fn bin_status(u: UiTheme, plan: &Plan, b: &Bin) -> El {
    let d = plan.drawer;
    let mine: Vec<(u32, String)> = problems(plan).into_iter().filter(|i| i.0 == b.id).collect();
    if mine.is_empty() {
        let at = if b.z == 0 { "On the baseplate".to_string() } else { format!("Stacked at {}u", b.z) };
        let lip = format!(
            "lip {} of {} {}",
            fmt_len(plan.top_mm(b), d.units),
            fmt_len(d.usable_height(), d.units),
            d.units.suffix()
        );
        return text(format!("✓ {at} · {lip}")).key("ok").font(SMALL).color(u.ok).wrap();
    }
    mine.iter().enumerate().fold(col().key("issues").gap(4.0), |c, (k, i)| {
        c.child(text(format!("✕ {}", i.1)).key(format!("issue-{k}")).font(SMALL).color(u.bad).wrap())
    })
}

/// The inspector: only while a bin is selected.
fn inspector(s: &State, u: UiTheme, b: &Bin, max_h: f32) -> El {
    let plan = s.plan();
    let id = b.id;
    let editing = s.editing.is_some();
    let head = row()
        .key("bin-title")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(el().size(14.0, 14.0).radius(4.0).fill(swatch(b.color)))
        .child(text(format!("Bin {}", b.id)).font(TextStyle::new(14.0, 600.0)).color(u.text))
        .child(chip_value(u, &plan.label(b)))
        .child(el().grow(1.0))
        .child(
            el().key("bin-more")
                .size(26.0, 24.0)
                .center()
                .radius(u.radius_small)
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("More bin actions")
                .on_press(|s: &mut State| s.toggle(Overlay::BinMenu))
                .child(text("⋯").font(type_::TITLE).color(u.muted).a11y_hidden()),
        );
    let resize: [fn(&mut State); 6] = if editing {
        [
            |s| s.resize_edited(-1, 0, 0),
            |s| s.resize_edited(1, 0, 0),
            |s| s.resize_edited(0, -1, 0),
            |s| s.resize_edited(0, 1, 0),
            |s| s.resize_edited(0, 0, -1),
            |s| s.resize_edited(0, 0, 1),
        ]
    } else {
        [
            |s| s.resize_selected(-1, 0, 0),
            |s| s.resize_selected(1, 0, 0),
            |s| s.resize_selected(0, -1, 0),
            |s| s.resize_selected(0, 1, 0),
            |s| s.resize_selected(0, 0, -1),
            |s| s.resize_selected(0, 0, 1),
        ]
    };
    let mut c = card(u, "inspector")
        .pin(None, Some(TOP), Some(GAP), None)
        .w(INSPECTOR_W)
        .gap(2.0)
        .child(if editing { caps(u, "Size").mb(6.0) } else { head.mb(8.0) })
        .child(stepper(u, "w", "Width", size_text(plan, b, 0), resize[0], resize[1]))
        .child(stepper(u, "d", "Depth", size_text(plan, b, 1), resize[2], resize[3]))
        .child(stepper(u, "h", "Height", format!("{}u", b.h), resize[4], resize[5]))
        .child(text(body_text(plan, b)).key("body").font(MONO_SMALL).color(u.muted).mt(6.0).mb(8.0));
    if editing {
        let i = &b.inside;
        let rowv = |k: &str, label: &str, v: String| {
            row()
                .key(k.to_string())
                .w_full()
                .h(28.0)
                .center_y()
                .child(text(label.to_string()).font(type_::BODY).color(u.muted).grow(1.0))
                .child(text(v).font(MONO).color(u.text))
        };
        if b.ext.iter().any(|e| *e) {
            c = c.child(sep(u).mb(10.0)).child(edges_section(u, plan, b));
        }
        c = c
            .child(sep(u).mb(10.0))
            .child(caps(u, "Inside").mb(4.0))
            .child(rowv("walls", "Walls", i.dividers.len().to_string()))
            .child(rowv("cells", "Cells", b.cell_list().len().to_string()))
            .child(rowv("tab", "Label tabs", i.tabs.len().to_string()))
            .child(rowv("scoop-row", "Scoops", i.scoops.len().to_string()));
        if let Some((kind, k)) = s.item
            && let Some(it) = i.items(kind).get(k)
        {
            let fp = plan.footprint(b);
            let wall = match i.run_of(&fp, it) {
                Some(r) if r.outer => it.facing.wall_name().to_string(),
                _ => "a divider".to_string(),
            };
            let name = if kind == ItemKind::Tab { "Label tab" } else { "Scoop" };
            c = c.child(sep(u).my(8.0)).child(caps(u, name).mb(4.0));
            if kind == ItemKind::Tab {
                c = c.child(label_field(s, u, plan, b, it));
            }
            c = c.child(rowv("item-wall", "On", wall)).child(rowv(
                "item-width",
                "Width",
                format!("{} {}", fmt_len(it.width(), plan.drawer.units), plan.drawer.units.suffix()),
            ));
            c = c.child(
                button(u, "item-delete", &format!("Delete {}  ⌫", kind.name()), true)
                    .mt(6.0)
                    .on_press(|s: &mut State| s.delete_item()),
            );
        }
        c = c.child(sep(u).my(8.0)).child(pockets_section(s, u, plan, b));
        c = c.child(sep(u).my(8.0)).child(colours_section(u, plan, b));
        if !b.has_room_inside() {
            c = c.child(note(u, "Dividers, label tabs, scoops and pockets need a bin 2u or taller.").mt(6.0));
        }
        return c.child(bin_status(u, plan, b).mt(8.0)).scroll(ScrollSpec::default()).max_h(max_h);
    }
    let edges = plan.edge_summary(b);
    if !edges.is_empty() {
        c = c.child(note(u, &format!("Floating: {edges}")).mt(4.0));
    }
    c = c.child(bin_status(u, plan, b)).child(note(u, &inside_summary(b)).mt(4.0));
    c = c.child(sep(u).my(10.0)).child(colours_section(u, plan, b));
    c.child(
        row()
            .key("edit-bin")
            .w_full()
            .h(32.0)
            .mt(12.0)
            .gap(8.0)
            .center()
            .radius(u.radius_small)
            .fill(u.chip)
            .border(1.0, u.chip_line)
            .hover(u.hover)
            .press(u.press)
            .focusable(true)
            .label("Edit inside")
            .help("Zoom in on the bin to draw dividers and place label tabs and scoops (or double-click it)")
            .on_press(move |s: &mut State| s.edit_bin(id))
            .child(text("Edit inside").font(type_::LABEL).color(u.text).a11y_hidden())
            .child(kbd(u, "↵")),
    )
}

/// What the picked label tab says and how it is turned, and under it how large that comes out or why it can't be
/// engraved.
fn label_field(s: &State, u: UiTheme, plan: &Plan, b: &Bin, it: &WallItem) -> El {
    let size = gridplanner_geom::label_size(&plan.footprint(b), &b.inside, it);
    let bad = matches!(size, Some(Err(_)));
    let stale = (!s.label_fresh()).then(|| TextEdit::new(it.text.to_string()));
    let input = text_input(stale.as_ref().unwrap_or(&s.label), type_::BODY)
        .key("label-text")
        .label("Label text")
        .placeholder("Text on the tab", u.muted)
        .color(u.text)
        .single_line()
        .max_len(LABEL_MAX)
        .w(0.0)
        .grow(1.0)
        .h(28.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(u.radius_small)
        .fill(u.field)
        .border(1.0, if bad { u.bad } else { u.chip_line })
        .focus_border(if bad { u.bad } else { u.accent })
        .on_edit(|s: &mut State| s.label_edit())
        .on_input_change(|s: &mut State, _: &mut Tx| s.apply_label())
        .on_submit(|_: &mut State, tx: &mut Tx| tx.blur());
    let turn = button(u, "label-turn", &format!("↻ {}°", it.turn.degrees()), true)
        .w(64.0)
        .px(0.0)
        .label(format!("Rotate text, now {}°", it.turn.degrees()))
        .help("Turn the text a quarter clockwise (R)")
        .on_press(|s: &mut State| s.turn_label());
    let line = row().key("label-line").w_full().gap(6.0).child(input).child(turn);
    let c = col().key("label-row").w_full().gap(4.0).mb(4.0).child(line);
    match size {
        Some(Ok(cap)) => {
            let units = plan.drawer.units;
            let how = b.colours_built().text.map_or("Engraved".to_string(), |f| format!("Flush, in filament {f}"));
            c.child(note(u, &format!("{how}, capitals {} {} tall", fmt_len(cap, units), units.suffix())))
        }
        Some(Err(e)) => c.child(text(format!("✕ {}", e.message())).key("label-bad").font(SMALL).color(u.bad).wrap()),
        None => c,
    }
}

/// The bin editor's tool pockets: adding one from an SVG, and the picked one's depth, clearance,
/// turn and finger holes.
fn pockets_section(s: &State, u: UiTheme, plan: &Plan, b: &Bin) -> El {
    let units = plan.drawer.units;
    let len = |mm: f64| format!("{} {}", fmt_len(mm, units), units.suffix());
    let n = b.inside.pockets.len();
    let mut c = col().key("pockets").w_full().gap(2.0).child(
        row()
            .key("pockets-head")
            .w_full()
            .center_y()
            .child(caps(u, "Tool pockets").grow(1.0))
            .child(text(n.to_string()).font(MONO).color(u.text)),
    );
    c = c.child(
        button(u, "pocket-add", "Add pocket from SVG…", true)
            .mt(4.0)
            .help("A traced tool outline (Tracefinity's tool.svg, Tooltrace, Inkscape) sunk into the bin, filled solid; or drop an SVG on the view")
            .on_press(|s: &mut State, tx: &mut Tx| import_pocket(s, tx)),
    );
    let Some(i) = s.pocket.filter(|&i| i < n) else {
        if n > 0 {
            c = c.child(note(u, "Click a pocket to pick it; drag it to move it.").mt(4.0));
        }
        return c;
    };
    let q = &b.inside.pockets[i];
    let size = q.size();
    let name = if q.name.is_empty() { format!("Pocket {}", i + 1) } else { q.name.clone() };
    c = c
        .child(text(name).key("pocket-name").font(type_::LABEL).color(u.text).mt(8.0).wrap())
        .child(note(u, &format!("{} × {} tool", len(size[0]), len(size[1]))))
        .child(stepper(u, "pocket-depth", "Depth", len(q.depth), |s| s.pocket_depth(-1.0), |s| s.pocket_depth(1.0)))
        .child(stepper(
            u,
            "pocket-clearance",
            "Clearance",
            len(q.clearance),
            |s| s.pocket_clearance(-0.1),
            |s| s.pocket_clearance(0.1),
        ))
        .child(stepper(
            u,
            "pocket-turn",
            "Turn",
            format!("{}°", q.angle.round()),
            |s| s.pocket_turn(-15.0),
            |s| s.pocket_turn(15.0),
        ))
        .child(
            row()
                .key("pocket-actions")
                .w_full()
                .gap(6.0)
                .mt(2.0)
                .child(
                    button(u, "pocket-turn-90", "Turn 90°", true)
                        .grow(1.0)
                        .on_press(|s: &mut State| s.pocket_turn(90.0)),
                )
                .child(
                    button(u, "pocket-delete", "Delete  ⌫", true).grow(1.0).on_press(|s: &mut State| s.delete_pocket()),
                ),
        );
    let k = s.finger.min(q.fingers.len().saturating_sub(1));
    let fd = q.fingers.get(k).map_or(0.0, |f| f.d);
    c = c
        .child(
            row()
                .key("finger-head")
                .w_full()
                .h(28.0)
                .mt(6.0)
                .center_y()
                .child(text("Finger holes").font(type_::BODY).color(u.muted).grow(1.0))
                .child(text(format!("{} of {}", k + 1, q.fingers.len())).font(MONO).color(u.text)),
        )
        .child(stepper(u, "finger-size", "Size", len(fd), |s| s.finger_size(-2.0), |s| s.finger_size(2.0)))
        .child(
            row()
                .key("finger-actions")
                .w_full()
                .gap(6.0)
                .mt(2.0)
                .child(
                    button(u, "finger-add", "Add finger hole", true).grow(1.0).on_press(|s: &mut State| s.add_finger()),
                )
                .child(
                    button(u, "finger-remove", "Remove", q.fingers.len() > 1)
                        .help("Every pocket keeps at least one finger hole, to lift the tool out")
                        .on_press(|s: &mut State| s.remove_finger()),
                ),
        );
    let [top, floor, finger] = q.levels(b.h);
    let deep = top - floor;
    if q.depth > deep + 1e-6 {
        c = c.child(note(u, &format!("Only {} deep in a {}u bin: it stops at the floor.", len(deep), b.h)).mt(4.0));
    }
    if floor - finger > 1e-6 {
        c = c.child(note(u, &format!("Finger holes go {} deeper than the pocket.", len(floor - finger))).mt(2.0));
    } else {
        c = c.child(note(u, "Finger holes stop at the floor with the pocket.").mt(2.0));
    }
    if let Some(e) = b.inside.pocket_problem(&plan.footprint(b), Some(i), q) {
        c = c.child(
            text(format!("✕ Cut short: {}", e.message())).key("pocket-bad").font(SMALL).color(u.bad).mt(4.0).wrap(),
        );
    }
    c
}

/// `s` with its first letter a capital.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// What the bin prints in: its top's filament and height and, if it has pockets or label text, theirs.
/// Filament 1 is the bin's own, shown in its colour; text in it is only engraved.
fn colours_section(u: UiTheme, plan: &Plan, b: &Bin) -> El {
    let units = plan.drawer.units;
    let pick = |key: &str, what: &str, own: &str, now: u8, set: fn(&mut State, u8)| {
        let mut r = row()
            .key(key.to_string())
            .w_full()
            .h(30.0)
            .gap(3.0)
            .center_y()
            .child(text(what.to_string()).font(type_::BODY).color(u.muted).grow(1.0));
        for f in 1..=FILAMENTS {
            let on = f == now;
            let c = if f == 1 { COLORS[b.color as usize % COLORS.len()] } else { crate::filament_colour(f) };
            let pale = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11 > 0.5;
            let ink = if pale { [0.05, 0.08, 0.12, 1.0] } else { [1.0; 4] };
            // A ring round the one it has, clear of it so it shows on a swatch of any colour.
            r = r.child(
                el().key(format!("{key}-{f}"))
                    .size(26.0, 26.0)
                    .center()
                    .radius(7.0)
                    .border(2.0, if on { u.text } else { Color::TRANSPARENT })
                    .focusable(true)
                    .label(if f == 1 { format!("{what}: {own}") } else { format!("{what}: filament {f}") })
                    .help(if f == 1 { capital(own) } else { format!("Filament {f}") })
                    .checked(on)
                    .on_press(move |s: &mut State| set(s, f))
                    .child(
                        el().key("fill")
                            .size(18.0, 18.0)
                            .center()
                            .radius(4.0)
                            .fill(crate::theme::from_srgb(c))
                            .border(1.0, u.chip_line)
                            .child(text(f.to_string()).font(SMALL).color(crate::theme::from_srgb(ink)).a11y_hidden()),
                    ),
            );
        }
        r
    };
    const OWN: &str = "same as the bin";
    let Colours { rim, pocket, text: letters } = b.colours_built();
    let mut c = col().key("colours").w_full().gap(2.0).child(caps(u, "Filaments").mb(2.0));
    c = c.child(pick("rim", "Top", OWN, rim.map_or(1, |r| r.filament), State::set_rim));
    if let Some(r) = rim {
        let height = format!("{} {}", fmt_len(r.height, units), units.suffix());
        c = c.child(stepper(u, "rim-height", "Top height", height, |s| s.step_rim(false), |s| s.step_rim(true)));
    }
    if b.has_room_inside() && !b.inside.pockets.is_empty() {
        c = c.child(pick("lining", "Pockets", OWN, pocket.map_or(1, |l| l.filament), State::set_lining));
        if let Some(l) = pocket {
            let part = |key: &str, label: &str, walls: bool| {
                segment(u, key, label, l.walls == walls).on_press(move |s: &mut State| {
                    s.set_colours(|c| {
                        if let Some(l) = &mut c.pocket {
                            l.walls = walls;
                        }
                    })
                })
            };
            let parts = vec![part("lining-floor", "Floor", false), part("lining-walls", "Floor + walls", true)];
            c = c.child(row().key("lining-part").w_full().center_y().justify_end().child(segmented(u, "part", parts)));
        }
    }
    let texts = b.inside.tabs.iter().any(|t| !t.text.is_empty());
    if b.has_room_inside() && b.inside.pockets.is_empty() && texts {
        let own = "engraved, same as the bin";
        c = c.child(pick("text", "Label text", own, letters.unwrap_or(1), State::set_text_filament));
    }
    if rim.is_some() || pocket.is_some() || letters.is_some() {
        c = c.child(note(u, "Each colour is its own part in the slicer. Pick any filament for it there.").mt(4.0));
        if plan.bins.iter().any(|o| o.colours != b.colours) {
            c = c.child(
                button(u, "colours-all", "Use for every bin", true)
                    .mt(4.0)
                    .on_press(|s: &mut State| s.colours_to_all()),
            );
        }
    }
    c
}

/// The bin editor's edge profiles: for each extended side, whether it stands straight in its
/// partial cell or floats over it with a chamfered, coved or stepped underside, and its angle,
/// radius or height; then whether it prints without supports.
fn edges_section(u: UiTheme, plan: &Plan, b: &Bin) -> El {
    let ext = plan.ext_mm(b);
    let mut c = col().key("edges").w_full().gap(4.0).child(caps(u, "Edges").mb(2.0));
    for side in (0..4).filter(|&k| b.ext[k]) {
        let p = b.edges[side];
        let name = ["Left", "Front", "Right", "Back"][side];
        let segs = EDGE_KINDS
            .into_iter()
            .map(|kind| {
                let on = p.same_kind(&kind);
                segment(u, &format!("edge-{side}-{}", kind.name().to_lowercase()), kind.name(), on)
                    .h(22.0)
                    .px(7.0)
                    .help(match kind {
                        EdgeProfile::Straight => "Walls and feet go down into the partial cell",
                        EdgeProfile::Chamfer { .. } => "Floats over the partial cell on a sloped underside",
                        EdgeProfile::Cove { .. } => "Floats over the partial cell on a curved underside",
                        _ => "Floats over the partial cell on a flat underside (needs supports when wide)",
                    })
                    .on_press(move |s: &mut State| {
                        s.set_edge(side, move |old| if old.same_kind(&kind) { old } else { kind })
                    })
            })
            .collect();
        c = c
            .child(
                text(format!("{name} +{}", gridplanner_core::fmt_mm(plan.drawer.units.from_mm(ext[side]))))
                    .key(format!("edge-{side}"))
                    .font(type_::BODY)
                    .color(u.muted)
                    .mt(2.0),
            )
            .child(segmented(u, &format!("edge-kind-{side}"), segs));
        if let Some((v, unit)) = p.value() {
            let label = match p {
                EdgeProfile::Chamfer { .. } => "Angle",
                EdgeProfile::Cove { .. } => "Radius",
                _ => "Height",
            };
            let small = |k: &str, l: &str, steps: i32| {
                el().key(k.to_string())
                    .size(24.0, 24.0)
                    .center()
                    .radius(u.radius_small - 2.0)
                    .hover(u.hover)
                    .press(u.press)
                    .focusable(true)
                    .label(format!("{l} {name} {label}"))
                    .on_press(move |s: &mut State| s.set_edge(side, move |p| p.nudged(steps)))
                    .child(text(l.to_string()).font(type_::TITLE).color(u.muted).a11y_hidden())
            };
            c = c.child(
                row()
                    .key(format!("edge-value-{side}"))
                    .w_full()
                    .h(30.0)
                    .center_y()
                    .child(text(label).font(SMALL).color(u.muted).pl(12.0).grow(1.0))
                    .child(
                        row()
                            .key("box")
                            .h(26.0)
                            .center_y()
                            .radius(u.radius_small)
                            .fill(u.field)
                            .border(1.0, u.chip_line)
                            .child(small("dec", "−", -1))
                            .child(
                                text(format!("{} {unit}", gridplanner_core::fmt_mm(v)))
                                    .font(MONO)
                                    .color(u.text)
                                    .w(72.0)
                                    .align(rune::Align::Center),
                            )
                            .child(small("inc", "+", 1)),
                    ),
            );
        }
    }
    if b.floating().iter().any(Option::is_some) {
        let notes = plan.edge_notes(b);
        if notes.is_empty() {
            c = c
                .child(text("✓ Floating edges print without supports").key("edges-ok").font(SMALL).color(u.ok).mt(2.0));
        }
        for (k, n) in notes.into_iter().enumerate() {
            c = c.child(text(format!("! {n}")).key(format!("edge-note-{k}")).font(SMALL).color(u.text).wrap());
        }
    }
    c
}

/// The bin editor's floating tool strip.
fn tool_strip(s: &State, u: UiTheme, b: &Bin, window_w: f32) -> El {
    let i = &b.inside;
    let mut strip = row()
        .key("tool-strip")
        .h(44.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(u.radius)
        .fill(if u.blur > 0.0 { u.panel } else { u.panel_solid })
        .border(1.0, u.panel_line)
        .shadow(12.0, 32.0, u.shadow)
        .backdrop_blur(u.blur)
        .child(
            toggle(u, "mode-walls", Some(Tool::Walls), "Wall", s.tool == Tool::Walls)
                .help("Drag across the bin to draw a wall")
                .on_press(|s: &mut State| s.set_tool(Tool::Walls)),
        )
        .child(
            toggle(u, "mode-cells", Some(Tool::Paint), "Paint cells", s.tool == Tool::Paint)
                .help("Turn cells off or on to make an L, U or any shape")
                .on_press(|s: &mut State| s.set_tool(Tool::Paint)),
        )
        .child(el().w(1.0).h(22.0).fill(u.line));
    if b.has_room_inside() {
        let segs = DividerGrid::ALL
            .into_iter()
            .map(|g| {
                segment(u, &format!("grid-{}", g.step()), g.name(), i.grid == g)
                    .on_press(move |s: &mut State| s.edit_inside(|i, _| i.grid = g))
            })
            .collect();
        let n = i.dividers.len();
        strip = strip
            .child(text("Snap").font(SMALL).color(u.muted).ml(2.0))
            .child(segmented(u, "divider-grid", segs))
            .child(el().w(1.0).h(22.0).fill(u.line))
            .child(
                toggle(u, "label-tab", Some(Tool::Tab), "Label", s.tool == Tool::Tab)
                    .help("Click any wall to add a Gridfinity-style label tab; click one to pick it, double-click it to type what it says, drag it to slide or resize it")
                    .on_press(|s: &mut State| s.set_tool(Tool::Tab)),
            )
            .child(
                toggle(u, "scoop", Some(Tool::Scoop), "Scoop", s.tool == Tool::Scoop)
                    .help("Click any wall to add a finger scoop; click one to pick it, drag it to slide or resize it")
                    .on_press(|s: &mut State| s.set_tool(Tool::Scoop)),
            )
            .child(el().w(1.0).h(22.0).fill(u.line))
            .child({
                let t = toggle(u, "dividers-clear", None, "Clear", false).help("Remove every divider");
                if n > 0 {
                    t.on_press(|s: &mut State| {
                        s.item = None;
                        s.edit_inside(|i, _| i.clear_dividers());
                    })
                } else {
                    t.disabled(true).opacity(0.5)
                }
            });
    } else {
        strip = strip.child(text("Walls, tab and scoop need 2u or taller").font(SMALL).color(u.muted).px(6.0));
    }
    // Centred over the view; its width is known only after layout, so estimate it.
    let w = if b.has_room_inside() { 640.0 } else { 520.0 };
    strip.pin(Some(((window_w - w) / 2.0).max(GAP)), Some(TOP), None, None)
}

/// With the Label or Scoop tool, why the tab or scoop the pointer would add can't go there (its
/// ghost shows red), for the hint line.
fn blocked_reason(s: &State) -> Option<String> {
    if let Some(why) = pocket_reason(s) {
        return Some(why);
    }
    let kind = s.tool.item()?;
    let b = s.editing.and_then(|id| s.plan().bin(id))?;
    if !b.has_room_inside() || s.gesture != crate::Gesture::Idle {
        return None;
    }
    let e = s.ghost?.result.err()?;
    Some(format!("Can't add a {} here: {}", kind.name(), e.message()))
}

/// In the bin editor, why the pocket being dragged can't go where it is (its outline shows red),
/// or why the picked one is cut short, for the hint line.
fn pocket_reason(s: &State) -> Option<String> {
    let b = s.editing.and_then(|id| s.plan().bin(id))?;
    let fp = s.plan().footprint(b);
    let (index, q) = match s.gesture {
        crate::Gesture::PocketMove { index, pos, .. } => {
            let mut q = b.inside.pockets.get(index)?.clone();
            q.pos = pos;
            (index, q)
        }
        crate::Gesture::FingerDrag { index, finger, at, .. } => {
            let mut q = b.inside.pockets.get(index)?.clone();
            q.fingers.get_mut(finger)?.at = at;
            (index, q)
        }
        crate::Gesture::Idle => (s.pocket?, b.inside.pockets.get(s.pocket?)?.clone()),
        _ => return None,
    };
    let e = b.inside.pocket_problem(&fp, Some(index), &q)?;
    Some(if s.gesture == crate::Gesture::Idle {
        format!("This pocket is cut short: {}", e.message())
    } else {
        format!("Can't put the pocket here: {}", e.message())
    })
}

/// The hint line: what the mouse does right now.
fn hint(s: &State) -> &'static str {
    if s.editing.is_some() && s.tool == Tool::Paint {
        "Click or drag over cells to turn them off or on · drag beside the bin to orbit · esc returns"
    } else if s.editing.is_some() && s.over.is_some_and(|o| o.0 == ItemKind::Tab) && s.tool != Tool::Scoop {
        "Click to pick it · double-click or ↵ to type its label · drag to slide or resize it with the Label tool · ⌫ deletes"
    } else if s.editing.is_some() && s.over.is_some() {
        if s.tool.item().is_some() {
            "Click to pick it · drag to slide it, its end to resize · ⌫ deletes the picked one · esc returns"
        } else {
            "Click to pick it: arrows slide it, ⌥-arrows resize, ⌫ deletes · drag from here to draw a wall · esc returns"
        }
    } else if s.editing.is_some() && s.tool.item().is_some() {
        "Click a highlighted wall to add · drag one to slide it, its end to resize · ⌫ deletes · esc returns"
    } else if s.editing.and_then(|id| s.plan().bin(id)).is_some_and(|b| !b.inside.pockets.is_empty()) {
        "Drag a pocket to move it · drag its finger hole round its edge · drag elsewhere to draw a wall · esc returns"
    } else if s.editing.is_some() {
        "Drag across the bin to draw a wall · drag a wall to move it · click a wall to delete it · esc returns"
    } else {
        "Drag to move · ⌥-drag a side to resize · drag empty space to orbit · shift-drag or middle-drag to pan · ? for keys"
    }
}

/// The title block: the drawing's facts in the bottom-right corner.
fn title_block(s: &State, u: UiTheme) -> El {
    let plan = s.plan();
    let d = plan.drawer;
    let layout = PlateLayout::new(&d);
    let issues = problems(plan);
    let cell = |k: &str, label: &str, value: String, color: Color| {
        col()
            .key(k.to_string())
            .w(118.0)
            .px(8.0)
            .py(5.0)
            .gap(1.0)
            .border(0.5, u.title_line)
            .child(text(label.to_string()).font(TextStyle::new(9.0, 500.0).tracking(0.5)).color(u.muted))
            .child(text(value).font(MONO_SMALL).color(color))
    };
    let un = d.units;
    let inside = format!("{}×{}×{}", fmt_len(d.width, un), fmt_len(d.depth, un), fmt_len(d.height, un));
    let pieces = if d.have_baseplate { "YOURS".to_string() } else { format!("{} PIECES", layout.pieces.len()) };
    let (plates, filament) = match &s.estimate.summary {
        Some(sum) => {
            let (g, _) = sum.weight();
            let time = sum.minutes().map_or(String::new(), |m| format!(" · ~{}", fmt_minutes(m)));
            (format!("{} PLATES", sum.plates.len()), format!("{g:.0} G{time}").to_uppercase())
        }
        None => ("…".into(), "…".into()),
    };
    let checks = if issues.is_empty() {
        ("ALL FIT ✓".to_string(), u.ok)
    } else {
        (plural(issues.len() as i32, "issue").to_uppercase(), u.bad)
    };
    let r = |a: El, b: El, c: El| row().child(a).child(b).child(c);
    col()
        .key("title-block")
        .pin(None, None, Some(GAP), Some(GAP))
        .fill(if u.blur > 0.0 { u.panel } else { u.panel_solid })
        .border(1.5, u.title_line)
        .backdrop_blur(u.blur)
        .child(
            row()
                .key("tb-head")
                .w_full()
                .px(10.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .border_sides([0.0, 0.0, 2.0, 0.0], u.accent)
                .child(mark(16.0))
                .child(text("GRIDPLANNER").font(TextStyle::new(14.0, 700.0).tracking(1.6)).color(u.text)),
        )
        .child(r(
            cell("tb-inside", "INSIDE", inside, u.text),
            cell("tb-printer", "PRINTER", printer_short(&d.printer).to_uppercase(), u.text),
            cell("tb-base", "BASEPLATE", pieces, u.text),
        ))
        .child(r(
            cell("tb-kit", "KIT", format!("{} BINS", plan.bins.len()), u.text),
            cell("tb-plates", "PLATES", plates, u.text),
            cell("tb-checks", "CHECKS", checks.0, checks.1),
        ))
        .child(row().child(cell("tb-filament", "FILAMENT · TIME", filament, u.text).w(354.0)))
}

/// Everything that floats over the 3D view.
pub fn floating(s: &State, viewport: Option<[f32; 4]>, window: (f32, f32), title_rect: Option<[f32; 4]>) -> Vec<El> {
    let u = ui();
    let mut out = Vec::new();
    let editing = s.editing.and_then(|id| s.plan().bin(id));
    match editing {
        Some(b) => out.push(tool_strip(s, u, b, window.0)),
        None => out.push(tray(s, u, viewport)),
    }
    if let Some(b) = s.selected.and_then(|id| s.plan().bin(id)) {
        // In the bin editor it reaches down to the title block at most, and scrolls.
        let bottom = title_rect.map_or(window.1 - 200.0, |r| r[1]) - GAP;
        out.push(inspector(s, u, b, (bottom - TOP).max(200.0)));
    }
    let (line, color) = match blocked_reason(s) {
        Some(why) => (why, u.bad),
        None => (hint(s).to_string(), u.hint),
    };
    out.push(
        text(line.to_uppercase())
            .key("hint")
            .font(TextStyle::new(11.0, 500.0).tracking(0.7))
            .color(color)
            .max_w((window.0 - TITLE_BLOCK_W - 3.0 * GAP - 4.0).max(0.0))
            .max_lines(1)
            .pin(Some(GAP + 4.0), None, None, Some(GAP + 4.0)),
    );
    out.push(title_block(s, u));
    if let Some(field) = &s.link {
        out.push(link_popover(u, field));
    }
    if s.overlay != Overlay::None {
        // A press anywhere outside the open popover or menu closes it.
        out.push(
            el().key("scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(u.scrim)
                .on_press(|s: &mut State| s.toggle(Overlay::None)),
        );
        out.push(match s.overlay {
            Overlay::Setup => setup(s, u),
            Overlay::Menu => app_menu(s, u),
            Overlay::Palette => palette(s, u, window),
            Overlay::Context { id, x, y } => {
                bin_menu(s, u, id).pin(Some(x.min(window.0 - 250.0)), Some(y.min(window.1 - 300.0)), None, None)
            }
            Overlay::BinMenu => {
                let id = s.selected.unwrap_or(0);
                bin_menu(s, u, id).pin(None, Some(TOP + 40.0), Some(GAP + 10.0), None)
            }
            Overlay::Export => export_panel(s, u, window),
            Overlay::Shortcuts => shortcuts(u, window),
            Overlay::Checks => checks(s, u),
            Overlay::Projects => projects_popover(s, u, window.1),
            Overlay::None => el(),
        });
    }
    // Over any popover and its scrim, so its Undo and close stay reachable.
    if let Some(t) = toast(s, u, window, title_rect) {
        out.push(t);
    }
    out
}

/// The title block's outer width.
const TITLE_BLOCK_W: f32 = 357.0;
/// The widest a toast grows before its message wraps.
const TOAST_MAX_W: f32 = 440.0;
/// The narrowest gap beside the tray a toast squeezes into before it moves above the title block.
const TOAST_MIN_W: f32 = 240.0;

/// Where a toast goes and how wide it is, as (left, bottom, width) in window points: in the free
/// band along the bottom between the tray (in the drawer) and the title block, centred and above
/// the hint line; or, in a window too narrow for that band, right above the title block at its
/// width. `want` is the width the message would like.
pub fn toast_place(window: (f32, f32), editing: bool, title_block_top: Option<f32>, want: f32) -> (f32, f32, f32) {
    let left = if editing { GAP } else { GAP + TRAY_W + GAP };
    let right = window.0 - GAP - TITLE_BLOCK_W - GAP;
    let band = right - left;
    if band >= TOAST_MIN_W {
        let w = want.clamp(TOAST_MIN_W.min(band), band.min(TOAST_MAX_W));
        (left + (band - w) / 2.0, GAP + 30.0, w)
    } else {
        let w = TITLE_BLOCK_W.min(window.0 - 2.0 * GAP);
        let top = title_block_top.unwrap_or(window.1 - GAP - 150.0);
        (window.0 - GAP - w, window.1 - top + 10.0, w)
    }
}

/// The transient message about the last action, with an Undo for a deleted project and a close
/// button. It goes away on its own (`crate::TOAST_SECS`).
fn toast(s: &State, u: UiTheme, window: (f32, f32), title_block: Option<[f32; 4]>) -> Option<El> {
    let msg = s.status.as_ref()?;
    let undo = s.undo_toast.as_deref() == Some(msg.as_str());
    // About 6.4 points a character at this size, plus padding, the close button and Undo.
    let want = msg.chars().count() as f32 * 6.4 + 24.0 + 30.0 + if undo { 66.0 } else { 0.0 };
    let (x, bottom, w) = toast_place(window, s.editing.is_some(), title_block.map(|r| r[1]), want);
    let mut t = row()
        .key("status")
        .pin(Some(x), None, None, Some(bottom))
        .w(w)
        .pl(12.0)
        .pr(6.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(u.radius)
        .fill(u.panel_solid)
        .border(1.0, u.panel_line)
        .shadow(10.0, 24.0, u.shadow)
        .child(text(msg.clone()).key("status-text").font(SMALL).color(u.text).wrap().w(0.0).grow(1.0));
    if undo {
        t = t.child(
            row()
                .key("status-undo")
                .h(24.0)
                .px(10.0)
                .center()
                .radius(u.radius_small)
                .border(1.0, u.accent)
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("Undo")
                .on_press(|s: &mut State| s.undo_delete_project())
                .child(text("Undo").font(type_::LABEL).color(u.text).a11y_hidden()),
        );
    }
    Some(
        t.child(
            el().key("status-close")
                .size(24.0, 24.0)
                .center()
                .radius(4.0)
                .hover(u.hover)
                .focusable(true)
                .label("Dismiss")
                .on_press(|s: &mut State| s.status = None)
                .child(text("×").font(type_::BODY).color(u.muted).a11y_hidden()),
        ),
    )
}

/// Where a share link is pasted, with Open and Cancel.
fn link_popover(u: UiTheme, field: &TextEdit) -> El {
    let input = text_input(field, type_::BODY)
        .key("link-input")
        .label("Share link")
        .placeholder("Paste a GridPlanner share link", u.muted)
        .color(u.text)
        .single_line()
        .w(0.0)
        .grow(1.0)
        .h(28.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(u.radius_small)
        .fill(u.field)
        .border(1.0, u.chip_line)
        .focus_border(u.accent)
        .on_edit(|s: &mut State| s.link.get_or_insert_with(|| TextEdit::new(String::new())))
        .on_submit(|s: &mut State, _: &mut Tx| s.open_link_field());
    card(u, "link-row")
        .pin(Some(70.0), Some(BAR_H + 6.0), None, None)
        .w(520.0)
        .gap(10.0)
        .child(caps(u, "Open a share link"))
        .child(
            row()
                .key("link-line")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(input)
                .child(button(u, "link-open", "Open", true).on_press(|s: &mut State| s.open_link_field()))
                .child(button(u, "link-cancel", "Cancel", true).on_press(|s: &mut State| s.link = None)),
        )
}

/// The drawer setup popover, from the document title.
fn setup(s: &State, u: UiTheme) -> El {
    let d = s.plan().drawer;
    let units = segmented(
        u,
        "units",
        vec![
            segment(u, "mm", "mm", d.units == Units::Mm)
                .on_press(|s: &mut State| s.set_drawer(|d| d.units = Units::Mm)),
            segment(u, "in", "in", d.units == Units::Inch)
                .on_press(|s: &mut State| s.set_drawer(|d| d.units = Units::Inch)),
        ],
    );
    let dims = [(Field::Width, "W"), (Field::Depth, "D"), (Field::Height, "H")].into_iter().fold(
        row().key("dims").w_full().gap(8.0),
        |r, (f, p)| {
            r.child(
                row().key(format!("dim-{p}")).gap(6.0).center_y().child(text(p).font(MONO_SMALL).color(u.muted)).child(
                    field_input(
                        s,
                        u,
                        f,
                        ["Width", "Depth", "Height"][["W", "D", "H"].iter().position(|x| *x == p).unwrap()],
                        96.0,
                    ),
                ),
            )
        },
    );
    let drawer = col()
        .key("drawer")
        .w_full()
        .gap(10.0)
        .child(row().key("drawer-head").w_full().center_y().child(caps(u, "Drawer (inside)").grow(1.0)).child(units))
        .child(dims)
        .child(field(s, u, Field::Clearance, "Headroom under the lid"));

    // The printer: one dropdown, its list opening in place.
    let [bw, bd] = d.printer.bed();
    let mut printer = col().key("printer").w_full().gap(8.0).child(caps(u, "Printer")).child(
        row()
            .key("printer-pick")
            .w_full()
            .h(30.0)
            .px(10.0)
            .center_y()
            .radius(u.radius_small)
            .fill(u.field)
            .border(1.0, u.chip_line)
            .hover(u.hover)
            .press(u.press)
            .focusable(true)
            .label("Printer")
            .on_press(|s: &mut State| {
                s.printer_open = !s.printer_open;
                s.bump();
            })
            .child(text(d.printer.name()).font(type_::BODY).color(u.text).grow(1.0))
            .child(text(format!("{bw:.0} × {bd:.0}  ⌄")).font(MONO_SMALL).color(u.muted)),
    );
    if s.printer_open {
        let mut options: Vec<Printer> = Printer::PRESETS.to_vec();
        options.push(Printer::Custom { width: bw, depth: bd });
        let mut list = col().key("printer-list").w_full().padding(4.0).radius(u.radius_small).fill(u.chip);
        for (i, p) in options.into_iter().enumerate() {
            let on = std::mem::discriminant(&d.printer) == std::mem::discriminant(&p);
            let [w, dd] = p.bed();
            list = list.child(
                row()
                    .key(format!("printer-{i}"))
                    .w_full()
                    .h(28.0)
                    .px(8.0)
                    .center_y()
                    .radius(4.0)
                    .fill(if on { u.toggled } else { Color::TRANSPARENT })
                    .hover(u.hover)
                    .press(u.press)
                    .focusable(true)
                    .label(p.name())
                    .checked(on)
                    .on_press(move |s: &mut State| {
                        s.printer_open = false;
                        s.set_drawer(|d| d.printer = p)
                    })
                    .child(text(p.name()).font(type_::BODY).color(u.text).grow(1.0))
                    .child(
                        text(if matches!(p, Printer::Custom { .. }) {
                            String::new()
                        } else {
                            format!("{w:.0} × {dd:.0}")
                        })
                        .font(MONO_SMALL)
                        .color(u.muted),
                    ),
            );
        }
        printer = printer.child(list);
    }
    if matches!(d.printer, Printer::Custom { .. }) {
        printer =
            printer.child(field(s, u, Field::BedWidth, "Bed width")).child(field(s, u, Field::BedDepth, "Bed depth"));
    }

    // The baseplate: print or keep, where the leftover goes (a 3×3 anchor), and the wall gap.
    let layout = PlateLayout::new(&d);
    let g = layout.grid;
    let [pl, pf, pr, pb] = g.padding();
    let side = |a: f64, b: f64, an: &str, bn: &str| -> String {
        let (v, n) = if a > b + 0.05 {
            (a, an)
        } else if b > a + 0.05 {
            (b, bn)
        } else {
            (a + b, "split")
        };
        if v < 0.05 { "none".into() } else { format!("{} {} {n}", fmt_len(v, d.units), d.units.suffix()) }
    };
    let leftover = format!("{} · {}", side(pl, pr, "left", "right"), side(pf, pb, "front", "back"));
    let mut anchor = col().key("anchor").gap(3.0);
    for j in 0..3 {
        let mut line = row().gap(3.0);
        for i in 0..3 {
            let px = [Pad::Start, Pad::Even, Pad::End][i];
            // The top row is the back.
            let py = [Pad::End, Pad::Even, Pad::Start][j];
            let on = d.pad == [px, py];
            line = line.child(
                el().key(format!("pad-{i}-{j}"))
                    .size(20.0, 20.0)
                    .radius(3.0)
                    .fill(if on { u.accent } else { u.field })
                    .border(1.0, if on { u.accent } else { u.chip_line })
                    .hover(u.hover)
                    .press(u.press)
                    .focusable(true)
                    .label(format!("Leftover {} and {}", ["left", "even", "right"][i], ["back", "even", "front"][j]))
                    .checked(on)
                    .on_press(move |s: &mut State| s.set_drawer(|d| d.pad = [px, py])),
            );
        }
        anchor = anchor.child(line);
    }
    let mut baseplate = col()
        .key("baseplate")
        .w_full()
        .gap(10.0)
        .child(caps(u, "Baseplate"))
        .child(segmented(
            u,
            "have",
            vec![
                segment(u, "print-plate", "Print one", !d.have_baseplate)
                    .grow(1.0)
                    .on_press(|s: &mut State| s.set_drawer(|d| d.have_baseplate = false)),
                segment(u, "have-plate", "I already have one", d.have_baseplate)
                    .grow(1.0)
                    .on_press(|s: &mut State| s.set_drawer(|d| d.have_baseplate = true)),
            ],
        ))
        .child(
            row()
                .key("leftover")
                .w_full()
                .center_y()
                .gap(10.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Leftover space goes").font(type_::BODY).color(u.muted))
                        .child(text(leftover).key("leftover-mm").font(MONO_SMALL).color(u.text)),
                )
                .child(anchor),
        )
        .child(field(s, u, Field::WallGap, "Wall gap"));
    let cols = layout.pieces.iter().map(|p| p.index[0]).max().map_or(0, |m| m + 1);
    let rows = layout.pieces.iter().map(|p| p.index[1]).max().map_or(0, |m| m + 1);
    let summary = if d.have_baseplate {
        format!("{} × {} cells · your baseplate (not exported) · fits {}u", g.cols, g.rows, s.plan().max_units())
    } else {
        format!(
            "{} × {} cells · {} ({cols} × {rows}) · fits {}u",
            g.cols,
            g.rows,
            plural(layout.pieces.len() as i32, "piece"),
            s.plan().max_units()
        )
    };
    baseplate = baseplate.child(text(summary).key("summary").font(MONO_SMALL).color(u.muted).wrap());
    if g.cols == 0 || g.rows == 0 {
        baseplate = baseplate
            .child(text(format!("The drawer is smaller than one {PITCH:.0} mm cell.")).font(SMALL).color(u.bad).wrap());
    } else if !layout.fits {
        baseplate = baseplate.child(text("Some pieces are larger than the bed.").font(SMALL).color(u.bad).wrap());
    }
    let mut c = popover(u, "setup")
        .pin(Some(if crate::IN_WINDOW_MENU { 60.0 } else { 80.0 }), Some(BAR_H + 6.0), None, None)
        .w(440.0)
        .gap(12.0)
        .child(drawer)
        .child(sep(u))
        .child(printer)
        .child(sep(u))
        .child(baseplate);
    if !d.have_baseplate {
        let pins = format!(
            "Pin holes {}→{} · {} deep",
            fmt_len(d.pins.mouth, Units::Mm),
            fmt_len(d.pins.end, Units::Mm),
            fmt_len(d.pins.depth, Units::Mm)
        );
        c = c.child(sep(u)).child(
            row()
                .key("advanced")
                .w_full()
                .h(26.0)
                .center_y()
                .radius(4.0)
                .hover(u.hover)
                .press(u.press)
                .focusable(true)
                .label("Advanced")
                .checked(s.advanced)
                .on_press(|s: &mut State| {
                    s.advanced = !s.advanced;
                    s.bump();
                })
                .child(text(pins).font(MONO_SMALL).color(u.muted).grow(1.0))
                .child(text(if s.advanced { "Advanced ▾" } else { "Advanced ▸" }).font(SMALL).color(u.muted)),
        );
        if s.advanced {
            c = c
                .child(note(u, "Pieces join with 1.75 mm filament pins in tapered holes across each seam."))
                .child(field(s, u, Field::PinMouth, "Hole mouth"))
                .child(field(s, u, Field::PinEnd, "Hole end"))
                .child(field(s, u, Field::PinDepth, "Hole depth"));
        }
    }
    c
}

/// A menu row: its title, and its shortcut on the right.
fn menu_row(u: UiTheme, key: String, title: &str, keys: &str, enabled: bool, danger: bool) -> El {
    let r = row()
        .key(key)
        .w_full()
        .h(28.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(4.0)
        .label(title)
        .child(
            text(title.to_string())
                .font(type_::BODY)
                .color(if !enabled {
                    u.muted
                } else if danger {
                    u.bad
                } else {
                    u.text
                })
                .grow(1.0)
                .a11y_hidden(),
        )
        .child(text(keys.to_string()).font(SMALL).color(u.muted).a11y_hidden());
    if enabled {
        r.focus_highlight(u.hover).hover(u.hover).press(u.press).focusable(true)
    } else {
        r.disabled(true).opacity(0.55)
    }
}

/// The ≡ menu (web and platforms without a native menu bar): the same File, Edit, View, Bin and
/// Help commands.
fn app_menu(s: &State, u: UiTheme) -> El {
    let mut c =
        popover(u, "app-menu-list").pin(Some(12.0), Some(BAR_H + 4.0), None, None).w(260.0).padding(5.0).gap(0.0);
    for (k, menu) in ["File", "Edit", "View", "Bin", "Help"].into_iter().enumerate() {
        if k > 0 {
            c = c.child(sep(u).my(4.0));
        }
        c = c.child(caps(u, menu).px(10.0).py(4.0));
        for cmd in Cmd::ALL.into_iter().filter(|c| c.menu() == menu && c.shown()) {
            c = c.child(
                menu_row(u, format!("menu-{cmd:?}").to_lowercase(), cmd.title(), cmd.keys(), cmd.enabled(s), false)
                    .on_press(move |s: &mut State, tx: &mut Tx| cmd.run(s, tx)),
            );
        }
    }
    c
}

/// The bin's menu: from right-clicking it, or its ⋯ button.
fn bin_menu(s: &State, u: UiTheme, id: u32) -> El {
    let Some(b) = s.plan().bin(id) else { return el() };
    let h = b.h;
    let editing = s.editing.is_some();
    let mut colours = row().key("ctx-colours").gap(5.0).px(10.0).py(4.0);
    for i in 0..COLORS.len() as u8 {
        colours = colours.child(
            el().key(format!("ctx-colour-{i}"))
                .size(18.0, 18.0)
                .radius(4.0)
                .fill(swatch(i))
                .border(if b.color == i { 2.0 } else { 1.0 }, if b.color == i { u.text } else { u.chip_line })
                .focusable(true)
                .label(format!("Colour {}", i + 1))
                .on_press(move |s: &mut State| {
                    s.ed.edit(|p| {
                        if let Some(b) = p.bins.iter_mut().find(|b| b.id == id) {
                            b.color = i;
                        }
                    });
                    s.bump();
                }),
        );
    }
    let height = row()
        .key("ctx-height")
        .w_full()
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .child(text("Height").font(type_::BODY).color(u.text).grow(1.0))
        .child(button(u, "ctx-shorter", "−", h > 1).h(22.0).px(8.0).on_press(move |s: &mut State| {
            s.selected = Some(id);
            s.resize_selected(0, 0, -1)
        }))
        .child(text(format!("{h}u")).font(MONO).color(u.text).w(34.0).align(rune::Align::Center))
        .child(button(u, "ctx-taller", "+", true).h(22.0).px(8.0).on_press(move |s: &mut State| {
            s.selected = Some(id);
            s.resize_selected(0, 0, 1)
        }));
    let run = |cmd: Cmd| {
        move |s: &mut State, tx: &mut Tx| {
            s.selected = Some(id);
            cmd.run(s, tx)
        }
    };
    let mut c = popover(u, "bin-menu").w(240.0).padding(5.0).gap(0.0);
    if !editing {
        c = c.child(menu_row(u, "ctx-edit".into(), "Edit inside", "↵", true, false).on_press(run(Cmd::EditInside)));
    }
    c = c.child(menu_row(u, "ctx-duplicate".into(), "Duplicate", "⌘D", true, false).on_press(run(Cmd::Duplicate)));
    if !editing {
        c = c.child(menu_row(u, "ctx-rotate".into(), "Rotate a quarter", "R", true, false).on_press(run(Cmd::Rotate)));
    }
    c = c
        .child(sep(u).my(4.0))
        .child(menu_row(u, "ctx-add-tab".into(), "Add label tab", "", true, false).on_press(run(Cmd::AddTab)))
        .child(menu_row(u, "ctx-add-scoop".into(), "Add scoop", "", true, false).on_press(run(Cmd::AddScoop)))
        .child(
            menu_row(u, "ctx-add-pocket".into(), "Add tool pocket from SVG…", "", true, false)
                .on_press(run(Cmd::AddPocket)),
        );
    if Cmd::TurnLabel.enabled(s) {
        c = c.child(
            menu_row(u, "ctx-turn-label".into(), "Rotate label text", "R", true, false).on_press(run(Cmd::TurnLabel)),
        );
    }
    if editing && let Some((kind, _)) = s.item {
        c = c.child(
            menu_row(u, "ctx-delete-item".into(), &format!("Delete {}", kind.name()), "⌫", true, true)
                .on_press(|s: &mut State| s.delete_item()),
        );
    }
    c.child(sep(u).my(4.0))
        .child(height)
        .child(colours)
        .child(sep(u).my(4.0))
        .child(menu_row(u, "ctx-delete".into(), "Delete", "⌫", true, true).on_press(run(Cmd::Delete)))
}

/// The ⌘K palette.
fn palette(s: &State, u: UiTheme, window: (f32, f32)) -> El {
    let items = palette_items(s, &s.palette.text);
    let sel = s.palette_sel.min(items.len().saturating_sub(1));
    let input = text_input(&s.palette, TextStyle::new(16.0, 400.0))
        .key("palette-input")
        .label("Command")
        .placeholder("Add a bin (2x1x3, L 3x2) or run a command", u.muted)
        .color(u.text)
        .single_line()
        .w(0.0)
        .grow(1.0)
        .h(30.0)
        .align_y(rune::Align::Center)
        .caret_color(u.accent)
        .on_edit(|s: &mut State| &mut s.palette)
        .on_input_change(|s: &mut State, _: &mut Tx| {
            s.palette_sel = 0;
            s.bump();
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.run_palette(tx));
    let mut list = col().key("palette-list").w_full().py(4.0);
    let mut group = "";
    for (i, it) in items.iter().enumerate().take(14) {
        if it.group != group {
            group = it.group;
            let label = match (group, s.selected) {
                ("Selected", Some(id)) => format!("Selected · Bin {id}"),
                _ => group.to_string(),
            };
            list = list.child(caps(u, &label).px(16.0).pt(10.0).pb(4.0));
        }
        let on = i == sel;
        let act = it.act.clone();
        list = list.child(
            row()
                .key(format!("palette-{i}"))
                .w_full()
                .h(34.0)
                .px(16.0)
                .gap(10.0)
                .center_y()
                .fill(if on { u.chip } else { Color::TRANSPARENT })
                .hover(u.hover)
                .press(u.press)
                .label(it.title.clone())
                .on_press(move |s: &mut State, tx: &mut Tx| run_item(s, &act, tx))
                .child(el().w(3.0).h(34.0).ml(-16.0).mr(3.0).fill(if on { u.accent } else { Color::TRANSPARENT }))
                .child(text(it.title.clone()).font(TextStyle::new(13.5, 400.0)).color(u.text).grow(1.0).a11y_hidden())
                .child(if it.keys.is_empty() { el() } else { kbd(u, it.keys) }),
        );
    }
    if items.is_empty() {
        list = list.child(note(u, "Nothing matches").px(16.0).py(10.0));
    }
    let w = 600.0;
    popover(u, "palette")
        .pin(Some(((window.0 - w) / 2.0).max(GAP)), Some(150.0), None, None)
        .w(w)
        .padding(0.0)
        .gap(0.0)
        .child(
            row()
                .key("palette-q")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], u.line)
                .child(search_icon(14.0, u.muted))
                .child(input),
        )
        .child(list)
}

/// Keyboard shortcuts and mouse controls (Help › Keyboard Shortcuts, or ?).
fn shortcuts(u: UiTheme, window: (f32, f32)) -> El {
    let rows = [
        ("Move a bin", "Drag it"),
        ("Resize", "⌥-drag a side, or the top for height"),
        ("Orbit", "Drag empty space, or right-drag"),
        ("Pan", "⇧-drag or middle-drag · two-finger scroll · arrows or WASD"),
        ("Zoom", "Mouse wheel, pinch or ⌘-scroll · + and −"),
        ("Frame", "F: the selected bin, or the drawer"),
        ("Reset view", "0 or Home"),
        ("Rotate", "R turns the selected bin a quarter; in the editor, a picked tab's text"),
        ("Edit inside", "Double-click a bin, or ↵"),
        ("Label text", "In the editor, double-click a label tab, or ↵ with one picked"),
        ("Bin menu", "Right-click a bin"),
        ("Delete", "⌫"),
        ("Nudge", "Arrows slide a picked tab or scoop 1 mm (⇧ 5 mm); ⌥-arrows resize it"),
        ("Undo / redo", "⌘Z / ⇧⌘Z"),
        ("Projects", "⌘N new · ⌘O open · ⌘S save · ⇧⌘S duplicate · ⇧⌘O import"),
        ("Commands", "⌘K"),
    ];
    let w = 520.0;
    rows.into_iter().fold(
        popover(u, "shortcuts")
            .pin(Some(((window.0 - w) / 2.0).max(GAP)), Some(120.0), None, None)
            .w(w)
            .gap(6.0)
            .child(caps(u, "Controls").mb(4.0)),
        |c, (what, how)| {
            c.child(
                row()
                    .key(format!("key-{}", what.to_lowercase().replace(' ', "-")))
                    .w_full()
                    .gap(12.0)
                    .child(text(what).font(type_::LABEL).color(u.text).w(110.0))
                    .child(text(how).font(SMALL).color(u.muted).wrap().grow(1.0)),
            )
        },
    )
}

/// A top-down sketch of a drawer and its bins, `w` × `h` points at most, on the drawing's sheet.
pub fn project_thumb(t: &Thumb, w: f32, h: f32) -> El {
    let k = (w / t.size[0].max(1.0)).min(h / t.size[1].max(1.0));
    let (dw, dh) = ((t.size[0] * k).max(4.0), (t.size[1] * k).max(4.0));
    let scene = crate::theme::current().scene;
    let ink = Color { r: 0.03, g: 0.06, b: 0.12, a: 0.55 };
    let mut sheet = el()
        .key("sheet")
        .size(dw, dh)
        .radius(2.0)
        .fill(crate::theme::from_srgb(scene.sheet[1]))
        .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.7 });
    for (j, c) in t.cells.iter().enumerate() {
        let [x0, y0, x1, y1] = c.rect;
        // The drawer's front is at the bottom, as in the Top view.
        sheet = sheet.child(
            el().key(format!("c{j}"))
                .absolute((x0 * k).max(0.0), (dh - y1 * k).max(0.0))
                .size(((x1 - x0) * k).max(1.0), ((y1 - y0) * k).max(1.0))
                .fill(swatch(c.color))
                .border(0.5, ink),
        );
    }
    el().key("thumb").size(w, h).center().child(sheet)
}

/// A small text button for a project row.
fn row_action(u: UiTheme, key: String, label: &str, danger: bool) -> El {
    row()
        .key(key)
        .h(22.0)
        .px(7.0)
        .center()
        .radius(4.0)
        .hover(u.hover)
        .press(u.press)
        .focusable(true)
        .label(label.to_string())
        .child(text(label.to_string()).font(SMALL).color(if danger { u.bad } else { u.muted }).a11y_hidden())
}

/// The project library, from the document title or ⌘O: recent projects with thumbnails, the
/// open one marked, each with Open (a press on it), Rename, Duplicate and Delete; New and the
/// imports below.
fn projects_popover(s: &State, u: UiTheme, window_h: f32) -> El {
    let left = if crate::IN_WINDOW_MENU { 60.0 } else { 80.0 };
    let mut c = popover(u, "projects").pin(Some(left), Some(BAR_H + 6.0), None, None).w(470.0).padding(0.0);
    let head = row()
        .key("projects-head")
        .w_full()
        .px(GAP)
        .pt(GAP)
        .pb(10.0)
        .center_y()
        .child(caps(u, "Projects").grow(1.0))
        .child(
            primary(u, "project-new", "New project")
                .help("An empty project with this drawer (⌘N)")
                .on_press(|s: &mut State| s.new_project()),
        );
    c = c.child(head);
    let Some(p) = &s.projects else {
        return c.child(
            note(u, "Projects aren't kept in this run (headless or a test).").key("projects-none").px(GAP).pb(GAP),
        );
    };
    let now = crate::projects::now_ms();
    let open = p.lib.current.as_deref();
    let mut list = col().key("projects-list").w_full().px(8.0).pb(8.0).gap(2.0);
    for m in p.lib.recent() {
        let id = m.id.clone();
        let is_open = Some(m.id.as_str()) == open;
        let live;
        let (thumb, bins, drawer) = if is_open {
            live = Thumb::of(s.plan());
            let d = s.plan().drawer;
            (&live, s.plan().bins.len(), [d.width, d.depth, d.height])
        } else {
            (&m.thumb, m.bins, m.drawer)
        };
        let when =
            if is_open { "Open now".to_string() } else { format!("Edited {}", crate::projects::ago(m.modified, now)) };
        let units = s.plan().drawer.units;
        let size = format!("{}×{}×{}", fmt_len(drawer[0], units), fmt_len(drawer[1], units), fmt_len(drawer[2], units));
        let renaming = s.renaming.as_ref().filter(|(r, _)| *r == m.id).map(|(_, f)| f);
        let title = match renaming {
            Some(field) => text_input(field, type_::BODY)
                .key("rename-input")
                .label("Project name")
                .color(u.text)
                .single_line()
                .w_full()
                .h(26.0)
                .align_y(rune::Align::Center)
                .px(6.0)
                .radius(u.radius_small)
                .fill(u.field)
                .border(1.0, u.chip_line)
                .focus_border(u.accent)
                .on_edit(|s: &mut State| {
                    &mut s.renaming.get_or_insert_with(|| (String::new(), TextEdit::new(String::new()))).1
                })
                .on_submit(|s: &mut State, _: &mut Tx| s.finish_rename()),
            None => text(m.name.clone()).key("name").font(TextStyle::new(13.0, 600.0)).color(u.text).max_lines(1),
        };
        let open_id = id.clone();
        let target =
            row().key("open").grow(1.0).w(0.0).gap(12.0).center_y().child(project_thumb(thumb, 84.0, 60.0)).child(
                col()
                    .key("about")
                    .grow(1.0)
                    .w(0.0)
                    .gap(3.0)
                    .child(title)
                    .child(note(u, &format!("{when} · {}", plural(bins as i32, "bin"))))
                    .child(text(size).font(MONO_SMALL).color(u.muted)),
            );
        let target = if renaming.is_some() {
            target
        } else {
            target
                .focusable(true)
                .label(format!("Open {}", m.name))
                .on_press(move |s: &mut State| s.open_project(&open_id))
        };
        let (rid, did, xid) = (id.clone(), id.clone(), id.clone());
        let actions = col()
            .key("actions")
            .gap(0.0)
            .child(if renaming.is_some() {
                row_action(u, "rename-done".into(), "Done", false).on_press(|s: &mut State| s.finish_rename())
            } else {
                row_action(u, "rename".into(), "Rename", false).on_press(move |s: &mut State, tx: &mut Tx| {
                    s.start_rename(Some(&rid));
                    tx.focus("rename-input", true);
                })
            })
            .child(
                row_action(u, "duplicate".into(), "Duplicate", false)
                    .on_press(move |s: &mut State| s.duplicate_project(Some(&did))),
            )
            .child(
                row_action(u, "delete".into(), "Delete", true).on_press(move |s: &mut State| s.delete_project(&xid)),
            );
        list = list.child(
            row()
                .key(format!("project-{}", m.id))
                .w_full()
                .padding(6.0)
                .gap(8.0)
                .center_y()
                .radius(u.radius_small)
                .fill(if is_open { u.toggled } else { Color::TRANSPARENT })
                .border(1.0, if is_open { u.accent } else { Color::TRANSPARENT })
                .hover(u.hover)
                .child(target)
                .child(actions),
        );
    }
    let list_h = (window_h - BAR_H - 170.0).clamp(150.0, 520.0);
    c.child(col().key("projects-scroll").w_full().child(list).scroll(ScrollSpec::default()).max_h(list_h)).child(
        row()
            .key("projects-foot")
            .w_full()
            .padding(GAP)
            .gap(8.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], u.line)
            .child(
                button(u, "project-import", "Import plan file…", true)
                    .help("A .gridplan.json file becomes a new project (⇧⌘O)")
                    .on_press(|s: &mut State, tx: &mut Tx| Cmd::Import.run(s, tx)),
            )
            .child(
                button(u, "project-import-link", "Import share link…", true)
                    .help("A share link becomes a new project")
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        Cmd::OpenLink.run(s, tx);
                        tx.focus("link-input", false);
                    }),
            ),
    )
}

/// The checks, opened from the status pill.
fn checks(s: &State, u: UiTheme) -> El {
    let plan = s.plan();
    let issues = problems(plan);
    let mut c = popover(u, "checks-list")
        .pin(None, Some(BAR_H + 6.0), Some(120.0), None)
        .w(340.0)
        .gap(8.0)
        .child(caps(u, "Checks"));
    if issues.is_empty() {
        let msg = if plan.bins.is_empty() { "No bins yet." } else { "Every bin is supported and fits under the lid." };
        c = c.child(text(msg).font(SMALL).color(u.ok).wrap());
    }
    if plan.issues().iter().any(|i| matches!(i, Issue::OutsideGrid { .. })) {
        c = c.child(button(u, "fit", "Pull bins inside the drawer", true).w_full().on_press(|s: &mut State| {
            s.ed.edit(|p| p.fit_bins());
            s.bump();
        }));
    }
    for (k, (id, message)) in issues.into_iter().enumerate() {
        c = c.child(
            row()
                .key(format!("check-{k}"))
                .w_full()
                .padding(8.0)
                .radius(u.radius_small)
                .fill(Color { a: 0.12, ..u.bad })
                .hover(u.hover)
                .focusable(true)
                .on_press(move |s: &mut State| {
                    s.selected = Some(id);
                    s.overlay = Overlay::None;
                    s.bump();
                })
                .child(text(message).font(SMALL).color(u.text).wrap().grow(1.0)),
        );
    }
    c
}

/// The export panel: format, the plates and totals, the print settings, and Export.
fn export_panel(s: &State, u: UiTheme, window: (f32, f32)) -> El {
    popover(u, "export-panel")
        .pin(None, Some(BAR_H + 6.0), Some(GAP), None)
        .w(380.0)
        .padding(0.0)
        .child(
            col()
                .key("export-scroll")
                .w_full()
                .padding(GAP)
                .gap(12.0)
                .child(kit_section(s, u))
                .scroll(ScrollSpec::default())
                .h((window.1 - BAR_H - 120.0 - foot_extra(s)).clamp(160.0, 640.0)),
        )
        .child(export_foot(s, u))
}

/// How much taller the desktop footer is than the web one (its hint line, and the slicer list).
fn foot_extra(s: &State) -> f32 {
    if cfg!(target_arch = "wasm32") {
        return 0.0;
    }
    let found = s.slicers.as_ref().map_or(0, Vec::len).max(1) as f32;
    50.0 + if s.slicer_menu { 80.0 + 28.0 * found } else { 0.0 }
}

/// On the web: what Export downloads, and Export.
#[cfg(target_arch = "wasm32")]
fn export_foot(s: &State, u: UiTheme) -> El {
    row()
        .key("export-foot")
        .w_full()
        .padding(GAP)
        .border_sides([1.0, 0.0, 0.0, 0.0], u.line)
        .child(note(u, export_help(s.plan().print.export)).grow(1.0).mr(10.0))
        .child(primary(u, "export-go", "Export…").on_press(|s: &mut State, tx: &mut Tx| {
            s.overlay = Overlay::None;
            export_kit(s, tx)
        }))
}

/// On desktop: Export… to save the kit, and "Open in <slicer> ▾", whose menu lists the slicers
/// installed.
#[cfg(not(target_arch = "wasm32"))]
fn export_foot(s: &State, u: UiTheme) -> El {
    let printer = s.plan().drawer.printer.name();
    let default = s.default_slicer();
    let hint = match default {
        Some(f)
            if f.slicer().plates
                && gridplanner_geom::names_printer(&s.plan().drawer.printer, s.plan().print.material) =>
        {
            format!("Opens the 3MF in {}, set to the {printer}. Pick your filaments there", f.slicer().name)
        }
        Some(f) if f.slicer().plates => {
            format!(
                "Opens the 3MF in {}. Pick the {printer} there, then Arrange: it may not keep the plates",
                f.slicer().name
            )
        }
        Some(f) => format!("{} doesn't read plates, so it gets the kit's STLs", f.slicer().name),
        None if s.slicers.is_some() => "No slicer found, so this saves the 3MF project instead".to_string(),
        None => "Opens the 3MF project in your slicer".to_string(),
    };
    let label = default.map_or("Open in slicer".to_string(), |f| format!("Open in {}", f.slicer().name));
    let split = row()
        .key("slicer-split")
        .gap(1.0)
        .child(
            primary(u, "slicer-go", &label)
                .help("Write the kit to a temporary folder and open it in the slicer")
                .on_press(|s: &mut State, tx: &mut Tx| open_in_slicer(s, tx, None)),
        )
        .child(primary(u, "slicer-more", "▾").px(9.0).label("Choose a slicer").on_press(|s: &mut State| {
            s.slicer_menu = !s.slicer_menu;
            s.bump();
        }));
    let buttons = row()
        .key("export-buttons")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(button(u, "export-go", "Export…", true).help(export_help(s.plan().print.export)).on_press(
            |s: &mut State, tx: &mut Tx| {
                s.overlay = Overlay::None;
                export_kit(s, tx)
            },
        ))
        .child(el().grow(1.0))
        .child(split);
    let mut foot = col().key("export-foot").w_full().padding(GAP).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], u.line);
    if s.slicer_menu {
        foot = foot.child(slicer_menu(s, u));
    }
    foot.child(note(u, &hint)).child(buttons)
}

/// The installed slicers, the default one checked, and Save 3MF….
#[cfg(not(target_arch = "wasm32"))]
fn slicer_menu(s: &State, u: UiTheme) -> El {
    let mut c = col()
        .key("slicer-menu")
        .w_full()
        .padding(4.0)
        .radius(u.radius_small)
        .fill(u.chip)
        .border(1.0, u.chip_line)
        .child(caps(u, "Open in").px(10.0).py(4.0));
    let current = s.default_slicer().map(|f| f.key);
    let found = s.slicers.as_deref().unwrap_or(&[]);
    if found.is_empty() {
        c = c.child(menu_row(u, "slicer-none".into(), "No slicer found", "", false, false));
    }
    for f in found {
        let (key, sl) = (f.key, f.slicer());
        let on = current == Some(key);
        c = c.child(
            menu_row(u, format!("slicer-{key}"), sl.name, sl.takes(), true, false)
                .fill(if on { u.toggled } else { Color::TRANSPARENT })
                .checked(on)
                .help(f.path.display().to_string())
                .on_press(move |s: &mut State, tx: &mut Tx| open_in_slicer(s, tx, Some(key))),
        );
    }
    c.child(sep(u).my(4.0)).child(menu_row(u, "slicer-save".into(), "Save 3MF Project…", "", true, false).on_press(
        |s: &mut State, tx: &mut Tx| {
            s.overlay = Overlay::None;
            s.slicer_menu = false;
            save_kit(tx, ExportFormat::ThreeMf)
        },
    ))
}

/// The open project's name, for the kit's file name.
#[cfg(not(target_arch = "wasm32"))]
fn project_name(s: &State) -> String {
    s.projects
        .as_ref()
        .and_then(|p| p.lib.current.as_deref().and_then(|id| p.lib.get(id)))
        .map_or_else(|| "GridPlanner".to_string(), |m| m.name.clone())
}

/// Opens the kit in `key` (remembered as the slicer to use from now on), or in the default one;
/// with no slicer installed, offers to save the 3MF project instead.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_in_slicer(s: &mut State, tx: &mut Tx, key: Option<&'static str>) {
    use crate::slicer;
    s.overlay = Overlay::None;
    s.slicer_menu = false;
    let settings = crate::persist::library_dir().filter(|_| !rune::is_headless());
    if s.slicers.is_none() {
        s.slicers = Some(if rune::is_headless() { Vec::new() } else { slicer::detected_now().to_vec() });
        if s.last_slicer.is_none() {
            s.last_slicer = settings.as_deref().and_then(slicer::load_last);
        }
    }
    if let Some(k) = key {
        s.last_slicer = Some(k.to_string());
        if let Some(dir) = &settings
            && let Err(e) = slicer::save_last(dir, k)
        {
            eprintln!("gridplanner: couldn't remember the slicer in {}: {e}", dir.display());
        }
    }
    let Some(found) = s.default_slicer().cloned() else {
        s.status = Some("No slicer found: save the 3MF project and open it in yours".to_string());
        save_kit(tx, ExportFormat::ThreeMf);
        return;
    };
    s.status = Some(match slicer::send(s.plan(), &project_name(s), &found) {
        Ok(done) => done,
        Err(e) => format!("Couldn't open {}: {e}", found.slicer().name),
    });
    s.bump();
}

/// On the web there's no slicer to open: the kit downloads.
#[cfg(target_arch = "wasm32")]
pub fn open_in_slicer(s: &mut State, tx: &mut Tx, _: Option<&'static str>) {
    export_kit(s, tx)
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
    save_kit(tx, s.plan().print.export)
}

/// Saves the kit in `format` where the user picks.
#[cfg(not(target_arch = "wasm32"))]
fn save_kit(tx: &mut Tx, format: ExportFormat) {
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
fn kit_section(s: &State, u: UiTheme) -> El {
    let plan = s.plan();
    let print = plan.print;
    let mut formats =
        row().key("export-format").padding(2.0).gap(2.0).radius(u.radius_small).fill(u.chip).border(1.0, u.chip_line);
    for f in ExportFormat::ALL {
        formats = formats.child(
            segment(u, &format!("export-{}", f.name()), f.name(), print.export == f)
                .help(export_help(f))
                .on_press(move |s: &mut State| s.set_print(|p| p.export = f)),
        );
    }
    let mut sec = col().key("kit").w_full().gap(10.0).child(caps(u, "Kit")).child(formats);
    sec = match &s.estimate.summary {
        None => sec.child(note(u, "Laying out plates…")),
        Some(sum) => {
            let mut sec = sec.child(totals_card(u, sum, s.estimate.stale(plan)));
            for (i, plate) in sum.plates.iter().enumerate() {
                sec = sec.child(plate_row(u, sum, i, plate));
            }
            sec
        }
    };
    let pick = |key: &str, label: &str, on: bool| segment(u, key, label, on).h(24.0).px(8.0);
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
    let mut fillets = row().key("fillet").gap(4.0);
    for f in Print::FILLETS {
        let label = format!("{} mm", gridplanner_core::fmt_mm(f));
        fillets = fillets.child(
            pick(&format!("fillet-{}", (f * 10.0).round()), &label, (print.fillet - f).abs() < 1e-6)
                .help(format!(
                    "Round the bins' inside corners, where walls and dividers meet each other and the floor, {label}"
                ))
                .on_press(move |s: &mut State| s.set_print(|p| p.fillet = f)),
        );
    }
    let labelled = |key: &str, label: &str, control: El| {
        row()
            .key(key.to_string())
            .w_full()
            .center_y()
            .gap(8.0)
            .child(text(label.to_string()).font(type_::LABEL).color(u.text).w(52.0))
            .child(control)
    };
    sec.child(labelled("row-material", "Material", materials))
        .child(labelled("row-infill", "Infill", infills))
        .child(labelled("row-walls", "Walls", walls))
        .child(labelled("row-fillet", "Fillet", fillets))
        .child(note(
            u,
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
fn totals_card(u: UiTheme, sum: &PrintSummary, stale: bool) -> El {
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
        .radius(u.radius_small)
        .fill(u.chip)
        .child(
            text(format!(
                "{} part{} on {n} plate{}",
                sum.part_count(),
                if sum.part_count() == 1 { "" } else { "s" },
                if n == 1 { "" } else { "s" }
            ))
            .key("totals-title")
            .font(type_::TITLE)
            .color(u.text),
        )
        .child(note(u, &format!("{g:.0} g · {m:.1} m of {} · {time}", sum.print.material.name())));
    let pieces = sum.count_of(PartKind::Baseplate);
    let bins = sum.count_of(PartKind::Bin);
    let mut counts = format!("{bins} bin{}", if bins == 1 { "" } else { "s" });
    if pieces > 0 {
        counts.push_str(&format!(", {pieces} baseplate piece{}", if pieces == 1 { "" } else { "s" }));
    }
    if sum.count_of(PartKind::PinTest) > 0 {
        counts.push_str(", pin-fit test");
    }
    card = card.child(note(u, &counts));
    if sum.pins > 0 {
        card =
            card.child(note(u, &format!("Plus {} pins cut from filament, {:.0} mm each.", sum.pins, sum.pin_length)));
    }
    if stale {
        card = card.child(text("Updating…").key("updating").font(type_::LABEL).color(u.muted));
    }
    card
}

/// One plate: a small top view of the bed with its parts, its name, what's on it, and its
/// filament and time.
fn plate_row(u: UiTheme, sum: &PrintSummary, i: usize, plate: &Plate) -> El {
    const SIZE: f32 = 56.0;
    let bed = sum.printer.bed();
    let k = SIZE / bed[0].max(bed[1]) as f32;
    let (bw, bh) = (bed[0] as f32 * k, bed[1] as f32 * k);
    let mut thumb = el().key("thumb").size(bw, bh).radius(3.0).fill(u.field).border(1.0, u.chip_line);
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
    if let Some(t) = plate.tower {
        thumb = thumb.child(
            el().key("tower")
                .absolute(t.min[0] as f32 * k, bh - (t.min[1] + t.size) as f32 * k)
                .size(t.size as f32 * k, t.size as f32 * k)
                .radius(1.0)
                .border(1.0, u.muted),
        );
    }
    let (g, _) = filament_weight(plate.filament_mm3, &sum.print);
    let time = plate.minutes.map_or("time unknown".to_string(), |m| format!("~{}", fmt_minutes(m)));
    let mut info = col()
        .key("info")
        .gap(2.0)
        .grow(1.0)
        .child(text(format!("{}. {}", i + 1, plate.name)).key("name").font(type_::LABEL).color(u.text).wrap())
        .child(note(u, &sum.plate_contents(plate)))
        .child(note(u, &format!("{g:.0} g · {time} · {} mm tall", gridplanner_core::fmt_mm(plate.height))));
    if plate.filaments.len() > 1 {
        let f: Vec<String> = plate.filaments.iter().map(|f| f.to_string()).collect();
        info = info.child(note(u, &format!("Filaments {} · prime tower not counted", f.join(", "))));
    }
    if plate.lacks_tower() {
        let what = "No room for a prime tower: turn it off in the slicer.";
        info = info.child(text(what).key("no-tower").font(type_::LABEL).color(u.bad).wrap());
    }
    if plate.oversize {
        info = info.child(text("A part is larger than the bed.").font(type_::LABEL).color(u.bad).wrap());
    } else if plate.in_exclusion {
        info = info.child(note(u, "Can't clear the P1/X1 front-left exclusion zone; fine on an A1."));
    }
    row().key(format!("plate-{i}")).w_full().gap(10.0).child(thumb).child(info)
}

/// A plan file's name for the open project.
fn plan_file_name(s: &State) -> String {
    let safe: String =
        s.project_name().chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    format!("{}.gridplan.json", safe.trim())
}

/// On the web the plan file downloads.
#[cfg(target_arch = "wasm32")]
pub fn export_plan(s: &mut State, _: &mut Tx) {
    let name = &plan_file_name(s);
    s.status = Some(match crate::web::download(name, "application/json", to_json(s.plan()).as_bytes()) {
        Ok(()) => format!("Downloaded {name}"),
        Err(e) => format!("Export failed: {e}"),
    });
}

#[cfg(target_arch = "wasm32")]
pub fn import_plan(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Import plan", "", "GridPlanner plan", "json"),
        |_: &mut State, r: FileHandleResult, _: &mut Tx| crate::web::open_picked(r),
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_plan(s: &mut State, tx: &mut Tx) {
    tx.pick_save_file(
        options("Export plan", &plan_file_name(s), "GridPlanner plan", "json"),
        |s: &mut State, r: FileHandleResult, _: &mut Tx| {
            let json = to_json(s.plan());
            s.status = match write_all(r, || json.into_bytes()) {
                Ok(Some(name)) => Some(format!("Exported {name}")),
                Ok(None) => None,
                Err(e) => Some(format!("Export failed: {e}")),
            };
        },
    );
}

/// Reads a plan file into a new project.
#[cfg(not(target_arch = "wasm32"))]
pub fn import_plan(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Import plan", "", "GridPlanner plan", "json"),
        |s: &mut State, r: FileHandleResult, _: &mut Tx| {
            let read = |r: FileHandleResult| -> Result<Option<(String, Plan)>, String> {
                let Some(h) = r.map_err(|e| format!("{e:?}"))? else { return Ok(None) };
                let mut text = String::new();
                h.reader().map_err(|e| e.to_string())?.read_to_string(&mut text).map_err(|e| e.to_string())?;
                Ok(Some((h.name().to_string(), from_json(&text).map_err(|e| e.to_string())?)))
            };
            match read(r) {
                Ok(Some((name, plan))) => s.import_project(&crate::projects::name_from_file(&name), plan),
                Ok(None) => {}
                Err(e) => s.status = Some(format!("Import failed: {e}")),
            }
        },
    );
}

/// Reads an SVG picked or dropped on the window into a tool pocket (see
/// `State::add_pocket_svg`).
#[cfg(target_arch = "wasm32")]
pub fn read_pocket(_: &mut State, h: &rune::FileHandle) {
    crate::web::pocket_picked(Ok(Some(h.clone())));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_pocket(s: &mut State, h: &rune::FileHandle) {
    let mut text = String::new();
    match h.reader().and_then(|mut r| r.read_to_string(&mut text)) {
        Ok(_) => s.add_pocket_svg(h.name(), &text),
        Err(e) => s.status = Some(format!("Import failed: {e}")),
    }
}

/// Tool outlines (SVG) dropped on the window become pockets; other files are ignored.
pub fn drop_pockets(s: &mut State, files: &[rune::FileHandle]) {
    match files.iter().find(|f| f.name().to_ascii_lowercase().ends_with(".svg")) {
        Some(f) => read_pocket(s, f),
        None => s.status = Some("Drop an SVG tool outline to make a pocket".into()),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn import_pocket(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Add tool pocket", "", "Tool outline (SVG)", "svg"),
        |_: &mut State, r: FileHandleResult, _: &mut Tx| crate::web::pocket_picked(r),
    );
}

/// Reads a tool outline (an SVG, as Tracefinity, Tooltrace or Inkscape save one) into a pocket.
#[cfg(not(target_arch = "wasm32"))]
pub fn import_pocket(_: &mut State, tx: &mut Tx) {
    tx.pick_file(
        options("Add tool pocket", "", "Tool outline (SVG)", "svg"),
        |s: &mut State, r: FileHandleResult, _: &mut Tx| match r {
            Ok(Some(h)) => read_pocket(s, &h),
            Ok(None) => {}
            Err(e) => s.status = Some(format!("Import failed: {e:?}")),
        },
    );
}
