//! Vendor logos: the agents and connectors we connect to, each in its own shape and all filled with our gradient, the
//! one the landing page fills them with (owner, Nov 20 2026, reviews 6 and 7: "map the logos to our theme tokens",
//! "styled like our landing page", then "where they have the gradient, not just still colour"). The page masks its
//! `--logo-fill` with the mark (`site/src/app/app.css`, `.nv-brand`): sky to deep sky on light, sky to peach on dark,
//! at 150 degrees. [`fill`] is that gradient and [`crate::icons::icon`] paints every `logo-` file with it. Until then
//! each logo drew in its brand's colour (owner, Nov 5: "not monotone"), which put orange, red and purple on screens
//! that are otherwise ink and one blue. The files are the old app's (`app/ui/src/logos.ts`, Simple Icons paths) in
//! `assets/icons/logo-<key>.svg`. docs/redesign/ICONS.md 6.

use gpui::{Hsla, Svg};

use crate::theme::{Mode, Theme};

/// The brand's sky and deep sky (BRAND 2, `tokens.json`): the theme's `signal`, and light's `primary`.
const SKY: u32 = 0x7cc4ff;
const SKY_DEEP: u32 = 0x0b63bd;
/// The brand's peach, the far end of the fill on dark (`site/src/brand/brand.css`, `--peach`).
const PEACH: u32 = 0xffd9c4;
/// The landing page's `--logo-fill`: `linear-gradient(150deg, <sky> 8%, <far end> 92%)`.
const FILL_ANGLE: f32 = 150.0;
const FILL_START: f32 = 0.08;
const FILL_END: f32 = 0.92;
/// One colour for a logo on light, where a gradient cannot draw: halfway from sky to deep sky, the middle of the fill.
pub const TINT_LIGHT: u32 = 0x4393de;
/// One colour for a logo on dark, where a gradient cannot draw: the sky.
pub const TINT_DARK: u32 = SKY;

/// Every logo key. Devin's is the three hexagons of devin.ai's own favicon (owner, Nov 20: "this is the Devin logo"). OpenCode's is the Simple
/// Icons mark the site ships. OpenRouter's and Ollama's are from the brands' own files (source in each svg); LM Studio
/// publishes no SVG, so it has no logo. Docker's is the Simple Icons mark (owner, Nov 19: the real logo).
pub const LOGOS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "grok",
    "cursor",
    "antigravity",
    "hermes",
    "openai",
    "opencode",
    "devin",
    "kiro",
    "pi",
    "muse",
    "fx",
    "openrouter",
    "ollama",
    "notion",
    "gmail",
    "calendar",
    "slack",
    "drive",
    "vercel",
    "figma",
    "github",
    "linear",
    "supermemory",
    "x",
    "postgres",
    "docker",
];

/// The logo key for any name the app uses for a vendor ("Claude Code", "brand-notion", "gdrive").
pub fn key(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    let n = n.strip_prefix("brand-").or_else(|| n.strip_prefix("provider-")).or_else(|| n.strip_prefix("logo-")).unwrap_or(&n);
    let k = match n {
        "claude" | "claude code" | "claude-code" | "anthropic" => "claude",
        "codex" => "codex",
        "gemini" | "gemini cli" | "gemini-cli" | "google" => "gemini",
        "grok" | "xai" | "grok build" | "grok-build" => "grok",
        "cursor" | "composer" => "cursor",
        "antigravity" | "google antigravity" => "antigravity",
        "hermes" | "hermes agent" | "hermes-agent" => "hermes",
        "kiro" | "kiro cli" | "kiro-cli" => "kiro",
        "pi" | "pi coding agent" => "pi",
        "muse" | "muse code" | "meta" => "muse",
        "openai" | "gpt" | "chatgpt" => "openai",
        "open router" => "openrouter",
        "calendar" | "google calendar" | "google-calendar" | "gcal" => "calendar",
        "drive" | "gdrive" | "google drive" | "google-drive" => "drive",
        "postgres" | "postgresql" => "postgres",
        other => return LOGOS.iter().find(|l| **l == other).copied(),
    };
    Some(k)
}

/// The embedded file of a logo key.
pub fn file(key: &str) -> String {
    format!("icons/logo-{key}.svg")
}

/// The gradient every logo is filled with on `mode`, the landing page's `--logo-fill`: sky to deep sky on light, sky
/// to peach on dark.
pub fn fill(mode: Mode) -> gpui::SvgFill {
    gpui::SvgFill { angle: FILL_ANGLE, from: SKY, to: if mode == Mode::Dark { PEACH } else { SKY_DEEP }, start: FILL_START, end: FILL_END }
}

/// The one colour that stands for [`fill`] on `mode` where a gradient cannot draw (a label, a rule): ours, not the
/// brand's.
pub fn tint(mode: Mode) -> Hsla {
    gpui::rgb(if mode == Mode::Dark { TINT_DARK } else { TINT_LIGHT }).into()
}

/// The colour `key` draws in on `mode`: the theme's logo [`tint`], whoever's mark it is. `ink` is what a name with
/// no logo keeps.
pub fn colour(key: &str, mode: Mode, ink: Hsla) -> Hsla {
    if LOGOS.contains(&key) {
        tint(mode)
    } else {
        ink
    }
}

/// A vendor's logo at `size` (14, 16 or 20 px on a whole pixel), filled with the theme's logo gradient.
pub fn logo(name: &str, size: f32, t: &Theme) -> Option<Svg> {
    let k = key(name)?;
    Some(crate::icons::icon(&format!("logo-{k}"), size, colour(k, t.mode, t.text1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vendor mark drawn straight from its file takes whatever colour the caller gives it (the Claude mark was orange
    /// in the Pilot's Model row, Nov 25 walk): only `logos::logo` and `icons::icon` draw it, in the theme's fill.
    fn draws_a_logo_file_itself(src: &str) -> bool {
        src.contains(&["logos::", "file("].concat())
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("a readable source dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    #[test]
    fn the_scan_for_a_hand_drawn_logo_finds_a_planted_one() {
        assert!(draws_a_logo_file_itself("svg().path(nova_kit::logos::file(key)).text_color(ink)"));
        assert!(!draws_a_logo_file_itself("nova_kit::logos::logo(key, size, t)"));
    }

    #[test]
    fn no_screen_draws_a_vendor_logo_in_a_colour_of_its_own() {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rust_files(&here.join("src"), &mut files);
        rust_files(&here.join("../scenes/src"), &mut files);
        let owners = [here.join("src/logos.rs"), here.join("src/icons.rs")];
        let hits: Vec<_> = files.iter().filter(|f| !owners.contains(f)).filter(|f| draws_a_logo_file_itself(&std::fs::read_to_string(f).unwrap_or_default())).collect();
        assert!(hits.is_empty(), "these draw a logo file with their own colour, use logos::logo: {hits:?}");
    }

    #[test]
    fn every_agent_and_connector_draws_its_real_logo() {
        // The owner's list (Nov 5): agents, then connectors.
        let names = [
            "Claude Code", "Codex", "Gemini CLI", "Grok", "Cursor", "Antigravity", "Hermes Agent", "OpenCode", "Devin", "Kiro", "Pi", "Muse Code", "fx", "Notion", "Gmail", "Google Calendar", "Slack", "Drive", "Vercel", "Figma", "GitHub", "Linear",
        ];
        for n in names {
            let k = key(n).unwrap_or_else(|| panic!("{n} has no logo"));
            assert!(crate::assets::exists(&file(k)), "{n}: {} is not embedded", file(k));
        }
        for k in LOGOS {
            assert_eq!(key(k), Some(*k));
            assert!(crate::assets::exists(&file(k)), "{k} is not embedded");
        }
        // Contract change (owner, Nov 20 2026, reviews 6 and 7: "map the logos to our theme tokens ... styled like
        // our landing page"; it was "not monotone", each brand in its own colour): no logo draws in its brand's
        // colour or in the text's ink. Each is filled with the page's gradient (the tests below); where only one
        // colour can draw, it is the theme's sky: the signal on dark, halfway to light's deep sky on light.
        let (l, d) = (Theme::light(), Theme::dark());
        assert_eq!(tint(Mode::Dark), d.signal, "dark: the sky");
        let half = |shift: u32| (((SKY >> shift) & 0xff) + ((SKY_DEEP >> shift) & 0xff)) / 2 << shift;
        assert_eq!(TINT_LIGHT, half(16) | half(8) | half(0), "light: halfway from the sky to the deep sky");
        assert_eq!((gpui::Hsla::from(gpui::rgb(SKY)), gpui::Hsla::from(gpui::rgb(SKY_DEEP))), (l.signal, l.primary), "the two are the theme's own tokens");
        assert_ne!(tint(Mode::Light), tint(Mode::Dark));
        for k in LOGOS {
            assert_eq!(colour(k, Mode::Light, l.text1), tint(Mode::Light), "{k} on light");
            assert_eq!(colour(k, Mode::Dark, d.text1), tint(Mode::Dark), "{k} on dark");
        }
        assert_eq!(colour("no-such-logo", Mode::Light, l.text1), l.text1, "a name with no logo keeps its ink");
        // The monochrome redraws are gone for every vendor with a logo, and the old names land on it.
        for k in LOGOS {
            assert!(!crate::assets::exists(&format!("icons/brand-{k}.svg")), "brand-{k}.svg is a redraw of a real logo");
        }
        assert_eq!(crate::icons::path("brand-notion"), Some("icons/logo-notion.svg"));
        assert_eq!(key("x-ray"), None, "unknown names draw no logo");
    }

    /// Review 6 (owner, Nov 20 2026: "make sure Devin's the right logo", then, with a picture of the three hexagons,
    /// "this is the Devin logo"): the app drew Devin.app's sessions glyph, a thin split hexagon. The file is the one
    /// filled path of devin.ai's favicon, cut to the mark so it stands as tall as the logos beside it.
    #[test]
    fn devins_logo_is_the_three_hexagons() {
        let svg = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons/logo-devin.svg")).unwrap();
        assert_eq!(svg.matches("<path").count(), 1, "one filled shape, not the outline's several strokes");
        assert!(svg.contains("<path d=\"M70 159.333V91.3471"), "the favicon's path");
        assert!(svg.contains("fill=\"currentColor\"") && !svg.contains("stroke"), "filled, and it takes the theme's fill");
        // The mark's ink runs from 49 to 377 of the favicon's 425; the box is cut to it, so it is not a small mark in
        // a wide margin beside logos that fill their boxes.
        assert!(svg.contains("viewBox=\"45 45 336 336\""));
        // It rasterises: ink in each of the three hexagons (top left, bottom left, right) and none in the notch between.
        let r = gpui::SvgRenderer::new(std::sync::Arc::new(crate::assets::Assets));
        let side = 64;
        let params = gpui::RenderSvgParams { path: file("devin").into(), size: gpui::size(gpui::DevicePixels(side), gpui::DevicePixels(side)) };
        let image = r.render_filled(&params, fill(Mode::Light)).unwrap().expect("the logo is embedded");
        let px = image.as_bytes(0).unwrap();
        let alpha = |x: i32, y: i32| px[((y * side + x) * 4 + 3) as usize];
        for (x, y, what) in [(18, 14, "top left"), (18, 50, "bottom left"), (46, 32, "right")] {
            assert_eq!(alpha(x, y), 255, "{what} hexagon at {x},{y}");
        }
        assert_eq!(alpha(26, 32), 0, "the notch between the three is open");
        assert_eq!(alpha(4, 32), 0, "the left edge between the two left hexagons is open");
    }

    /// Owner, Nov 20 2026: "make sure the logo slice is like we did on our site, where they have the gradient, not
    /// just still colour". The fill is the landing page's own `--logo-fill`, read from the site's stylesheets, so the
    /// two cannot drift.
    #[test]
    fn the_logo_fill_is_the_landing_pages() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/src");
        let (app, brand) = (std::fs::read_to_string(root.join("app/app.css")).unwrap(), std::fs::read_to_string(root.join("brand/brand.css")).unwrap());
        // The first value of a custom property in the brand sheet: the light root's.
        let var = |name: &str| {
            let at = brand.find(&format!("--{name}: #")).unwrap_or_else(|| panic!("--{name} is not in brand.css")) + name.len() + 5;
            u32::from_str_radix(&brand[at..at + 6], 16).unwrap()
        };
        // `--logo-fill: linear-gradient(150deg, var(--sky) 8%, var(--link) 92%);`, light first, then dark.
        let fills: Vec<gpui::SvgFill> = app
            .lines()
            .filter_map(|l| l.trim().strip_prefix("--logo-fill: linear-gradient(")?.strip_suffix(");").map(str::to_string))
            .map(|g| {
                let parts: Vec<&str> = g.split(", ").collect();
                assert_eq!(parts.len(), 3, "{g}");
                let stop = |p: &str| {
                    let (v, pct) = p.split_once(' ').unwrap();
                    (var(v.strip_prefix("var(--").unwrap().strip_suffix(')').unwrap()), pct.strip_suffix('%').unwrap().parse::<f32>().unwrap() / 100.0)
                };
                let ((from, start), (to, end)) = (stop(parts[1]), stop(parts[2]));
                gpui::SvgFill { angle: parts[0].strip_suffix("deg").unwrap().parse().unwrap(), from, to, start, end }
            })
            .collect();
        assert_eq!(fills.len(), 2, "the page sets the fill once for light and once for dark");
        // On dark the page's far end is the peach; `--link` there is the sky itself, so the light sheet's value is not it.
        assert_eq!(fill(Mode::Light), fills[0]);
        assert_eq!(fill(Mode::Dark), fills[1]);
        assert_ne!(fill(Mode::Light), fill(Mode::Dark));
    }

    /// The fill is what is painted: a logo's raster is its shape with the gradient in it, sky at the top left and the
    /// far end at the bottom right, and no pixel in the flat tint's one colour throughout.
    #[test]
    fn a_logo_rasterises_filled_with_the_gradient() {
        let r = gpui::SvgRenderer::new(std::sync::Arc::new(crate::assets::Assets));
        let side = 64u32;
        for k in LOGOS {
            for mode in [Mode::Light, Mode::Dark] {
                let f = fill(mode);
                let params = gpui::RenderSvgParams { path: file(k).into(), size: gpui::size(gpui::DevicePixels(side as i32), gpui::DevicePixels(side as i32)) };
                let image = r.render_filled(&params, f).unwrap().unwrap_or_else(|| panic!("{k} is not embedded"));
                let (size, px) = (image.size(0), image.as_bytes(0).unwrap());
                assert_eq!(size.width.0 as u32, side, "{k}");
                let (w, h) = (size.width.0 as u32, size.height.0 as u32);
                let mut inked = std::collections::BTreeSet::new();
                for (i, p) in px.chunks_exact(4).enumerate() {
                    let [red, green, blue] = f.at(i as u32 % w, i as u32 / w, w, h);
                    assert_eq!((p[2], p[1], p[0]), (red, green, blue), "{k}: BGRA holds the gradient at pixel {i}");
                    if p[3] == 255 {
                        inked.insert((p[2], p[1], p[0]));
                    }
                }
                assert!(inked.len() > 8, "{k} on {mode:?}: the ink holds {} colours, a gradient holds many", inked.len());
            }
        }
        // The ends: before the first stop it is the sky, after the last the far end, and the middle is halfway.
        let f = fill(Mode::Light);
        assert_eq!(f.at(0, 0, 64, 64), [0x7c, 0xc4, 0xff]);
        assert_eq!(f.at(63, 63, 64, 64), [0x0b, 0x63, 0xbd]);
        let mid = f.at(31, 31, 64, 64);
        assert!((mid[0] as i32 - 0x43).abs() <= 3 && (mid[2] as i32 - 0xde).abs() <= 3, "the centre is the midpoint, the flat tint: {mid:?}");
        // 150 degrees runs down and a little right: the bottom left is further along than the top right.
        assert!(f.at(0, 63, 64, 64)[0] < f.at(63, 0, 64, 64)[0]);
    }

    /// Every way a logo is drawn goes through `icons::icon`, and it sets the fill there: a `logo-` file carries the
    /// theme's gradient, any other glyph carries none.
    #[test]
    fn the_icon_of_a_logo_carries_the_fill_and_a_plain_glyph_does_not() {
        let (l, d) = (Theme::light(), Theme::dark());
        for k in LOGOS {
            assert_eq!(crate::icons::icon(&format!("logo-{k}"), 16., l.text1).gradient_fill(), Some(fill(Mode::Light)), "{k} on light");
            assert_eq!(crate::icons::icon(&format!("logo-{k}"), 16., d.text1).gradient_fill(), Some(fill(Mode::Dark)), "{k} on dark");
            // Through `logo()` and through a caller that hands the logo's one colour as the ink (the model label, a
            // provider's mark): the light tint is a mid blue, and it still means the light theme.
            for t in [&l, &d] {
                assert_eq!(logo(k, 16., t).unwrap().gradient_fill(), Some(fill(t.mode)), "{k} through logo() on {:?}", t.mode);
                for ink in [colour(k, t.mode, t.text1), t.text2, t.text3] {
                    assert_eq!(crate::icons::icon(&format!("logo-{k}"), 16., ink).gradient_fill(), Some(fill(t.mode)), "{k} on {:?} with ink {ink:?}", t.mode);
                }
            }
        }
        for t in [&l, &d] {
            let p = crate::catalog::Provider::Anthropic;
            assert_eq!(crate::catalog::provider_icon(p, 16., t).gradient_fill(), Some(fill(t.mode)), "a provider's mark on {:?}", t.mode);
        }
        for plain in ["plus", "settings", "globe", "brand-apple"] {
            assert!(crate::icons::path(plain).is_some(), "{plain} is an icon");
            assert_eq!(crate::icons::icon(plain, 16., l.text1).gradient_fill(), None, "{plain}");
        }
    }

    #[test]
    fn the_custom_provider_presets_with_a_brand_file_draw_a_logo_at_16_px() {
        let t = Theme::light();
        for n in ["OpenRouter", "Ollama"] {
            assert!(key(n).is_some(), "{n} is not in the registry");
            assert!(logo(n, 16.0, &t).is_some(), "{n}: no logo at 16 px");
            assert!(crate::assets::exists(&file(key(n).unwrap())), "{n}: svg not embedded");
        }
        // LM Studio publishes no SVG; it stays without a logo rather than get a redraw.
        assert!(key("LM Studio").is_none());
    }
}
