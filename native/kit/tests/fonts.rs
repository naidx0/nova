//! The embedded faces cover what the UI draws. Inter is a subset (PERF, Nov 5:
//! `kit/assets/fonts/subset.py`): Latin, punctuation, arrows, symbols and the macOS key glyphs; other
//! scripts and emoji fall back to the system font by design.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nova_kit::typeface::{INTER_TTF, MONO_TTF};

fn be16(b: &[u8], o: usize) -> u32 {
    u16::from_be_bytes([b[o], b[o + 1]]) as u32
}

fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// The glyph a font's Unicode cmap (format 12 or 4) gives `c`, 0 when it has none.
fn glyph(ttf: &[u8], c: u32) -> u32 {
    let tables = be16(ttf, 4) as usize;
    let cmap = (0..tables)
        .find(|i| &ttf[12 + 16 * i..16 + 16 * i] == b"cmap")
        .map(|i| be32(ttf, 20 + 16 * i) as usize)
        .expect("cmap");
    let subtables: Vec<(u32, u32, usize)> = (0..be16(ttf, cmap + 2) as usize)
        .map(|i| {
            (
                be16(ttf, cmap + 4 + 8 * i),
                be16(ttf, cmap + 6 + 8 * i),
                cmap + be32(ttf, cmap + 8 + 8 * i) as usize,
            )
        })
        .collect();
    if let Some(&(_, _, t)) = subtables
        .iter()
        .find(|s| (s.0, s.1) == (3, 10) && be16(ttf, s.2) == 12)
    {
        for g in 0..be32(ttf, t + 12) as usize {
            let (start, end, first) = (
                be32(ttf, t + 16 + 12 * g),
                be32(ttf, t + 20 + 12 * g),
                be32(ttf, t + 24 + 12 * g),
            );
            if (start..=end).contains(&c) {
                return first + c - start;
            }
        }
        return 0;
    }
    let &(_, _, t) = subtables
        .iter()
        .find(|s| (s.0, s.1) == (3, 1) && be16(ttf, s.2) == 4)
        .expect("a Unicode cmap");
    if c > 0xFFFF {
        return 0;
    }
    let segs = be16(ttf, t + 6) as usize / 2;
    let (ends, starts) = (t + 14, t + 16 + 2 * segs);
    let (deltas, ranges) = (starts + 2 * segs, starts + 4 * segs);
    for s in 0..segs {
        let (start, end) = (be16(ttf, starts + 2 * s), be16(ttf, ends + 2 * s));
        if (start..=end).contains(&c) {
            let (delta, range) = (
                be16(ttf, deltas + 2 * s),
                be16(ttf, ranges + 2 * s) as usize,
            );
            if range == 0 {
                return (c + delta) & 0xFFFF;
            }
            let g = be16(ttf, ranges + 2 * s + range + 2 * (c - start) as usize);
            return if g == 0 { 0 } else { (g + delta) & 0xFFFF };
        }
    }
    0
}

/// Every character above ASCII in the UI sources, written out or as a `\u{..}` escape, with every
/// file that uses it.
fn ui_chars() -> BTreeMap<char, BTreeSet<String>> {
    fn walk(dir: &Path, out: &mut BTreeMap<char, BTreeSet<String>>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
                continue;
            }
            let Ok(s) = std::fs::read_to_string(&p) else {
                continue;
            };
            let name = p.display().to_string();
            for c in s.chars().filter(|c| *c as u32 > 0x7E) {
                out.entry(c).or_default().insert(name.clone());
            }
            for (i, _) in s.match_indices("\\u{") {
                let hex: String = s[i + 3..]
                    .chars()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .collect();
                if let Some(c) = u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .filter(|c| *c as u32 > 0x7E)
                {
                    out.entry(c).or_default().insert(name.clone());
                }
            }
        }
    }
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = BTreeMap::new();
    for d in [
        "kit/src",
        "shell/src",
        "scenes/src",
        "scenes/fixtures",
        "app/src",
        "surfaces/src",
    ] {
        walk(&native.join(d), &mut out);
    }
    out
}

/// Drawn by the system font, never by the embedded faces: CJK and Hangul, the private use area
/// (Segoe Fluent Icons), emoji and the miscellaneous symbols (task boxes), the replacement character.
fn falls_back(c: char) -> bool {
    matches!(c as u32, 0x2600..=0x26FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xE000..=0xF8FF | 0xFFFD | 0x1F000..)
}

/// Input separators: matched in the person's text and cut off it, never drawn, so no face needs them. Each is allowed
/// only in the files named here; the same character anywhere else is a drawn glyph and the scan still fails on it.
/// (The ideographic full stop U+3002 needs no entry: it is CJK and falls back by design.)
/// Each entry names the file and how many times the character appears there (the separator match itself), so a drawn
/// use added to the same file fails too.
// Empty since ui-r4 #17 (Nov 25 2026): the fullwidth semicolon and full stop left with the New Pilot stepper's presets.
const INPUT_ONLY: &[(char, &[(&str, usize)])] = &[];

/// True when every file that uses `c` is one the allow-list names for it (a whole path segment, not a name suffix).
fn input_only(c: char, files: &BTreeSet<String>) -> bool {
    input_only_in(INPUT_ONLY, c, files)
}

/// [`input_only`] over any allow-list, so the rules keep their controls while the real list is empty.
fn input_only_in(list: &[(char, &[(&str, usize)])], c: char, files: &BTreeSet<String>) -> bool {
    list.iter()
        .find(|(k, _)| *k == c)
        .is_some_and(|(_, ok)| {
            files
                .iter()
                .all(|f| ok.iter().any(|(o, _)| f.replace('\\', "/").ends_with(o)))
        })
}

/// #1163 review: the allow-list is per file (one other file using the character fails), it names no file the
/// character has left (a stale entry is a silent exemption), and each listed file uses it exactly as often as listed.
#[test]
fn input_only_is_per_file_never_stale_and_counted() {
    let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    // A planted entry keeps the rules' controls now that the real list is empty (ui-r4 #17).
    const PLANTED: &[(char, &[(&str, usize)])] = &[('\u{FF1B}', &[("/scenes/src/pages/settings/pilots.rs", 1)])];
    let cap = "/n/native/scenes/src/pages/settings/pilots.rs";
    assert!(
        input_only_in(PLANTED, '\u{FF1B}', &set(&[cap])),
        "the listed file alone passes"
    );
    assert!(
        !input_only_in(PLANTED, '\u{FF1B}', &set(&[cap, "/n/native/scenes/src/other.rs"])),
        "one more file fails"
    );
    assert!(
        !input_only_in(
            PLANTED,
            '\u{FF1B}',
            &set(&["/n/native/fooscenes/src/pages/settings/pilots.rs"])
        ),
        "a name suffix is not the file"
    );
    assert!(
        !input_only_in(PLANTED, '!', &set(&[cap])),
        "an unlisted character is never input-only"
    );
    let chars = ui_chars();
    for (c, ok) in INPUT_ONLY {
        let used = chars.get(c).cloned().unwrap_or_default();
        for (o, n) in *ok {
            let f = used.iter().find(|f| f.replace('\\', "/").ends_with(o));
            let f = f.unwrap_or_else(|| {
                panic!(
                    "U+{:04X} is listed for {o} but no longer used there: drop the entry",
                    *c as u32
                )
            });
            let src = std::fs::read_to_string(f).unwrap();
            let count =
                src.matches(*c).count() + src.matches(&format!("\\u{{{:X}}}", *c as u32)).count();
            assert_eq!(
                count, *n,
                "U+{:04X} in {o}: listed {n} use(s), found {count}",
                *c as u32
            );
        }
    }
}

#[test]
fn the_cmap_reader_tells_covered_from_missing() {
    assert_ne!(glyph(INTER_TTF, 'A' as u32), 0);
    assert_ne!(glyph(MONO_TTF, '{' as u32), 0);
    assert_eq!(glyph(INTER_TTF, 0x4F60), 0, "no CJK in Inter");
    assert_eq!(
        glyph(MONO_TTF, 0x2318),
        0,
        "no command key in Geist Mono"
    );
}

#[test]
fn inter_keeps_latin_punctuation_and_the_mac_key_glyphs() {
    let missing: Vec<String> = (0x20..=0x7E)
        .chain(0xA0..=0x17F)
        .chain([
            0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC,
        ])
        // Inter never drew the soft hyphen or the deprecated U+0149.
        .filter(|c| ![0xAD, 0x149].contains(c))
        .filter(|c| glyph(INTER_TTF, *c) == 0)
        .map(|c| format!("U+{c:04X}"))
        .collect();
    assert!(
        missing.is_empty(),
        "Latin-1, Latin Extended-A and punctuation: {missing:?}"
    );
    let keys: String = [
        "cmd-a",
        "ctrl-a",
        "alt-a",
        "shift-a",
        "up",
        "down",
        "left",
        "right",
        "enter",
        "backspace",
        "tab",
    ]
    .iter()
    .map(|k| nova_kit::keys::format(k, true))
    .collect();
    let missing: Vec<char> = keys
        .chars()
        .filter(|c| glyph(INTER_TTF, *c as u32) == 0)
        .collect();
    assert!(missing.is_empty(), "the macOS key glyphs: {missing:?}");
}

#[test]
fn every_character_the_ui_uses_has_a_glyph_or_falls_back_by_design() {
    let chars = ui_chars();
    assert!(
        chars.contains_key(&'\u{2318}'),
        "the scan finds the command key in keys.rs"
    );
    let missing: Vec<String> = chars
        .iter()
        .filter(|(c, files)| !falls_back(**c) && !input_only(**c, files))
        .filter(|(c, _)| glyph(INTER_TTF, **c as u32) == 0 && glyph(MONO_TTF, **c as u32) == 0)
        .map(|(c, files)| format!("U+{:04X} in {files:?}", *c as u32))
        .collect();
    assert!(
        missing.is_empty(),
        "add these to kit/assets/fonts/subset.py and run it again: {missing:?}"
    );
}
