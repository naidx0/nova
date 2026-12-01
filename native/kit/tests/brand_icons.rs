//! BRAND 14 (Max, Nov 23 2026: "a clean icon set: one family, one stroke, one size grid"): every line icon the app
//! ships is a Hugeicons port (named in `tools/icons/hugeicons/map.txt`), and every icon the app's source draws at a
//! fixed size sits on the size grid. Another company's mark (brand-, logo-, device-) and a Pilot mark are not line
//! icons and stay out.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The sizes an icon is drawn at: the book's 16, 18, 20, 24 and the 12 and 14 small cuts.
const GRID: [u32; 6] = [12, 14, 16, 18, 20, 24];

/// Line icons with no Hugeicons equivalent yet: the list may only shrink.
const OFF_FAMILY: [&str; 1] = ["mac-mini"];

/// Files another lane owns (or the chat box, which changes only with the owner) that still draw icons off the grid,
/// with how many: the count may only fall, and an entry goes when its file is clean.
const OWED: [(&str, &str, usize); 2] = [
    ("kit/src/controls/composer.rs", "the chat box (owner's call)", 4),
    ("scenes/src/chat/tray.rs", "chat lane", 3),
];

/// The base names `map.txt` ports from Hugeicons.
fn family() -> BTreeSet<String> {
    let map = std::fs::read_to_string(root().join("tools/icons/hugeicons/map.txt")).expect("map.txt");
    map.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

/// The line icons (an `svg` head with `fill="none"`) whose base name (a `.12`/`.14` cut stripped) is not in `family`.
fn strays(files: &[(String, String)], family: &BTreeSet<String>) -> Vec<String> {
    let mut out = vec![];
    for (name, body) in files {
        if ["brand-", "logo-", "device-", "pilot-"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let head = &body[..body.find('>').unwrap_or(body.len())];
        if !head.contains("fill=\"none\"") {
            continue;
        }
        let base = name.trim_end_matches(".12").trim_end_matches(".14").trim_end_matches(".box");
        if !family.contains(base) && !OFF_FAMILY.contains(&base) {
            out.push(name.clone());
        }
    }
    out
}

fn number_after(s: &str) -> Option<f32> {
    let n: String = s.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.trim_end_matches('.').parse().ok()
}

/// `src` without its `#[cfg(test)]` items.
fn without_tests(src: &str) -> &str {
    &src[..src.find("#[cfg(test)]").unwrap_or(src.len())]
}

/// The off-grid sizes in one file: `icon("x", 10., ..)`, or `icon("x", SMALL, ..)` with `SMALL` a 10 in the same file.
fn off_grid(src: &str) -> Vec<String> {
    let src = without_tests(src);
    let consts: Vec<(String, f32)> = src
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let at = l.find("const ")?;
            let (name, rest) = l[at + 6..].split_once(": f32 =")?;
            Some((name.trim().to_string(), number_after(rest)?))
        })
        .collect();
    let mut out = vec![];
    for (i, _) in src.match_indices("icon(") {
        // A call, not `fn icon(` or `some_icon(`.
        if src[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') || src[..i].trim_end().ends_with("fn") {
            continue;
        }
        let args = &src[i + 5..];
        let Some(comma) = args.find(',') else { continue };
        if args[..comma].contains(['(', ')', '\n']) {
            continue;
        }
        let size = args[comma + 1..].trim_start();
        let v = number_after(size).or_else(|| {
            let name: String = size.chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_').collect();
            consts.iter().find(|(n, _)| !name.is_empty() && *n == name).map(|(_, v)| *v)
        });
        let Some(v) = v else { continue };
        if !(v.fract() == 0.0 && GRID.contains(&(v as u32))) {
            let line: String = src[i..].chars().take(50).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            out.push(format!("{v}: {line}"));
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn icons_are_one_family_on_one_size_grid() {
    let family = family();
    assert!(family.len() > 150 && family.contains("chevron-down"), "control: map.txt reads ({} names)", family.len());
    // Controls: a planted hand-drawn line icon and an off-grid size are caught; a port, a logo and a grid size are not.
    let planted = vec![("hand-made".to_string(), "<svg fill=\"none\" stroke-width=\"1.25\"><path/></svg>".to_string())];
    assert_eq!(strays(&planted, &family), ["hand-made"], "control: a stray line icon is caught");
    let fine = vec![
        ("chevron-down.12".to_string(), "<svg fill=\"none\"><path/></svg>".to_string()),
        ("logo-made".to_string(), "<svg fill=\"none\"><path/></svg>".to_string()),
        ("filled".to_string(), "<svg><path/></svg>".to_string()),
    ];
    assert!(strays(&fine, &family).is_empty(), "control: a port's cut, a logo and a filled mark are not strays");
    for planted in ["icon(\"x\", 10., ink)", "const SMALL: f32 = 11.0;\nfn f() { icon(\"x\", SMALL, ink) }", "d.child(icon(name, 13., t.text2))"] {
        assert_eq!(off_grid(planted).len(), 1, "control: {planted}");
    }
    for fine in ["icon(\"x\", 12., ink)", "const BIG: f32 = 16.0;\nfn f() { icon(\"x\", BIG, ink) }", "pub fn icon(name: &str, size: f32)", "kind_icon(k, 9.)"] {
        assert!(off_grid(fine).is_empty(), "control: {fine}");
    }

    let icons = root().join("assets/icons");
    let files: Vec<(String, String)> = std::fs::read_dir(&icons)
        .expect("assets/icons")
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?.strip_suffix(".svg")?.to_string();
            Some((name, std::fs::read_to_string(&p).ok()?))
        })
        .collect();
    assert!(files.len() > 200, "control: the icon folder reads ({} files)", files.len());
    let stray = strays(&files, &family);

    let native = root().join("native");
    let mut srcs = vec![];
    for krate in std::fs::read_dir(&native).expect("native").flatten() {
        sources(&krate.path().join("src"), &mut srcs);
    }
    let (mut wrong, mut owed_now) = (vec![], vec![]);
    for f in &srcs {
        let rel = f.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
        let found = off_grid(&std::fs::read_to_string(f).unwrap());
        match OWED.iter().find(|(p, ..)| *p == rel) {
            Some((_, lane, n)) if found.is_empty() || found.len() > *n => owed_now.push(format!("{rel} ({lane}): owed {n}, found {}: {found:#?}", found.len())),
            Some(_) => {}
            None => wrong.extend(found.into_iter().map(|o| format!("{rel}: {o}"))),
        }
    }
    assert!(
        stray.is_empty() && wrong.is_empty() && owed_now.is_empty(),
        "line icons that are not Hugeicons ports (add the port to map.txt):\n{stray:#?}\n\nicons off the 12/14/16/18/20/24 grid:\n{}\n\nowed files clean or over:\n{}",
        wrong.join("\n"),
        owed_now.join("\n")
    );
}
