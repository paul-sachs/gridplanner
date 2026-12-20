//! Share links: the whole plan in a URL fragment, so a link opens the plan with no server.
//!
//! A link is `<page>#plan=<link version>.<data>`, where `data` is the plan file's compact JSON
//! (with its own format version), raw-deflated and base64url-encoded. Opening a link goes through
//! the plan file loader, so links made by older builds migrate like old plan files do. The
//! fragment never reaches a web server.

use std::fmt;

use base64::Engine as _;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use crate::Plan;
use crate::file::{FileError, plan_from_value, plan_to_value};

/// The link encoding this build writes; later encodings bump it.
pub const LINK_VERSION: u32 = 1;

/// Links longer than this many characters may be cut off by chat apps, mail clients and some
/// browsers; the app warns when it copies one.
pub const LONG_LINK: usize = 8000;

/// Where the web build is published: what the desktop app's links open.
pub const WEB_URL: &str = "https://paul-sachs.github.io/gridplanner/";

/// The most a link may inflate to (a plan file is a few tens of KB), so a crafted link can't
/// exhaust memory.
const MAX_JSON: usize = 4 << 20;

const B64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::URL_SAFE,
    GeneralPurposeConfig::new().with_encode_padding(false).with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

#[derive(Debug)]
pub enum ShareError {
    /// The text holds no `plan=` fragment.
    NotALink,
    /// The link was made by a newer build.
    NewerLink(u32),
    /// The data is cut short or damaged.
    Damaged,
    /// The data is a plan this build can't open.
    Plan(FileError),
}

impl fmt::Display for ShareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShareError::NotALink => write!(f, "not a GridPlanner share link"),
            ShareError::NewerLink(v) => {
                write!(f, "the link was made by a newer GridPlanner (link format {v}); update GridPlanner")
            }
            ShareError::Damaged => write!(f, "the link is damaged or cut short; copy the whole link"),
            ShareError::Plan(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ShareError {}

/// The fragment (without `#`) that carries `plan`.
pub fn fragment(plan: &Plan) -> String {
    let json = serde_json::to_vec(&plan_to_value(plan)).expect("plans serialize");
    let packed = miniz_oxide::deflate::compress_to_vec(&json, 10);
    format!("plan={LINK_VERSION}.{}", B64.encode(packed))
}

/// A link to `plan` on the page at `base` (any fragment `base` had is replaced).
pub fn link(base: &str, plan: &Plan) -> String {
    let page = base.split('#').next().unwrap_or(base);
    format!("{page}#{}", fragment(plan))
}

/// Whether `text` looks like a share link (or just its fragment), before decoding it.
pub fn is_link(text: &str) -> bool {
    payload(text).is_some()
}

/// The plan in a share link, a bare fragment (`plan=…`, with or without `#`), or a link that
/// a chat app wrapped across lines.
pub fn from_link(text: &str) -> Result<Plan, ShareError> {
    let (version, data) = payload(text).ok_or(ShareError::NotALink)?;
    let version: u32 = version.parse().map_err(|_| ShareError::Damaged)?;
    if version > LINK_VERSION {
        return Err(ShareError::NewerLink(version));
    }
    let data: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let packed = B64.decode(data.as_bytes()).map_err(|_| ShareError::Damaged)?;
    let json =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_JSON).map_err(|_| ShareError::Damaged)?;
    let value = serde_json::from_slice(&json).map_err(|_| ShareError::Damaged)?;
    plan_from_value(value).map_err(ShareError::Plan)
}

/// The link version and data of the `plan` entry in `text`'s fragment.
fn payload(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let frag = match text.split_once('#') {
        Some((_, f)) => f,
        None => text,
    };
    let value = frag.split('&').find_map(|kv| kv.trim().strip_prefix("plan="))?;
    value.split_once('.')
}
