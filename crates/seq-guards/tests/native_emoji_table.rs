//! The vendored gpui-pre used the `regex` crate once, for `\p{Emoji_Presentation}` when it picks an emoji font for an
//! SVG's text, and that one use linked the whole regex engine into the app (about 0.7 MB of the macOS release binary,
//! measured Nov 19 2026; the 17 MiB cap in scripts/check-footprint.mjs). It is a range table now, generated from
//! regex 1.13.1 for every code point (`native/vendor/README.md`). This guard keeps `regex` out of gpui-pre's manifest
//! and checks the table: sorted, disjoint, the generated count, and known characters on the right side.
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The `(lo, hi)` pairs of `EMOJI_PRESENTATION` in svg_renderer.rs, as written (`('\u{231A}', '\u{231B}'),`).
fn table() -> Vec<(u32, u32)> {
    let src = read("native/vendor/gpui-pre/src/svg_renderer.rs");
    let start = src
        .find("const EMOJI_PRESENTATION: &[(char, char)] = &[")
        .expect("the table");
    let body = &src[start..src[start..].find("];").unwrap() + start];
    let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
    body.lines()
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_prefix("('\\u{")?;
            let (a, rest) = l.split_once("}', '\\u{")?;
            let (b, _) = rest.split_once("}')")?;
            Some((hex(a), hex(b)))
        })
        .collect()
}

fn presents(t: &[(u32, u32)], c: char) -> bool {
    t.iter().any(|&(lo, hi)| (lo..=hi).contains(&(c as u32)))
}

#[test]
fn gpui_pre_links_no_regex() {
    let manifest = read("native/vendor/gpui-pre/Cargo.toml");
    assert!(
        !manifest.contains("[dependencies.regex]"),
        "gpui-pre depends on regex again"
    );
    let src = read("native/vendor/gpui-pre/src/svg_renderer.rs");
    assert!(
        !src.contains("regex::"),
        "svg_renderer.rs calls regex again"
    );
}

#[test]
fn the_emoji_table_is_sorted_disjoint_and_whole() {
    let t = table();
    assert_eq!(t.len(), 80, "the ranges regex 1.13.1 matched");
    for w in t.windows(2) {
        assert!(
            w[0].0 <= w[0].1 && w[0].1 + 1 < w[1].0,
            "sorted, disjoint, merged: {w:x?}"
        );
    }
    for c in [
        '\u{231A}',
        '\u{1F600}',
        '\u{1F1E6}',
        '\u{1FAF8}',
        '\u{2B50}',
        '\u{1F004}',
    ] {
        assert!(
            presents(&t, c),
            "{:X} shows as an emoji by default",
            c as u32
        );
    }
    // Emoji that default to text presentation, and plain text.
    for c in ['a', '#', '0', '\u{A9}', '\u{2764}', '\u{263A}', '\u{1F170}'] {
        assert!(!presents(&t, c), "{:X} is text by default", c as u32);
    }
}
