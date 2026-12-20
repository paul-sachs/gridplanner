//! Themes: one table of settings per look, driving both the UI and the 3D scene.

use gridplanner_render3d::SceneStyle;
use rune::Color;

/// An sRGB colour from `0xRRGGBB` and an alpha (Rune's colours are linear).
pub fn hex(c: u32, a: f32) -> Color {
    Color { a, ..Color::srgb(c) }
}

/// A colour given as sRGB channels (as the scene's are), for the UI.
pub fn from_srgb(c: [f32; 4]) -> Color {
    let d = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    Color { r: d(c[0]), g: d(c[1]), b: d(c[2]), a: c[3] }
}

/// The UI half of a theme.
#[derive(Clone, Copy, Debug)]
pub struct UiTheme {
    /// The titlebar.
    pub bar: Color,
    /// Floating panels, popovers and menus, and how much they blur what is behind them (points;
    /// 0 for a solid panel).
    pub panel: Color,
    pub panel_solid: Color,
    pub blur: f32,
    pub panel_line: Color,
    pub shadow: Color,
    pub radius: f32,
    pub radius_small: f32,
    pub text: Color,
    pub muted: Color,
    pub line: Color,
    /// Fields, chips, tiles and their borders, and the hover overlay.
    pub field: Color,
    pub chip: Color,
    pub chip_line: Color,
    pub hover: Color,
    pub press: Color,
    /// A neutral "on" fill for toggles that aren't the active segment.
    pub toggled: Color,
    /// The accent, and text on it.
    pub accent: Color,
    pub accent_text: Color,
    pub ok: Color,
    pub bad: Color,
    /// The hint line and title block over the sheet.
    pub hint: Color,
    pub title_line: Color,
    pub scrim: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub ui: UiTheme,
    pub scene: SceneStyle,
}

/// Blueprint v3: a cyanotype drawing under frosted graphite panels with dark mustard accents.
pub fn blueprint() -> Theme {
    Theme {
        name: "Blueprint",
        ui: UiTheme {
            bar: hex(0x12161C, 0.92),
            panel: hex(0x181C22, 0.84),
            panel_solid: hex(0x1B2027, 1.0),
            blur: 12.0,
            panel_line: hex(0xFFFFFF, 0.16),
            shadow: hex(0x020C1E, 0.5),
            radius: 8.0,
            radius_small: 6.0,
            text: hex(0xE9ECEF, 1.0),
            muted: hex(0xAAB1BB, 1.0),
            line: hex(0xFFFFFF, 0.10),
            field: hex(0xFFFFFF, 0.06),
            chip: hex(0xFFFFFF, 0.06),
            chip_line: hex(0xFFFFFF, 0.16),
            hover: hex(0xFFFFFF, 0.08),
            press: hex(0xFFFFFF, 0.14),
            toggled: hex(0xFFFFFF, 0.14),
            accent: hex(0xA0741A, 1.0),
            accent_text: hex(0xFFF8EA, 1.0),
            ok: hex(0x7FD8A0, 1.0),
            bad: hex(0xFF8F80, 1.0),
            hint: hex(0xE8F2FF, 0.88),
            title_line: hex(0xE9ECEF, 0.6),
            scrim: hex(0x05192F, 0.0),
        },
        scene: SceneStyle::BLUEPRINT,
    }
}

/// Every theme. Blueprint is the default (and, for now, the only one).
pub const THEMES: [fn() -> Theme; 1] = [blueprint];

pub fn current() -> Theme {
    THEMES[0]()
}
