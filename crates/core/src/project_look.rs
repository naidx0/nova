//! A project's look (owner, Nov 20 2026, plan section 14: "letting people choose when adding a project folder or
//! github repo, with a color as well like T3 Code does"): a glyph or two letters of its name, on a colour. A coding
//! thread wears it wherever the laptop stood; a chat with no project keeps the laptop.
//!
//! The store keeps only what the person picked (`projects.icon`, `projects.color`, both NULL until then). With
//! nothing picked, the letters come from the name and the colour from a hash of the name, so a project looks the same
//! on every run and every computer.

use crate::store::ProjectRow;

/// The glyphs a project can wear: line icons the app already draws (the 001 catalogue). Review 10 (Max, Nov 20 2026:
/// "add a couple more icons") added the last four.
pub const PROJECT_GLYPHS: [&str; 16] = [
    "code",
    "globe",
    "terminal",
    "layout",
    "table",
    "brain",
    "sparkle",
    "file-text",
    "mail",
    "layers",
    "wrench",
    "home",
    "database",
    "package",
    "zap",
    "star",
];

/// The stored word for the plain style (`projects.style`).
pub const PLAIN: &str = "plain";

/// The pages a plain tile is drawn on, the harder of each mode to read against: white, and dark mode's raised surface.
pub const PLAIN_ON_LIGHT: u32 = 0xffffff;
pub const PLAIN_ON_DARK: u32 = 0x2a2a2a;
/// What a plain tile's glyph reads at against its page (a graphic, WCAG 1.4.11), and its letters (small text).
pub const PLAIN_GLYPH_MIN: f64 = 3.0;
pub const PLAIN_LETTERS_MIN: f64 = 4.5;

/// The ink a plain tile draws in on `surface`: the project's own colour, mixed toward black on a light page or white on
/// a dark one in small steps until it reads at `min` to 1 (a colour that already reads is kept as it is).
pub fn plain_ink(hex: u32, surface: u32, min: f64) -> u32 {
    let toward = if luminance(surface) > 0.5 {
        0x000000
    } else {
        0xffffff
    };
    let mix = |a: u32, b: u32, k: f64| {
        let ch = |shift: u32| {
            let (x, y) = (
                f64::from((a >> shift) & 0xff),
                f64::from((b >> shift) & 0xff),
            );
            ((x + (y - x) * k).round() as u32).min(255) << shift
        };
        ch(16) | ch(8) | ch(0)
    };
    (0..=20)
        .map(|i| mix(hex, toward, f64::from(i) * 0.05))
        .find(|c| contrast(*c, surface) >= min)
        .unwrap_or(toward)
}

/// The colours a project can wear: the brand's Pilot colours (`pilots.json`) by name, with their hex. No purple, and
/// neither ink nor paper, which read as the page. Cocoa is left out: neither ink nor white letters on it reach 4.5 to 1
/// (4.17 and 4.41), and a tile's two letters are small text.
pub const PROJECT_COLORS: [(&str, u32); 8] = [
    ("sky", 0x7cc4ff),
    ("teal", 0x12a594),
    ("grass", 0x1fb85c),
    ("tangerine", 0xff7a1a),
    ("tomato", 0xf2452e),
    ("navy", 0x27408f),
    ("graphite", 0x6e6e6e),
    ("manila", 0xe4d5b0),
];

/// The brand's ink, the darker of the two inks a tile's letters can take (the other is white).
pub const TILE_INK: u32 = 0x141414;
pub const TILE_PAPER: u32 = 0xffffff;

/// WCAG relative luminance of `0xRRGGBB`.
pub fn luminance(hex: u32) -> f64 {
    let ch = |v: u32| {
        let v = f64::from(v & 0xff) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(hex >> 16) + 0.7152 * ch(hex >> 8) + 0.0722 * ch(hex)
}

/// The contrast ratio of two colours, 1 to 21.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The ink a tile's letters and glyph take on `fill`: the brand's ink or white, whichever reads more strongly.
pub fn ink_on(fill: u32) -> u32 {
    if contrast(fill, TILE_INK) >= contrast(fill, TILE_PAPER) {
        TILE_INK
    } else {
        TILE_PAPER
    }
}

/// What a project shows: its glyph when one is picked (else its letters), on its colour's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLook {
    pub glyph: Option<String>,
    pub letters: String,
    pub color: String,
    /// The plain style: the glyph or letters in the colour on no fill.
    pub plain: bool,
}

impl ProjectLook {
    /// The colour's hex (`0xRRGGBB`).
    pub fn hex(&self) -> u32 {
        color_hex(&self.color).unwrap_or(PROJECT_COLORS[0].1)
    }
}

/// The hex of a colour name from [`PROJECT_COLORS`]; `None` for any other name.
pub fn color_hex(name: &str) -> Option<u32> {
    PROJECT_COLORS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, h)| *h)
}

/// Whether `glyph` is one a project can wear.
pub fn glyph_ok(glyph: &str) -> bool {
    PROJECT_GLYPHS.contains(&glyph)
}

/// Up to two capital letters for `name`: the first letter of its first two words ("mobile-app" is "MA", "Site
/// launch" is "SL"), else its first two letters ("website" is "WE"). A name with no letter or digit is "P".
pub fn letters(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let picked: String = match words.as_slice() {
        [] => return "P".into(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    picked.to_uppercase()
}

/// The colour a project with none picked wears: FNV-1a over its lowercased name, so the same name gets the same colour
/// on every run and every build (`std`'s hasher makes no such promise).
pub fn default_color(name: &str) -> &'static str {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.trim().to_lowercase().bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    PROJECT_COLORS[(h as usize) % PROJECT_COLORS.len()].0
}

/// What `row` shows: what the person picked, else the defaults from its name. A stored value the app no longer offers
/// falls back to the default rather than drawing nothing.
pub fn look(row: &ProjectRow) -> ProjectLook {
    let glyph = row.icon.clone().filter(|g| glyph_ok(g));
    let color = row
        .color
        .as_deref()
        .filter(|c| color_hex(c).is_some())
        .unwrap_or_else(|| default_color(&row.name));
    ProjectLook {
        glyph,
        letters: letters(&row.name),
        color: color.to_string(),
        plain: row.style.as_deref() == Some(PLAIN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, icon: Option<&str>, color: Option<&str>) -> ProjectRow {
        ProjectRow {
            id: name.into(),
            name: name.into(),
            path: format!("/p/{name}"),
            created_at: 0,
            icon: icon.map(Into::into),
            color: color.map(Into::into),
            style: None,
        }
    }

    /// Review 10: a plain tile's glyph reads at 3 to 1 and its letters at 4.5 on both pages, for every colour; a colour
    /// that already reads keeps its own hex (navy on white), and one that does not is shifted (sky on white, navy on
    /// dark). The stored style is the look's.
    #[test]
    fn a_plain_tile_reads_on_both_pages_in_every_colour() {
        for (name, hex) in PROJECT_COLORS {
            for surface in [PLAIN_ON_LIGHT, PLAIN_ON_DARK] {
                for min in [PLAIN_GLYPH_MIN, PLAIN_LETTERS_MIN] {
                    let ink = plain_ink(hex, surface, min);
                    assert!(
                        contrast(ink, surface) >= min,
                        "{name} on {surface:06x}: {:.2} with {ink:06x}",
                        contrast(ink, surface)
                    );
                }
            }
        }
        assert_eq!(
            plain_ink(0x27408f, PLAIN_ON_LIGHT, PLAIN_GLYPH_MIN),
            0x27408f,
            "navy already reads on white"
        );
        assert_ne!(
            plain_ink(0x7cc4ff, PLAIN_ON_LIGHT, PLAIN_GLYPH_MIN),
            0x7cc4ff,
            "sky is darkened on white"
        );
        assert!(
            contrast(0x7cc4ff, PLAIN_ON_LIGHT) < PLAIN_GLYPH_MIN,
            "the planted case: sky alone fails on white"
        );
        assert_ne!(
            plain_ink(0x27408f, PLAIN_ON_DARK, PLAIN_GLYPH_MIN),
            0x27408f,
            "navy is lightened on dark"
        );
        let mut r = row("docs", Some("zap"), Some("teal"));
        assert!(!look(&r).plain, "filled until the person picks plain");
        r.style = Some(PLAIN.into());
        let l = look(&r);
        assert!(
            l.plain && l.glyph.as_deref() == Some("zap"),
            "a new glyph is one a project can wear"
        );
    }

    #[test]
    fn letters_take_two_words_or_two_letters() {
        assert_eq!(letters("mobile-app"), "MA");
        assert_eq!(letters("Site launch"), "SL");
        assert_eq!(letters("website"), "WE");
        assert_eq!(letters("x"), "X");
        assert_eq!(letters("  --  "), "P", "no letter at all");
        assert_eq!(
            letters("über_tool"),
            "ÜT",
            "a letter outside ASCII is a letter"
        );
    }

    /// The default is stable (a pinned name keeps its pinned colour, so a build that changed the hash fails here), and
    /// it spreads: ten everyday names do not all land on one colour.
    #[test]
    fn the_default_colour_is_stable_and_spreads() {
        assert_eq!(
            default_color("website"),
            default_color(" Website "),
            "case and spaces do not change it"
        );
        let pinned = [
            ("website", default_color("website")),
            ("mobile-app", default_color("mobile-app")),
        ];
        for (name, c) in pinned {
            for _ in 0..3 {
                assert_eq!(default_color(name), c);
            }
            assert!(color_hex(c).is_some(), "{c} is a project colour");
        }
        let names = [
            "website",
            "mobile-app",
            "docs",
            "infra",
            "design",
            "api",
            "shop",
            "site",
            "repo",
            "blog",
        ];
        let mut seen: Vec<&str> = names.iter().map(|n| default_color(n)).collect();
        seen.sort_unstable();
        seen.dedup();
        assert!(
            seen.len() >= 4,
            "ten names spread over {} colours: {seen:?}",
            seen.len()
        );
    }

    #[test]
    fn a_picked_look_wins_and_an_unknown_one_falls_back() {
        let picked = look(&row("website", Some("globe"), Some("teal")));
        assert_eq!(
            (
                picked.glyph.as_deref(),
                picked.color.as_str(),
                picked.letters.as_str()
            ),
            (Some("globe"), "teal", "WE")
        );
        assert_eq!(picked.hex(), 0x12a594);
        let stale = look(&row("website", Some("rocket-old"), Some("purple")));
        assert_eq!(
            (stale.glyph, stale.color.as_str()),
            (None, default_color("website")),
            "nothing the app no longer offers"
        );
        let plain = look(&row("docs", None, None));
        assert_eq!(
            (plain.glyph, plain.color.as_str()),
            (None, default_color("docs"))
        );
    }

    /// A tile's two letters are small text, so on every colour the ink they take reads at 4.5 to 1 or more. Cocoa
    /// (4.41 at best) is the planted negative: it fails, which is why it is not in the palette.
    #[test]
    fn letters_on_every_project_colour_read_at_4_5_to_1() {
        for (name, hex) in PROJECT_COLORS {
            let ink = ink_on(hex);
            assert!(
                contrast(hex, ink) >= 4.5,
                "{name}: {:.2} with {ink:06x}",
                contrast(hex, ink)
            );
        }
        let cocoa = 0xa8693f;
        assert!(
            contrast(cocoa, ink_on(cocoa)) < 4.5,
            "the check catches a colour too mid to letter"
        );
        assert_eq!(
            (ink_on(0x27408f), ink_on(0x7cc4ff)),
            (TILE_PAPER, TILE_INK),
            "navy takes white, sky takes ink"
        );
    }

    /// The palette is the brand's: no purple (a hue between 255 and 320 degrees with any colour in it), no ink or
    /// paper, and every name once.
    #[test]
    fn the_palette_has_no_purple_and_no_page_colours() {
        let mut names: Vec<&str> = PROJECT_COLORS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PROJECT_COLORS.len(), "every colour once");
        for (name, hex) in PROJECT_COLORS {
            assert!(
                !["ink", "paper", "purple", "violet", "lilac"].contains(&name),
                "{name}"
            );
            let (r, g, b) = (
                ((hex >> 16) & 0xff) as f32,
                ((hex >> 8) & 0xff) as f32,
                (hex & 0xff) as f32,
            );
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            if max - min < 24.0 {
                continue; // a grey has no hue
            }
            let h = if max == r {
                60.0 * (((g - b) / (max - min)).rem_euclid(6.0))
            } else if max == g {
                60.0 * ((b - r) / (max - min) + 2.0)
            } else {
                60.0 * ((r - g) / (max - min) + 4.0)
            };
            assert!(
                !(255.0..=320.0).contains(&h),
                "{name} reads as purple: hue {h}"
            );
        }
    }
}
