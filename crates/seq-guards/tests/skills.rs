//! Agent skills (`.claude/skills/<name>/SKILL.md` for Claude Code, `.agents/skills/<name>/SKILL.md` for Codex and others)
//! are loaded by name and description only, so a broken header is a skill nobody sees. Three rules, each with a positive
//! control (the mistake, planted) and a negative control (the clean form):
//! 1. every first-party SKILL.md has `name` (equal to its folder) and a one-line `description`
//! 2. a description is under 300 characters (it sits in every session's context)
//! 3. the two folders hold the same skills, byte for byte
//!
//! Third-party skills installed by a tool, not written here, are listed in `VENDORED` and skipped by the header rules;
//! the list is exact names. Vendored skills still take part in the byte-for-byte copy rule.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_DESCRIPTION: usize = 300;
const VENDORED: [&str; 54] = [
    "architect",
    "arena",
    "benchmark-checklist",
    "blast-radius",
    "bro",
    "correct",
    "create-formal-verification-skill",
    "create-verification-skill",
    "figure-it-out",
    "how",
    "impeccable",
    "in-your-own-words",
    "interrogate",
    "ketchup",
    "ketchup-video",
    "maintain-formal-verification-skill",
    "maintain-verification-skill",
    "no-comments",
    "poteto-mode",
    "principle-attack-the-premise",
    "principle-boundary-discipline",
    "principle-build-the-lever",
    "principle-encode-lessons-in-structure",
    "principle-exhaust-the-design-space",
    "principle-experience-first",
    "principle-explain-the-number",
    "principle-fix-root-causes",
    "principle-foundational-thinking",
    "principle-guard-the-context-window",
    "principle-laziness-protocol",
    "principle-make-operations-idempotent",
    "principle-migrate-callers-then-delete-legacy-apis",
    "principle-minimize-reader-load",
    "principle-model-the-domain",
    "principle-never-block-on-the-human",
    "principle-outcome-oriented-execution",
    "principle-prove-it-works",
    "principle-redesign-from-first-principles",
    "principle-separate-before-serializing-shared-state",
    "principle-sequence-verifiable-units",
    "principle-subtract-before-you-add",
    "principle-test-behavior-not-implementation",
    "principle-type-system-discipline",
    "recall",
    "sharpen",
    "show-me-your-work",
    "statechart",
    "swarm",
    "tdd",
    "teach",
    "technical-writing",
    "typescript-best-practices",
    "unslop",
    "why",
];
const DIRS: [&str; 2] = [".claude/skills", ".agents/skills"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn vendored(name: &str) -> bool {
    VENDORED.contains(&name)
}

fn pstack_names() -> impl Iterator<Item = &'static str> {
    VENDORED.iter().copied().filter(|n| *n != "impeccable")
}

/// `name` and `description` from the frontmatter, or None when there is no closed `---` block.
fn frontmatter(text: &str) -> Option<(Option<String>, Option<String>)> {
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let (mut name, mut desc) = (None, None);
    for line in lines {
        let line = line.trim_end();
        if line == "---" {
            return Some((name, desc));
        }
        let unquote = |v: &str| v.trim().trim_matches('"').trim_matches('\'').to_string();
        if let Some(v) = line.strip_prefix("name:") {
            name = Some(unquote(v));
        } else if let Some(v) = line.strip_prefix("description:") {
            desc = Some(unquote(v));
        }
    }
    None
}

/// What is wrong with one SKILL.md whose folder is `dir`.
fn problems(dir: &str, text: &str) -> Vec<String> {
    let Some((name, desc)) = frontmatter(text) else {
        return vec![format!("{dir}: no frontmatter block")];
    };
    let mut out = vec![];
    match name.as_deref() {
        None | Some("") => out.push(format!("{dir}: no name")),
        Some(n) if n != dir => out.push(format!("{dir}: name `{n}` is not the folder name")),
        _ => {}
    }
    match desc.as_deref() {
        None | Some("") => out.push(format!("{dir}: no description")),
        Some(d) if d.chars().count() >= MAX_DESCRIPTION => out.push(format!(
            "{dir}: description is {} characters, limit is under {MAX_DESCRIPTION}",
            d.chars().count()
        )),
        _ => {}
    }
    out
}

/// First-party skill folder name to SKILL.md bytes, for one skills directory.
fn read_skill_headers(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut m = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return m;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if vendored(&name) {
            continue;
        }
        if let Ok(b) = std::fs::read(e.path().join("SKILL.md")) {
            m.insert(name, b);
        }
    }
    m
}

fn read_file_tree(dir: &Path, prefix: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = prefix.join(&name).to_string_lossy().replace('\\', "/");
        if p.is_dir() {
            read_file_tree(&p, &prefix.join(&name), out);
        } else if let Ok(b) = std::fs::read(&p) {
            out.insert(rel, b);
        }
    }
}

/// Skill folder name to every file in that folder (relative path to bytes), for one skills directory.
fn read_skill_trees(dir: &Path) -> BTreeMap<String, BTreeMap<String, Vec<u8>>> {
    let mut m = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return m;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if !p.is_dir() || !p.join("SKILL.md").is_file() {
            continue;
        }
        let mut files = BTreeMap::new();
        read_file_tree(&p, Path::new(""), &mut files);
        m.insert(name, files);
    }
    m
}

/// Differences between the two copies: a skill in only one, or with different bytes.
fn copy_differences(
    a: &BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    b: &BTreeMap<String, BTreeMap<String, Vec<u8>>>,
) -> Vec<String> {
    let mut out = vec![];
    for (k, v) in a {
        match b.get(k) {
            None => out.push(format!("{k}: only in the first folder")),
            Some(w) if w != v => out.push(format!("{k}: the two copies differ")),
            _ => {}
        }
    }
    for k in b.keys().filter(|k| !a.contains_key(*k)) {
        out.push(format!("{k}: only in the second folder"));
    }
    out
}

fn md(name: &str, desc: &str) -> String {
    format!("---\nname: {name}\ndescription: {desc}\n---\n\n# body\n")
}

fn tempdir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("seq-skills-guard-{tag}-{}", std::process::id()))
}

#[test]
fn every_skill_has_a_name_and_a_short_description() {
    let mut bad = vec![];
    let mut seen = 0;
    for d in DIRS {
        for (name, bytes) in read_skill_headers(&root().join(d)) {
            seen += 1;
            bad.extend(problems(&name, &String::from_utf8_lossy(&bytes)));
        }
    }
    assert!(
        seen >= 2,
        "no first-party skills found under {DIRS:?}: the scan read nothing"
    );
    assert!(bad.is_empty(), "skill headers:\n{}", bad.join("\n"));
}

#[test]
fn the_claude_and_agents_copies_are_identical() {
    let a = read_skill_trees(&root().join(DIRS[0]));
    let b = read_skill_trees(&root().join(DIRS[1]));
    assert!(!a.is_empty(), "no skills under {}", DIRS[0]);
    let diff = copy_differences(&a, &b);
    assert!(diff.is_empty(), "copies differ:\n{}", diff.join("\n"));
}

#[test]
fn the_pstack_release_is_complete_vendored_and_noncolliding() {
    let trees = read_skill_trees(&root().join(DIRS[0]));
    let missing: Vec<_> = pstack_names().filter(|n| !trees.contains_key(*n)).collect();
    assert_eq!(pstack_names().count(), 53);
    assert!(missing.is_empty(), "pstack skills missing: {missing:?}");
    for first_party in [
        "anatomy",
        "cli-management",
        "code-smells",
        "design-slop",
        "gpui-layout",
        "motion-and-states",
        "performance-and-footprint",
        "provider-integration",
        "repeated-red",
        "rust-core-workflow",
        "stageshow",
        "testing-and-verification",
        "ui-parity",
        "ui-polish",
        "usage-and-limits",
        "verify-and-merge",
    ] {
        assert!(
            !vendored(first_party),
            "first-party skill collides: {first_party}"
        );
    }
}

#[test]
fn motion_and_states_has_an_animate_review() {
    let skills = read_skill_headers(&root().join(DIRS[1]));
    let skill = std::str::from_utf8(skills.get("motion-and-states").unwrap()).unwrap();
    let review = skill
        .split_once("Animate review:")
        .expect("animate review section missing")
        .1
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    // The skill moved from the retired webview (CSS tokens, html.still) to the native kit's motion.rs; the
    // phrases follow it, one for one.
    for phrase in [
        "cause for every motion",
        "named durations and curves from motion.rs",
        "returns to its rest pose",
        "reduced motion",
        "Nothing moves at rest",
        "retargets from where it is",
    ] {
        assert!(review.contains(phrase), "animate review missing: {phrase}");
    }
}

#[test]
fn controls_for_the_header_rules() {
    // negative controls: clean forms pass, including a description one character under the limit
    assert!(problems("x", &md("x", "Use when testing.")).is_empty());
    assert!(problems("x", &md("x", &"a".repeat(MAX_DESCRIPTION - 1))).is_empty());
    assert!(problems("x", "---\nname: \"x\"\ndescription: 'quoted'\n---\n").is_empty());
    // positive controls: each mistake is caught, and only that mistake
    assert_eq!(
        problems("x", &md("x", &"a".repeat(MAX_DESCRIPTION))).len(),
        1
    );
    assert_eq!(
        problems("x", "---\ndescription: d\n---\n"),
        vec!["x: no name"]
    );
    assert_eq!(
        problems("x", "---\nname: x\n---\n"),
        vec!["x: no description"]
    );
    assert_eq!(
        problems("x", "---\nname: x\ndescription:\n---\n"),
        vec!["x: no description"]
    );
    assert_eq!(problems("x", &md("y", "d")).len(), 1);
    assert_eq!(
        problems("x", "# no header\n"),
        vec!["x: no frontmatter block"]
    );
    assert_eq!(
        problems("x", "---\nname: x\ndescription: d\n"),
        vec!["x: no frontmatter block"]
    );
}

#[test]
fn controls_for_the_copy_rule() {
    let one = |k: &str, v: &str| {
        let mut files = BTreeMap::new();
        files.insert("SKILL.md".to_string(), v.as_bytes().to_vec());
        (k.to_string(), files)
    };
    let a: BTreeMap<_, _> = [one("s", "same"), one("t", "t")].into();
    let same = a.clone();
    assert!(copy_differences(&a, &same).is_empty());
    let changed: BTreeMap<_, _> = [one("s", "other"), one("t", "t")].into();
    assert_eq!(
        copy_differences(&a, &changed),
        vec!["s: the two copies differ"]
    );
    let missing: BTreeMap<_, _> = [one("s", "same")].into();
    assert_eq!(
        copy_differences(&a, &missing),
        vec!["t: only in the first folder"]
    );
    assert_eq!(
        copy_differences(&missing, &a),
        vec!["t: only in the second folder"]
    );
}

#[test]
fn the_vendored_list_is_exact_names() {
    let tmp = tempdir("exact");
    for n in ["impeccable", "impeccable2"] {
        let d = tmp.join(n);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), "x").unwrap();
    }
    let got: Vec<String> = read_skill_headers(&tmp).into_keys().collect();
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(got, vec!["impeccable2"]);
}

#[test]
fn vendored_skills_skip_header_rules_but_not_the_copy_rule() {
    let tmp = tempdir("vendored-parity");
    let a = tmp.join("a/impeccable");
    let b = tmp.join("b/impeccable");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("SKILL.md"), "not a valid header").unwrap();
    std::fs::write(b.join("SKILL.md"), "not a valid header").unwrap();
    assert!(read_skill_headers(&tmp.join("a")).is_empty());
    let ta = read_skill_trees(&tmp.join("a"));
    let tb_same = read_skill_trees(&tmp.join("b"));
    assert!(copy_differences(&ta, &tb_same).is_empty());
    std::fs::write(b.join("SKILL.md"), "changed").unwrap();
    let tb_changed = read_skill_trees(&tmp.join("b"));
    assert_eq!(
        copy_differences(&ta, &tb_changed),
        vec!["impeccable: the two copies differ"]
    );
    std::fs::remove_dir_all(&tmp).unwrap();
}
