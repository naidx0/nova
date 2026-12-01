//! #1029: GPUI paints a box shadow as a filled rectangle, so a shadow focus ring drew a dark block behind transparent
//! or square controls. Every control draws the kit's band (`KeyRing`); no source under native/ may bring the shadow
//! ring back.
use std::path::{Path, PathBuf};

/// The lines of `src` that style keyboard focus with a shadow: the old ring helpers, or a focus style
/// (`focus_visible`, `focus`, `in_focus`) whose closure sets a shadow, on its own line or within the next few
/// (a closure split over lines, 1275 review). Line comments are skipped.
fn offences(src: &str) -> Vec<String> {
    let code: Vec<&str> = src.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect();
    let opens = [".focus_visible(", ".focus(", ".in_focus("];
    code.iter()
        .enumerate()
        .filter(|(i, l)| {
            l.contains(".focus_ring(")
                || l.contains("focus::ring(")
                || (opens.iter().any(|o| l.contains(o))
                    && code[*i..(*i + 6).min(code.len())].iter().any(|n| n.contains("shadow") || n.contains("BoxShadow")))
        })
        .map(|(_, l)| l.to_string())
        .collect()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') {
                sources(&p, out);
            }
        } else if name.ends_with(".rs") && name != "no_shadow_ring.rs" {
            out.push(p);
        }
    }
}

#[test]
fn the_scan_finds_a_planted_shadow_ring() {
    assert_eq!(offences("        .focus_ring(&t)\n").len(), 1);
    assert_eq!(offences("    .focus_visible(|s| s.shadow(r))\n").len(), 1);
    assert_eq!(offences("let r = focus::ring(&t);\n").len(), 1);
    assert!(offences("    // .focus_ring(&t) was the shadow\n.map(|d| ring.on(d, 6., px(0.), &t))\n").is_empty());
    assert_eq!(offences("    .focus_visible(|s| {\n        s.shadow(r)\n    })\n").len(), 1, "a closure over lines");
    assert_eq!(offences("    .in_focus(|s| s.shadow(vec![]))\n").len(), 1, "in_focus");
    assert_eq!(offences("    .focus(move |s| s.shadow(r))\n").len(), 1, "a move closure");
    assert!(offences("    .focus(&handle)\n    .bg(t.bg)\n").is_empty(), "focusing a handle styles nothing");
}

#[test]
fn no_control_under_native_styles_focus_with_a_shadow() {
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    sources(&native, &mut files);
    assert!(files.len() > 50, "the scan reads the native tree: {} files", files.len());
    let bad: Vec<String> = files
        .iter()
        .flat_map(|f| offences(&std::fs::read_to_string(f).unwrap_or_default()).into_iter().map(move |l| format!("{}: {}", f.display(), l.trim())))
        .collect();
    assert!(bad.is_empty(), "shadow focus rings (use focus::KeyRing):\n{}", bad.join("\n"));
}
