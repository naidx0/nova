//! T346: the default cube glyph is gone. `icons/cube.svg` no longer exists and
//! no surface may name `"cube"` as a fall-back or deliberate icon: a plain thread draws no model
//! glyph and an unknown provider draws its monogram or nothing. The 001 grid box survives only as
//! the deliberate `sandbox` glyph.
//!
//! Two literals are allowed and pinned here: the kit's negative control (it proves `path("cube")`
//! resolves to nothing) and the automation picker's back-compat row (an automation saved when the
//! glyph was named "cube" still draws it, now as `sandbox`).

use std::path::{Path, PathBuf};

/// Lines allowed to name the removed glyph: (file suffix, the whole trimmed line).
const ALLOWED: [(&str, &str); 0] = [];

fn hits(dir: &Path, out: &mut Vec<(PathBuf, usize, String)>, skip: &[&str]) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !skip.contains(&name.as_str()) {
                hits(&p, out, skip);
            }
        } else if p
            .extension()
            .is_some_and(|x| x == "rs" || x == "tsx" || x == "ts")
        {
            let Ok(s) = std::fs::read_to_string(&p) else {
                continue;
            };
            for (i, line) in s.lines().enumerate() {
                if line.contains("\"cube\"")
                    && !ALLOWED
                        .iter()
                        .any(|(f, l)| p.ends_with(Path::new(f)) && line.trim() == *l)
                {
                    out.push((p.clone(), i + 1, line.trim().to_string()));
                }
            }
        }
    }
}

#[test]
fn no_surface_can_draw_the_cube() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // The glyph itself is gone; the deliberate sandbox box carries its drawing.
    for dead in ["cube.svg", "cube.14.svg", "cube.12.svg"] {
        assert!(
            !root.join("assets/icons").join(dead).exists(),
            "{dead} must stay deleted"
        );
    }
    assert!(
        root.join("assets/icons/sandbox.svg").exists(),
        "the sandbox glyph keeps the 001 grid box"
    );
    let mut found = vec![];
    hits(&root.join("desktop/src"), &mut found, &["vendor", "target"]);
    assert!(
        found.is_empty(),
        "a surface can still draw the cube: {found:?}"
    );
}

/// Positive control: the scan flags a planted `"cube"` reference and an unexpected new file.
#[test]
fn the_scan_catches_a_cube() {
    let mut found = vec![];
    let tmp = std::env::temp_dir().join(format!("cube-guard-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("planted.rs"),
        "let _ = icon(\"cube\", 14., t.text1);\n",
    )
    .unwrap();
    hits(&tmp, &mut found, &[]);
    assert_eq!(
        found.len(),
        1,
        "a planted surface fallback must fail the scan"
    );
    std::fs::remove_dir_all(&tmp).unwrap();
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/src/main.tsx"),
    )
    .unwrap();
    // The renderer imports Phosphor paths through its local icon module.
    assert!(src.contains(r#"from "./icons""#) && !src.contains("BoxIcon"));
    let icons = super::desktop::read("desktop/src/icons.tsx");
    assert!(icons.contains("glyph(") && !icons.contains("BoxIcon") && !icons.contains("CubeIcon"));
}
