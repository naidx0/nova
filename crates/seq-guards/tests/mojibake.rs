//! UTF-8 punctuation, accents and emoji read as Windows-1252 and saved again.
use std::process::Command;

fn locations(path: &str, source: &str) -> Vec<String> {
    // The second byte of a UTF-8 sequence is 80..BF. Windows-1252 maps 80..9F
    // to punctuation (or leaves the control intact). A real accent alone is fine.
    let broken = |line: &str| {
        line.match_indices(['\u{c2}', '\u{c3}', '\u{e2}', '\u{f0}'])
            .any(|(i, lead)| {
                line[i + lead.len()..].starts_with(|c: char| {
                    ('\u{80}'..='\u{bf}').contains(&c) || "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".contains(c)
                })
            })
    };
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.is_ascii() && broken(line))
        .map(|(i, _)| format!("{path}:{}", i + 1))
        .collect()
}

#[test]
fn tracked_sources_have_no_mojibake() {
    let root = seq_guards::repo_root();
    let mut git = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        git.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = git
        .current_dir(&root)
        .args(["ls-files", "-z", "--", "desktop/src", "crates", "scripts"])
        .output()
        .expect("git ls-files");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let paths = String::from_utf8(out.stdout).unwrap();
    let mut hits = vec![];
    let mut read = 0;
    for path in paths.split('\0') {
        if !matches!(path.rsplit('.').next(), Some("ts" | "tsx" | "rs" | "mjs")) {
            continue;
        }
        let src =
            std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        hits.extend(locations(path, &src));
        read += 1;
    }
    assert!(read > 100, "only {read} sources scanned");
    assert!(
        hits.is_empty(),
        "UTF-8 read as Windows-1252:\n{}",
        hits.join("\n")
    );
}

#[test]
fn reports_broken_punctuation_but_accepts_real_utf8() {
    let clean = "café, déjà vu, São Paulo, pâte, Straße, £5, “hello” — ‘world’…";
    assert!(locations("clean.ts", clean).is_empty());
    for ending in ["…", "”", "\"", "˜", "™", "œ", ""] {
        let bad = format!("{clean}\r\nlet text = '\u{e2}\u{20ac}{ending}';\n{clean}");
        assert_eq!(locations("broken.tsx", &bad), ["broken.tsx:2"]);
    }
    let bad = "caf\u{c3}\u{a9}\n\u{c2}\u{a0}\n\u{f0}\u{178}\u{2dc}\u{20ac}";
    assert_eq!(locations("x.rs", bad), ["x.rs:1", "x.rs:2", "x.rs:3"]);
}
