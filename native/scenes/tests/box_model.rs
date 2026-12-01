//! BRAND 10 (the model lives in a Pilot's Details, never in a channel's, a Pilot chat's or a routine draft's box): no
//! scene hand-draws a model chip in a box of its own, except the boxes of threads where a worker runs code, which show
//! the model they run on (BRAND 10's table: "under the composer").
//!
//! Contract change (walk r6, gap 5; DECISIONS "The chat box": "One box on every chat surface ... draw the kit's one
//! composer"): the drawn box and its parts literal, whose `model:` this file also read, are gone from the kit
//! (`kit/tests/one_chat_box.rs`); every box is now the kit composer, so the scan counts those.

use std::path::{Path, PathBuf};

/// Files whose box belongs to a coding worker, so a model there is right.
const CODING_BOXES: &[&str] = &["pages/factory/ticket.rs"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read src") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// A hand-drawn model chip inside a hand-drawn box: an element id ending in `-model"` within 25 lines after a
/// `.bg(t.composer)` or `.bg(t.composer_box)` fill (the routine draft drew one beside its field). A Details or Settings row named `-model`
/// is where the model belongs, so it does not count.
fn hand_drawn_chips(src: &str) -> Vec<usize> {
    let lines: Vec<&str> = src.lines().collect();
    let in_box = |i: usize| lines[i.saturating_sub(25)..i].iter().any(|l| l.contains(".bg(t.composer)") || l.contains(".bg(t.composer_box)"));
    (0..lines.len()).filter(|&i| lines[i].contains(".id(\"") && lines[i].contains("-model\")") && in_box(i)).map(|i| i + 1).collect()
}

#[test]
fn no_box_outside_a_coding_thread_shows_a_model() {
    // Controls: a planted chip in a box is found; a Details row is not.
    assert_eq!(hand_drawn_chips("div()\n  .bg(t.composer)\n  .child(div()\n  .id(\"auto-refine-model\"))"), vec![4]);
    assert_eq!(hand_drawn_chips("div()\n  .bg(t.composer_box)\n  .child(div()\n  .id(\"auto-refine-model\"))"), vec![4], "the box's own fill is a box too");
    assert!(hand_drawn_chips("row()\n  .id(\"dm-model\")").is_empty(), "a Details row is not a box");

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut seen = 0;
    let mut bad = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&src).expect("under src").to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(f).expect("read");
        seen += text.matches("Composer::new(").count();
        if CODING_BOXES.contains(&rel.as_str()) {
            continue;
        }
        bad.extend(hand_drawn_chips(&text).into_iter().map(|l| format!("{rel}:{l} (hand-drawn chip)")));
    }
    assert!(seen >= 3, "the scan reads the scenes' composers (saw {seen})");
    assert!(bad.is_empty(), "a model in a box that is not a coding thread's: {bad:?}");
}
