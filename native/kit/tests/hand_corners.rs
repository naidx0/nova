//! Walk r4 (owner, Nov 28 23:21: "instead of our hard-coded boxes ... I want to use pills ... nice and consistent"):
//! corners come from the kit (`units::radius`, `controls::field_well`, the kit's cards, pills and menus), not from a
//! number typed at the call site. Every `.rounded(u(<number>))` or `.rounded(px(<number>))` outside the kit is counted
//! per file; a file may only lose them. Move a box onto a kit token or primitive and lower its count here.

use std::path::Path;

/// The hand-set corners each file may still have; none may be added, and a file not listed has none. Nov 28 2026 it was
/// 135 in 47 files (and 36 more the scan missed, after a mid-file `#[cfg(test)]`); walk r4 lane F3 moved the rest onto the
/// kit's tokens. What stays is either special or another lane's open work:
const BASELINE: &[(&str, usize)] = &[
    // Chat items, reactions, the thread view and the channel header: lane F1's files while it works on them.
    ("scenes/src/chat/items.rs", 21),
    ("scenes/src/chat/mod.rs", 1),
    ("scenes/src/chat/reactions.rs", 8),
    ("scenes/src/chat/view.rs", 3),
    // The Ask tray's top corners 16, flush on the box (DECISIONS, Ask tray), and its bottom when it covers a card.
    ("scenes/src/chat/tray.rs", 3),
    // A keycap, the kit `kbd`'s own 4.
    ("scenes/src/pages/foundations/composer.rs", 1),
    // Onboarding's step dashes: lane F2's file while it works on it.
    ("scenes/src/pages/foundations/onboarding.rs", 2),
    // A workspace's initials tile, an identity mark like the project tile.
    ("scenes/src/pages/settings/account.rs", 1),
    // A drawing inside the Appearance thumbnail, at the thumbnail's scale.
    ("scenes/src/pages/settings/general.rs", 1),
    // Chart bars (top-rounded columns, a strip's bars, a legend swatch) and an inline image: data and media, not boxes.
    ("scenes/src/pages/settings/skills.rs", 1),
    ("scenes/src/pages/surfaces/doc.rs", 4),
    // A rendered markdown image.
    ("scenes/src/pages/surfaces/files.rs", 1),
    // The video frame, its poster and live view, and the deck's slide and thumbnails: media keep their own corners.
    ("scenes/src/pages/surfaces/media.rs", 5),
    // The phone bezel the mobile preview draws: a device's own corner.
    ("scenes/src/pages/surfaces/preview.rs", 1),
    // The token specimen page, drawn to its reference (TOKENS).
    ("scenes/src/pages/tokens.rs", 3),
];

/// Hand-set corner radii in `src` (all four corners or one side), ignoring a trailing test module. Only the last
/// `#[cfg(test)] mod` ends the scan: a `#[cfg(test)]` on one helper mid-file hid every corner after it.
fn hand_corners(src: &str) -> usize {
    let src = trailing_tests(src).map_or(src, |i| &src[..i]);
    let mut n = 0;
    for call in [".rounded(", ".rounded_t(", ".rounded_b(", ".rounded_l(", ".rounded_r(", ".rounded_tl(", ".rounded_tr(", ".rounded_bl(", ".rounded_br("]
        .iter()
        .flat_map(|c| [format!("{c}u("), format!("{c}px(")])
    {
        let call = call.as_str();
        let mut rest = src;
        while let Some(i) = rest.find(call) {
            rest = &rest[i + call.len()..];
            let arg: String = rest.chars().take_while(|c| *c != ')').collect();
            let arg = arg.trim();
            if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '_') {
                n += 1;
            }
        }
    }
    n
}

/// Where the last `#[cfg(test)]` that opens a module starts.
fn trailing_tests(src: &str) -> Option<usize> {
    src.match_indices("#[cfg(test)]").map(|(i, _)| i).filter(|&i| src[i + "#[cfg(test)]".len()..].trim_start().starts_with("mod ")).last()
}

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.file_name().unwrap().to_string_lossy().contains("test") {
            out.push(p);
        }
    }
}

#[test]
fn the_scan_counts_a_typed_radius_and_not_a_token() {
    assert_eq!(hand_corners("div().rounded(u(7.)).bg(x)"), 1, "positive control: a typed radius");
    assert_eq!(hand_corners("div().rounded(px(12.0))"), 1);
    assert_eq!(hand_corners("div().rounded(u(radius::CARD)).rounded(u(r)).rounded_full()"), 0, "negative control: tokens and names");
    assert_eq!(hand_corners("fn a() {}\n#[cfg(test)]\nmod t { fn b() { div().rounded(u(3.)); } }"), 0, "tests may type numbers");
    assert_eq!(hand_corners("#[cfg(test)]\nfn probe() {}\nfn a() { div().rounded(u(6.)); }\n#[cfg(test)]\nmod t {}"), 1, "a test helper mid-file hides nothing");
    assert_eq!(hand_corners("div().rounded_t(u(16.)).rounded_br(px(3.))"), 2, "one side's corners count too");
    assert_eq!(hand_corners("div().rounded_t(u(radius::TRAY))"), 0);
}

#[test]
fn no_file_outside_the_kit_gains_a_hand_set_corner() {
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for root in ["shell/src", "scenes/src", "app/src"] {
        rust_files(&native.join(root), &mut files);
    }
    assert!(files.len() > 100, "the scan reads the app's sources: {} files", files.len());
    let mut over = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
        let n = hand_corners(&std::fs::read_to_string(f).unwrap());
        let allowed = BASELINE.iter().find(|(p, _)| *p == rel).map_or(0, |(_, n)| *n);
        if n > allowed {
            over.push(format!("{rel}: {n} hand-set corners (allowed {allowed}); use a kit radius token or primitive"));
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
