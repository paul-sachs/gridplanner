//! Which filaments a bin prints in. Its body is always filament 1; its top, its tool pockets and
//! its labels' text can each take another. Filaments are numbered as slicers number them: a slicer gets every
//! coloured area as a part of its own with that number, to load any filament for.

use serde::{Deserialize, Serialize};

/// Filaments a kit may use, the body's included: as many as a four-colour printer holds.
pub const FILAMENTS: u8 = 4;

/// What filaments 1 to 4 are shown as, 0xRRGGBB, here and in the slicer until others are picked there.
pub const FILAMENT_COLOURS: [u32; FILAMENTS as usize] = [0x4A8DB7, 0xF4F4F2, 0xE0672C, 0x26282B];

/// The coloured top of a bin: every layer of its last `height` mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rim {
    pub filament: u8,
    /// From the top of the stacking lip down, mm.
    pub height: f64,
}

impl Rim {
    /// A new one's height, mm: five 0.2 mm layers.
    pub const HEIGHT: f64 = 1.0;
    /// The heights offered, mm: whole 0.2 mm layers, up to all of the stacking lip.
    pub const HEIGHTS: [f64; 4] = [0.6, 1.0, 2.0, crate::LIP];
    /// The tallest a plan may ask for, mm.
    pub const MAX: f64 = 10.0;
}

/// The coloured surface of a bin's tool pockets.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lining {
    pub filament: u8,
    /// Up the pockets' walls too, not just their floors.
    #[serde(default)]
    pub walls: bool,
}

/// The areas of a bin that print in another filament than its body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colours {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rim: Option<Rim>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pocket: Option<Lining>,
    /// The filament that fills the text cut in its label tabs, flush with their tops (plan format 13).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<u8>,
}

impl Colours {
    pub fn is_plain(&self) -> bool {
        *self == Colours::default()
    }

    /// The filaments its coloured areas use, lowest first.
    pub fn filaments(&self) -> Vec<u8> {
        let areas = [self.rim.map(|r| r.filament), self.pocket.map(|l| l.filament), self.text];
        let mut f: Vec<u8> = areas.into_iter().flatten().collect();
        f.sort();
        f.dedup();
        f
    }

    /// Kept to filaments and heights there are (a plan file may say anything).
    pub(crate) fn tidy(&mut self) {
        let ok = |f: u8| f.clamp(1, FILAMENTS);
        if let Some(r) = &mut self.rim {
            r.filament = ok(r.filament);
            r.height = if r.height.is_finite() { r.height.clamp(0.2, Rim::MAX) } else { Rim::HEIGHT };
        }
        if let Some(l) = &mut self.pocket {
            l.filament = ok(l.filament);
        }
        self.text = self.text.map(ok);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Drawer, Facing, LabelText, Plan, Turn, WallItem, from_json, from_link, share_link, to_json};

    /// A bin with text turned a quarter on its tab, as the build that wrote format 11 shared it.
    const LINK_11: &str = "https://paul-sachs.github.io/gridplanner/#plan=1.PVHRjoMgEPyXfSZNtfXa8x_uC5rGrIpKDsEg1d4Z__1maXMvwMIwMzu7UefDyJFK6oNpJ8vO6UCK5ETlRrVxM5W3jRpvfaAyU9SmdaDypMi8CoBMqwXfmgWnIH_uKnGCemDbgTNy_eISvXN-OCrquDGuB6QL3kVgsI9UHuUt6qf4-jrJV0_l9ZxuHwHGPo_7fVe0UpkreuKDop-0_mLdodwGXtEIHDVWc2DXwF6SbPUUYT67XKUaeNFVzbNGwxGQju2sca1NP0D9kpxMjC5upBft4CVtkJhSNNs_4fnwgUcniRwuhaLRP-Q-P-QFrE7BuPhy9G0ERJ3leUD8va6aoDn6UBXVFDwB_XAmgpzGEYIrW1v1PEku4F1Nm3hzeAPUIaZKYs7fIiKhn5MPkl7tgUWsxlodxVkh05JS2DKxib6DYdQy9LcctPMd5AtGaTwCz7L9Dw";

    #[test]
    fn plans_keep_colours_and_older_ones_load_plain() {
        let mut plan = Plan::new(Drawer::default());
        let id = plan.add(0, 0, 1, 1, 3, 0);
        let plain = to_json(&plan);
        assert!(!plain.contains("colours"), "a plan of one colour doesn't mention them");
        // The same plan as the formats before wrote it.
        for version in [10, 11, 12] {
            let now = format!("\"version\": {}", crate::PLAN_VERSION);
            let old = plain.replace(&now, &format!("\"version\": {version}"));
            assert_ne!(old, plain);
            assert_eq!(from_json(&old).expect("it loads"), plan);
        }

        let set = |c| {
            let mut p = plan.clone();
            p.bins.iter_mut().filter(|b| b.id == id).for_each(|b| b.colours = c);
            from_json(&to_json(&p)).expect("it loads").bins[0].colours
        };
        let c = Colours {
            rim: Some(Rim { filament: 4, height: 2.0 }),
            pocket: Some(Lining { filament: 3, walls: true }),
            text: Some(2),
        };
        assert_eq!(set(c), c);
        assert_eq!(c.filaments(), [2, 3, 4]);
        // As format 12 wrote them, before text had one.
        let mut p = plan.clone();
        p.bins[0].colours = Colours { text: None, ..c };
        let json = to_json(&p);
        assert!(!json.contains("\"text\""), "{json}");
        let old = json.replace(&format!("\"version\": {}", crate::PLAN_VERSION), "\"version\": 12");
        assert_ne!(old, json);
        assert_eq!(from_json(&old).expect("format 12 loads"), p);
        // Filaments and heights there aren't are brought back to ones there are.
        let odd = set(Colours { rim: Some(Rim { filament: 9, height: 900.0 }), pocket: None, text: Some(0) });
        assert_eq!(odd.rim, Some(Rim { filament: FILAMENTS, height: Rim::MAX }));
        assert_eq!(odd.text, Some(1));
    }

    #[test]
    fn a_format_11_plan_keeps_its_turned_text_and_takes_colours() {
        let mut p = from_link(LINK_11).expect("format 11 loads");
        let tab = WallItem {
            text: LabelText::new("M3"),
            turn: Turn::ALL[1],
            ..WallItem::new(Facing::Front, 42.0, 0.0, 84.0)
        };
        assert_eq!(p.bins[0].inside.tabs, [tab]);
        assert!(p.bins[0].colours.is_plain());
        p.bins[0].colours.rim = Some(Rim { filament: 2, height: 1.0 });
        assert_eq!(from_json(&to_json(&p)).unwrap(), p);
        assert_eq!(from_link(&share_link("https://example.com/", &p)).unwrap(), p);
    }

    #[test]
    fn only_what_a_bin_has_is_coloured() {
        let mut plan = Plan::new(Drawer::default());
        plan.add(0, 0, 1, 1, 3, 0);
        let b = &mut plan.bins[0];
        b.colours = Colours {
            rim: Some(Rim { filament: 1, height: 1.0 }),
            pocket: Some(Lining { filament: 3, walls: true }),
            text: Some(2),
        };
        assert!(b.colours_built().is_plain(), "its top is filament 1 as the rest is, and it has no pocket or text");
        b.inside.tabs.push(WallItem { text: LabelText::new("M3"), ..WallItem::new(Facing::Front, 42.0, 0.0, 42.0) });
        assert_eq!(b.colours_built(), Colours { text: Some(2), ..Colours::default() });
    }
}
