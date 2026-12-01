//! Object bodies (#1215): a Pilot may wear an object silhouette (rocket, book, ghost, ...) in place of the bar face.
//!
//! The definition is open-bot-avatar's v1 contract (MIT, Dominik Scholz; notice in `assets/marks/bodies/LICENSE`): one
//! filled path in a 0..100 box plus an eye pair. [`validate`] follows its `validate.ts` and refuses everything else, with
//! input size and path command count bounded so a hostile definition cannot hang or grow memory. [`still`] draws the
//! outline flat in the Pilot's ink with the eyes in [`super::palette::eye`] (owner, Nov 29 2026: "a lot of the edges
//! look rough"), its straight sides and resting eyes hinted onto whole pixels at the size it draws (walk r6: "We should
//! go back to the original one").

use serde_json::Value;

pub type P = (f32, f32);

/// The largest definition read, in bytes, and the most path commands (implicit repeats count).
pub const MAX_JSON: usize = 16 * 1024;
pub const MAX_COMMANDS: usize = 400;
const MAX_COORD: f32 = 10_000.0;
/// The neutral eye at scale 1, and the hard body limits of the 0..100 box (validate.ts).
pub const EYE_W: f32 = 4.0;
pub const EYE_H: f32 = 11.0;
const BODY_MIN: f32 = 6.0;
const BODY_MAX: f32 = 94.0;
const EYE_MARGIN: f32 = 1.2;
/// The resting view (motion.ts BASE_YAW, BASE_PITCH), in radians.
pub const REST_YAW: f32 = -0.3;
pub const REST_PITCH: f32 = 0.2;
/// The sides' shade of the ink (toward black), so the face reads at sidebar size.
pub const SIDE_SHADE: f32 = -0.22;
/// #1231: the house signature. A body is a solid silhouette in the Pilot's hue with two `GAP` wide slots at the bar
/// mark's -45 degree slant either side of the eye band, each with `MIN_PART` of fill all round it, so no part is cut off
/// or left thinner; all in the 48 unit box at every body's scale.
/// Whether a body is cut with the previous edition's slanted slots. Off: BRAND 7 allows the outline and the eyes only.
pub const SLOTS: bool = false;
/// Whether a body of the cast draws as the house tile ([`super::house`], walk r5). Off (owner, Nov 29 2026 16:22: "I
/// don't like how the pilots are square... We should go back to the original one"): every Pilot wears its own shape.
pub const TILE: bool = false;
/// Whether a house Pilot that picked nothing wears its cast body ([`brand`]). Off (owner, Nov 29 2026 17:13, the
/// onboarding look picker's robot, bot, bat, mushroom, acorn, bell, cat, fox and hood: "the best pilots we had"): it
/// draws its own shape.
pub const DRESS: bool = false;
pub const GAP: f32 = 1.5;
pub const MIN_PART: f32 = 3.0;
/// The face's solid area in the 48 unit box at rest, and the eye width there (#1231).
pub const AREA: f32 = 560.0;
pub const EYE: f32 = 2.8;

#[derive(Clone, Debug, PartialEq)]
pub struct Eyes {
    pub x: f32,
    pub y: f32,
    pub spacing: f32,
    pub scale: f32,
}

/// A validated definition with its flattened outline (one polygon per closed subpath, nonzero fill).
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub id: String,
    pub name: String,
    pub path: String,
    pub eyes: Eyes,
    pub polys: Vec<Vec<P>>,
    /// Drawn in its own 0..100 box at the size asked, not fitted to the house's optical area: a bot design keeps the
    /// size and strokes the look picker draws it with ([`super::bot_marks::as_body`]).
    pub own_box: bool,
    /// The resting eye's own size in the body's box (width, height), in place of the house pill: a Pilot shape's short
    /// pill, at least two pixels wide at 20 px ([`super::shapes`]). The states still stretch the house pill's shape.
    pub eye: Option<P>,
}

/// The vendored gallery, as JSON (assets/marks/bodies).
pub const GALLERY: [(&str, &str); 37] = [
    ("book", include_str!("../../../../assets/marks/bodies/book.json")),
    ("brain", include_str!("../../../../assets/marks/bodies/brain.json")),
    ("bull", include_str!("../../../../assets/marks/bodies/bull.json")),
    ("bunny", include_str!("../../../../assets/marks/bodies/bunny.json")),
    ("camera", include_str!("../../../../assets/marks/bodies/camera.json")),
    ("cat", include_str!("../../../../assets/marks/bodies/cat.json")),
    ("cloud", include_str!("../../../../assets/marks/bodies/cloud.json")),
    ("ghost", include_str!("../../../../assets/marks/bodies/ghost.json")),
    ("magnifier", include_str!("../../../../assets/marks/bodies/magnifier.json")),
    ("paint-brush", include_str!("../../../../assets/marks/bodies/paint-brush.json")),
    ("palette", include_str!("../../../../assets/marks/bodies/palette.json")),
    ("rocket", include_str!("../../../../assets/marks/bodies/rocket.json")),
    ("shield", include_str!("../../../../assets/marks/bodies/shield.json")),
    ("star", include_str!("../../../../assets/marks/bodies/star.json")),
    ("witch-hat", include_str!("../../../../assets/marks/bodies/witch-hat.json")),
    ("nova", include_str!("../../../../assets/marks/bodies/nova.json")),
    ("scout", include_str!("../../../../assets/marks/bodies/scout.json")),
    ("ops", include_str!("../../../../assets/marks/bodies/ops.json")),
    ("analyst", include_str!("../../../../assets/marks/bodies/analyst.json")),
    ("messenger", include_str!("../../../../assets/marks/bodies/messenger.json")),
    ("designer", include_str!("../../../../assets/marks/bodies/designer.json")),
    ("guard", include_str!("../../../../assets/marks/bodies/guard.json")),
    ("planner", include_str!("../../../../assets/marks/bodies/planner.json")),
    ("writer", include_str!("../../../../assets/marks/bodies/writer.json")),
    ("builder", include_str!("../../../../assets/marks/bodies/builder.json")),
    ("owl", include_str!("../../../../assets/marks/bodies/owl.json")),
    // The Good Company cast's own shapes (pilots.json), after the gallery so its places hold.
    ("briefcase", include_str!("../../../../assets/marks/bodies/briefcase.json")),
    ("clipboard", include_str!("../../../../assets/marks/bodies/clipboard.json")),
    ("stamp", include_str!("../../../../assets/marks/bodies/stamp.json")),
    ("receipt", include_str!("../../../../assets/marks/bodies/receipt.json")),
    ("chat", include_str!("../../../../assets/marks/bodies/chat.json")),
    // Open-bot-avatar 0.3's starter examples and its gallery's egg (docs/pilot-states-plan.md slice 5), last so every
    // place above holds. Its own chat stays out (the cast's chat has the id), and so does its watering can: the spout
    // fills the box, so it cannot carry the shared optical area (#1231) and would read 15% small.
    ("controller", include_str!("../../../../assets/marks/bodies/controller.json")),
    ("barbell", include_str!("../../../../assets/marks/bodies/barbell.json")),
    ("mug", include_str!("../../../../assets/marks/bodies/mug.json")),
    ("lightbulb", include_str!("../../../../assets/marks/bodies/lightbulb.json")),
    ("sprout", include_str!("../../../../assets/marks/bodies/sprout.json")),
    ("egg", include_str!("../../../../assets/marks/bodies/egg.json")),
];

/// A gallery body by id.
pub fn gallery(id: &str) -> Option<Body> {
    GALLERY.iter().find(|(k, _)| *k == id).and_then(|(_, j)| validate(j).ok())
}

/// The Good Company body a Pilot wears when nothing was picked for it (`docs/brand/concepts/good-company/pilots.json`):
/// the four named house Pilots wear the cast's shape for their job (the one that runs the room a briefcase, research
/// a magnifier, the builder a clipboard, design a paint brush), every other house Pilot wears Nova, and provider
/// agents (`agent:` ids) draw their own marks and get no house body.
pub fn brand(id: &str) -> Option<&'static str> {
    match id {
        // The cast by id. A Pilot hired before the cast was renamed keeps its old id and its body.
        "lead" | "researcher" => Some("briefcase"),
        "scout" => Some("magnifier"),
        "shipper" | "atlas" => Some("rocket"),
        "reviewer" | "iris" => Some("clipboard"),
        _ if id.starts_with("agent:") => None,
        _ => Some("nova"),
    }
}

/// The Good Company cast: each body's default colour (pilots.json `hex`). Shape is the identity; this is the colour
/// each ships with.
pub const CAST: [(&str, u32); 18] = [
    ("nova", 0x7cc4ff),
    ("briefcase", 0x6e6e6e),
    ("magnifier", 0x12a594),
    ("clipboard", 0xe4d5b0),
    ("paint-brush", 0xff7a1a),
    ("book", 0xa8693f),
    ("rocket", 0xf2452e),
    ("stamp", 0x141414),
    ("shield", 0x27408f),
    ("receipt", 0xf4f4f4),
    ("chat", 0x1fb85c),
    ("ghost", 0xf4f4f4),
    // More to choose from (owner, Nov 28 walk: "They had more things to choose"): object bodies in the cast's own
    // style, never the retired faces or animals; each in a palette colour until a swatch is picked.
    ("lightbulb", 0xfacc15),
    ("mug", 0xa8693f),
    ("controller", 0x6d28d9),
    ("camera", 0x2a2a2e),
    ("cloud", 0x7cc4ff),
    ("star", 0xd28f09),
];

/// The body a stored mark carries after `|body=`: a gallery id or a definition's JSON. `None` when there is none or it
/// does not validate (the mark then draws the bar face).
pub fn from_stored(s: &str) -> Option<Body> {
    let (_, b) = s.split_once("|body=")?;
    let b = b.trim();
    if b.starts_with('{') {
        validate(b).ok()
    } else {
        gallery(b)
    }
}

fn slug(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=40).contains(&b.len())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// Reads and checks a definition; the errors say what to fix.
pub fn validate(json: &str) -> Result<Body, Vec<String>> {
    if json.len() > MAX_JSON {
        return Err(vec![format!("definition is {} bytes; at most {MAX_JSON}", json.len())]);
    }
    let v: Value = crate::json_from_str(json).map_err(|e| vec![format!("not JSON: {e}")])?;
    let Some(o) = v.as_object() else { return Err(vec!["definition must be a JSON object".into()]) };
    let mut errors = Vec::new();
    for k in o.keys().filter(|k| !["version", "id", "name", "body", "eyes"].contains(&k.as_str())) {
        errors.push(format!("unknown field \"{k}\""));
    }
    if o.get("version").and_then(Value::as_f64) != Some(1.0) {
        errors.push("version must be 1".into());
    }
    let id = o.get("id").and_then(Value::as_str).filter(|s| slug(s)).map(str::to_string);
    if id.is_none() {
        errors.push("id must be a lowercase slug of 1-40 chars [a-z0-9-]".into());
    }
    let name = o.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(|c| c.is_control() || c == '<' || c == '>') {
        errors.push("name must be 1-40 printable characters without < or >".into());
    }
    let mut path = None;
    match o.get("body").and_then(Value::as_object) {
        None => errors.push("body must be an object { \"path\": \"...\" }".into()),
        Some(b) => {
            for k in b.keys().filter(|k| *k != "path") {
                errors.push(format!("unknown field \"body.{k}\""));
            }
            match b.get("path").and_then(Value::as_str) {
                Some(p) => path = Some(p.to_string()),
                None => errors.push("body.path must be a string".into()),
            }
        }
    }
    let mut eyes = None;
    match o.get("eyes").and_then(Value::as_object) {
        None => errors.push("eyes must be an object { x, y, spacing, scale }".into()),
        Some(e) => {
            for k in e.keys().filter(|k| !["x", "y", "spacing", "scale"].contains(&k.as_str())) {
                errors.push(format!("unknown field \"eyes.{k}\""));
            }
            let n = |k: &str| e.get(k).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
            match (n("x"), n("y"), n("spacing"), n("scale")) {
                (Some(x), Some(y), Some(spacing), Some(scale)) => {
                    if !(0.6..=1.8).contains(&scale) {
                        errors.push(format!("eyes.scale {scale} out of range 0.6..1.8"));
                    }
                    if spacing < EYE_W * scale * 1.75 || spacing > 40.0 {
                        errors.push(format!("eyes.spacing {spacing} out of range for scale {scale}"));
                    }
                    eyes = Some(Eyes { x, y, spacing, scale });
                }
                _ => errors.push("eyes.x, y, spacing and scale must be finite numbers".into()),
            }
        }
    }
    let mut polys = Vec::new();
    if let Some(p) = &path {
        match parse(p) {
            Err(e) => errors.push(format!("body.path: {e}")),
            Ok(ps) => polys = ps,
        }
    }
    if !polys.is_empty() {
        let (x0, y0, x1, y1) = bounds(&polys);
        if x0 < BODY_MIN || y0 < BODY_MIN || x1 > BODY_MAX || y1 > BODY_MAX {
            errors.push("body.path leaves the safe area; keep geometry within 8..92".into());
            return Err(errors);
        }
        let (w, h) = (x1 - x0, y1 - y0);
        if w.max(h) < 40.0 || w.min(h) < 14.0 {
            errors.push(format!("body is too small ({w:.1}x{h:.1})"));
        }
        if area(&polys) < 600.0 {
            errors.push("body fill area is too thin to carry eyes; at least 600 units".into());
        }
        if let Some(e) = &eyes {
            if !eyes_fit(&polys, e, e.scale, EYE_MARGIN) {
                errors.push("eyes must sit inside the body with 1.2 units margin".into());
            }
        }
    }
    match (errors.is_empty(), id, eyes, path) {
        (true, Some(id), Some(eyes), Some(path)) => Ok(Body { id, name: name.to_string(), path, eyes, polys, own_box: false, eye: None }),
        _ => Err(errors),
    }
}

/// One filled path: M L H V C Q A Z, absolute or relative. Every subpath must close; curves flatten to polylines.
pub fn parse(d: &str) -> Result<Vec<Vec<P>>, String> {
    let b = d.as_bytes();
    let (mut i, mut cmds, mut cmd) = (0usize, 0usize, 0u8);
    let (mut out, mut cur): (Vec<Vec<P>>, Vec<P>) = (Vec::new(), Vec::new());
    let (mut x, mut y, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    let sep = |b: &[u8], i: &mut usize| {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
    };
    loop {
        sep(b, &mut i);
        if i >= b.len() {
            break;
        }
        let c = b[i];
        if c.is_ascii_alphabetic() {
            if !b"MmLlHhVvCcQqAaZz".contains(&c) {
                return Err(format!("unsupported command {}", c as char));
            }
            cmd = c;
            i += 1;
        } else if cmd == 0 || cmd.eq_ignore_ascii_case(&b'z') {
            return Err("a number without a command".into());
        }
        cmds += 1;
        if cmds > MAX_COMMANDS {
            return Err(format!("more than {MAX_COMMANDS} commands"));
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let up = cmd.to_ascii_uppercase();
        if up == b'Z' {
            if cur.len() >= 3 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            (x, y) = (sx, sy);
            continue;
        }
        if up == b'M' {
            if cur.len() > 1 {
                return Err("a subpath is not closed (end it with Z)".into());
            }
            (x, y) = (ox + num(b, &mut i)?, oy + num(b, &mut i)?);
            (sx, sy) = (x, y);
            cur = vec![(x, y)];
            cmd = if rel { b'l' } else { b'L' };
            continue;
        }
        if cur.is_empty() {
            cur.push((x, y));
        }
        let (px, py) = (x, y);
        match up {
            b'L' => (x, y) = (ox + num(b, &mut i)?, oy + num(b, &mut i)?),
            b'H' => x = ox + num(b, &mut i)?,
            b'V' => y = (if rel { y } else { 0.0 }) + num(b, &mut i)?,
            b'C' | b'Q' => {
                let k = if up == b'C' { 3 } else { 2 };
                let mut q = [(0f32, 0f32); 3];
                for p in q.iter_mut().take(k) {
                    *p = (ox + num(b, &mut i)?, oy + num(b, &mut i)?);
                }
                for s in 1..=8 {
                    let t = s as f32 / 8.0;
                    let m = 1.0 - t;
                    cur.push(if k == 3 {
                        let (a, b2, c2, d2) = (m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t);
                        (a * px + b2 * q[0].0 + c2 * q[1].0 + d2 * q[2].0, a * py + b2 * q[0].1 + c2 * q[1].1 + d2 * q[2].1)
                    } else {
                        (m * m * px + 2.0 * m * t * q[0].0 + t * t * q[1].0, m * m * py + 2.0 * m * t * q[0].1 + t * t * q[1].1)
                    });
                }
                (x, y) = q[k - 1];
                cur.pop();
            }
            _ => {
                let (rx, ry, phi) = (num(b, &mut i)?, num(b, &mut i)?, num(b, &mut i)?);
                let (large, sweep) = (flag(b, &mut i)?, flag(b, &mut i)?);
                (x, y) = (ox + num(b, &mut i)?, oy + num(b, &mut i)?);
                arc(&mut cur, (px, py), (rx, ry, phi), large, sweep, (x, y));
            }
        }
        cur.push((x, y));
    }
    if cur.len() > 1 {
        return Err("a subpath is not closed (end it with Z)".into());
    }
    if out.is_empty() {
        return Err("no closed subpath".into());
    }
    Ok(out)
}

fn num(b: &[u8], i: &mut usize) -> Result<f32, String> {
    while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
        *i += 1;
    }
    let s = *i;
    if *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') {
        *i += 1;
    }
    let mut digits = 0;
    while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !b[s..*i].contains(&b'.'))) {
        digits += b[*i].is_ascii_digit() as usize;
        *i += 1;
    }
    if digits > 0 && *i < b.len() && (b[*i] == b'e' || b[*i] == b'E') {
        *i += 1;
        if *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') {
            *i += 1;
        }
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
    }
    let v: f32 = std::str::from_utf8(&b[s..*i]).ok().filter(|_| digits > 0).and_then(|t| t.parse().ok()).ok_or("expected a number")?;
    if !v.is_finite() || v.abs() > MAX_COORD {
        return Err("a number out of range".into());
    }
    Ok(v)
}

fn flag(b: &[u8], i: &mut usize) -> Result<bool, String> {
    while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
        *i += 1;
    }
    let f = b.get(*i).copied();
    *i += 1;
    match f {
        Some(b'0') => Ok(false),
        Some(b'1') => Ok(true),
        _ => Err("an arc flag must be 0 or 1".into()),
    }
}

/// The SVG endpoint arc (SVG 1.1 F.6.5) as at most 16 chords, end point excluded.
fn arc(out: &mut Vec<P>, (x1, y1): P, (rx, ry, phi): (f32, f32, f32), large: bool, sweep: bool, (x2, y2): P) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 || ((x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6) {
        return;
    }
    let (s, c) = phi.to_radians().sin_cos();
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (xp, yp) = (c * dx + s * dy, -s * dx + c * dy);
    let lam = xp * xp / (rx * rx) + yp * yp / (ry * ry);
    if lam > 1.0 {
        (rx, ry) = (rx * lam.sqrt(), ry * lam.sqrt());
    }
    let den = rx * rx * yp * yp + ry * ry * xp * xp;
    let k = ((rx * rx * ry * ry - den) / den).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cxp, cyp) = (k * rx * yp / ry, -k * ry * xp / rx);
    let (cx, cy) = (c * cxp - s * cyp + (x1 + x2) / 2.0, s * cxp + c * cyp + (y1 + y2) / 2.0);
    let t1 = ((yp - cyp) / ry).atan2((xp - cxp) / rx);
    let mut dt = ((-yp - cyp) / ry).atan2((-xp - cxp) / rx) - t1;
    let tau = std::f32::consts::TAU;
    if sweep && dt < 0.0 {
        dt += tau;
    } else if !sweep && dt > 0.0 {
        dt -= tau;
    }
    let n = (dt.abs() / (tau / 16.0)).ceil().clamp(1.0, 16.0) as usize;
    for k in 1..n {
        let (st, ct) = (t1 + dt * k as f32 / n as f32).sin_cos();
        out.push((cx + rx * ct * c - ry * st * s, cy + rx * ct * s + ry * st * c));
    }
}

pub fn bounds(polys: &[Vec<P>]) -> (f32, f32, f32, f32) {
    polys.iter().flatten().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)))
}

fn edges(polys: &[Vec<P>]) -> impl Iterator<Item = (P, P)> + '_ {
    tally(polys.iter().map(Vec::len).sum());
    polys.iter().flat_map(|p| (0..p.len()).map(move |k| (p[(k + p.len() - 1) % p.len()], p[k])))
}

thread_local! {
    static WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Adds `n` edge visits to this thread's tally (one add per pass, not per edge).
fn tally(n: usize) {
    WORK.with(|w| w.set(w.get().saturating_add(n as u64)));
}

/// The edges this thread has walked in outline passes so far ([`validate`], [`build`]: every winding test, scanline,
/// slant line and clip). A test bounds a hostile import by this count instead of by the wall clock, which a loaded
/// machine stretches (rev1244: 1,335 ms against a 500 ms cap under a parallel gate).
pub fn work() -> u64 {
    WORK.with(std::cell::Cell::get)
}

/// Nonzero winding: inside the fill.
pub fn inside(polys: &[Vec<P>], x: f32, y: f32) -> bool {
    let mut w = 0;
    for (a, b) in edges(polys) {
        let cross = (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1);
        if a.1 <= y {
            if b.1 > y && cross > 0.0 {
                w += 1;
            }
        } else if b.1 <= y && cross < 0.0 {
            w -= 1;
        }
    }
    w != 0
}

/// Filled area under the nonzero rule, by half-unit scanlines, within the 0..100 box (at most 200 lines).
pub fn area(polys: &[Vec<P>]) -> f32 {
    let (_, y0, _, y1) = bounds(polys);
    let (y0, y1) = (y0.max(0.0), y1.min(100.0));
    let mut total = 0.0;
    let mut y = y0 + 0.25;
    while y < y1 {
        let mut xs: Vec<(f32, i32)> = edges(polys)
            .filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
            .map(|(a, b)| (a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }))
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut w = 0;
        for k in 0..xs.len() {
            w += xs[k].1;
            if w != 0 && k + 1 < xs.len() {
                total += (xs[k + 1].0 - xs[k].0) * 0.5;
            }
        }
        y += 0.5;
    }
    total
}

/// Whether `e` sits inside the fill as the validator checks it (its own scale, the 1.2 unit margin).
pub fn eyes_inside(polys: &[Vec<P>], e: &Eyes) -> bool {
    eyes_fit(polys, e, e.scale, EYE_MARGIN)
}

/// Whether both eye pills at `scale`, grown by `margin`, sit inside the fill (validate.ts eyeOutline).
fn eyes_fit(polys: &[Vec<P>], e: &Eyes, scale: f32, margin: f32) -> bool {
    let (hw, hh) = (EYE_W * scale / 2.0 + margin, EYE_H * scale / 2.0 + margin);
    let straight = (hh - hw).max(0.0);
    [e.x - e.spacing / 2.0, e.x + e.spacing / 2.0].iter().all(|&cx| {
        let ring = (0..16).map(|k| {
            let (s, c) = (k as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
            (cx + c * hw, e.y + s * hw + s.signum() * straight)
        });
        let flanks = [-0.5f32, 0.0, 0.5].into_iter().flat_map(|f| [(cx - hw, e.y + f * straight), (cx + hw, e.y + f * straight)]);
        ring.chain(flanks).chain([(cx, e.y)]).all(|(x, y)| inside(polys, x, y))
    })
}

/// A frame in a `size` unit box: cross-sections back to front (`true` = face, in the ink; `false` = side, in the shade)
/// and the two eyes as (centre x, centre y, width, height). `body` is how much of its size the body keeps while it
/// gives way to a mark (1 whole, 0 gone: [`body_scale`]), and `marks` are the mark's parts as outlines in the face's
/// ink, drawn over the body ([`mark_parts`]). `look` is the eyes' shape as (arc, slit), 0..1 each: (0, 0) is the plain
/// pill, which `eyes` draws as is; anything else is the outline [`eye_outline`] gives. An eye `0` wide is on the far
/// side of a body turned away and is not drawn. `ribbons` are the pieces of a working turn's band or a celebration's
/// cage ([`super::ribbons`]), behind the body or in front of it, coloured from `seed`'s run of the body's hue.
#[derive(Clone, Debug)]
pub struct Still {
    pub layers: Vec<(Vec<Vec<P>>, bool)>,
    pub eyes: [(f32, f32, f32, f32); 2],
    pub body: f32,
    pub marks: Vec<Vec<P>>,
    /// Drawn in the surface's colour under a badge's marks, so the badge reads over the body's corner.
    pub ground: Vec<Vec<P>>,
    pub look: P,
    pub ribbons: Vec<super::ribbons::Piece>,
    pub seed: u32,
    /// How far the eyes lean, radians: the left eye this way, the right the other ([`super::house::Eye::Tilt`]).
    pub tilt: f32,
    /// Where the body's 0..100 box lands in this frame (scale, x, y): a bot design's own coloured parts follow the
    /// outline through it ([`super::paint::bot_at`]).
    pub place: (f32, f32, f32),
}

/// A body at one size: its outline in the 0..100 box (one flat layer), the eyes, how far they may look
/// each way (left, right, up, down, as shares of `GAZE`), and the fit of the resting view into the box. [`volume`] keeps
/// one per (body, size); a frame only re-projects it.
#[derive(Debug, PartialEq)]
pub struct Volume {
    layers: Vec<(Vec<Vec<P>>, f32, bool)>,
    /// The outline's bounds in the 0..100 box (x0, y0, x1, y1) and the frame's size: a mark is sized from them
    /// ([`mark_parts`]).
    outline: (f32, f32, f32, f32),
    size: f32,
    centre: P,
    half: f32,
    eyes: [P; 2],
    /// The pill the states stretch, and the face's own eye at rest (the same pill but on a house face), in the box.
    eye: P,
    rest: P,
    tilt: f32,
    reach: [f32; 4],
    fit: (f32, f32, f32),
    cuts: Vec<(f32, f32, f32)>,
    /// The resting silhouette in the frame: the hoops of the ribbons stand off it ([`super::ribbons::Rim`]).
    rim: Vec<Vec<P>>,
}

impl Volume {
    /// The signature cuts' centres across the slant ((x + y) / sqrt 2) on the front face seen straight on, in the box.
    pub fn cuts(&self) -> Vec<f32> {
        self.cuts.iter().map(|(c, _, _)| (c + CUT_LEAN * self.half) * self.fit.0 + (self.fit.1 + self.fit.2) * FRAC_1_SQRT_2).collect()
    }
}

use std::f32::consts::FRAC_1_SQRT_2;
/// How far a cut leans with depth so the cuts of every layer line up at the resting view (a clean gap, not a seam): a
/// layer `z` deep is cut `CUT_LEAN * z` further across the slant.
const CUT_LEAN: f32 = -((-0.29552) - 0.95534 * 0.19867) * FRAC_1_SQRT_2 / ((0.95534 + (-0.29552) * 0.19867 + 0.98007) / 2.0);

/// The clipboard's tan on a light ground: the cast's 0xe4d5b0 darkened to read at 3:1 on white.
pub const CLIPBOARD_ON_LIGHT: u32 = 0xa3824a;

/// Whether `id` is a body of the Good Company cast ([`CAST`]): these draw in their own colour.
pub(crate) fn is_brand(id: &str) -> bool {
    CAST.iter().any(|(k, _)| *k == id)
}

/// The hue a body draws in. A chosen (non-neutral) `ink` tints any body, including the Good Company cast (BRAND 3 & 7:
/// shape is the identity; colour is a choice). A neutral `ink` falls back to the cast's default from `pilots.json`
/// (paper in graphite on light, tan clipboard deeper on light, ink in paper on dark so none sinks), or a palette hue
/// picked by `(seed, id)` for non-cast bodies.
pub fn hue(ink: u32, surface: u32, seed: u64, id: &str) -> u32 {
    let ch = [ink >> 16 & 0xff, ink >> 8 & 0xff, ink & 0xff];
    let dark = super::palette::luminance(surface) < 0.4;
    if ch.iter().max().unwrap() - ch.iter().min().unwrap() > 24 {
        return ink;
    }
    // Owner, Nov 29 2026: "something more consistent": a cast Pilot's own colour, one for each ground (house::FACES).
    if let Some(f) = super::house::face(id) {
        return if dark { f.dark } else { f.light };
    }
    let sw = super::palette::PALETTE[1 + (super::palette::hash(&format!("{seed:x}:{id}")) % 9) as usize];
    if dark { sw.ink_dark } else { sw.ink_light }
}

/// [`hue`] when a swatch colour may have been explicitly picked (including graphite): a picked swatch always wins.
pub fn hue_for(ink: u32, surface: u32, seed: u64, id: &str, picked: bool) -> u32 {
    if picked {
        ink
    } else {
        hue(ink, surface, seed, id)
    }
}

/// How far a full look moves the eyes, in eye widths and heights (validate.ts GAZE_X, GAZE_Y).
const GAZE: P = (1.5, 1.1);

/// One view of the volume: its turn in radians, the eyes' look (-1..1 each way), their shape (shares of the pill's width
/// and height) and the lid (1 open). `dots` and `bang` (0..1 each) are how far the body has given way to the three dots
/// of thinking and the exclamation mark of an error (open-bot-avatar 0.3 `Pose.dots`, `Pose.bang`); `clock` is the
/// mark's time in seconds on the Pilot's own clock, 0 under reduced motion (the marks hold still there). `arc` and
/// `slit` (0..1) shape the eyes toward the happy arc and the waiting slit (open-bot-avatar 0.3 `Pose.eyes`); mixed, the
/// eyes morph from one shape to the next. `ribbons` (0..1) is how far a working turn's band or a done Pilot's
/// celebration cage is drawn out, `cage` which of the two it is (below 0.5 the band), `sweep` how far round the turn
/// has carried them (radians, signed) and `seed` the Pilot's draw of hoops, lanes and timing (open-bot-avatar 0.3
/// `Pose.ribbons`, `Pose.cage`, `Pose.sweep`; [`super::ribbons`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub look: P,
    pub shape: P,
    pub lid: f32,
    pub dots: f32,
    pub bang: f32,
    pub clock: f32,
    pub arc: f32,
    pub slit: f32,
    pub ribbons: f32,
    pub cage: f32,
    pub sweep: f32,
    pub seed: u32,
    /// The states of our own (slice 7, [`super::notes`]): how far a Pilot is asleep (eyes shut, Zs rising) and how far
    /// it is handing off (an arrow sliding off to the right), 0..1 each; the body draws back to make room for either.
    pub zz: f32,
    pub pass: f32,
    /// A Pilot shape's state mark ([`super::shapes::view`]): a small badge in the frame's top right corner, the body
    /// whole and the same size in every state.
    pub badge: Option<super::notes::Badge>,
}

impl View {
    pub const REST: View = View { yaw: REST_YAW, pitch: REST_PITCH, look: (0.0, 0.0), shape: (1.0, 1.0), lid: 1.0, dots: 0.0, bang: 0.0, clock: 0.0, arc: 0.0, slit: 0.0, ribbons: 0.0, cage: 0.0, sweep: 0.0, seed: 0, zz: 0.0, pass: 0.0, badge: None };
    pub fn lerp(&self, o: &View, t: f32) -> View {
        let m = |a: f32, b: f32| a + (b - a) * t;
        // The ribbons stay where the side that shows them has carried them, in its layout: a celebration fading out
        // keeps its cage (motion.ts `blendPoses`).
        let (a, b) = (self.ribbons > 0.0, o.ribbons > 0.0);
        let keep = |x: f32, y: f32| if a && b { m(x, y) } else if a { x } else { y };
        View {
            ribbons: m(self.ribbons, o.ribbons),
            cage: keep(self.cage, o.cage),
            sweep: keep(self.sweep, o.sweep),
            seed: o.seed,
            zz: m(self.zz, o.zz),
            pass: m(self.pass, o.pass),
            badge: if t < 0.5 { self.badge } else { o.badge },
            yaw: m(self.yaw, o.yaw),
            pitch: m(self.pitch, o.pitch),
            look: (m(self.look.0, o.look.0), m(self.look.1, o.look.1)),
            shape: (m(self.shape.0, o.shape.0), m(self.shape.1, o.shape.1)),
            lid: m(self.lid, o.lid),
            dots: m(self.dots, o.dots),
            bang: m(self.bang, o.bang),
            clock: o.clock,
            arc: m(self.arc, o.arc),
            slit: m(self.slit, o.slit),
        }
    }
}

/// Builds the volume (use [`volume`], which caches it). Owner, Nov 29 2026 13:59 ("a lot of the edges look rough"):
/// a body is drawn flat, one outline in one colour, no extruded sides, hinted onto the pixel grid at `size` ([`hint`]).
pub fn build(body: &Body, size: f32) -> Volume {
    if let Some(face) = super::house::face(&body.id).filter(|_| TILE) {
        return house(face, size);
    }
    let (x0, y0, x1, y1) = bounds(&body.polys);
    let centre = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let e = &body.eyes;
    let mut v = Volume { layers: vec![(body.polys.clone(), 0.0, true)], outline: (x0, y0, x1, y1), size, centre, half: 0.0, eyes: [(e.x - e.spacing / 2.0, e.y), (e.x + e.spacing / 2.0, e.y)], eye: (0.0, 0.0), rest: (0.0, 0.0), tilt: 0.0, reach: [0.0; 4], fit: (1.0, 0.0, 0.0), cuts: Vec::new(), rim: Vec::new() };
    // Fit the outline into the box with a 2/48 margin, centred; motion stays inside the 56 unit box.
    let (m, u) = (size * 2.0 / 48.0, size / 48.0);
    // #1231: then down to the house's optical area, so every face carries the same solid area (a ghost is no bigger
    // than a rocket); a body the box already holds back keeps its fit.
    let fit = (size - 2.0 * m) / (x1 - x0).max(y1 - y0);
    let solid = area(&body.polys) * fit * fit;
    let s = if body.own_box { size / 100.0 } else { fit.min(fit * (AREA * u * u / solid).sqrt()) };
    v.fit = if body.own_box { (s, 0.0, 0.0) } else { (s, size / 2.0 - centre.0 * s, size / 2.0 - centre.1 * s) };
    // The same eye pair on every body, [`EYE`] wide in the 48 unit box, smaller only where the body cannot hold it.
    // A body with its own resting eye keeps it; the states stretch the house pill of the same width.
    let scale = match body.eye {
        Some((w, _)) => w / EYE_W,
        None => [1.0, 0.85, 0.7, 0.55].into_iter().map(|k| k * EYE * u / s / EYE_W).find(|&k| eyes_fit(&body.polys, e, k, EYE_MARGIN)).unwrap_or(e.scale),
    };
    let (w, h) = (EYE_W * scale, EYE_H * scale);
    (v.eye, v.rest) = ((w, h), body.eye.unwrap_or((w, h)));
    v.reach = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)].map(|(ux, uy): P| {
        let moved = |k: f32| Eyes { x: e.x + ux * k * GAZE.0 * w, y: e.y + uy * k * GAZE.1 * w, ..e.clone() };
        [1.0, 0.8, 0.6, 0.4, 0.2].into_iter().find(|&k| eyes_fit(&body.polys, &moved(k), scale, EYE_MARGIN)).unwrap_or(0.0)
    });
    // The signature: as the bar mark's middle slice carries its eyes, the band between the two cuts carries the eye
    // pair; each cut sits a quarter box unit clear of the eyes, moved out up to 8 more until it fits as a slot with
    // MIN_PART of fill all round, else dropped.
    let along = |q: &P| (q.0 + q.1) * FRAC_1_SQRT_2;
    let (g, eye_clear) = (GAP * u / s, GAP * u / s / 2.0 + w / 2.0 + (h - w) / 2.0 * FRAC_1_SQRT_2);
    let eye_u = v.eyes.map(|q| along(&q));
    let (mid, reach) = ((eye_u[0] + eye_u[1]) / 2.0, (eye_u[0] - eye_u[1]).abs() / 2.0 + eye_clear + 0.25 * u / s);
    let slant = Slant::of(&body.polys);
    let ok = |c: f32| eye_u.iter().all(|e| (c - e).abs() > eye_clear).then(|| reach_of(&slant, c, g, MIN_PART * u / s)).flatten().map(|t| (c, t));
    let find = |from: f32, k: f32| (0..=32).map(|i| from + k * i as f32 * 0.25 * u / s).find_map(ok);
    let mut found: Vec<(f32, (f32, f32))> = [-1.0f32, 1.0].into_iter().filter_map(|k| find(mid + k * reach, k)).collect();
    // A side that cannot hold a slot (a horn, an ear) gives its cut to the other side, one bar period further out.
    if let [(c, _)] = found[..] {
        let k = (c - mid).signum();
        found.extend(find(c + k * (GAP + 2.0 * MIN_PART) * u / s, k));
    }
    // Good Company BRAND 7: a Pilot is one outline with two pill eyes and nothing else. The slanted slots were the
    // previous edition's signature and are no longer cut.
    if !SLOTS {
        found.clear();
    }
    v.cuts = found.into_iter().map(|(c, (t0, t1))| (c, t0, t1)).collect();
    for l in &mut v.layers {
        for &(c, t0, t1) in &v.cuts {
            l.0 = l.0.iter().flat_map(|p| notch(p, (c - g / 2.0, c + g / 2.0), (t0, t1))).collect();
        }
    }
    hint(&mut v);
    v.rim = v.layers[0].0.iter().map(|p| p.iter().map(|&(x, y)| (x * s + v.fit.1, y * s + v.fit.2)).collect()).collect();
    v
}

/// A side this close to level or upright (rise over run) is drawn straight on the grid.
pub(crate) const STRAIGHT: f32 = 0.02;

/// Puts flat polygons in px onto the pixel grid (walk r6): all of them move under half a pixel so the longest level and
/// upright sides land on whole pixels, then every level or upright side 0.4 px or longer goes onto its nearest whole
/// pixel. Returns the shift. Curves keep their shape; only the straight runs move.
pub(crate) fn snap(polys: &mut [Vec<P>]) -> P {
    let straight = |a: P, b: P| -> (bool, bool) {
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        (dx >= 0.4 && dy <= STRAIGHT * dx, dy >= 0.4 && dx <= STRAIGHT * dy)
    };
    let (mut level, mut upright) = ((0.0f32, None), (0.0f32, None));
    for p in polys.iter() {
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (h, u) = straight(a, b);
            if h && (b.0 - a.0).abs() > level.0 {
                level = ((b.0 - a.0).abs(), Some((a.1 + b.1) / 2.0));
            }
            if u && (b.1 - a.1).abs() > upright.0 {
                upright = ((b.1 - a.1).abs(), Some((a.0 + b.0) / 2.0));
            }
        }
    }
    let shift = |at: Option<f32>| at.map(|c| c.round() - c).unwrap_or(0.0);
    let (dx, dy) = (shift(upright.1), shift(level.1));
    for out in polys.iter_mut() {
        for q in out.iter_mut() {
            *q = (q.0 + dx, q.1 + dy);
        }
        // Twice: a short ledge beside a side that snapped can grow long enough to need its own snap.
        for _ in 0..2 {
            let px = out.clone();
            for i in 0..px.len() {
                let j = (i + 1) % px.len();
                let (h, u) = straight(px[i], px[j]);
                if h {
                    let y = ((px[i].1 + px[j].1) / 2.0).round();
                    (out[i].1, out[j].1) = (y, y);
                }
                if u {
                    let x = ((px[i].0 + px[j].0) / 2.0).round();
                    (out[i].0, out[j].0) = (x, x);
                }
            }
        }
    }
    (dx, dy)
}

/// Hints a flat body onto the pixel grid of its frame (walk r6: the originals back, as crisp as the r5 tile): the whole
/// outline moves under half a pixel so its longest level and upright sides land on whole pixels, then every level or
/// upright side half a pixel long or more goes onto its nearest whole pixel, and the resting eyes take whole pixel sizes and
/// edges. Curves keep their shape; only the straight runs and the eyes move.
fn hint(v: &mut Volume) {
    let s = v.fit.0;
    let to = |q: P, f: &(f32, f32, f32)| (q.0 * s + f.1, q.1 * s + f.2);
    let mut px: Vec<Vec<P>> = v.layers[0].0.iter().map(|p| p.iter().map(|&q| to(q, &v.fit)).collect()).collect();
    let (dx, dy) = snap(&mut px);
    v.fit.1 += dx;
    v.fit.2 += dy;
    let f = v.fit;
    v.layers[0].0 = px.into_iter().map(|p| p.into_iter().map(|(x, y)| ((x - f.1) / s, (y - f.2) / s)).collect()).collect();
    // The resting eyes: whole pixel sizes (two or more, above the paint's floor), left and top edges on whole pixels.
    let (w, h) = ((v.rest.0 * s).round().max(2.0), (v.rest.1 * s).round().max(2.0));
    v.eyes = v.eyes.map(|c| {
        let (x, y) = to(c, &f);
        let (l, t) = ((x - w / 2.0).round(), (y - h / 2.0).round());
        ((l + w / 2.0 - f.1) / s, (t + h / 2.0 - f.2) / s)
    });
    v.rest = (w / s, h / s);
}

/// The house tile of a cast Pilot at `size`: its outline and resting eyes laid out in whole pixels
/// ([`super::house::tile`], [`super::house::eyes`]), held in the box at 100 units to the frame so they land as laid out.
fn house(face: super::house::Face, size: f32) -> Volume {
    let k = 100.0 / size;
    let tile = super::house::tile(size);
    let polys = vec![tile.iter().map(|q| (q.0 * k, q.1 * k)).collect::<Vec<P>>()];
    let e = super::house::eyes(&face, size);
    // An eye looks as far as it stays clear of the tile's corners: inside the straight run, a pixel in.
    let t = size - 2.0 * super::house::margin(size);
    let (lo, hi) = (super::house::margin(size) + 0.16 * t, size - super::house::margin(size) - 0.16 * t);
    let r = (e.rest.0.max(e.pill.0) / 2.0, e.rest.1.max(e.pill.1) / 2.0);
    let [(lx, ly), (rx, _)] = e.centres;
    let step = (GAZE.0 * e.pill.0, GAZE.1 * e.pill.0);
    let room = |gap: f32, step: f32| (gap / step).clamp(0.0, 1.0);
    let reach = [room(lx - r.0 - lo, step.0), room(hi - rx - r.0, step.0), room(ly - r.1 - lo, step.1), room(hi - ly - r.1, step.1)];
    Volume {
        outline: bounds(&polys),
        layers: vec![(polys, 0.0, true)],
        size,
        centre: (50.0, 50.0),
        half: 0.0,
        eyes: e.centres.map(|q| (q.0 * k, q.1 * k)),
        eye: (e.pill.0 * k, e.pill.1 * k),
        rest: (e.rest.0 * k, e.rest.1 * k),
        tilt: e.tilt,
        reach,
        fit: (size / 100.0, 0.0, 0.0),
        cuts: Vec::new(),
        rim: vec![tile],
    }
}

/// The point a body turns and shrinks about, in the frame: its centre at rest.
fn pivot_of(v: &Volume) -> P {
    (v.centre.0 * v.fit.0 + v.fit.1, v.centre.1 * v.fit.0 + v.fit.2)
}

/// Where a `g` wide cut across the slant at `c` runs, as its ends `(t0, t1)` along the slant: the longest stretch
/// where the cut with `min` of fill on both sides and half that past both ends lies inside the body. The cut is a
/// slot that stops short of the outline, so it never cuts off a part or leaves one thinner than `min` beside it (an
/// ear, a brim, a handle stay whole). `None` when that stretch is under `min`.
fn reach_of(slant: &Slant, c: f32, g: f32, min: f32) -> Option<(f32, f32)> {
    // Each line across is cut against the outline once (its fill as spans along the slant); the samples read the spans.
    let lines: Vec<Vec<P>> = (0..=8).map(|i| slant.spans(c - g / 2.0 - min + i as f32 * (g + 2.0 * min) / 8.0)).collect();
    let (lo, hi) = slant.t;
    let ts: Vec<f32> = (-300..=300).map(|k| k as f32 * 0.5).filter(|t| (lo - 1.0..=hi + 1.0).contains(t)).collect();
    let column: Vec<bool> = ts.iter().map(|&t| lines.iter().all(|l| l.iter().any(|&(a, b)| a <= t && t <= b))).collect();
    let w = (min / 2.0 / 0.5).ceil() as usize;
    let fits: Vec<f32> = (w..ts.len().saturating_sub(w)).filter(|&i| column[i - w..=i + w].iter().all(|&ok| ok)).map(|i| ts[i]).collect();
    let r = fits.chunk_by(|a, b| b - a < 0.75).max_by(|a, b| (a[a.len() - 1] - a[0]).total_cmp(&(b[b.len() - 1] - b[0])))?;
    let (t0, t1) = (r[0], r[r.len() - 1]);
    (t1 - t0 >= min).then_some((t0, t1))
}

/// An outline's edges in slant coordinates (`u = (x + y) / sqrt 2` across, `t = (x - y) / sqrt 2` along), turned once
/// per build, and its extent along the slant.
struct Slant {
    edges: Vec<(P, P)>,
    t: P,
}

impl Slant {
    fn of(polys: &[Vec<P>]) -> Slant {
        let ut = |q: P| ((q.0 + q.1) * FRAC_1_SQRT_2, (q.0 - q.1) * FRAC_1_SQRT_2);
        let edges: Vec<(P, P)> = edges(polys).map(|(a, b)| (ut(a), ut(b))).collect();
        let t = edges.iter().fold((f32::MAX, f32::MIN), |(lo, hi), e| (lo.min(e.0 .1), hi.max(e.0 .1)));
        Slant { edges, t }
    }

    /// The fill along the line `u`, as spans of `t`, by the nonzero rule: the edges crossing the line, sorted along
    /// it, their windings summed (one pass over the edges, not one per sample).
    fn spans(&self, u: f32) -> Vec<P> {
        tally(self.edges.len());
        let mut xs: Vec<(f32, i32)> = (self.edges.iter())
            .filter(|(a, b)| (a.0 <= u) != (b.0 <= u))
            .map(|(a, b)| (a.1 + (b.1 - a.1) * (u - a.0) / (b.0 - a.0), if b.0 > a.0 { 1 } else { -1 }))
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut w, mut out) = (0, Vec::new());
        for k in 0..xs.len() {
            w += xs[k].1;
            if w != 0 && k + 1 < xs.len() {
                out.push((xs[k].0, xs[k + 1].0));
            }
        }
        out
    }
}

/// `p` less the slab `a..b` across the slant between `t0` and `t1` along it, as up to four convex clips.
fn notch(p: &[P], (a, b): P, (t0, t1): P) -> Vec<Vec<P>> {
    const N: P = (FRAC_1_SQRT_2, FRAC_1_SQRT_2);
    const D: P = (FRAC_1_SQRT_2, -FRAC_1_SQRT_2);
    let mid = cut(&cut(p, N, a, 1.0), N, b, -1.0);
    [cut(p, N, a, -1.0), cut(p, N, b, 1.0), cut(&mid, D, t0, -1.0), cut(&mid, D, t1, 1.0)].into_iter().filter(|q| q.len() >= 3).collect()
}

/// The part of `p` where `sign * (p . dir - at) >= 0` (Sutherland-Hodgman against one line).
fn cut(p: &[P], dir: P, at: f32, sign: f32) -> Vec<P> {
    tally(p.len());
    let d = |q: &P| sign * (q.0 * dir.0 + q.1 * dir.1 - at);
    let mut out = Vec::new();
    for k in 0..p.len() {
        let (a, b) = (p[(k + p.len() - 1) % p.len()], p[k]);
        let (da, db) = (d(&a), d(&b));
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
        if db >= 0.0 {
            out.push(b);
        }
    }
    out
}

/// The volume of `body` at `size`, built once and kept (at most 64; a new one evicts one).
pub fn volume(body: &Body, size: f32) -> std::sync::Arc<Volume> {
    use std::hash::{Hash, Hasher};
    static CACHE: std::sync::Mutex<Option<std::collections::HashMap<u64, std::sync::Arc<Volume>>>> = std::sync::Mutex::new(None);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&body.path, body.eyes.x.to_bits(), body.eyes.y.to_bits(), body.eyes.spacing.to_bits(), body.eyes.scale.to_bits(), size.to_bits()).hash(&mut h);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = c.get_or_insert_with(Default::default);
    if map.len() >= 64 {
        // Full: one entry makes room (any one; a frame asks for a few sizes, so a re-build is rare and cheap).
        if let Some(k) = map.keys().next().copied() {
            map.remove(&k);
        }
    }
    map.entry(h.finish()).or_insert_with(|| std::sync::Arc::new(build(body, size))).clone()
}

/// The volume held in a list row, where a Pilot's mark shares one icon column with the people's avatars (owner, relayed
/// Nov 29: "Every Pilot mark and every person avatar is centred on the same x in the same square footprint... Scout's z
/// badge shouldn't move its centre"): as [`frame`], but the body keeps its rest square in every state; the ribbons
/// alone draw back to the motion box, and a note is worn as a badge off the top right corner.
pub fn frame_held(v: &Volume, view: &View) -> Still {
    frame_in(v, view, true)
}

/// The volume seen at `view`: the body shrunk toward its centre as far as it has given way to a mark, and the mark.
pub fn frame(v: &Volume, view: &View) -> Still {
    frame_in(v, view, false)
}

/// [`frame`], or held ([`frame_held`]).
fn frame_in(v: &Volume, view: &View, held: bool) -> Still {
    let k = body_scale(view.bang, view.dots);
    let pivot = pivot_of(v);
    // While ribbons are out the whole frame draws back about the box's centre, just far enough that the farthest a
    // ribbon can reach stays in the motion box (56 of 48 units).
    let presence = view.ribbons.clamp(0.0, 1.0);
    let (unit, margin) = (super::ribbons::UNIT * v.fit.0, super::ribbons::RIM_MARGIN * v.fit.0);
    let mid = v.size / 2.0;
    let rim = super::ribbons::Rim { c: pivot, outlines: &v.rim };
    let raw = super::ribbons::pieces(&rim, presence, view.seed, view.sweep, view.cage, unit, margin);
    let zoom = if presence > 0.0 {
        let far = (pivot.0 - mid).hypot(pivot.1 - mid) + super::ribbons::reach_now(&rim, view.seed, view.cage, unit, margin);
        // A body that fills its box (the house tile) leaves the ribbons no slack: never less drawn back than the
        // pieces drawn now need.
        let drawn = raw.iter().flat_map(|p| p.pts.iter()).map(|q| (q.0 - mid).hypot(q.1 - mid)).fold(0.0, f32::max);
        (1.0 - super::states::smoothstep(presence) * (1.0 - (v.size * RIBBON_BOX / far).min(1.0))).min(if drawn > 0.0 { v.size * RIBBON_BOX / drawn } else { 1.0 })
    } else {
        1.0
    };
    // Asleep or handing off, the body draws back toward a corner or a side to make room for its note.
    let (zw, pw) = (super::states::smoothstep(view.zz.clamp(0.0, 1.0)), super::states::smoothstep(view.pass.clamp(0.0, 1.0)));
    let room = 1.0 - (1.0 - super::notes::ROOM) * (zw + pw).min(1.0);
    let anchor = if zw + pw > 0.0 {
        let (a, b) = (super::notes::ASLEEP_ANCHOR, super::notes::PASS_ANCHOR);
        (v.size * (a.0 * zw + b.0 * pw) / (zw + pw), v.size * (a.1 * zw + b.1 * pw) / (zw + pw))
    } else {
        (mid, mid)
    };
    // Held, the body neither draws back for the ribbons nor makes room for a note.
    let (body_zoom, room, anchor) = if held { (1.0, 1.0, (mid, mid)) } else { (zoom, room, anchor) };
    let fit = |(x, y): P| {
        let (x, y) = (mid + (x - mid) * body_zoom, mid + (y - mid) * body_zoom);
        (anchor.0 + (x - anchor.0) * room, anchor.1 + (y - anchor.1) * room)
    };
    let shrink = |(x, y): P| fit((pivot.0 + (x - pivot.0) * k, pivot.1 + (y - pivot.1) * k));
    // Flat (owner, Nov 29 2026: "a lot of the edges look rough"): the outline holds still in its own colour; the
    // volume's turn moves only the eyes, toward where it turned, so a look around, a swing or a celebration still reads.
    let to = |(x, y): P| (x * v.fit.0 + v.fit.1, y * v.fit.0 + v.fit.2);
    let layers = if k > 0.0 {
        v.layers.iter().map(|(polys, _, face)| (polys.iter().map(|p| p.iter().map(|&q| shrink(to(q))).collect()).collect(), *face)).collect()
    } else {
        Vec::new()
    };
    let turn = ((view.yaw - REST_YAW).sin() / LOOK_YAW.sin(), (view.pitch - REST_PITCH).sin() / LOOK_PITCH.sin());
    let (lx, ly) = ((view.look.0 + TURN_LOOK * turn.0).clamp(-1.0, 1.0), (view.look.1 - TURN_LOOK * turn.1).clamp(-1.0, 1.0));
    let dx = lx * if lx < 0.0 { v.reach[0] } else { v.reach[1] } * GAZE.0 * v.eye.0;
    let dy = ly * if ly < 0.0 { v.reach[2] } else { v.reach[3] } * GAZE.1 * v.eye.0;
    // A state's eye (stretched from the pill) takes over from the face's own as the state's shape leaves the rest.
    let state = (((view.shape.0 - 1.0).abs() + (view.shape.1 - 1.0).abs()) / 0.3).min(1.0);
    let mixed = |rest: f32, pill: f32| rest + (pill - rest) * state;
    let unit = v.fit.0 * k * body_zoom * room;
    let (w, h) = (mixed(v.rest.0, v.eye.0 * view.shape.0) * unit, mixed(v.rest.1, v.eye.1 * view.shape.1) * view.lid * unit);
    let eyes = v.eyes.map(|(x, y)| {
        let (x, y) = shrink(to((x + dx, y + dy)));
        (x, y, w, h)
    });
    let arc = view.arc.clamp(0.0, 1.0);
    let mut marks: Vec<Vec<P>> = mark_parts(v, view.bang, view.dots, view.clock).into_iter().map(|p| p.into_iter().map(fit).collect()).collect();
    // The notes sit in the room the body made, in the frame as it is; held, they hang off its top right corner.
    if held {
        marks.extend(super::notes::zs_held(v.size, view.zz, view.clock));
        marks.extend(super::notes::pass_held(v.size, view.pass, view.clock));
    } else {
        marks.extend(super::notes::zs(v.size, view.zz, view.clock));
        marks.extend(super::notes::pass(v.size, view.pass, view.clock));
    }
    let (ground, glyph) = view.badge.map(|b| super::notes::badge(v.size, b, view.clock)).unwrap_or_default();
    marks.extend(glyph);
    // Held, the ribbons still draw back about the box's centre, so they keep to the motion box round the whole body.
    let ribbon_fit = |(x, y): P| if held { (mid + (x - mid) * zoom, mid + (y - mid) * zoom) } else { fit((x, y)) };
    let ribbons = raw
        .into_iter()
        .map(|p| super::ribbons::Piece { pts: p.pts.into_iter().map(ribbon_fit).collect(), ..p })
        .collect();
    let (o, x1) = (shrink(to((0.0, 0.0))), shrink(to((1.0, 0.0))));
    Still { layers, eyes, body: k, marks, ground, look: (arc, view.slit.clamp(0.0, 1.0 - arc)), ribbons, seed: view.seed, tilt: v.tilt * (1.0 - state), place: (x1.0 - o.0, o.0, o.1) }
}

/// Half the motion box (56 of 48 units) as a share of the frame: everything a frame draws stays inside it.
pub const RIBBON_BOX: f32 = 28.0 / 48.0;

/// Points per eye outline: every shape is walked with as many, so two mix point by point.
pub const EYE_STEPS: usize = 40;
/// The happy arc as shares of the eye: half its width, its ends below the centre, its peak above, its stroke
/// (validate.ts `HAPPY_ARC`).
const HAPPY_ARC: (f32, f32, f32, f32) = (0.72, 0.1, 0.42, 0.6);
/// The slit: as long as the arc is wide, this thick (shares of the eye's width), tipped this far (eyes.ts `SLIT`).
const SLIT: (f32, f32, f32) = (1.9, 0.5, 0.2);

/// `count` points at even steps along a closed polyline, the first at its first point (eyes.ts `resample`).
fn resample(pts: &[P], count: usize) -> Vec<P> {
    let n = pts.len();
    let mut at = vec![0.0f32];
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        at.push(at[i] + (b.0 - a.0).hypot(b.1 - a.1));
    }
    let total = at[n];
    let mut i = 0;
    (0..count)
        .map(|k| {
            let s = k as f32 / count as f32 * total;
            while i < n - 1 && at[i + 1] < s {
                i += 1;
            }
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let u = if at[i + 1] > at[i] { (s - at[i]) / (at[i + 1] - at[i]) } else { 0.0 };
            (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
        })
        .collect()
}

/// An arc of a circle from angle `from` to `to` (radians, y down), ends included.
fn sweep(c: P, r: f32, from: f32, to: f32, steps: usize) -> Vec<P> {
    (0..=steps).map(|i| from + (to - from) * i as f32 / steps as f32).map(|a| (c.0 + a.cos() * r, c.1 + a.sin() * r)).collect()
}

/// The pill: a stadium `w` wide and `h` tall about `c`, from the top centre, clockwise.
fn pill(c: P, w: f32, h: f32) -> Vec<P> {
    use std::f32::consts::FRAC_PI_2 as Q;
    let r = w.min(h) / 2.0;
    let (fx, fy) = (w / 2.0 - r, h / 2.0 - r);
    let mut out = vec![(c.0, c.1 - h / 2.0)];
    out.extend(sweep((c.0 + fx, c.1 - fy), r, -Q, 0.0, 6));
    out.extend(sweep((c.0 + fx, c.1 + fy), r, 0.0, Q, 6));
    out.extend(sweep((c.0 - fx, c.1 + fy), r, Q, 2.0 * Q, 6));
    out.extend(sweep((c.0 - fx, c.1 - fy), r, 2.0 * Q, 3.0 * Q, 6));
    out
}

/// The happy arc as an outline, its stroke's two edges and round ends, from the top centre, clockwise (eyes.ts `arc`).
fn happy_arc((x, y): P, w: f32, h: f32) -> Vec<P> {
    use std::f32::consts::PI;
    let (hw, base, peak, r) = (w * HAPPY_ARC.0, y + h * HAPPY_ARC.1, y - h * HAPPY_ARC.2, w * HAPPY_ARC.3 / 2.0);
    // The centre line and its upward normal at s (0 the left end, 1 the right).
    let at = |s: f32| -> (P, P) {
        let m = 1.0 - s;
        let p = (x + hw * (2.0 * s - 1.0), (m * m + s * s) * base + 2.0 * m * s * peak);
        let (tx, ty) = (2.0 * hw, 2.0 * (2.0 * s - 1.0) * (base - peak));
        let len = tx.hypot(ty);
        (p, (ty / len, -tx / len))
    };
    let edge = |from: f32, to: f32, side: f32| -> Vec<P> {
        (0..=8).map(|i| at(from + (to - from) * i as f32 / 8.0)).map(|(p, n)| (p.0 + n.0 * r * side, p.1 + n.1 * r * side)).collect()
    };
    let end = |s: f32| -> Vec<P> {
        let (p, n) = at(s);
        let up = n.1.atan2(n.0);
        if s == 1.0 { sweep(p, r, up, up + PI, 8) } else { sweep(p, r, up + PI, up + 2.0 * PI, 8) }
    };
    [edge(0.5, 1.0, 1.0), end(1.0), edge(1.0, 0.0, -1.0), end(0.0), edge(0.0, 0.5, 1.0)].concat()
}

/// The slit: a thin capsule lying nearly flat, both eyes tipped the same way (eyes.ts `slit`).
fn slit_of((x, y): P, w: f32) -> Vec<P> {
    let (sn, cs) = SLIT.2.sin_cos();
    pill((0.0, 0.0), w * SLIT.0, w * SLIT.1).into_iter().map(|(px, py)| (x + px * cs - py * sn, y + px * sn + py * cs)).collect()
}

/// One eye's outline, [`EYE_STEPS`] points clockwise from the top: the pill `w` by `h` at `c`, the happy arc and the
/// slit mixed by `arc` and `slit` (the slit never more than `1 - arc`), so a change of state morphs the eyes (eyes.ts
/// `eyeOutline`).
pub fn eye_outline(c: P, w: f32, h: f32, arc: f32, slit: f32) -> Vec<P> {
    let a = arc.clamp(0.0, 1.0);
    let s = slit.clamp(0.0, 1.0 - a);
    let mut out = vec![(0.0f32, 0.0f32); EYE_STEPS];
    for (weight, shape) in [(1.0 - a - s, pill(c, w, h)), (a, happy_arc(c, w, h)), (s, slit_of(c, w))] {
        if weight <= 0.0 {
            continue;
        }
        for (o, q) in out.iter_mut().zip(resample(&shape, EYE_STEPS)) {
            o.0 += q.0 * weight;
            o.1 += q.1 * weight;
        }
    }
    out
}

/// How much of its size the body keeps while it gives way to a mark: gone a little past half way (effects.ts
/// `bodyScale`).
pub fn body_scale(bang: f32, dots: f32) -> f32 {
    1.0 - super::states::smoothstep((bang + dots).clamp(0.0, 1.0) / 0.55)
}

/// How much bigger a mark draws at 24 px and under than its upstream share of the body.
pub const SMALL_MARK: f32 = 0.4;
/// A mark's unit as shares of the frame: held between these; grown, the dots go no further than [`DOTS_MAX`]. The floor is
/// 0.58 of the frame so the dots read on a flat original as compact as the ghost (walk r6).
const MARK_UNIT: (f32, f32) = (0.58, 0.62);
const DOTS_MAX: f32 = 0.82;

/// How far a mark has grown at a body's `weight` toward it: it starts just before the body is gone, so something is
/// always on screen (effects.ts `grown`).
fn grown(weight: f32) -> f32 {
    super::states::smoothstep((weight.clamp(0.0, 1.0) - 0.45) / 0.55)
}

/// The points of a circle of radius `r` about the origin.
fn circle(r: f32) -> Vec<P> {
    (0..20).map(|i| (std::f32::consts::TAU * i as f32 / 20.0).sin_cos()).map(|(s, c)| (r * c, r * s)).collect()
}

/// The points of an upright capsule `w` wide and `h` tall about the origin.
fn capsule(w: f32, h: f32) -> Vec<P> {
    let (r, y) = (w / 2.0, h / 2.0 - w / 2.0);
    let arc = |cy: f32, from: f32| (0..=10).map(move |i| (from + std::f32::consts::PI * i as f32 / 10.0).sin_cos()).map(move |(s, c)| (r * c, cy + r * s));
    arc(y, 0.0).chain(arc(-y, std::f32::consts::PI)).collect()
}

/// The parts of the marks a body gives way to, as outlines in its frame's box, at `clock` seconds (effects.ts
/// `markParts`, sized from the outline's smaller side in the 0..100 box, 34 to 78). The exclamation mark (`bang`) jumps
/// with a shake that dies away every 2.6 s, its dot lagging the bar so it stretches; the three dots (`dots`) take turns
/// hopping, a beat apart, every 1.25 s. Each grows in from the body's centre. At clock 0 every part is at rest, which
/// is what reduced motion holds. Under 40 px the dots grow by up to [`SMALL_MARK`] (all of it from 24 px down) so they
/// still read in a sidebar row (BRAND 7: the shape reads at 20 px).
pub fn mark_parts(v: &Volume, bang: f32, dots: f32, clock: f32) -> Vec<Vec<P>> {
    use std::f32::consts::{PI, TAU};
    let (x0, y0, x1, y1) = v.outline;
    let s = v.fit.0;
    let boost = 1.0 + SMALL_MARK * ((40.0 - v.size) / 16.0).clamp(0.0, 1.0);
    // The upstream unit, held between MARK_UNIT shares of the frame (bodies are scaled to one optical area, #1231, so a
    // wide one would carry a bigger mark than a narrow one), then grown on a small face: the dots lie flat and may grow
    // to DOTS_MAX of it, the exclamation mark stands tall and stays inside the upper share.
    let up = (x1 - x0).min(y1 - y0).clamp(34.0, 78.0) * s;
    let base = up.clamp(MARK_UNIT.0 * v.size, MARK_UNIT.1 * v.size);
    let u = (base * boost).min(MARK_UNIT.1 * v.size);
    let u_dots = (base * boost).min(DOTS_MAX * v.size);
    let (cx, cy) = (v.centre.0 * s + v.fit.1, v.centre.1 * s + v.fit.2);
    let t = clock;
    // A part: its outline about its own centre, scaled, put at (x, y), then the whole turned about the mark's centre.
    let place = |shape: Vec<P>, x: f32, y: f32, turn: f32, scale: f32| -> Vec<P> {
        let (sn, cs) = turn.sin_cos();
        shape
            .into_iter()
            .map(|(px, py)| {
                let (qx, qy) = (x + px * scale - cx, y + py * scale - cy);
                (cx + qx * cs - qy * sn, cy + qx * sn + qy * cs)
            })
            .collect()
    };
    let mut parts = Vec::new();
    let gb = grown(bang);
    if gb > 0.0 {
        let (bar_w, bar_h, dot, gap) = (0.21 * u, 0.5 * u, 0.115 * u, 0.1 * u);
        let total = bar_h + gap + 2.0 * dot;
        let p = t.rem_euclid(2.6) / 2.6;
        let alarm = if p < 0.3 { p / 0.3 } else { 1.0 };
        let jump = (PI * alarm).sin();
        let turn = 0.2 * (TAU * 3.0 * alarm).sin() * (1.0 - alarm);
        let lift = -0.09 * u * jump;
        let (bar_y, dot_y) = (-total / 2.0 + bar_h / 2.0, total / 2.0 - dot);
        parts.push(place(capsule(bar_w, bar_h), cx, cy + (bar_y + lift) * gb, turn, gb));
        parts.push(place(circle(dot), cx, cy + (dot_y + lift * 0.45) * gb, turn, gb));
    }
    let gd = grown(dots);
    if gd > 0.0 {
        let (r, step, u) = (0.1 * u_dots, 0.31 * u_dots, u_dots);
        for i in 0..3 {
            let p = (t - i as f32 * 0.17).rem_euclid(1.25) / 1.25;
            let hop = if p < 0.4 { (PI * p / 0.4).sin() } else { 0.0 };
            parts.push(place(circle(r), cx + (i as f32 - 1.0) * step * gd, cy - 0.16 * u * hop * gd, 0.0, gd * (1.0 + 0.12 * hop)));
        }
    }
    parts
}

/// The resting frame of `body` in a `size` unit box.
pub fn still(body: &Body, size: f32) -> Still {
    frame(&volume(body, size), &View::REST)
}

/// The look toward a point turns the volume this far at a full look, and moves the eyes this share of their travel
/// (motion.ts LOOK_YAW, LOOK_PITCH, LOOK_EYES).
const LOOK_YAW: f32 = 0.32;
const LOOK_PITCH: f32 = 0.18;
const LOOK_EYES: f32 = 0.7;
/// How far a full look's turn moves the eyes of a flat body, as a share of their travel.
const TURN_LOOK: f32 = 0.6;
/// Idle's look around: hold each look, then ease to the next.
const IDLE_LOOKS: [P; 4] = [(0.0, 0.0), (0.5, -0.25), (0.0, 0.0), (-0.45, 0.15)];
pub const LOOK_HOLD_MS: f32 = 1800.0;
const LOOK_EASE_MS: f32 = 300.0;

/// Idle's look at `t_ms`, whether it is easing, and (while holding) how long until the next move.
pub fn idle_look(t_ms: f32) -> (P, bool, f32) {
    let step = LOOK_HOLD_MS + LOOK_EASE_MS;
    let t = t_ms.rem_euclid(step * IDLE_LOOKS.len() as f32);
    let i = ((t / step) as usize).min(IDLE_LOOKS.len() - 1);
    let local = t - i as f32 * step;
    if local < LOOK_HOLD_MS {
        return (IDLE_LOOKS[i], false, LOOK_HOLD_MS - local);
    }
    let (a, b, k) = (IDLE_LOOKS[i], IDLE_LOOKS[(i + 1) % IDLE_LOOKS.len()], super::states::smoothstep((local - LOOK_HOLD_MS) / LOOK_EASE_MS));
    ((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k), true, 0.0)
}

/// A body's view in `state` at `t_ms` on the Pilot's clock (`phase_ms` added here), the house states mapped onto the
/// volume as upstream turns it: idle rests and looks around, thinking leans back and gives way to three hopping dots
/// (open-bot-avatar 0.3), searching swings with round eyes leading, working nods with dashes, waiting flattens the eyes
/// to slits glancing off, done wears the happy arcs, an error gives way to an exclamation mark. `gaze` (-1..1 each way) turns the eyes and volume toward a point. Reduced motion holds the rest
/// turn and the marks at rest; the eyes and marks alone say the state. The other states hold the rest view.
pub fn view(state: super::states::State, t_ms: f32, phase_ms: f32, reduced: bool, gaze: Option<P>) -> View {
    use super::states::{k, State, LOOP_MS};
    let phi = std::f32::consts::TAU * (t_ms + phase_ms).rem_euclid(LOOP_MS) / LOOP_MS;
    let m = if reduced { 0.0 } else { 1.0 };
    // Only a working or done Pilot draws ribbons: every other view, and every view under reduced motion, keeps seed 0.
    let seed = if !reduced && matches!(state, State::Working | State::Done) { ribbon_seed(phase_ms) } else { 0 };
    let age = ((t_ms + phase_ms) / 1000.0).max(0.0);
    let mut v = View { clock: if reduced { 0.0 } else { (t_ms + phase_ms) / 1000.0 }, seed, ..View::REST };
    match state {
        State::Idle => v.look = if reduced { (0.0, 0.0) } else { idle_look(t_ms + phase_ms * 7.0).0 },
        State::Thinking => {
            (v.yaw, v.pitch) = (v.yaw + m * (0.12 + 0.05 * phi.sin()), v.pitch + m * 0.08);
            (v.look, v.shape) = ((0.55 + m * 0.3 * phi.sin(), -0.8), (1.25, 0.55));
            // Open-bot-avatar 0.3: thinking gives way to the three dots.
            v.dots = 1.0;
        }
        State::Searching => {
            v.yaw += m * k::SWING_DEG.to_radians() * phi.sin();
            let d = 1.6 * EYE_W / EYE_H;
            // Reduced motion holds the round eyes turned right (MARKS.md, reduced motion); moving, they lead the swing.
            (v.look, v.shape) = ((if reduced { 0.8 } else { 0.8 * phi.cos() }, 0.0), (1.6, d));
        }
        // Reading (states.rs: "Eyes scan the long face slice"): the eyes narrow to a line of text and run along it, left
        // to right and back to the start, looking down at the page; reduced motion holds them at the line's start.
        State::Reading => {
            let along = (phi / std::f32::consts::TAU).fract();
            v.pitch += m * 0.06;
            (v.look, v.shape) = ((if reduced { -0.7 } else { -0.7 + 1.4 * along }, 0.45), (1.45, 0.6));
        }
        // Writing (states.rs: "eyes watch the tip"): the eyes look down to the stroke's tip, following it as it moves.
        State::Writing => {
            v.pitch += m * 0.08;
            (v.look, v.shape) = ((0.5 + m * 0.25 * phi.sin(), 0.7), (1.15, 0.8));
        }
        State::Working => {
            (v.yaw, v.pitch) = (v.yaw + m * 0.05 * (2.0 * phi).sin(), v.pitch + m * 0.07 * phi.sin());
            v.shape = (1.7, 0.5 * EYE_W / EYE_H);
            // Open-bot-avatar 0.3: every few seconds it throws itself into the work, a band of ribbons sweeping once
            // round it; the body leans into the sweep and the eyes follow the band across.
            if let Some(into) = super::ribbons::work_turn(seed, age).filter(|_| !reduced) {
                let (turn, presence, swell) = super::ribbons::work_pose(into);
                (v.ribbons, v.sweep, v.yaw) = (presence, turn, v.yaw + 0.22 * swell);
                v.look = ((v.look.0 * (1.0 - swell) - 0.85 * turn.sin()).clamp(-1.0, 1.0), v.look.1 * (1.0 - swell) - 0.3 * swell);
            }
        }
        // Open-bot-avatar 0.3 `blocked`: the body gives way to an exclamation mark.
        State::Error => v.bang = 1.0,
        // Open-bot-avatar 0.3: waiting flattens the eyes to slits, glancing off at what it waits on.
        State::Waiting => (v.slit, v.look) = (1.0, (0.5 + m * 0.15 * phi.sin(), 0.1)),
        // Ours (slice 7): asleep, the eyes shut and look down, the body breathes slowly, Zs rise; handing off, it turns
        // to face the right and looks there, nudging toward the arrow as it leaves.
        State::Asleep => {
            (v.lid, v.shape, v.look, v.zz) = (0.1, (1.3, 1.0), (0.0, 0.35), 1.0);
            v.pitch += m * 0.035 * super::notes::breath(v.clock);
        }
        State::HandingOff => {
            (v.yaw, v.look, v.pass) = (LOOK_YAW + m * 0.1 * super::notes::nudge(v.clock), (0.9, 0.0), 1.0);
        }
        // Done is content: the happy arcs (BRAND 7, the happy mood one beat after a good result).
        State::Done => {
            v.arc = 1.0;
            // Open-bot-avatar 0.3: now and then it celebrates, a few turns in a cage of ribbons, the other way each
            // time.
            if let (Some((since, way)), _) = super::ribbons::done_cycle(seed, age) {
                if !reduced {
                    let (yaw, presence, sweep, _) = super::ribbons::done_pose(since, way);
                    (v.yaw, v.ribbons, v.sweep, v.cage) = (v.yaw + yaw, presence, sweep, 1.0);
                }
            }
        }
    }
    if let Some((gx, gy)) = gaze.filter(|g| g.0.is_finite() && g.1.is_finite()) {
        let (gx, gy) = (gx.clamp(-1.0, 1.0), gy.clamp(-1.0, 1.0));
        let share = if reduced { 1.0 } else { LOOK_EYES };
        v.look = (gx * share, gy * share);
        if !reduced {
            (v.yaw, v.pitch) = (v.yaw + gx * LOOK_YAW, v.pitch - gy * LOOK_PITCH);
        }
    }
    v
}

/// The Pilot's draw of hoops, lanes and timing for its ribbons, from its clock phase: Pilots side by side turn apart.
pub fn ribbon_seed(phase_ms: f32) -> u32 {
    (phase_ms.to_bits() ^ 0x5bd1_e995).wrapping_mul(0x9e37_79b1)
}

/// A state change in progress: `from` blends into `to` over [`super::states::BLEND_MS`] from `since_ms`, smoothstep;
/// reduced motion swaps at once.
pub fn view_blended(from: super::states::State, to: super::states::State, since_ms: f32, t_ms: f32, phase_ms: f32, reduced: bool, gaze: Option<P>) -> View {
    use super::states::{smoothstep, BLEND_MS};
    let target = view(to, t_ms, phase_ms, reduced, gaze);
    let k = (t_ms - since_ms) / BLEND_MS;
    if reduced || from == to || k >= 1.0 {
        return target;
    }
    view(from, t_ms, phase_ms, reduced, gaze).lerp(&target, smoothstep(k))
}

/// What a mark wears: `Some` a body, `None` an explicit bare face (stored `|body=none`), with the stored form. An
/// empty stored form marks a routed brand default ([`route`]): drawn, never a pick and never persisted.
type Worn = std::collections::HashMap<String, (Option<std::sync::Arc<Body>>, String)>;
static WORN: std::sync::Mutex<Option<Worn>> = std::sync::Mutex::new(None);

fn worn_map<R>(f: impl FnOnce(&mut Worn) -> R) -> R {
    f(WORN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}

/// The registry's key: what identifies the mark (its design and look), never what drives its motion: `icons::custom` and
/// `drawn_spec` pass a saved mark through `spec::known`, which sets clock, phase and rest, and must still find its body.
fn key(spec: &super::spec::MarkSpec) -> String {
    let id = super::spec::MarkSpec { clock: None, phase: None, rest: None, ..*spec };
    format!("{id:?}")
}

/// Puts `body` (with its stored form after `|body=`) on the Pilot whose mark is `spec`; `None` is a picked bare
/// face, stored `|body=none`, so a brand default does not come back over the pick. [`clear`] is "no pick".
pub fn wear(spec: &super::spec::MarkSpec, body: Option<(Body, String)>) {
    worn_map(|m| match body {
        Some((b, s)) => m.insert(key(spec), (Some(std::sync::Arc::new(b)), s)),
        None => m.insert(key(spec), (None, "none".to_string())),
    });
}

/// The body the Pilot whose mark is `spec` wears, if any: every place that paints the mark draws it.
pub fn worn(spec: &super::spec::MarkSpec) -> Option<std::sync::Arc<Body>> {
    worn_map(|m| if m.is_empty() { None } else { m.get(&key(spec)).and_then(|w| w.0.clone()) })
}

/// Puts the routed edition-3 default on `spec`: drawn like a pick but not one — `chosen` and `stored` ignore it, so
/// a Pilot's save stays `|body=` free until it picks for itself.
pub(crate) fn route(spec: &super::spec::MarkSpec, body: Body) {
    worn_map(|m| m.insert(key(spec), (Some(std::sync::Arc::new(body)), String::new())));
}

/// Routes `slug`'s default cast body onto `spec` when nothing has been picked or routed on it yet.
pub fn ensure_brand(spec: &super::spec::MarkSpec, slug: &str) {
    if DRESS && !chosen(spec) && worn(spec).is_none() {
        if let Some(b) = brand(slug).and_then(gallery) {
            route(spec, b);
        }
    }
}

/// Whether the Pilot whose mark is `spec` picked a body or a bare face: `icons::drawn_spec` routes the edition-3
/// default only over a spec that chose nothing (a routed default is not a pick).
pub fn chosen(spec: &super::spec::MarkSpec) -> bool {
    worn_map(|m| m.get(&key(spec)).is_some_and(|w| !w.1.is_empty()))
}

/// Drops the body pick (a body or a pinned bare face): the mark may take a brand default again.
pub fn clear(spec: &super::spec::MarkSpec) {
    worn_map(|m| m.remove(&key(spec)));
}

/// Reads a stored mark and puts on (or takes off) the body it carries: `|body=none` pins a bare face, no `|body=`
/// clears a stale in-memory pick so the mark may take its brand default.
pub fn load(s: &str) -> Option<super::spec::MarkSpec> {
    let m = super::spec::MarkSpec::from_stored(s)?;
    match s.split_once("|body=") {
        Some((_, t)) if t.trim() == "none" => wear(&m, None),
        Some((_, t)) => match from_stored(s) {
            Some(b) => wear(&m, Some((b, t.trim().to_string()))),
            None => clear(&m),
        },
        None => clear(&m),
    }
    Some(m)
}

/// The stored form of `spec` with the body it wears (`|body=<id>`, `|body=<json>` or `|body=none`), so a save keeps
/// it; a routed brand default (an empty stored form) writes no suffix.
pub fn stored(spec: &super::spec::MarkSpec) -> String {
    match worn_map(|m| m.get(&key(spec)).map(|w| w.1.clone())).filter(|t| !t.is_empty()) {
        Some(t) => format!("{}|body={t}", spec.stored()),
        None => spec.stored(),
    }
}

/// An edited mark takes the body the old one wore (unless it already wears one); the old mark no longer wears it.
pub fn carry(from: &super::spec::MarkSpec, to: &super::spec::MarkSpec) {
    let (f, t) = (key(from), key(to));
    if f == t {
        return;
    }
    worn_map(|m| {
        if m.get(&t).is_some_and(|w| !w.1.is_empty()) {
            return;
        }
        if let Some(w) = m.remove(&f) {
            m.insert(t, w);
        }
    });
}

/// A pasted definition to wear, with the form a save keeps (the exact bytes validated); refused, the validator's first
/// error on one line.
pub fn import(json: &str) -> Result<(Body, String), String> {
    let s = json.trim();
    validate(s).map(|b| (b, s.to_string())).map_err(|e| {
        let first = e.into_iter().next().unwrap_or_else(|| "the definition was refused".into());
        first.lines().next().unwrap_or_default().chars().take(160).collect()
    })
}
