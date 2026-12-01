//! Text-only scans that used to sit inside the crates they read (seq-shell, nova-scenes) and so waited for those
//! crates' whole build: a red here showed only after the native suite compiled (Nov 24 2026: 55 reds of
//! `fixtures::tests::sample_content_is_neutral`, 26 of `every_api_method_is_in_the_shell_api_doc` across gates).
//! Here they run in preflight, in seconds.

use seq_guards::repo_root;
use std::path::{Path, PathBuf};

/// The public methods and associated functions of every `impl Api` block in `src`.
fn api_methods(src: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = vec![];
    for line in src.lines() {
        if line.starts_with("impl Api {") {
            inside = true;
        } else if line.starts_with('}') {
            inside = false;
        } else if let Some(rest) = line
            .strip_prefix("    pub fn ")
            .or_else(|| line.strip_prefix("    pub async fn "))
        {
            if inside {
                out.push(rest.split(['(', '<']).next().unwrap().to_string());
            }
        }
    }
    out
}

fn files_with(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_with(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

/// Shell API methods `doc` does not name in backticks.
fn undocumented(names: &[String], doc: &str) -> Vec<String> {
    names
        .iter()
        .filter(|n| !doc.contains(&format!("`{n}`")))
        .cloned()
        .collect()
}

#[test]
fn every_api_method_is_in_the_shell_api_doc() {
    let planted = "impl Api {\n    pub fn a(&self) {}\n\n    pub async fn b() {}\n    fn c() {}\n}\npub fn d() {}\n";
    assert_eq!(api_methods(planted), ["a", "b"]);
    let root = repo_root();
    let doc = std::fs::read_to_string(root.join("docs/redesign/SHELL-API.md")).unwrap();
    let mut files = vec![];
    files_with(&root.join("crates/seq-shell/src"), "rs", &mut files);
    let names: Vec<String> = files
        .iter()
        .flat_map(|p| api_methods(&std::fs::read_to_string(p).unwrap()))
        .collect();
    assert!(names.iter().any(|n| n == "canvas_list"), "{names:?}");
    // Negative control: a method the doc does not name is caught.
    assert_eq!(
        undocumented(&["not_in_the_doc_xyz".to_string()], &doc),
        ["not_in_the_doc_xyz"]
    );
    let missing = undocumented(&names, &doc);
    assert!(
        missing.is_empty(),
        "add to docs/redesign/SHELL-API.md: {missing:?}"
    );
}

/// The words sample content may not use: the `BANNED` list in native/scenes/src/pages/home/platform.rs, read as text.
fn banned_words(root: &Path) -> Vec<String> {
    let src =
        std::fs::read_to_string(root.join("native/scenes/src/pages/home/platform.rs")).unwrap();
    let start = src
        .find("pub const BANNED: &[&str] = &[")
        .expect("platform.rs keeps `pub const BANNED`");
    let body = &src[start..];
    let body = &body[body.find('[').unwrap() + 1..body.find("];").unwrap()];
    let words: Vec<String> = literals(body)
        .into_iter()
        .map(|(_, l)| l.trim_matches('"').to_string())
        .collect();
    assert!(words.len() > 10, "BANNED parsed to {words:?}");
    words
}

/// String literals in `src` (plain and raw), with their line numbers.
fn literals(src: &str) -> Vec<(usize, String)> {
    let (b, mut out, mut i) = (src.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'"' {
            let start = i;
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            out.push((
                src[..start].matches('\n').count() + 1,
                src[start..(i + 1).min(src.len())].to_string(),
            ));
        }
        i += 1;
    }
    out
}

/// The literals of `src` the neutral-sample scan reads: all but those inside a `// product-copy: begin` ..
/// `// product-copy: end` block, which is product copy (the product's own name), not sample content.
fn sample_literals(src: &str) -> Vec<(usize, String)> {
    let mut copy = Vec::new();
    let mut open = None;
    for (i, l) in src.lines().enumerate() {
        if l.trim_start().starts_with("// product-copy: begin") {
            open = Some(i + 1);
        } else if l.trim_start().starts_with("// product-copy: end") {
            copy.extend(open.take().map(|b| b..=i + 1));
        }
    }
    literals(src)
        .into_iter()
        .filter(|(line, _)| !copy.iter().any(|r| r.contains(line)))
        .collect()
}

/// First-run truth (seat review blockers 1 and 2): the sample content in the scenes' screens,
/// and the sample workspace on disk, never reads as our own pricing or a real person.
#[test]
fn sample_content_is_neutral() {
    let root = repo_root();
    let banned = banned_words(&root);
    let planted = literals(concat!("let a = \"N", "ova pr", "icing v2\";"));
    assert!(
        planted
            .iter()
            .any(|(_, l)| banned.iter().any(|w| l.contains(w.as_str()))),
        "the scan finds a planted word"
    );
    // A product-copy block keeps its name; a sample literal outside one is still read.
    let mixed = concat!(
        "// product-copy: begin\nconst A: &str = \"N",
        "ova\";\n// product-copy: end\nlet b = \"N",
        "ova sample\";"
    );
    let read: Vec<String> = sample_literals(mixed).into_iter().map(|(_, l)| l).collect();
    assert_eq!(
        read,
        vec![concat!("\"N", "ova sample\"").to_string()],
        "control: only the sample literal outside the block is read"
    );
    let scenes = root.join("native/scenes");
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in ["src/chat", "src/pages/foundations", "src/pages/surfaces"] {
        for e in std::fs::read_dir(scenes.join(dir)).unwrap() {
            files.push(e.unwrap().path());
        }
    }
    files.extend(
        [
            "src/fixtures.rs",
            "src/registry.rs",
            "src/pages/chat.rs",
            "src/pages/tokens.rs",
        ]
        .map(|f| scenes.join(f)),
    );
    let mut hits = Vec::new();
    for f in &files {
        let Ok(src) = std::fs::read_to_string(f) else {
            continue;
        };
        for (line, lit) in sample_literals(&src) {
            if let Some(w) = banned.iter().find(|w| lit.contains(w.as_str())) {
                hits.push(format!("{}:{line}: {w:?} in {lit}", f.display()));
            }
        }
    }
    let mut stack = vec![scenes.join("fixtures/site")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(text) = std::fs::read_to_string(&p) {
                if let Some(w) = banned.iter().find(|w| text.contains(w.as_str())) {
                    hits.push(format!("{}: {w:?}", p.display()));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "sample content uses banned words:\n{}",
        hits.join("\n")
    );
}
