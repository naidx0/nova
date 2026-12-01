//! One chat box on every chat surface (DECISIONS "The chat box": "a coding thread, a sub-thread, a Pilot chat, a people
//! DM, a group chat, a channel, the Pilot-to-Pilot room and New draw the kit's one composer"; "No mic (Nov 27 walk)").
//! The drawn one-row box with its mic is gone from the kit, and no native source builds it.
//!
//! Contract change (walk r6, gap 5): this file tested that drawn box's grey send. The pages that drew it (the setup
//! chat, a ticket's follow-up, the overlay scenes' backdrop) now draw the kit composer, whose empty send is tested in
//! `kit/src/controls/composer.rs` (`send_ink`).

use std::path::{Path, PathBuf};

/// The retired box's names, split so this file does not name them itself.
const GONE: [&str; 2] = [concat!("composer", "_shell"), concat!("Composer", "Parts")];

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

/// The lines of `src` that name a retired box part, as "line: text".
fn named(src: &str) -> Vec<String> {
    src.lines().enumerate().filter(|(_, l)| GONE.iter().any(|g| l.contains(g))).map(|(i, l)| format!("{}: {}", i + 1, l.trim())).collect()
}

#[test]
fn no_native_source_builds_the_drawn_box() {
    // Controls: a planted call and a planted import are found; the kit composer is not.
    assert_eq!(named(&format!("let c = {}(parts, cx);", GONE[0])).len(), 1);
    assert_eq!(named(&format!("use nova_kit::controls::{{{}, Composer}};", GONE[1])).len(), 1);
    assert!(named("let c = cx.new(|cx| Composer::new(id, config, cx));").is_empty());

    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = vec![];
    for krate in std::fs::read_dir(&native).expect("native").flatten() {
        for part in ["src", "tests"] {
            sources(&krate.path().join(part), &mut files);
        }
    }
    let field = files.iter().find(|f| f.ends_with("kit/src/controls/field.rs")).expect("control: the scan reads the kit's field.rs");
    assert!(std::fs::read_to_string(field).unwrap().contains("pub fn field_well"), "control: it reads the file's text");
    assert!(files.len() > 100, "control: the scan reads the app's source ({} files)", files.len());
    let mut found = vec![];
    for f in &files {
        let rel = f.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
        found.extend(named(&std::fs::read_to_string(f).unwrap()).into_iter().map(|l| format!("{rel}:{l}")));
    }
    assert!(found.is_empty(), "the drawn box is still built:\n{}", found.join("\n"));
}
