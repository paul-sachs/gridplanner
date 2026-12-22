//! Reads closed outlines from an SVG for tool pockets: Tracefinity's tool.svg (`<polygon>`s in mm),
//! Tooltrace and Inkscape exports (`<path>`, `<polyline>`, `<rect>`, `<circle>`, `<ellipse>`), with
//! `transform`s on elements and groups. Lengths come out in mm with y pointing back (SVG's y points
//! down), using the root's width/height and viewBox; without them a user unit is a millimetre.

/// Why an SVG gave no outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgError {
    NotSvg,
    NoShapes,
    /// A path or polyline that doesn't close: not an outline.
    OpenPath,
    /// Separate outlines: a pocket takes one tool.
    ManyOutlines,
}

impl SvgError {
    pub fn message(self) -> &'static str {
        match self {
            SvgError::NotSvg => "That file isn't an SVG.",
            SvgError::NoShapes => "That SVG has no closed shapes to make a pocket from.",
            SvgError::OpenPath => "That SVG has an open path; a pocket needs a closed outline (end the path with Z).",
            SvgError::ManyOutlines => {
                "That SVG has more than one separate outline; a pocket takes one tool (export tools one at a time)."
            }
        }
    }
}

type M = [f64; 6];
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mul(a: M, b: M) -> M {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn apply(m: M, p: [f64; 2]) -> [f64; 2] {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

/// Numbers in a list, separated by commas and/or spaces (`1-2` and `.5.5` split too).
fn numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'-' || c == b'+' || c == b'.' || c.is_ascii_digit() {
            let start = i;
            i += 1;
            let mut dot = c == b'.';
            while i < b.len() {
                let d = b[i];
                if d.is_ascii_digit() {
                    i += 1;
                } else if d == b'.' && !dot {
                    dot = true;
                    i += 1;
                } else if (d == b'e' || d == b'E') && i + 1 < b.len() {
                    i += 1;
                    if b[i] == b'-' || b[i] == b'+' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(v) = s[start..i].parse() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn transform(s: &str) -> M {
    let mut m = ID;
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else { break };
        let a = numbers(&rest[open + 1..open + close]);
        let g = |k: usize, d: f64| a.get(k).copied().unwrap_or(d);
        let t = match name {
            "matrix" if a.len() >= 6 => [a[0], a[1], a[2], a[3], a[4], a[5]],
            "translate" => [1.0, 0.0, 0.0, 1.0, g(0, 0.0), g(1, 0.0)],
            "scale" => [g(0, 1.0), 0.0, 0.0, g(1, g(0, 1.0)), 0.0, 0.0],
            "rotate" => {
                let (s, c) = g(0, 0.0).to_radians().sin_cos();
                let (cx, cy) = (g(1, 0.0), g(2, 0.0));
                let r = [c, s, -s, c, 0.0, 0.0];
                mul(mul([1.0, 0.0, 0.0, 1.0, cx, cy], r), [1.0, 0.0, 0.0, 1.0, -cx, -cy])
            }
            "skewX" => [1.0, 0.0, g(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, g(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => ID,
        };
        m = mul(m, t);
        rest = &rest[open + close + 1..];
    }
    m
}

/// A length attribute in mm (None for a percentage or an unknown unit).
fn length_mm(s: &str) -> Option<f64> {
    let s = s.trim();
    let v = *numbers(s).first()?;
    let unit = s.trim_start_matches(|c: char| c.is_ascii_digit() || "+-.eE".contains(c)).trim();
    Some(match unit {
        "mm" => v,
        "cm" => v * 10.0,
        "in" => v * 25.4,
        "pt" => v * 25.4 / 72.0,
        "pc" => v * 25.4 / 6.0,
        "px" | "" => v * 25.4 / 96.0,
        _ => return None,
    })
}

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    closing: bool,
    empty: bool,
}

impl Tag<'_> {
    fn get(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str())
    }

    fn num(&self, k: &str) -> f64 {
        self.get(k).and_then(|v| numbers(v).first().copied()).unwrap_or(0.0)
    }
}

fn tags(s: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(lt) = s[i..].find('<') {
        let start = i + lt + 1;
        if s[start..].starts_with("!--") {
            i = s[start..].find("-->").map_or(s.len(), |e| start + e + 3);
            continue;
        }
        if s[start..].starts_with('!') || s[start..].starts_with('?') {
            i = s[start..].find('>').map_or(s.len(), |e| start + e + 1);
            continue;
        }
        // The tag's end, skipping '>' inside quoted values.
        let mut j = start;
        let mut quote = 0u8;
        while j < b.len() {
            let c = b[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        let body = &s[start..j.min(s.len())];
        i = (j + 1).min(s.len());
        let closing = body.starts_with('/');
        let body = body.trim_start_matches('/');
        let empty = body.ends_with('/');
        let body = body.trim_end_matches('/');
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let name = &body[..name_end];
        let name = name.rsplit(':').next().unwrap_or(name);
        let mut attrs = Vec::new();
        let mut rest = &body[name_end..];
        while let Some(eq) = rest.find('=') {
            let key = rest[..eq].trim();
            let after = rest[eq + 1..].trim_start();
            let Some(q) = after.chars().next() else { break };
            if q != '"' && q != '\'' {
                break;
            }
            let Some(end) = after[1..].find(q) else { break };
            attrs.push((key.rsplit(':').next().unwrap_or(key), after[1..1 + end].to_string()));
            rest = &after[end + 2..];
        }
        out.push(Tag { name, attrs, closing, empty });
    }
    out
}

/// Points along a cubic Bézier, after `p0`.
fn cubic(out: &mut Vec<[f64; 2]>, p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2]) {
    let n = 12;
    for k in 1..=n {
        let t = k as f64 / n as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push([a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]]);
    }
}

/// Points along an elliptical arc, after `p0` (SVG's endpoint form).
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<[f64; 2]>, p0: [f64; 2], rx: f64, ry: f64, phi: f64, large: bool, sweep: bool, p1: [f64; 2]) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 {
        out.push(p1);
        return;
    }
    let (s, c) = phi.to_radians().sin_cos();
    let (dx, dy) = ((p0[0] - p1[0]) / 2.0, (p0[1] - p1[1]) / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        k = -k;
    }
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (c * cx1 - s * cy1 + (p0[0] + p1[0]) / 2.0, s * cx1 + c * cy1 + (p0[1] + p1[1]) / 2.0);
    let t0 = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let mut dt = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx) - t0;
    let tau = std::f64::consts::TAU;
    if sweep && dt < 0.0 {
        dt += tau;
    } else if !sweep && dt > 0.0 {
        dt -= tau;
    }
    let n = ((dt.abs() / tau * 48.0).ceil() as usize).max(2);
    for i in 1..=n {
        let t = t0 + dt * i as f64 / n as f64;
        let (x, y) = (rx * t.cos(), ry * t.sin());
        out.push([c * x - s * y + cx, s * x + c * y + cy]);
    }
}

/// Whether a ring's ends meet, so it was drawn closed without saying so.
fn ends_meet(r: &[[f64; 2]]) -> bool {
    r.len() >= 3 && (r[0][0] - r[r.len() - 1][0]).hypot(r[0][1] - r[r.len() - 1][1]) < 0.01
}

/// The rings of a path's data; a subpath that neither ends in Z nor comes back to its start is
/// open.
fn path(d: &str) -> Result<Vec<Vec<[f64; 2]>>, SvgError> {
    let mut cmds: Vec<(char, Vec<f64>)> = Vec::new();
    let mut from = 0;
    let mut cmd = None;
    for (i, ch) in d.char_indices() {
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            if let Some(c) = cmd {
                cmds.push((c, numbers(&d[from..i])));
            }
            cmd = Some(ch);
            from = i + 1;
        }
    }
    if let Some(c) = cmd {
        cmds.push((c, numbers(&d[from..])));
    }
    let mut rings = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    let mut open = false;
    // An unclosed subpath with any length is open; a lone moveto is nothing.
    let mut flush = |cur: &mut Vec<[f64; 2]>, rings: &mut Vec<Vec<[f64; 2]>>, closed: bool| {
        if cur.len() >= 2 && !closed && !ends_meet(cur) {
            open = true;
        }
        if cur.len() >= 3 {
            rings.push(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    let (mut p, mut start) = ([0.0, 0.0], [0.0, 0.0]);
    // The last cubic's second control point, and the last quadratic's control point.
    let (mut last_c, mut last_q): (Option<[f64; 2]>, Option<[f64; 2]>) = (None, None);
    for (c, a) in cmds {
        let rel = c.is_ascii_lowercase();
        let base = |p: [f64; 2]| if rel { p } else { [0.0, 0.0] };
        let up = c.to_ascii_uppercase();
        let (mut next_c, mut next_q) = (None, None);
        match up {
            'M' | 'L' => {
                for (k, xy) in a.as_chunks::<2>().0.iter().enumerate() {
                    let b = base(p);
                    p = [b[0] + xy[0], b[1] + xy[1]];
                    if up == 'M' && k == 0 {
                        flush(&mut cur, &mut rings, false);
                        start = p;
                    }
                    cur.push(p);
                }
            }
            'H' | 'V' => {
                let k = if up == 'H' { 0 } else { 1 };
                for v in &a {
                    p[k] = if rel { p[k] + v } else { *v };
                    cur.push(p);
                }
            }
            'C' | 'S' => {
                let n = if up == 'C' { 6 } else { 4 };
                for v in a.chunks_exact(n) {
                    let b = base(p);
                    let c1 = if up == 'C' {
                        [b[0] + v[0], b[1] + v[1]]
                    } else {
                        next_c.or(last_c).map_or(p, |q: [f64; 2]| [2.0 * p[0] - q[0], 2.0 * p[1] - q[1]])
                    };
                    let (c2, e) = ([b[0] + v[n - 4], b[1] + v[n - 3]], [b[0] + v[n - 2], b[1] + v[n - 1]]);
                    cubic(&mut cur, p, c1, c2, e);
                    next_c = Some(c2);
                    p = e;
                }
            }
            'Q' | 'T' => {
                let n = if up == 'Q' { 4 } else { 2 };
                for v in a.chunks_exact(n) {
                    let b = base(p);
                    let q = if up == 'Q' {
                        [b[0] + v[0], b[1] + v[1]]
                    } else {
                        next_q.or(last_q).map_or(p, |q: [f64; 2]| [2.0 * p[0] - q[0], 2.0 * p[1] - q[1]])
                    };
                    let e = [b[0] + v[n - 2], b[1] + v[n - 1]];
                    let c1 = [p[0] + 2.0 / 3.0 * (q[0] - p[0]), p[1] + 2.0 / 3.0 * (q[1] - p[1])];
                    let c2 = [e[0] + 2.0 / 3.0 * (q[0] - e[0]), e[1] + 2.0 / 3.0 * (q[1] - e[1])];
                    cubic(&mut cur, p, c1, c2, e);
                    next_q = Some(q);
                    p = e;
                }
            }
            'A' => {
                for v in a.as_chunks::<7>().0 {
                    let b = base(p);
                    let e = [b[0] + v[5], b[1] + v[6]];
                    arc(&mut cur, p, v[0], v[1], v[2], v[3] != 0.0, v[4] != 0.0, e);
                    p = e;
                }
            }
            'Z' => {
                flush(&mut cur, &mut rings, true);
                p = start;
            }
            _ => {}
        }
        (last_c, last_q) = (next_c, next_q);
    }
    flush(&mut cur, &mut rings, false);
    if open { Err(SvgError::OpenPath) } else { Ok(rings) }
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<[f64; 2]> {
    let n = 48;
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

/// One drawn shape of an SVG: its outlines (a path's inner subpaths are holes, even-odd), and
/// whether it is filled white, which Tracefinity uses for holes through a tool.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgPart {
    pub rings: Vec<Vec<[f64; 2]>>,
    pub white: bool,
}

/// Whether an element is filled white, by its `fill` attribute or its style's `fill:`.
fn is_white(t: &Tag) -> bool {
    let style_fill = t.get("style").and_then(|st| {
        st.split(';').find_map(|d| {
            let (k, v) = d.split_once(':')?;
            (k.trim() == "fill").then(|| v.trim().to_string())
        })
    });
    let fill = style_fill.or_else(|| t.get("fill").map(str::to_string)).unwrap_or_default();
    let f: String = fill.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    matches!(f.as_str(), "white" | "#fff" | "#ffffff" | "rgb(255,255,255)")
}

/// Every closed outline in an SVG, in mm, y pointing back, where the drawing puts it.
pub fn svg_rings(src: &str) -> Result<Vec<Vec<[f64; 2]>>, SvgError> {
    Ok(svg_parts(src)?.into_iter().flat_map(|p| p.rings).collect())
}

/// Every drawn shape in an SVG, in mm, y pointing back, where the drawing puts it.
pub fn svg_parts(src: &str) -> Result<Vec<SvgPart>, SvgError> {
    let all = tags(src);
    let Some(at) = all.iter().position(|t| t.name == "svg" && !t.closing) else { return Err(SvgError::NotSvg) };
    let root = &all[at];
    // The root's user units to mm.
    let vb = root.get("viewBox").map(numbers).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let (w, h) = (root.get("width").and_then(length_mm), root.get("height").and_then(length_mm));
    let root_m = match vb {
        Some(v) => {
            let sx = w.map_or(1.0, |w| w / v[2]);
            let sy = h.map_or(sx, |h| h / v[3]);
            [sx, 0.0, 0.0, sy, -v[0] * sx, -v[1] * sy]
        }
        None if w.is_some() => {
            let s = 25.4 / 96.0;
            [s, 0.0, 0.0, s, 0.0, 0.0]
        }
        None => ID,
    };
    // SVG's y points down; the plan's points back.
    let mut stack = vec![mul([1.0, 0.0, 0.0, -1.0, 0.0, 0.0], root_m)];
    // How deep inside a container whose shapes aren't drawn (defs, clip paths, …).
    let mut hidden = 0usize;
    let mut out = Vec::new();
    for t in &all[at + 1..] {
        let unseen = matches!(t.name, "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker");
        let container = unseen || matches!(t.name, "g" | "svg" | "a" | "switch");
        if t.closing {
            if container {
                stack.pop();
                hidden = hidden.saturating_sub(1);
            }
            continue;
        }
        let m = mul(*stack.last().unwrap_or(&ID), t.get("transform").map_or(ID, transform));
        if container {
            if !t.empty {
                stack.push(m);
                if hidden > 0 || unseen {
                    hidden += 1;
                }
            }
            continue;
        }
        if hidden > 0 || t.get("display") == Some("none") {
            continue;
        }
        let rings: Vec<Vec<[f64; 2]>> = match t.name {
            "polygon" | "polyline" => {
                let n = numbers(t.get("points").unwrap_or(""));
                let r = n.as_chunks::<2>().0.to_vec();
                if t.name == "polyline" && r.len() >= 2 && !ends_meet(&r) {
                    return Err(SvgError::OpenPath);
                }
                vec![r]
            }
            "path" => path(t.get("d").unwrap_or(""))?,
            "rect" => {
                let (x, y, w, h) = (t.num("x"), t.num("y"), t.num("width"), t.num("height"));
                vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]]
            }
            "circle" => vec![ellipse(t.num("cx"), t.num("cy"), t.num("r"), t.num("r"))],
            "ellipse" => vec![ellipse(t.num("cx"), t.num("cy"), t.num("rx"), t.num("ry"))],
            _ => Vec::new(),
        };
        let mut part = SvgPart { rings: Vec::new(), white: is_white(t) };
        for r in rings {
            let mut r: Vec<[f64; 2]> = r.into_iter().map(|p| apply(m, p)).collect();
            r.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
            while r.len() > 3 && (r[0][0] - r[r.len() - 1][0]).hypot(r[0][1] - r[r.len() - 1][1]) < 1e-6 {
                r.pop();
            }
            if r.len() >= 3 && area(&r).abs() > 1e-3 {
                part.rings.push(r);
            }
        }
        if !part.rings.is_empty() {
            out.push(part);
        }
    }
    if out.is_empty() { Err(SvgError::NoShapes) } else { Ok(out) }
}

/// A ring's signed area (positive counter-clockwise).
pub(crate) fn area(r: &[[f64; 2]]) -> f64 {
    let n = r.len();
    (0..n).map(|i| r[i][0] * r[(i + 1) % n][1] - r[(i + 1) % n][0] * r[i][1]).sum::<f64>() / 2.0
}
