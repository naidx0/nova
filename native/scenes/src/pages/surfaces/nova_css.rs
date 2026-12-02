//! Nova's look for an HTML artifact: the app's own theme tokens as CSS variables, and base styles at zero specificity
//! (`:where`), put first in the page. A page that brings a design (what the person asked for, their project's) wins
//! with any rule of its own; a plain page reads as Nova, in the app's light or dark.
use gpui::{Hsla, Rgba};
use nova_kit::theme::Mode;
use nova_kit::typeface::{DISPLAY, MONO, UI};
use nova_kit::units::radius;
use nova_kit::Theme;

/// The tag that marks the tokens, so a page is never given them twice (`webview::html_ground` reads its `--seq-bg`).
const MARK: &str = "<style id=\"seq-tokens\">";

/// A colour as CSS: hex when opaque, `rgba()` when not.
fn css(c: Hsla) -> String {
    let Rgba { r, g, b, a } = Rgba::from(c);
    let n = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    if a >= 0.999 {
        format!("#{:02x}{:02x}{:02x}", n(r), n(g), n(b))
    } else {
        format!("rgba({},{},{},{:.3})", n(r), n(g), n(b), a)
    }
}

/// The icons a page can draw with `<i class="seq-icon" data-icon="NAME"></i>`: the app's own line set (Hugeicons on
/// the kit grid), so a Pilot never draws its own glyphs or reaches for emoji.
pub use nova_data::sequence_core::artifacts::ARTIFACT_ICONS as ICONS;

/// The variables (`--seq-*`, the names the artifact tool gives Pilots) and the base styles, from theme `t`. Every
/// value follows the brand book (BRAND.md 5 and 6): sizes 12 to 17 and the display face from 26; gaps of 8 inside a
/// group, 24 between groups, 48 before a section; hairlines, no fills, no box in a box; sky only for links.
pub fn sheet(t: &Theme) -> String {
    let vars = [
        ("bg", css(t.bg)),
        ("fill", css(t.fill)),
        ("text", css(t.text1)),
        ("text-2", css(t.text2)),
        ("text-3", css(t.text3)),
        ("border", css(t.border_control)),
        ("hairline", css(t.hairline)),
        ("accent", css(t.primary)),
        ("ok", css(t.ok)),
        ("warn", css(t.warn)),
        ("bad", css(t.bad)),
        ("radius", format!("{}px", radius::INPUT)),
        ("radius-card", format!("{}px", radius::CARD)),
        (
            "font",
            format!("\"{UI}\", -apple-system, system-ui, sans-serif"),
        ),
        (
            "display",
            format!("\"{DISPLAY}\", \"{UI}\", -apple-system, system-ui, sans-serif"),
        ),
        (
            "mono",
            format!("\"{MONO}\", ui-monospace, Menlo, monospace"),
        ),
    ];
    let scheme = if t.mode == Mode::Dark {
        "dark"
    } else {
        "light"
    };
    let mut s = format!(":root{{color-scheme:{scheme};");
    for (k, v) in vars {
        s.push_str(&format!("--seq-{k}:{v};"));
    }
    s.push('}');
    s.push_str(concat!(
        ":where(html){background:var(--seq-bg);color:var(--seq-text);font:15px/24px var(--seq-font);-webkit-font-smoothing:antialiased}",
        // The reading column is the body's padding, never a capped box: a page that sets its own ground fills the pane.
        ":where(body){margin:0;padding:48px max(32px,calc((100% - 680px) / 2)) 64px}",
        // One rhythm: no stray browser margins; 24 between groups, 48 before a section, 8 inside a list.
        ":where(h1,h2,h3,p,ul,ol,table,pre,blockquote,figure,hr){margin:0}",
        ":where(body>*+*,section>*+*,article>*+*,main>*+*){margin-top:24px}",
        ":where(body>*+h2,section>*+h2,article>*+h2,main>*+h2,body>section+section){margin-top:48px}",
        ":where(li+li){margin-top:8px}:where(ul,ol){padding-left:24px}",
        ":where(h1){font:500 26px/32px var(--seq-display);letter-spacing:-0.035em}",
        ":where(h2){font-size:17px;line-height:24px;font-weight:600}",
        ":where(h3){font-size:15px;line-height:24px;font-weight:600}",
        ":where(h1+p,h2+p,h3+p,h2+ul,h3+ul){margin-top:8px}",
        ":where(small,figcaption,time){font-size:13px;color:var(--seq-text-3)}",
        ":where(a){color:var(--seq-accent);text-decoration:none}:where(a:hover){text-decoration:underline}",
        ":where(hr){border:0;border-top:1px solid var(--seq-hairline)}",
        ":where(code,pre,kbd){font-family:var(--seq-mono);font-size:13px}",
        ":where(pre){border:1px solid var(--seq-hairline);border-radius:var(--seq-radius);padding:16px;overflow:auto;line-height:20px}",
        ":where(table){width:100%;border-collapse:collapse;font-size:14px}",
        ":where(th){text-align:left;font-size:13px;color:var(--seq-text-3);font-weight:500}",
        ":where(th,td){padding:8px 12px 8px 0;border-bottom:1px solid var(--seq-hairline)}",
        // A quote is a voice, not a stripe: the second ink one size up, its source under it.
        ":where(blockquote){font-size:17px;line-height:26px;color:var(--seq-text-2)}",
        ":where(blockquote cite,blockquote footer){display:block;margin-top:8px;font-size:13px;font-style:normal;color:var(--seq-text-3)}",
        ":where(img,video){display:block;max-width:100%;border-radius:var(--seq-radius)}",
        ":where(figure figcaption){margin-top:8px}",
        ":where(button){font:inherit;font-size:13px;line-height:20px;font-weight:500;color:var(--seq-text);background:transparent;border:1px solid var(--seq-border);border-radius:999px;padding:4px 12px;cursor:pointer}",
        ":where(input,select,textarea){font:inherit;font-size:14px;color:var(--seq-text);background:var(--seq-bg);border:1px solid var(--seq-border);border-radius:var(--seq-radius);padding:8px 12px}",
        // The app's own pieces, for a page with no design of its own.
        ":where(.seq-notice){display:flex;gap:8px;align-items:flex-start;padding:12px 16px;border:1px solid var(--seq-hairline);border-radius:var(--seq-radius);font-size:14px;line-height:20px}",
        ":where(.seq-notice>.seq-icon){flex:none;margin-top:2px;color:var(--seq-text-2)}",
        ":where(.seq-dot){display:inline-block;width:6px;height:6px;border-radius:50%;background:var(--seq-text-3);vertical-align:middle;margin-right:8px}",
        ":where(.seq-dot.ok){background:var(--seq-ok)}:where(.seq-dot.warn){background:var(--seq-warn)}:where(.seq-dot.bad){background:var(--seq-bad)}",
        ":where(.seq-mark){display:inline-flex;align-items:center;gap:4px;padding:2px 8px;border-radius:999px;background:var(--seq-fill);color:var(--seq-text-2);font-size:12px;line-height:16px;font-weight:500}",
        ":where(.seq-stats){display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:8px}",
        ":where(.seq-stat){padding:16px;border:1px solid var(--seq-hairline);border-radius:var(--seq-radius-card)}",
        ":where(.seq-stat .label){display:block;font-size:13px;line-height:20px;color:var(--seq-text-3)}",
        ":where(.seq-stat .value){display:block;margin-top:4px;font:500 26px/32px var(--seq-display);letter-spacing:-0.035em}",
        ":where(.seq-stat .delta){display:block;margin-top:4px;font-size:12px;line-height:16px;color:var(--seq-text-3)}",
        ":where(.seq-icon){display:inline-block;width:16px;height:16px;background:currentColor;-webkit-mask:var(--seq-i) center/contain no-repeat;mask:var(--seq-i) center/contain no-repeat;vertical-align:text-bottom}",
    ));
    s
}

/// The mask rules for the icons `html` names (`data-icon="..."`), each the app's own SVG: only those, so a page
/// that draws none carries none.
pub fn icon_rules(html: &str) -> String {
    use gpui::AssetSource;
    let mut out = String::new();
    for name in ICONS {
        if !html.contains(&format!("data-icon=\"{name}\""))
            && !html.contains(&format!("data-icon='{name}'"))
        {
            continue;
        }
        let Some(svg) = nova_kit::icons::path(name)
            .and_then(|p| nova_kit::assets::Assets.load(p).ok().flatten())
        else {
            continue;
        };
        let svg = String::from_utf8_lossy(&svg)
            .replace(['\n', '\r'], " ")
            .replace('"', "'")
            .replace('#', "%23")
            .replace('<', "%3C")
            .replace('>', "%3E");
        out.push_str(&format!(":where(.seq-icon[data-icon=\"{name}\"]){{--seq-i:url(\"data:image/svg+xml;utf8,{svg}\")}}"));
    }
    out
}

/// What a page says about light and dark: `Some(true)` dark only, `Some(false)` light only (said, or a design of its
/// own made for a browser's white ground), `None` both or nothing said (it follows the app).
fn page_scheme(html: &str) -> Option<bool> {
    let lower = html.to_ascii_lowercase();
    if lower.contains("prefers-color-scheme") {
        return None;
    }
    let (mut light, mut dark) = (false, false);
    for (i, _) in lower.match_indices("color-scheme") {
        // In a tag (`<meta name="color-scheme" content="dark">`, either attribute first) the whole tag; in a style
        // sheet the declaration.
        let open = lower[..i].rfind('<').filter(|&o| lower[..i].rfind('>').is_none_or(|c| c < o));
        let said = match open {
            Some(o) => &lower[o..lower[i..].find('>').map_or(lower.len(), |e| i + e)],
            None => &lower[i..lower[i..].find([';', '}', '<']).map_or(lower.len(), |e| i + e)],
        };
        light |= said.contains("light");
        dark |= said.contains("dark");
    }
    match (light, dark) {
        (true, true) => None,
        (false, true) => Some(true),
        (true, false) => Some(false),
        // Its own colours and no word on dark: it was made for the white ground a browser gives it.
        (false, false) => ((lower.contains("<style") || lower.contains("style=")) && lower.contains("color")).then_some(false),
    }
}

/// The token sheet `marked` was given ([`with_tokens`]), without its tags.
pub fn sheet_of(marked: &str) -> Option<&str> {
    let rest = &marked[marked.find(MARK)? + MARK.len()..];
    rest.get(..rest.find("</style>")?)
}

/// `html` with Nova's tokens first in its head (or before it all, for a fragment); a page that has them already is
/// left as it is. The tokens are the app's theme unless the page was made for one ground: then that ground's.
pub fn with_tokens(html: &str, t: &Theme) -> String {
    if html.contains(MARK) {
        return html.to_string();
    }
    let own = match page_scheme(html) {
        Some(true) if t.mode != Mode::Dark => Some(Theme::dark()),
        Some(false) if t.mode == Mode::Dark => Some(Theme::light()),
        _ => None,
    };
    let style = format!("{MARK}{}{}</style>", sheet(own.as_ref().unwrap_or(t)), icon_rules(html));
    let lower = html.to_ascii_lowercase();
    let at = lower
        .find("<head")
        .and_then(|i| lower[i..].find('>').map(|j| i + j + 1));
    match at {
        Some(i) => format!("{}{style}{}", &html[..i], &html[i..]),
        None => match lower
            .find("<html")
            .and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
        {
            Some(i) => format!("{}<head>{style}</head>{}", &html[..i], &html[i..]),
            None => format!("{style}{html}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tokens are the app's theme, not copies: each variable is that theme colour, light and dark.
    #[test]
    fn the_tokens_are_the_apps_own_theme() {
        for t in [Theme::light(), Theme::dark()] {
            let s = sheet(&t);
            assert!(s.contains(&format!("--seq-bg:{};", css(t.bg))), "{s}");
            assert!(s.contains(&format!("--seq-text:{};", css(t.text1))));
            assert!(s.contains(&format!("--seq-accent:{};", css(t.primary))));
            assert!(s.contains(&format!("--seq-ok:{};", css(t.ok))));
            assert!(s.contains(if t.mode == Mode::Dark {
                "color-scheme:dark"
            } else {
                "color-scheme:light"
            }));
        }
        assert_ne!(
            css(Theme::light().bg),
            css(Theme::dark().bg),
            "light and dark differ"
        );
    }

    /// Every base style is zero specificity, so any rule a page brings (its own design) wins over Nova's.
    #[test]
    fn a_pages_own_design_always_wins() {
        let s = sheet(&Theme::light());
        let rules = s
            .split('}')
            .filter(|r| r.contains('{') && !r.trim_start().starts_with(":root"));
        for r in rules {
            assert!(
                r.trim_start().starts_with(":where("),
                "a base style that could beat a page's own: {r}"
            );
        }
    }

    /// The page could scale but was stuck at one size. The base sheet capped `body` at
    /// 680, so a page that set its own ground and margin stood 680 wide at the pane's left with the app's ground beside
    /// it, whatever the pane's width. The body box is never capped: a plain page keeps its reading column through its
    /// padding, and a page of its own fills the pane and reflows with it.
    #[test]
    fn the_body_box_is_never_capped_so_a_page_fills_its_pane() {
        let s = sheet(&Theme::light());
        let body: Vec<&str> = s.split('}').filter(|r| r.trim_start().starts_with(":where(body){")).collect();
        assert_eq!(body.len(), 1, "one body rule: {s}");
        for cap in ["max-width", "width:", "margin:0 auto"] {
            assert!(!body[0].contains(cap), "the body box is capped ({cap}): {}", body[0]);
        }
        assert!(body[0].contains("680px"), "a plain page still reads in its 680 column: {}", body[0]);
    }

    /// The ground and ink a page is given, from its injected sheet.
    fn ground(page: &str) -> (bool, String) {
        let dark = page.contains("color-scheme:dark;");
        let bg = page.split("--seq-bg:").nth(1).and_then(|r| r.split(';').next()).unwrap_or_default().to_string();
        (dark, bg)
    }

    /// A page styled for a light ground (its own dark ink, no ground of its own, as a browser
    /// shows it on white) was given the dark app's ground and colour scheme, and read as dark text on dark. A page
    /// renders as its author styled it: one with its own design and no word on dark gets the light ground, one that
    /// asks for dark only gets dark, one that supports both and a plain page follow the app.
    #[test]
    fn a_page_keeps_the_scheme_its_author_styled_it_for() {
        let (light, dark) = (Theme::light(), Theme::dark());
        let (light_bg, dark_bg) = (css(light.bg), css(dark.bg));
        let authored = "<html><head><style>body{color:#1a1a1a;font:16px sans-serif}.box{border:1px solid #e5e5e5}</style></head><body><h1>Launch Brief</h1></body></html>";
        assert_eq!(ground(&with_tokens(authored, &dark)), (false, light_bg.clone()), "a light page in the dark app keeps a light ground");
        assert_eq!(ground(&with_tokens(authored, &light)), (false, light_bg.clone()));
        let inline = "<p style=\"color:#222\">Plan</p>";
        assert_eq!(ground(&with_tokens(inline, &dark)), (false, light_bg.clone()), "inline colours are a design too");

        let dark_only = "<html><head><meta name=\"color-scheme\" content=\"dark\"><style>body{background:#0b0b0c;color:#fff}</style></head></html>";
        assert_eq!(ground(&with_tokens(dark_only, &light)), (true, dark_bg.clone()), "a dark page in the light app stays dark");
        let dark_css = "<style>:root{color-scheme: dark}body{color:#eee}</style><p>x</p>";
        assert_eq!(ground(&with_tokens(dark_css, &light)), (true, dark_bg.clone()));
        let meta_first = "<meta content='dark' name='color-scheme'><style>body{color:#eee}</style>";
        assert_eq!(ground(&with_tokens(meta_first, &light)), (true, dark_bg.clone()), "attribute order does not matter");

        let both = "<style>body{color:#111}@media (prefers-color-scheme: dark){body{color:#eee}}</style><p>x</p>";
        assert_eq!(ground(&with_tokens(both, &dark)), (true, dark_bg.clone()), "a page that supports both follows the app");
        assert_eq!(ground(&with_tokens(both, &light)), (false, light_bg.clone()));
        let both_meta = "<meta name=\"color-scheme\" content=\"light dark\"><style>body{color:CanvasText}</style>";
        assert_eq!(ground(&with_tokens(both_meta, &dark)), (true, dark_bg.clone()));

        let plain = "<h1>Plan</h1><p>No design of its own.</p>";
        assert_eq!(ground(&with_tokens(plain, &dark)), (true, dark_bg), "control: a plain page follows the app's dark");
        assert_eq!(ground(&with_tokens(plain, &light)), (false, light_bg));
    }

    /// Tokens go first in the head, wrap a fragment, and are never added twice.
    #[test]
    fn the_tokens_go_first_and_once() {
        let t = Theme::light();
        let page = "<!doctype html><html><head><title>x</title><style>body{color:red}</style></head><body>hi</body></html>";
        let out = with_tokens(page, &t);
        assert!(
            out.find(MARK).unwrap() < out.find("<title>").unwrap(),
            "first in the head: {out}"
        );
        assert!(
            out.find(MARK).unwrap() < out.find("color:red").unwrap(),
            "before the page's own styles"
        );
        assert_eq!(with_tokens(&out, &t), out, "once");
        let frag = with_tokens("<h1>Plan</h1>", &t);
        assert!(frag.starts_with(MARK) && frag.ends_with("<h1>Plan</h1>"));
        let bare = with_tokens("<html><body>x</body></html>", &t);
        assert!(
            bare.starts_with("<html><head><style id=\"seq-tokens\">"),
            "{bare}"
        );
    }

    /// The brand book's rules hold in the sheet: no coloured stripe on a quote, every px on the space scale or a
    /// product size, no fill but the mark's grey, sizes only 12 to 17 and the display 26.
    #[test]
    fn the_sheet_follows_the_brand_book() {
        let s = sheet(&Theme::light());
        assert!(!s.contains("border-left"), "no side stripe: {s}");
        let rules: Vec<&str> = s.split('}').collect();
        for r in &rules {
            if r.contains("background:") && !r.contains(":root") {
                let ok = [
                    "html",
                    ".seq-dot",
                    ".seq-mark",
                    ".seq-icon",
                    "button",
                    "input",
                ]
                .iter()
                .any(|k| r.contains(k));
                assert!(ok, "a fill outside the allowed pieces: {r}");
            }
        }
        // Every px value is on the 4 grid (spacing, radius, line heights) or a product type size.
        let sizes = [12, 13, 14, 15, 17, 26];
        for (i, _) in s.match_indices("px") {
            let num: String = s[..i]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let Ok(n) = num.parse::<u32>() else { continue };
            assert!(
                n % 4 == 0
                    || sizes.contains(&n)
                    || n == 1
                    || n == 999
                    || n == 2
                    || n == 6
                    || n == 26,
                "{n}px is off the scale"
            );
        }
        for fs in s.match_indices("font-size:") {
            let v: String = s[fs.0 + 10..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            assert!(
                sizes.contains(&v.parse::<u32>().unwrap()),
                "font-size {v} is not a product size"
            );
        }
    }

    /// Every icon a page may name is in the app's set, and a page carries only the icons it draws.
    #[test]
    fn a_page_gets_the_apps_icons_it_names_and_no_others() {
        for name in ICONS {
            let rule = icon_rules(&format!("<i class=\"seq-icon\" data-icon=\"{name}\"></i>"));
            assert!(
                rule.contains("data:image/svg+xml")
                    && rule.contains(&format!("data-icon=\"{name}\"")),
                "{name} has no glyph"
            );
            assert!(
                !rule.contains('#') && !rule.contains('<'),
                "{name}: the svg is escaped for a url"
            );
        }
        assert!(icon_rules("<p>no icons</p>").is_empty());
        let two = icon_rules("<i class='seq-icon' data-icon='check'></i><i class=\"seq-icon\" data-icon=\"clock\"></i>");
        assert_eq!(two.matches("data:image").count(), 2);
        let page = with_tokens(
            "<i class=\"seq-icon\" data-icon=\"bell\"></i>",
            &Theme::dark(),
        );
        assert!(
            page.contains("data-icon=\"bell\"]"),
            "the page's style carries its icon"
        );
    }

    /// What `show` help tells a Pilot is what the preview gives: every variable and piece in the sheet is in the help,
    /// and the help names no variable the sheet lacks.
    #[test]
    fn the_pilots_guide_names_exactly_what_the_sheet_gives() {
        let help = nova_data::sequence_core::artifacts::artifact_style_help();
        let s = sheet(&Theme::light());
        let vars = |t: &str| -> std::collections::BTreeSet<String> {
            t.match_indices("--seq-")
                .map(|(i, _)| {
                    t[i..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .collect::<String>()
                })
                .filter(|v| v != "--seq-i")
                .collect()
        };
        assert_eq!(
            vars(&help),
            vars(&s),
            "the guide's variables are the sheet's"
        );
        for piece in [
            "seq-notice",
            "seq-dot",
            "seq-mark",
            "seq-stats",
            "seq-stat",
            "seq-icon",
        ] {
            assert!(help.contains(piece) && s.contains(piece), "{piece}");
        }
        for name in ICONS {
            assert!(help.contains(name), "{name} is listed for Pilots");
        }
    }
}
