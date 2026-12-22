//! The scene half of a theme: every colour, width and lighting term the 3D view draws with.
//! Colours are sRGB with alpha, as a designer writes them; the scene shades in sRGB space.

/// An sRGB colour from `0xRRGGBB` and an alpha.
pub const fn rgb(hex: u32, a: f32) -> [f32; 4] {
    [((hex >> 16) & 0xff) as f32 / 255.0, ((hex >> 8) & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0, a]
}

/// A line's look: colour, width in points, and a dash (on, off) in points (`[0, 0]` is solid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub col: [f32; 4],
    pub width: f32,
    pub dash: [f32; 2],
}

impl Stroke {
    pub const fn solid(col: [f32; 4], width: f32) -> Stroke {
        Stroke { col, width, dash: [0.0, 0.0] }
    }

    pub const fn dashed(col: [f32; 4], width: f32, on: f32, off: f32) -> Stroke {
        Stroke { col, width, dash: [on, off] }
    }

    pub const fn with_width(self, width: f32) -> Stroke {
        Stroke { width, ..self }
    }
}

/// How something picked, under the pointer or out of place is lit up: a tint over the surface that
/// shows, and a line round it (its dash is ignored).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    pub tint: [f32; 4],
    pub line: Stroke,
}

/// How the 3D view looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneStyle {
    /// The sheet behind the scene: a radial gradient from `sheet[0]` at its centre through
    /// `sheet[1]` to `sheet[2]` at the corners.
    pub sheet: [[f32; 4]; 3],
    /// The drafting grid on the ground (see `Ground`): minor and major lines, colour with alpha.
    pub grid_minor: [f32; 4],
    pub grid_major: [f32; 4],
    /// What ghosted geometry fades toward, and how much of it stays at a full fade.
    pub ghost_bg: [f32; 4],
    pub ghost_keep: f32,
    /// The direction light comes from (drawer space: x right, y up, z toward the back), and how
    /// dark a face turned away from it gets (`shade` of its colour) and how hard the key light
    /// pushes (`gain`).
    pub light: [f32; 3],
    pub shade: f32,
    pub gain: f32,
    /// The bin colours, indexed by `Bin::color`.
    pub bins: [[f32; 4]; 8],
    /// A bin that fails a check is mixed this far toward `bad`.
    pub bad: [f32; 4],
    pub bad_mix: f32,
    /// Bin feature edges and silhouettes.
    pub bin_edge: Stroke,
    /// Contact shadow under each bin and how far (mm) it spreads past the bin.
    pub contact: [f32; 4],
    pub contact_spread: f32,
    /// The baseplate's fill, mixed from the sheet toward white: tops, sides, and the drawer floor.
    pub plate_top: [f32; 4],
    pub plate_side: [f32; 4],
    pub floor: [f32; 4],
    pub plate_edge: Stroke,
    pub label_plate: [f32; 4],
    /// Seams between baseplate pieces and the pins across them.
    pub seam: Stroke,
    pub pin: [f32; 4],
    pub pin_size: f32,
    /// The drawer's walls (dashed wireframe) and the usable-height line.
    pub drawer: Stroke,
    pub lid: Stroke,
    /// Dimension lines and their lettering.
    pub dims: Stroke,
    pub dims_selected: Stroke,
    /// What is selected, under the pointer, or somewhere it can't be; the thin dark edge outside
    /// a selection's line that sets it off from pale bins; and how strongly the line shows round the
    /// part of a selected bin that something hides.
    pub selected: Highlight,
    pub hovered: Highlight,
    pub invalid: Highlight,
    pub highlight_edge: Stroke,
    pub highlight_hidden: f32,
    /// The strength of a selected bin's tint: weaker than `selected`'s, which is for parts of one,
    /// so that the bin's own colour still shows.
    pub selected_bin_tint: f32,
    /// The handles on a selected bin's sides.
    pub handle: [f32; 4],
    pub handle_border: [f32; 4],
    /// A side under the pointer with ⌥ held (what an ⌥-drag resizes).
    pub resize_hint: [f32; 4],
    /// Where a dragged bin will land.
    pub landing: [f32; 4],
    /// A bin outlined because it sits over the one being edited.
    pub over_edited: Stroke,
    /// The divider snap grid: cell lines and finer lines.
    pub snap_cell: Stroke,
    pub snap_fine: Stroke,
    /// Paint-cells mode: cells that are on and off.
    pub paint_on: Stroke,
    pub paint_off: Stroke,
    pub paint_off_fill: [f32; 4],
    /// The wall being drawn, its underlay, and its length readout (chip fill, border, text).
    pub wall: [f32; 4],
    pub wall_under: Stroke,
    pub readout: [f32; 4],
    pub readout_border: [f32; 4],
    pub readout_text: [f32; 4],
}

/// The accent: dark mustard, used sparingly.
pub const MUSTARD: [f32; 4] = rgb(0xA0741A, 1.0);

impl SceneStyle {
    /// Blueprint v3: a cyanotype sheet with white line work and solid multicolour bins in ink.
    pub const BLUEPRINT: SceneStyle = SceneStyle {
        sheet: [rgb(0x1A5EA4, 1.0), rgb(0x145394, 1.0), rgb(0x0E3E73, 1.0)],
        grid_minor: rgb(0xDCECFF, 0.07),
        grid_major: rgb(0xDCECFF, 0.16),
        ghost_bg: rgb(0x145394, 1.0),
        ghost_keep: 0.35,
        light: [-0.35, 0.75, -0.6],
        shade: 0.52,
        gain: 1.06,
        bins: [
            rgb(0xFF5E57, 1.0),
            rgb(0xFF7AC1, 1.0),
            rgb(0x22D6B0, 1.0),
            rgb(0x5BD46A, 1.0),
            rgb(0xA98BFF, 1.0),
            rgb(0xF1EDE2, 1.0),
            rgb(0xFF8A3D, 1.0),
            rgb(0xF19BFF, 1.0),
        ],
        bad: rgb(0xD62828, 1.0),
        bad_mix: 0.55,
        bin_edge: Stroke::solid(rgb(0x07162E, 0.92), 1.3),
        contact: rgb(0x04142D, 0.45),
        contact_spread: 5.0,
        plate_top: rgb(0x2C64A0, 1.0),
        plate_side: rgb(0x245D9C, 1.0),
        floor: rgb(0x1A5796, 1.0),
        plate_edge: Stroke::solid(rgb(0xE1F0FF, 0.42), 0.8),
        label_plate: rgb(0x3A6FA8, 1.0),
        seam: Stroke::dashed(rgb(0xECF6FF, 0.85), 1.2, 6.0, 4.0),
        pin: rgb(0xECF6FF, 1.0),
        pin_size: 3.6,
        drawer: Stroke::dashed(rgb(0xE6F2FF, 0.7), 1.1, 7.0, 5.0),
        lid: Stroke::dashed(rgb(0xFF8F80, 0.8), 1.0, 3.0, 4.0),
        dims: Stroke::solid(rgb(0xF0F8FF, 0.92), 0.9),
        dims_selected: Stroke::solid(rgb(0xF0F8FF, 0.95), 0.9),
        selected: Highlight { tint: rgb(0xE6F1FF, 0.45), line: Stroke::solid(rgb(0xFFFFFF, 1.0), 3.2) },
        hovered: Highlight { tint: rgb(0xA0741A, 0.34), line: Stroke::solid(MUSTARD, 2.0) },
        invalid: Highlight { tint: rgb(0xD62828, 0.45), line: Stroke::solid(rgb(0xD62828, 1.0), 2.4) },
        highlight_edge: Stroke::solid(rgb(0x07162E, 0.9), 1.2),
        highlight_hidden: 0.35,
        selected_bin_tint: 0.15,
        handle: MUSTARD,
        handle_border: rgb(0xF0F6FF, 1.0),
        resize_hint: rgb(0xF0F6FF, 0.95),
        landing: rgb(0xF0F8FF, 0.22),
        over_edited: Stroke::dashed(rgb(0xDCECFF, 0.45), 1.0, 4.0, 4.0),
        snap_cell: Stroke::solid(rgb(0xF0F8FF, 0.6), 1.0),
        snap_fine: Stroke::solid(rgb(0xF0F8FF, 0.26), 0.8),
        paint_on: Stroke::solid(rgb(0xF0F8FF, 0.85), 1.2),
        paint_off: Stroke::dashed(rgb(0xF0F8FF, 0.85), 1.2, 4.0, 3.0),
        paint_off_fill: rgb(0xF0F8FF, 0.12),
        wall: MUSTARD,
        wall_under: Stroke::solid(rgb(0x07162E, 0.9), 5.0),
        readout: MUSTARD,
        readout_border: rgb(0xF0F6FF, 0.9),
        readout_text: rgb(0xFFF8EA, 1.0),
    };
}
