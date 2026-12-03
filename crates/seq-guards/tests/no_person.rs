//! The repository is public: no line names or quotes a real person, cites a private review session (a walk, a
//! numbered review, a shot file), or uses a private project, workspace, machine or path name. Comments and docs state
//! the behaviour and its reason, never who asked; sample people and workspaces carry invented names.
//!
//! "Max" stays where it is a product word: Claude's plan ("Pro or Max", "Max 20x", "Max plan"), a reasoning level
//! ("Max" beside "Low", "High") or part of an identifier (`max_`, `MAX`, `Effort::Max`).
//!
//! Files that still hold such lines are listed in `no_person_baseline.txt` with how many: a count may only fall, and a
//! file leaves the list once it is clean.
use std::path::{Path, PathBuf};

const SKIP_DIRS: [&str; 10] = [
    "node_modules",
    "target",
    "dist",
    ".git",
    ".venv",
    "venv",
    "__pycache__",
    ".lake",
    "vendor",
    "gen",
];
const BINARY: [&str; 22] = [
    "png", "jpg", "jpeg", "gif", "ico", "icns", "webp", "woff", "woff2", "ttf", "otf", "gz", "zip",
    "db", "exe", "dll", "pdf", "mp4", "mov", "wasm", "lock", "bin",
];
const BASELINE: &str = "crates/seq-guards/tests/no_person_baseline.txt";
const SELF: &str = "crates/seq-guards/tests/no_person.rs";

/// FNV-1a hashes of private project, workspace, machine and account names, lowercased: the names themselves never
/// enter the tree. The last one is the control word `zzprivatecontrol`.
const PRIVATE: [u64; 11] = [
    0xf672_6a48_f767_4075,
    0x266b_939a_a429_9c30,
    0xc811_4899_4cb8_576c,
    0x10c6_fdff_ce00_1dd0,
    0x1c3a_efb5_aa58_905b,
    0x314f_190d_2935_7f2f,
    0x61ac_8d41_244b_5e1e,
    0xfa2a_5924_6e4a_dc4c,
    0xef77_4658_7f5d_0611,
    0xcd0d_88d5_eea2_e46a,
    0x1925_b7a8_1a92_c9e1,
];

fn fnv(word: &str) -> u64 {
    word.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The text after a product "Max" that keeps it a product word.
const AFTER_OK: [&str; 9] = [
    " plan",
    " Plan",
    " Subscription",
    " subscription",
    "-Age",
    " tier",
    " effort",
    "\".to_string()",
    " parallel",
];
/// The text before it.
const BEFORE_OK: [&str; 12] = [
    "Claude ",
    "Devin ",
    "Codex ",
    "SWE ",
    "upgrade to ",
    "Pro or ",
    "Pro/",
    "Pro, ",
    "Pro and ",
    "::",
    "Connected: ",
    "Extra, ",
];
/// A quoted "Max" is a plan or a level when its line says so.
const QUOTED_OK: [&str; 13] = [
    "plan",
    ".account",
    "\"max\") =>",
    "subscriptiontype",
    "signin::",
    "\"claude\"",
    "\"high\"",
    "\"extra\"",
    "=> \"max\"",
    "\"max\": \"max\"",
    "effort",
    "chatgpt",
    "state()",
];

/// Whether `line` holds "Max" as a person: the word, not inside an identifier and not one of the product uses.
fn max_person(line: &str) -> bool {
    let b = line.as_bytes();
    let lower = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = line[from..].find("Max").map(|i| i + from) {
        from = at + 3;
        let end = at + 3;
        if (at > 0 && word_char(b[at - 1])) || (end < b.len() && word_char(b[end])) {
            continue;
        }
        let after = &line[end..];
        let before = &line[..at];
        if after.starts_with(' ') && after[1..].starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if AFTER_OK.iter().any(|a| after.starts_with(a))
            || BEFORE_OK.iter().any(|p| before.ends_with(p))
        {
            continue;
        }
        let quoted = (before.ends_with('"') && after.starts_with('"'))
            || (before.ends_with('\'') && after.starts_with('\''));
        if quoted && QUOTED_OK.iter().any(|c| lower.contains(c)) {
            continue;
        }
        return true;
    }
    false
}

/// Whether `lower` (a lowercased line) cites a walk: "walk r4", "walk 1127", "walkr2_", "Nov 26 walk",
/// "a person's walk",
/// "walk round 2".
fn walk_ref(lower: &str) -> bool {
    let b = lower.as_bytes();
    let mut from = 0;
    while let Some(at) = lower[from..].find("walk").map(|i| i + from) {
        from = at + 4;
        if at > 0 && b[at - 1].is_ascii_alphabetic() {
            continue;
        }
        let mut rest = &lower[at + 4..];
        if rest.starts_with("s ") {
            rest = &rest[1..];
        }
        let rest = rest.strip_prefix([' ', '-', '_']).unwrap_or(rest);
        let digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        if digit(rest) || (rest.starts_with('r') && digit(&rest[1..])) || rest.starts_with("round ")
        {
            return true;
        }
        if ["nov ", "dec ", "oct "].iter().any(|m| rest.starts_with(m)) {
            return true;
        }
        let before = lower[..at].trim_end_matches(' ');
        if before.ends_with("'s") || before.ends_with(|c: char| c.is_ascii_digit()) {
            return true;
        }
    }
    false
}

/// Whether `lower` cites a shot file ("21.png", "07b.png", "shots/06") or a numbered review ("Review 14").
fn shot_or_review(lower: &str) -> bool {
    let b = lower.as_bytes();
    let mut from = 0;
    while let Some(at) = lower[from..].find(".png").map(|i| i + from) {
        from = at + 4;
        let mut s = at;
        if s > 0 && b[s - 1].is_ascii_lowercase() {
            s -= 1;
        }
        let digits = lower[..s]
            .bytes()
            .rev()
            .take_while(u8::is_ascii_digit)
            .count();
        let start = s - digits;
        // A name of its own ("icon-192.png", "web-102.png", "shots/core-1.png") is not a cited shot.
        let lead = |c: u8| word_char(c) || b"-/.".contains(&c);
        // A file named in words ("Screen Shot 1.png", "hero 2.png") is sample data.
        let named = lower[..start]
            .strip_suffix(' ')
            .is_some_and(|w| w.ends_with(|c: char| c.is_ascii_alphabetic()));
        // A scene's own render ("102.png") has three digits; a cited shot has one or two.
        if (1..=2).contains(&digits) && (start == 0 || !lead(b[start - 1])) && !named {
            return true;
        }
    }
    for (at, _) in lower.match_indices("shots/") {
        let rest = &lower[at + 6..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let tail = &rest[digits..];
        if (1..=3).contains(&digits)
            && (tail.is_empty()
                || tail.starts_with([' ', ')', ',', ';'])
                || tail.starts_with(".png"))
        {
            return true;
        }
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("review ").map(|i| i + from) {
        from = at + 7;
        let rest = &lower[at + 7..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        // "in review 3 h" is a time, not a numbered review.
        let unit = rest[digits..].trim_start_matches(' ');
        let time = ["h", "min", "s", "d", "m"].iter().any(|u| {
            unit.strip_prefix(u)
                .is_some_and(|t| !t.starts_with(|c: char| c.is_ascii_alphanumeric()))
        });
        if (at == 0 || !word_char(b[at - 1])) && digits > 0 && !time {
            return true;
        }
    }
    false
}

/// Whether `lower` holds a private name, a handle on the person's name (`@max`, `max@`), or a word from [`PRIVATE`].
fn private_name(lower: &str) -> bool {
    let b = lower.as_bytes();
    for (i, _) in lower.match_indices("max") {
        let end = i + 3;
        let handle = i > 0 && b[i - 1] == b'@' && (end == b.len() || !word_char(b[end]));
        let mail = (i == 0 || !word_char(b[i - 1])) && b.get(end) == Some(&b'@');
        if handle || mail {
            return true;
        }
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .any(|w| PRIVATE.contains(&fnv(w)))
}

/// Whether `lower` cites a private note or a pull request's review: a lane path (`~/dev/lanes/..`, `C:/dev/lanes`,
/// `review-tests/`), "PR 1247's review", "review of PR 1259", "review of #1188".
fn private_ref(lower: &str) -> bool {
    if ["dev/lanes", r"dev\lanes", "review-tests/"]
        .iter()
        .any(|p| lower.contains(p))
    {
        return true;
    }
    let num = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    for (at, _) in lower.match_indices("review of ") {
        let rest = &lower[at + 10..];
        let rest = rest.strip_prefix("pr ").or_else(|| rest.strip_prefix('#'));
        if rest.is_some_and(num) {
            return true;
        }
    }
    for (at, _) in lower.match_indices("'s review") {
        let digits = lower[..at]
            .bytes()
            .rev()
            .take_while(u8::is_ascii_digit)
            .count();
        let before = lower[..at - digits].trim_end_matches(' ');
        if digits > 0 && (before.ends_with("pr") || before.ends_with('#')) {
            return true;
        }
    }
    false
}

fn flagged(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    max_person(line)
        || walk_ref(&lower)
        || shot_or_review(&lower)
        || private_name(&lower)
        || private_ref(&lower)
}

/// How many lines of `text` are flagged, and which (1-based).
fn hits(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| flagged(l))
        .map(|(i, _)| i + 1)
        .collect()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        // A worktree's `.git` is a file naming the main checkout's path, which is the machine's, not the tree's.
        // A link may lead out of the tree (a checkout's `.venv-dev`); what it names inside the tree is read there.
        if name == ".git" || e.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        if p.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) && !p.join("pyvenv.cfg").exists() {
                files(&p, out);
            }
        } else if !p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| BINARY.contains(&x.to_ascii_lowercase().as_str()))
        {
            out.push(p);
        }
    }
}

fn rel(p: &Path) -> String {
    p.strip_prefix(root())
        .unwrap()
        .display()
        .to_string()
        .replace('\\', "/")
}

#[test]
fn no_person_walk_shot_or_private_name_in_the_tree() {
    let baseline = std::fs::read_to_string(root().join(BASELINE)).unwrap_or_default();
    let owed: Vec<(String, usize)> = baseline
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (p, n) = l.rsplit_once(' ').expect("baseline line: <path> <count>");
            (p.trim().to_string(), n.parse().expect("baseline count"))
        })
        .collect();
    let mut all = vec![];
    files(&root(), &mut all);
    assert!(
        all.len() > 1000,
        "only {} files read: is the root right?",
        all.len()
    );
    let (mut new, mut stale) = (vec![], vec![]);
    let mut seen = vec![];
    for f in &all {
        let path = rel(f);
        if path == BASELINE || path == SELF {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let found = hits(&text);
        match owed.iter().find(|(p, _)| *p == path) {
            Some((_, n)) => {
                seen.push(path.clone());
                if found.is_empty() {
                    stale.push(format!("{path}: clean now, take it off the baseline"));
                } else if found.len() > *n {
                    new.push(format!(
                        "{path}: {} lines, the baseline allows {n}: {found:?}",
                        found.len()
                    ));
                }
            }
            None => new.extend(found.iter().map(|l| format!("{path}:{l}"))),
        }
    }
    for (p, _) in &owed {
        if !seen.contains(p) {
            stale.push(format!("{p}: gone, take it off the baseline"));
        }
    }
    assert!(
        new.is_empty() && stale.is_empty(),
        "A line names a person, cites a walk, a review or a shot file, or uses a private name. State the behaviour and \
         its reason; sample people get invented names (Ana Ruiz, Bo Chen).\n{}\n\nbaseline:\n{}",
        new.join("\n"),
        stale.join("\n")
    );
}

#[test]
fn the_person_scan_catches_planted_lines_and_passes_product_words() {
    // Built from parts so this file does not carry what it plants.
    let m = ["M", "ax"].concat();
    let caught = [
        format!("/// {m}, Nov 30: \"Coding tasks should be routed to the coding agent\""),
        format!("// Full access is full access ({m}'s walk, Nov 22): the box asks once."),
        format!("/// Review 10 ({m}, Nov 20 2026: the card is too tall)"),
        format!("/// Walk r4, 33 ({m}: \"the row is tight\")"),
        "/// the stray backtick is not drawn (21.png)".to_string(),
        "/// beside the pane (owner, walk r6: \"make it smaller\")".to_string(),
        "/// a person's line with a link (shots/06, 07b.png)".to_string(),
        "// Review 14 sweep: the status in plain words".to_string(),
        "mod walkr2_b_tests;".to_string(),
        "/// Nov 26 walk: the Ask box is too narrow".to_string(),
        format!("s.add_chat_member(\"g1\", &ChatMember::person(\"me\", \"{m}\"))"),
        format!("let home = machine(hub, 1, \"{m}\");"),
        format!("{m} and Tom each bring a Pilot"),
        format!("assert_eq!(s.asker_of(t).unwrap().as_deref(), Some(\"{m}\"));"),
        format!("\"identity\": \"{}@example.com\"", m.to_lowercase()),
        format!("a mention of @{}:researcher", m.to_lowercase()),
        "the zzPrivateControl workspace".to_string(),
        "/// memory every turn (`~/dev/lanes/token-budget.md`).".to_string(),
        r"// notes in C:/dev/lanes/x and C:\dev\lanes\y".to_string(),
        "/// PR 1247's review tests (approval lens)".to_string(),
        "// Review of PR 1259 (adopted), written from the plan".to_string(),
        "/// Review of #1188: the table follows the server".to_string(),
    ];
    for line in &caught {
        assert!(flagged(line), "positive control missed: {line}");
    }
    let fine = [
        format!("Claude's plan, Pro or {m}"),
        format!("Some(\"{m} 20x\".into())"),
        format!("assert_eq!(row.plan.as_deref(), Some(\"{m}\"));"),
        format!("pub const EFFORTS: [&str; 4] = [\"Low\", \"Medium\", \"High\", \"{m}\"];"),
        format!("\"max\" => \"{m}\","),
        format!("Some(\"max\") => Some(\"{m}\".into()),"),
        format!("ready(\"{m} plan\")"),
        format!("Some(\"Claude {m} Subscription\")"),
        format!("Set-Cookie: who=signed-in; {m}-Age=3600"),
        format!("Effort::{m} => 4,"),
        format!("let max_tokens = MAX_TOKENS.{}(1);", "max"),
        "/// Limit reached, /upgrade to Max".to_string(),
        "fn walk(dir: &Path, out: &mut Vec<PathBuf>)".to_string(),
        "// The walk stops after this many entries.".to_string(),
        "--shot light.png and dark.png".to_string(),
        "`web/icon-192.png`, spike/shots/web-102.png and shots/core-*.txt".to_string(),
        "tmp-shots/".to_string(),
        "Image::save(d / \"102.png\") and (102.png, 102-win-dark.png)".to_string(),
        "share(\"Screen Shot 1.png\", \"image/png\")".to_string(),
        "assert!(!folder.join(\"hero 3.png\").exists());".to_string(),
        format!("line(\"a-parallel\", \"{m} parallel runs\")"),
        format!("acp(\"Devin {m}\", \"Devin\")"),
        format!("\"maxplan\" | \"max5\" => \"{m}\".to_string(),"),
        "a code review of the diff; review it first".to_string(),
        "let reviewed = 3;".to_string(),
        "PR 1247 adds a review step; the lanes of the road".to_string(),
        "\"In review 3 h, past 1 h 30 min\"".to_string(),
        "user@example.com".to_string(),
        "Ana Ruiz and Bo Chen each bring a Pilot to Studio".to_string(),
        "max(1, 2) and maxima".to_string(),
    ];
    for line in &fine {
        assert!(!flagged(line), "negative control flagged: {line}");
    }
    assert_eq!(hits("ok\nok\n// Walk r6: x\n"), [3]);
}

#[test]
fn the_private_word_hashes_are_fnv_1a() {
    // The reference vectors of 64-bit FNV-1a, then the control word, which must be in the set.
    assert_eq!(fnv(""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv("foobar"), 0x8594_4171_f739_67e8);
    assert!(PRIVATE.contains(&fnv("zzprivatecontrol")));
}

#[test]
fn the_tree_walk_skips_a_virtual_environment_and_links_out_of_the_tree() {
    let base = std::env::temp_dir().join(format!("guard-walk-{}", std::process::id()));
    let (tree, outside) = (base.join("tree"), base.join("outside"));
    let _ = std::fs::remove_dir_all(&base);
    let plant = "the zzPrivateControl workspace\n";
    for dir in [
        tree.join("src"),
        tree.join(".venv-dev/lib"),
        outside.clone(),
    ] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(tree.join("src/a.rs"), plant).unwrap();
    std::fs::write(tree.join(".venv-dev/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    std::fs::write(tree.join(".venv-dev/lib/b.py"), plant).unwrap();
    std::fs::write(outside.join("c.py"), plant).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, tree.join(".venv-link")).unwrap();
    let mut all = vec![];
    files(&tree, &mut all);
    let found: Vec<String> = all
        .iter()
        .filter(|f| !hits(&std::fs::read_to_string(f).unwrap()).is_empty())
        .map(|f| {
            f.strip_prefix(&tree)
                .unwrap()
                .display()
                .to_string()
                .replace('\\', "/")
        })
        .collect();
    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(found, ["src/a.rs"]);
}
