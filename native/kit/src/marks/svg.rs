//! SVG export. Mark files keep the icon lane's contract (ICONS.md 3): a 56 x 56 viewBox holding the
//! 48 unit mark with a 4 unit margin, ink in `currentColor` with the light colour as the `color`
//! fallback, eyes cut out with a mask so they show the surface in both themes, and no `var()`
//! (usvg ignores it).

use super::avatar::{Logo, LogoContent, TILE_MARK, TILE_RADIUS};
use super::geom::Capsule;
use super::palette::hex;
use super::states::Pose;

/// A number with at most two decimals and no trailing zeros.
pub fn num(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    let s = format!("{:.2}", if r == 0.0 { 0.0 } else { r });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One capsule as an SVG element in `paint` (a stroke colour), offset by `dx`, `dy`.
pub fn capsule(c: &Capsule, paint: &str, dx: f32, dy: f32) -> String {
    if c.span() < 0.01 {
        format!(r#"<circle cx="{}" cy="{}" r="{}" fill="{paint}"/>"#, num(c.a.x + dx), num(c.a.y + dy), num(c.r))
    } else {
        format!(
            r#"<path d="M{} {}L{} {}" stroke="{paint}" stroke-width="{}" stroke-linecap="round"/>"#,
            num(c.a.x + dx),
            num(c.a.y + dy),
            num(c.b.x + dx),
            num(c.b.y + dy),
            num(c.thickness())
        )
    }
}

/// A mark file: `pose` in `currentColor`, eyes as mask holes (`eyes: false` drops them).
pub fn mark_file(pose: &Pose, id: &str, colour: u32, comment: &str, eyes: bool) -> String {
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"56\" height=\"56\" viewBox=\"0 0 56 56\" color=\"{}\">\n<!-- {comment} -->\n",
        hex(colour)
    );
    let bars: String = pose.bars.iter().map(|b| capsule(b, "currentColor", 4.0, 4.0)).collect();
    if eyes {
        let holes: String = pose.eyes.iter().map(|e| capsule(e, "#000", 4.0, 4.0)).collect();
        s.push_str(&format!(
            "<mask id=\"eyes-{id}\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"56\" height=\"56\"><rect width=\"56\" height=\"56\" fill=\"#fff\"/>{holes}</mask>\n<g mask=\"url(#eyes-{id})\" fill=\"none\">{bars}</g>\n"
        ));
    } else {
        s.push_str(&format!("<g fill=\"none\">{bars}</g>\n"));
    }
    s.push_str("</svg>\n");
    s
}

/// A workspace tile on a 48 unit box: rounded square in a flat fill (GPUI dithers gradients into
/// grain), a white mark or letter, and a faint inner hairline that keeps a dark tile's edge on a
/// dark sidebar.
pub fn logo_file(logo: &Logo, id: &str, comment: &str) -> String {
    let fill = logo.fill().fill;
    let r = num(48.0 * TILE_RADIUS);
    let _ = id;
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" viewBox=\"0 0 48 48\">\n<!-- {comment} -->\n<rect width=\"48\" height=\"48\" rx=\"{r}\" fill=\"{}\"/>\n",
        hex(fill)
    );
    match &logo.content {
        LogoContent::Mark(spec) => {
            let k = TILE_MARK;
            let off = 24.0 - 24.0 * k;
            let bars: String = super::spec::tile_bars(spec)
                .iter()
                .map(|b| {
                    let scaled = Capsule::new(b.a.mul(k), b.b.mul(k), b.r * k);
                    capsule(&scaled, "#fff", off, off)
                })
                .collect();
            s.push_str(&format!("<g fill=\"none\">{bars}</g>\n"));
        }
        LogoContent::Letter(l) => s.push_str(&format!(
            "<text x=\"24\" y=\"24\" dy=\".36em\" text-anchor=\"middle\" font-family=\"Inter, system-ui, sans-serif\" font-size=\"22\" font-weight=\"600\" fill=\"#fff\">{l}</text>\n"
        )),
        LogoContent::Image => {}
    }
    s.push_str(&format!(
        "<rect x=\".5\" y=\".5\" width=\"47\" height=\"47\" rx=\"{}\" fill=\"none\" stroke=\"#fff\" stroke-opacity=\".1\"/>\n</svg>\n",
        num(48.0 * TILE_RADIUS - 0.5)
    ));
    s
}

/// A Pilot with an object body (#1215) on `surface`: the flat outline in `ink`, eyes in
/// [`super::palette::eye`], the 48 unit frame inside the 56 unit file with a 4 unit margin (nonzero fill).
pub fn body_file(body: &super::body::Body, seed: u64, ink: u32, surface: u32, comment: &str) -> String {
    let still = super::body::still(body, 48.0);
    let ink = super::body::hue(ink, surface, seed, &body.id);
    let side = super::palette::shade(ink, super::body::SIDE_SHADE);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"56\" height=\"56\" viewBox=\"0 0 56 56\">\n<!-- {comment} -->\n");
    for (polys, face) in &still.layers {
        let d: String = polys
            .iter()
            .map(|p| p.iter().enumerate().map(|(k, q)| format!("{}{} {}", if k == 0 { 'M' } else { 'L' }, num(q.0 + 4.0), num(q.1 + 4.0))).collect::<String>() + "Z")
            .collect();
        s.push_str(&format!("<path d=\"{d}\" fill=\"{}\"/>\n", hex(if *face { ink } else { side })));
    }
    for (i, (x, y, w, h)) in still.eyes.into_iter().enumerate() {
        let lean = if i == 0 { still.tilt } else { -still.tilt }.to_degrees();
        let turn = if lean == 0.0 { String::new() } else { format!(" transform=\"rotate({} {} {})\"", num(lean), num(x + 4.0), num(y + 4.0)) };
        s.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\"{turn}/>\n",
            num(x - w / 2.0 + 4.0),
            num(y - h / 2.0 + 4.0),
            num(w),
            num(h),
            num(w.min(h) / 2.0),
            hex(super::palette::eye(ink, surface))
        ));
    }
    s.push_str("</svg>\n");
    s
}
