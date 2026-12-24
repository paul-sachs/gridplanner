//! The text on a label tab.

use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The most characters a label tab's text has.
pub const LABEL_MAX: usize = 40;
const BYTES: usize = 2 * LABEL_MAX;

/// One line of text, without space round it, held in place so that what carries it can be copied
/// about freely while it is dragged.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LabelText {
    len: u8,
    utf8: [u8; BYTES],
}

impl LabelText {
    /// `s` as a label's text: one line, trimmed, and cut to what a label holds.
    pub fn new(s: &str) -> LabelText {
        let mut out = LabelText::default();
        for c in s.trim().chars().take(LABEL_MAX).map(|c| if c.is_control() { ' ' } else { c }) {
            let (at, n) = (out.len as usize, c.len_utf8());
            if at + n > BYTES {
                break;
            }
            c.encode_utf8(&mut out.utf8[at..at + n]);
            out.len += n as u8;
        }
        while out.ends_with(char::is_whitespace) {
            let n = out.trim_end().len();
            out.utf8[n..].fill(0);
            out.len = n as u8;
        }
        out
    }
}

impl Default for LabelText {
    fn default() -> LabelText {
        LabelText { len: 0, utf8: [0; BYTES] }
    }
}

impl Deref for LabelText {
    type Target = str;

    fn deref(&self) -> &str {
        std::str::from_utf8(&self.utf8[..self.len as usize]).unwrap_or_default()
    }
}

impl fmt::Display for LabelText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&**self, f)
    }
}

impl fmt::Debug for LabelText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

/// How far a label's text is turned from reading the right way up from the side its tab faces:
/// quarters, clockwise seen from above. Saved in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Turn(u8);

impl Turn {
    pub const ALL: [Turn; 4] = [Turn(0), Turn(1), Turn(2), Turn(3)];

    pub fn degrees(self) -> u32 {
        self.0 as u32 * 90
    }

    /// A quarter further.
    pub fn next(self) -> Turn {
        Turn((self.0 + 1) % 4)
    }

    /// Whether the text runs out from its wall rather than along it.
    pub fn is_sideways(self) -> bool {
        self.0 % 2 == 1
    }

    /// `p`, turned so about the origin.
    pub fn apply(self, [x, y]: [f64; 2]) -> [f64; 2] {
        match self.0 {
            0 => [x, y],
            1 => [y, -x],
            2 => [-x, -y],
            _ => [-y, x],
        }
    }
}

impl Serialize for Turn {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.degrees())
    }
}

impl<'de> Deserialize<'de> for Turn {
    /// To the nearest quarter.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Turn, D::Error> {
        Ok(Turn(((u32::deserialize(d)? % 360 + 45) / 90 % 4) as u8))
    }
}

impl Serialize for LabelText {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self)
    }
}

impl<'de> Deserialize<'de> for LabelText {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<LabelText, D::Error> {
        Ok(LabelText::new(&String::deserialize(d)?))
    }
}
