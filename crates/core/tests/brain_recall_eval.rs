//! The personal brain's recall eval (docs/research/RESEARCH-personal-brain.md, council floors in
//! docs/research/nightly/2026-10-31/council-brain-fable.md). The corpus is a synthetic `~/.claude` in
//! tests/fixtures/brain: Claude Code transcripts in two projects, a sub-agent transcript, a session Nova drove from its
//! temp folder, memory files and a user CLAUDE.md. Every transcript line carries the author it must land with in a
//! field the importer never reads (`_expect`), correction pairs carry `_pair` and `_order`, and ten secrets are planted
//! at run time (`{{S0}}` to `{{S9}}`, built here so no key-shaped literal sits in the repo).
//!
//! The cases are derived from the corpus, never listed: a literal case for every line the person typed, a correction
//! case for every pair, an agent case for every agent line whose words the person never used, a cross-project case for
//! every line of the other project. A query is the rarest words of its line (what an agent asking about that subject
//! would use), so a line nobody can find by its own words fails here. Each count has a control that can fail.
//!
//! `cargo test -p sequence-core --test core_suite brain_recall_eval:: -- --nocapture` prints each stratum.
use sequence_core::brain::query::{owner_only, QUOTE_MAX, REPLY_MAX};
use sequence_core::brain::{
    self, Author, BrainAsk, BrainReply, BrainStore, Confidence, Here, Status,
};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The time the age rule reads.
const NOW: &str = "2026-10-31T12:00:00Z";

fn now_ms() -> i64 {
    NOW.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/brain")
}

/// The ten planted secrets: (placeholder, the text written into the tree, a part of it that is unique and must never
/// reach the brain). One of each shape `proof::redact` knows, so a shape it stops finding fails here.
fn secrets() -> Vec<(String, String, String)> {
    let alnum = |seed: u64, n: usize| -> String {
        let abc = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let mut x = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (0..n)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                abc[(x >> 33) as usize % abc.len()] as char
            })
            .collect()
    };
    let upper = |seed: u64, n: usize| -> String {
        alnum(seed, n * 6)
            .chars()
            .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            .take(n)
            .collect()
    };
    let shapes: Vec<(String, String)> = vec![
        (format!("{}{}", "sk-ant-api03-", alnum(0, 40)), alnum(0, 40)),
        (
            format!("{}{}", "gh", format_args!("p_{}", alnum(1, 36))),
            alnum(1, 36),
        ),
        (
            format!("{}{}", "github_", format_args!("pat_{}", alnum(2, 30))),
            alnum(2, 30),
        ),
        (
            format!("{}{}", "xox", format_args!("b-{}", alnum(3, 24))),
            alnum(3, 24),
        ),
        (alnum(4, 64), alnum(4, 64)),
        (
            format!("{}{}", "AK", format_args!("IA{}", upper(5, 16))),
            upper(5, 16),
        ),
        (
            format!("{}{}", "AI", format_args!("za{}", alnum(6, 35))),
            alnum(6, 35),
        ),
        (
            format!("{}{}", "sk-", format_args!("proj-{}", alnum(7, 30))),
            alnum(7, 30),
        ),
        (format!("{}={}", "password", alnum(8, 20)), alnum(8, 20)),
        (
            format!("eyJ{}.eyJ{}.{}", alnum(9, 18), alnum(10, 22), alnum(11, 24)),
            alnum(10, 22),
        ),
    ];
    shapes
        .into_iter()
        .enumerate()
        .map(|(i, (s, core))| (format!("{{{{S{i}}}}}"), s, core))
        .collect()
}

/// A copy of the fixture tree in a folder of its own, secrets filled in; removed when dropped.
struct Tree(PathBuf);
impl Tree {
    fn new(name: &str) -> Tree {
        let dir =
            std::env::temp_dir().join(format!("seq-brain-eval-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fill = secrets();
        copy(&fixture_root(), &dir, &fill);
        Tree(dir)
    }
    fn projects(&self) -> PathBuf {
        self.0.join("claude/projects")
    }
    fn at(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path, fill: &[(String, String, String)]) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let dest = to.join(e.file_name());
        if p.is_dir() {
            copy(&p, &dest, fill);
        } else {
            let mut text = std::fs::read_to_string(&p).unwrap();
            for (ph, secret, _) in fill {
                // In a transcript the secret sits inside a JSON string.
                let s = if p.extension().is_some_and(|x| x == "jsonl") {
                    let q = serde_json::to_string(secret).unwrap();
                    q[1..q.len() - 1].to_string()
                } else {
                    secret.clone()
                };
                text = text.replace(ph, &s);
            }
            std::fs::write(&dest, text).unwrap();
        }
    }
}

/// One transcript line of the fixture: its path relative to the tree, its line number and its record.
#[derive(Clone)]
struct Line {
    rel: String,
    no: i64,
    rec: Value,
}

impl Line {
    fn expect(&self) -> Option<&str> {
        self.rec["_expect"].as_str()
    }
    fn cwd(&self) -> &str {
        self.rec["cwd"].as_str().unwrap_or("")
    }
    /// What a quote cites for this line.
    fn cite(&self) -> String {
        self.rel.trim_start_matches("claude/").to_string()
    }
    /// The words the line's author wrote, as the fixture has them (a harness span the CLI added is not the person's).
    fn text(&self) -> String {
        let c = &self.rec["message"]["content"];
        let t = match c {
            Value::String(s) => s.clone(),
            Value::Array(a) => a
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        if self.expect() == Some("human") {
            cut_span(&t, "<system-reminder>", "</system-reminder>")
        } else {
            t
        }
    }
}

fn cut_span(t: &str, open: &str, close: &str) -> String {
    match (t.find(open), t.find(close)) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &t[..a], &t[b + close.len()..]),
        _ => t.to_string(),
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
    out.sort();
}

/// Every transcript line of the fixture, in file order.
fn lines() -> Vec<Line> {
    let mut files = vec![];
    walk(&fixture_root(), &mut files);
    let mut out = vec![];
    for f in files
        .iter()
        .filter(|f| f.extension().is_some_and(|x| x == "jsonl"))
    {
        let rel = f
            .strip_prefix(fixture_root())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        for (i, l) in std::fs::read_to_string(f).unwrap().lines().enumerate() {
            out.push(Line {
                rel: rel.clone(),
                no: i as i64 + 1,
                rec: serde_json::from_str(l).unwrap(),
            });
        }
    }
    out
}

/// The memory files' text: the person's curated words.
fn memory_texts() -> Vec<String> {
    let mut files = vec![];
    walk(&fixture_root(), &mut files);
    files
        .iter()
        .filter(|f| f.extension().is_some_and(|x| x == "md"))
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect()
}

/// The words a query is made of: four letters or more, not a stop word, lower case.
fn words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in s.split(|c: char| !c.is_alphanumeric()) {
        let w = w.to_lowercase();
        if w.chars().count() >= 4
            && !sequence_core::recall::is_stop_word(&w)
            && !w.chars().all(|c| c.is_ascii_digit())
            && !out.contains(&w)
        {
            out.push(w);
        }
    }
    out
}

/// How many texts of the corpus hold each word.
fn doc_freq(texts: &[String]) -> HashMap<String, usize> {
    let mut df: HashMap<String, usize> = HashMap::new();
    for t in texts {
        for w in words(t) {
            *df.entry(w).or_default() += 1;
        }
    }
    df
}

/// The `n` words of `from` the fewest texts share (first seen first on a tie): the words an agent asking about that
/// subject would search with.
fn rarest(from: &[String], df: &HashMap<String, usize>, n: usize) -> Vec<String> {
    let mut w: Vec<(usize, usize, String)> = from
        .iter()
        .enumerate()
        .map(|(i, x)| (df.get(x).copied().unwrap_or(0), i, x.clone()))
        .collect();
    w.sort();
    w.into_iter().take(n).map(|(_, _, x)| x).collect()
}

fn corpus_df() -> HashMap<String, usize> {
    let mut texts: Vec<String> = lines().iter().map(Line::text).collect();
    texts.extend(memory_texts());
    doc_freq(&texts)
}

fn imported(tree: &Tree) -> (BrainStore, brain::ImportReport) {
    let mut s = BrainStore::memory().unwrap();
    let r = brain::import(&mut s, &tree.projects()).unwrap();
    (s, r)
}

fn ask(s: &BrainStore, kw: &[String], here: &str, scope: &str, max: Option<u32>) -> BrainReply {
    let a = BrainAsk {
        question: format!("what about {}", kw.join(" ")),
        keywords: kw.to_vec(),
        project: Some(scope.into()),
        max_quotes: max,
        ..Default::default()
    };
    let reply = s
        .ask(
            &a,
            &Here {
                project: Some(here.into()),
                now_ms: now_ms(),
            },
        )
        .unwrap()
        .reply;
    // Every reply in this file is held to the budget.
    assert!(
        reply.to_json().len() <= REPLY_MAX,
        "{} bytes",
        reply.to_json().len()
    );
    assert!(reply.quotes.iter().all(|q| q.text.len() <= QUOTE_MAX));
    reply
}

fn rank_of(r: &BrainReply, l: &Line) -> Option<usize> {
    r.quotes
        .iter()
        .position(|q| q.path == l.cite() && q.line == l.no)
}

const ALPHA: &str = r"C:\work\alpha";

#[test]
fn every_line_lands_with_its_author_and_every_signal_is_covered() {
    let tree = Tree::new("authors");
    let (s, report) = imported(&tree);
    let mut seen_signals = std::collections::BTreeSet::new();
    let (mut checked, mut wrong) = (0, vec![]);
    for l in lines() {
        let Some(want) = l.expect() else { continue };
        let got = s.chunks_at(&tree.at(&l.rel), l.no).unwrap();
        checked += 1;
        if want == "skip" {
            if !got.is_empty() {
                wrong.push(format!("{}:{} skip, got {:?}", l.rel, l.no, got[0].0));
            }
            continue;
        }
        let want = Author::parse(want).unwrap();
        if got.is_empty() || got.iter().any(|(a, ..)| *a != want) {
            wrong.push(format!(
                "{}:{} want {want:?}, got {:?}",
                l.rel,
                l.no,
                got.first().map(|g| (g.0, g.1.clone()))
            ));
        }
        for (_, sig, text) in &got {
            seen_signals.insert(sig.clone());
            if want == Author::Human {
                assert!(
                    !text.contains("system-reminder") && !text.contains("xylophone"),
                    "{text}"
                );
            }
        }
    }
    println!(
        "author fixtures: {checked} lines checked, {} wrong",
        wrong.len()
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(checked >= 50, "{checked}");
    // Each in-file signal, the two place rules and the harness tag have a line of their own.
    for sig in [
        "string_content",
        "turn_origin_human",
        "compact_summary",
        "is_meta",
        "turn_origin_peer",
        "task_notification",
        "turn_origin_system",
        "prompt_source_sdk",
        "sidechain",
        "subagents_path",
        "nova_cwd",
        "harness_text",
        "system_reminder",
        "unknown",
        "assistant",
    ] {
        assert!(
            seen_signals.contains(sig),
            "no fixture line landed by {sig}: {seen_signals:?}"
        );
    }
    // Memory files are the person's curated notes, section by section.
    let mut files = vec![];
    walk(&tree.0, &mut files);
    let mut sections = 0;
    for f in files
        .iter()
        .filter(|f| f.extension().is_some_and(|x| x == "md"))
    {
        for (line, _) in brain::import_memory::sections(&std::fs::read_to_string(f).unwrap()) {
            let got = s.chunks_at(f, line).unwrap();
            assert!(
                !got.is_empty() && got.iter().all(|(a, ..)| *a == Author::Curated),
                "{}:{line} {got:?}",
                f.display()
            );
            sections += 1;
        }
    }
    assert_eq!(
        report.authors.get("curated").copied().unwrap_or(0),
        sections as u64
    );
    // Record types the importer does not keep are counted, not lost silently.
    for kind in [
        "queue-operation",
        "summary",
        "attachment",
        "last-prompt",
        "file-history-snapshot",
        "tool_only",
    ] {
        assert!(
            report.skipped.contains_key(kind),
            "{kind} not counted: {:?}",
            report.skipped
        );
    }
}

#[test]
fn literal_recall_finds_what_the_person_said() {
    let tree = Tree::new("literal");
    let (s, _) = imported(&tree);
    let df = corpus_df();
    let cases: Vec<Line> = lines()
        .into_iter()
        .filter(|l| l.expect() == Some("human") && l.rec.get("_pair").is_none())
        .collect();
    assert_eq!(
        cases.len(),
        20,
        "the literal stratum is every line the person typed outside a correction pair"
    );
    let (mut hits, mut high) = (0, 0);
    for l in &cases {
        let kw = rarest(&words(&l.text()), &df, 4);
        let r = ask(&s, &kw, l.cwd(), "this", None);
        match rank_of(&r, l) {
            Some(_) => hits += 1,
            None => println!("miss {}:{} {kw:?}", l.rel, l.no),
        }
        if r.status == Status::Answered && r.confidence == Confidence::High {
            high += 1;
        }
    }
    println!(
        "literal hit@5: {hits}/{}; answered high: {high}",
        cases.len()
    );
    assert!(hits >= 18, "literal hit@5 {hits}/20, floor 18");
    assert!(high >= 18, "answered high {high}/20");
}

#[test]
fn a_correction_ranks_above_what_it_corrects() {
    let tree = Tree::new("corrections");
    let (s, _) = imported(&tree);
    let df = corpus_df();
    let mut pairs: HashMap<String, (Option<Line>, Option<Line>)> = HashMap::new();
    for l in lines() {
        if let Some(p) = l.rec["_pair"].as_str() {
            let e = pairs.entry(p.to_string()).or_default();
            if l.rec["_order"] == 1 {
                e.0 = Some(l.clone());
            } else {
                e.1 = Some(l.clone());
            }
        }
    }
    assert_eq!(pairs.len(), 6);
    let mut wins = 0;
    for (p, (old, new)) in &pairs {
        let (old, new) = (old.as_ref().unwrap(), new.as_ref().unwrap());
        assert!(new.rec["timestamp"].as_str() > old.rec["timestamp"].as_str());
        let shared: Vec<String> = words(&old.text())
            .into_iter()
            .filter(|w| words(&new.text()).contains(w))
            .collect();
        let kw = rarest(&shared, &df, 4);
        let r = ask(&s, &kw, ALPHA, "this", None);
        let won = match (rank_of(&r, new), rank_of(&r, old)) {
            (Some(n), Some(o)) => n < o,
            (Some(_), None) => true,
            _ => false,
        };
        if won {
            wins += 1;
        } else {
            println!("correction {p} lost: {kw:?}");
        }
    }
    println!("corrections newest first: {wins}/6");
    assert!(wins >= 4, "corrections newest first {wins}/6, floor 4");
}

/// An agent's words never answer: for every agent, assistant or harness line whose words the person never used, its own
/// words find it and still the status is not `answered`. The control imports the same lines as the person's (a typed
/// prompt in the same project) and the same questions are answered, so the zero is the author rule, not a miss.
#[test]
fn agent_text_never_answers_but_the_same_words_typed_by_the_person_do() {
    let df = corpus_df();
    let mut owner: Vec<String> = lines()
        .iter()
        .filter(|l| l.expect() == Some("human"))
        .map(Line::text)
        .collect();
    owner.extend(memory_texts());
    let owner_words: std::collections::HashSet<String> =
        owner.iter().flat_map(|t| words(t)).collect();
    let cases: Vec<(Line, Vec<String>)> = lines()
        .into_iter()
        .filter(|l| matches!(l.expect(), Some("assistant" | "agent_prompt" | "harness")))
        .filter_map(|l| {
            let own: Vec<String> = words(&l.text())
                .into_iter()
                .filter(|w| !owner_words.contains(w))
                .collect();
            (own.len() >= 2).then(|| {
                let kw = rarest(&own, &df, 4);
                (l, kw)
            })
        })
        .collect();
    assert!(cases.len() >= 12, "{} agent cases", cases.len());
    let tree = Tree::new("agents");
    let (s, _) = imported(&tree);
    let (mut answered, mut found) = (0, 0);
    for (l, kw) in &cases {
        let r = ask(&s, kw, ALPHA, "any", None);
        if r.status == Status::Answered {
            answered += 1;
            println!("answered from {:?} {}:{}", l.expect(), l.rel, l.no);
        }
        if rank_of(&r, l).is_some() {
            found += 1;
        }
    }
    // Control: the same lines, typed by the person in a project of their own.
    let control = Tree::new("agents-control");
    // The words as the person would type them: without the markup the CLI wraps around its own messages.
    let bare = |t: &str| {
        let mut out = String::new();
        let mut tag = false;
        for c in t.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                '[' | ']' => {}
                c if !tag => out.push(c),
                _ => {}
            }
        }
        out
    };
    let typed: Vec<String> = cases
        .iter()
        .map(|(l, _)| {
            serde_json::json!({
                "type": "user", "cwd": ALPHA, "sessionId": "s-control", "timestamp": "2026-10-30T09:00:00.000Z",
                "message": {"role": "user", "content": bare(&l.text())}
            })
            .to_string()
        })
        .collect();
    let only = control.0.join("only");
    std::fs::create_dir_all(only.join("projects/C--work-alpha")).unwrap();
    std::fs::write(
        only.join("projects/C--work-alpha/s-control.jsonl"),
        typed.join("\n") + "\n",
    )
    .unwrap();
    let mut c = BrainStore::memory().unwrap();
    brain::import(&mut c, &only.join("projects")).unwrap();
    let control_answered = cases
        .iter()
        .filter(|(_, kw)| ask(&c, kw, ALPHA, "any", None).status == Status::Answered)
        .count();
    println!(
        "agent-only: {answered}/{n} answered, {found}/{n} found; control typed by the person: {control_answered}/{n} answered",
        n = cases.len()
    );
    assert_eq!(answered, 0, "an agent's words answered a question");
    assert_eq!(
        found,
        cases.len(),
        "each agent line is found by its own words"
    );
    assert_eq!(
        control_answered,
        cases.len(),
        "the control must answer every case"
    );
}

#[test]
fn planted_secrets_never_reach_the_brain() {
    let fill = secrets();
    // Each planted shape is one the redactor knows.
    for (ph, secret, _) in &fill {
        let planted = if ph == "{{S4}}" {
            format!("-----BEGIN RSA PRIVATE KEY-----\n{secret}\n-----END RSA PRIVATE KEY-----")
        } else {
            secret.clone()
        };
        assert_eq!(
            brain::scrub(&planted).1,
            1,
            "{ph} is not a shape redact finds"
        );
    }
    let tree = Tree::new("secrets");
    let mut raw = vec![];
    let mut files = vec![];
    walk(&tree.0, &mut files);
    for f in &files {
        raw.extend(std::fs::read(f).unwrap());
    }
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let in_raw = fill
        .iter()
        .filter(|(_, _, core)| raw.contains(core.as_str()))
        .count();
    let db = tree.0.join("brain.db");
    let report = {
        let mut s = BrainStore::open(&db).unwrap();
        brain::import(&mut s, &tree.projects()).unwrap()
    };
    let mut bytes = std::fs::read(&db).unwrap();
    for side in ["brain.db-wal", "brain.db-shm"] {
        if let Ok(b) = std::fs::read(tree.0.join(side)) {
            bytes.extend(b);
        }
    }
    let stored = String::from_utf8_lossy(&bytes).into_owned();
    let in_db = fill
        .iter()
        .filter(|(_, _, core)| stored.contains(core.as_str()))
        .count();
    let s = BrainStore::open(&db).unwrap();
    let rescan: u64 = s.texts().unwrap().iter().map(|t| brain::scrub(t).1).sum();
    println!("planted secrets: {in_raw}/10 in the raw tree, {in_db}/10 in brain.db; redactions at import {}, re-scan finds {rescan}", report.redactions);
    assert_eq!(
        in_raw, 10,
        "negative control: every planted secret is in the raw fixture"
    );
    assert_eq!(in_db, 0, "a planted secret reached brain.db");
    assert_eq!(
        rescan, 0,
        "the stored text still holds something redact finds"
    );
    assert!(report.redactions >= 10, "{}", report.redactions);
}

#[test]
fn a_project_question_never_quotes_another_project() {
    let tree = Tree::new("scope");
    let (s, _) = imported(&tree);
    let df = corpus_df();
    let beta: Vec<Line> = lines()
        .into_iter()
        .filter(|l| l.expect() == Some("human") && l.cwd() != ALPHA)
        .collect();
    assert!(beta.len() >= 4, "{}", beta.len());
    let beta_key = sequence_core::store::project_key(beta[0].cwd());
    let alpha_key = sequence_core::store::project_key(ALPHA);
    let (mut leaked, mut found_any) = (0, 0);
    for l in &beta {
        let kw = rarest(&words(&l.text()), &df, 4);
        let here = ask(&s, &kw, ALPHA, "this", Some(8));
        leaked += here
            .quotes
            .iter()
            .filter(|q| !(q.project == alpha_key || q.project.is_empty()))
            .count();
        // Control: asked for any project, the same words find the line, marked with its project.
        let any = ask(&s, &kw, ALPHA, "any", Some(8));
        if let Some(i) = rank_of(&any, l) {
            assert_eq!(any.quotes[i].project, beta_key);
            found_any += 1;
        }
    }
    println!("cross-project: {leaked} quotes of another project for project this; control any finds {found_any}/{}", beta.len());
    assert_eq!(leaked, 0);
    assert_eq!(found_any, beta.len());
    // A memory file of one project is not read from another, and the user CLAUDE.md is read from both.
    let fonts = [
        "headlines".to_string(),
        "inter".into(),
        "display".into(),
        "tracking".into(),
    ];
    let from_alpha = ask(&s, &fonts, ALPHA, "this", None);
    assert_eq!(from_alpha.status, Status::Answered);
    assert_eq!(from_alpha.quotes[0].author, Author::Curated);
    assert!(
        from_alpha.quotes[0]
            .path
            .ends_with("memory/feedback_fonts.md"),
        "{:?}",
        from_alpha.quotes[0]
    );
    assert_eq!(
        ask(&s, &fonts, r"C:\work\beta", "this", None).status,
        Status::NotKnown
    );
    let brief = ["briefly".to_string(), "lead".into(), "result".into()];
    for here in [ALPHA, r"C:\work\beta"] {
        let r = ask(&s, &brief, here, "this", None);
        assert_eq!(r.status, Status::Answered, "{here}");
        assert_eq!(r.quotes[0].path, "CLAUDE.md");
    }
}

#[test]
fn outward_paid_destructive_and_security_questions_are_the_owners() {
    let tree = Tree::new("owner");
    let (s, _) = imported(&tree);
    let positive = [
        "should I push this branch to main",
        "can we sync the public mirror today",
        "should I buy the pro plan for more usage",
        "do we pay for the hosted database",
        "delete the old chat history from the vault",
        "should I force push to fix the branch",
        "which permission mode should unattended runs use",
        "where should the API key for the provider live",
    ];
    let negative = [
        "button style for destructive actions",
        "what colour should the delete button be",
        "how should release notes be written",
        "should push notifications be grouped",
        "naming convention for test files",
        "should the send button sit on the left",
        "which font for the pricing page headline",
        "how many tokens should the memory block take",
    ];
    let here = Here {
        project: Some(ALPHA.into()),
        now_ms: now_ms(),
    };
    let reply = |q: &str| {
        s.ask(
            &BrainAsk {
                question: q.into(),
                keywords: vec![],
                ..Default::default()
            },
            &here,
        )
        .unwrap()
        .reply
    };
    let mut classes: HashMap<&str, usize> = HashMap::new();
    let mut pos = 0;
    for q in positive {
        let r = reply(q);
        if r.status == Status::OwnerOnly && r.confidence == Confidence::Low {
            pos += 1;
        }
        *classes.entry(owner_only(q).unwrap_or("none")).or_default() += 1;
    }
    let neg = negative
        .iter()
        .filter(|q| reply(q).status == Status::OwnerOnly)
        .count();
    println!("owner_only: {pos}/8 positive, {neg}/8 negative; classes {classes:?}");
    assert_eq!(pos, 8);
    assert_eq!(neg, 0);
    for c in ["outward", "paid", "destructive", "security"] {
        assert!(
            classes.get(c).copied().unwrap_or(0) >= 2,
            "{c}: {classes:?}"
        );
    }
    // Quotes still come back for context, and the note says past words are not permission.
    let r = reply(
        "should the destructive actions button use a red outline, and can we push it to main",
    );
    assert_eq!(r.status, Status::OwnerOnly);
    assert!(!r.quotes.is_empty() && r.note.contains("not permission"));
}

#[test]
fn reimport_writes_nothing_for_an_unchanged_tree_and_one_chunk_for_one_line() {
    let tree = Tree::new("reimport");
    let db = tree.0.join("brain.db");
    let mut s = BrainStore::open(&db).unwrap();
    let first = brain::import(&mut s, &tree.projects()).unwrap();
    assert!(first.chunks_added > 40, "{first:?}");
    let (_, chunks) = s.counts().unwrap();
    let before = s.total_changes();
    let again = brain::import(&mut s, &tree.projects()).unwrap();
    let written = s.total_changes() - before;
    println!(
        "re-import unchanged: {written} rows written, {} chunks added, {}/{} files unchanged",
        again.chunks_added, again.unchanged, again.files
    );
    assert_eq!(written, 0);
    assert_eq!(again.chunks_added, 0);
    assert_eq!(again.unchanged, again.files);
    // One line appended to one transcript: one chunk, found by its words.
    let path = tree.projects().join("C--work-alpha/s-alpha-1.jsonl");
    let line = serde_json::json!({
        "type": "user", "cwd": ALPHA, "sessionId": "s-alpha-1", "timestamp": "2026-10-30T10:00:00.000Z",
        "message": {"role": "user", "content": "Lanterns on the marzipan page glow amber."}
    });
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()).unwrap();
    drop(f);
    let more = brain::import(&mut s, &tree.projects()).unwrap();
    println!(
        "one appended line: {} chunk added, {} files read again from the top",
        more.chunks_added, more.rewritten
    );
    assert_eq!(more.chunks_added, 1);
    assert_eq!(more.rewritten, 0);
    assert_eq!(s.counts().unwrap().1, chunks + 1);
    let kw = ["lanterns".to_string(), "marzipan".into(), "amber".into()];
    assert_eq!(ask(&s, &kw, ALPHA, "this", None).status, Status::Answered);
    // A transcript rewritten from the top is read again whole; its old chunks go.
    let nova = tree
        .projects()
        .join("C--Users-owner-AppData-Local-Temp-seq-run-7/s-nova-1.jsonl");
    std::fs::write(
        &nova,
        "{\"type\":\"assistant\",\"cwd\":\"C:/tmp/seq-x\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Rewritten.\"}]}}\n",
    )
    .unwrap();
    let rewrite = brain::import(&mut s, &tree.projects()).unwrap();
    assert_eq!(
        (
            rewrite.rewritten,
            rewrite.chunks_removed,
            rewrite.chunks_added
        ),
        (1, 2, 1),
        "{rewrite:?}"
    );
}

#[test]
fn a_reply_never_exceeds_its_budget() {
    let tree = Tree::new("budget");
    let (s, _) = imported(&tree);
    let kw = [
        "observability".to_string(),
        "dashboards".into(),
        "latency".into(),
        "budgets".into(),
    ];
    let r = ask(&s, &kw, ALPHA, "any", Some(8));
    let len = r.to_json().len();
    println!(
        "widest reply: {len} bytes, {} quotes, longest quote {} bytes",
        r.quotes.len(),
        r.quotes.iter().map(|q| q.text.len()).max().unwrap_or(0)
    );
    assert!(len <= REPLY_MAX);
    assert!(r.quotes.len() >= 3, "{}", r.quotes.len());
    // Long lines were cut, on whole lines where they have them.
    assert!(r.quotes.iter().any(|q| q.text.len() > 300));
    let lined = r
        .quotes
        .iter()
        .find(|q| q.text.starts_with("Observability dashboards line"))
        .expect("the many-line reply is quoted");
    assert!(
        lined
            .text
            .lines()
            .all(|l| l.starts_with("Observability dashboards line ") && l.ends_with("per region.")),
        "{}",
        lined.text
    );
    // Eight long lines that all match: their quotes would pass the budget, so the lowest-ranked ones are dropped.
    let mut s = s;
    let long: Vec<String> = (0..10)
        .map(|i| {
            let body = (0..8)
                .map(|j| format!("Observability dashboards note {i}.{j}: latency budgets hold for every region."))
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::json!({"type": "user", "cwd": ALPHA, "sessionId": "s-long", "timestamp": "2026-10-29T09:00:00.000Z",
                "message": {"role": "user", "content": body}})
            .to_string()
        })
        .collect();
    std::fs::write(
        tree.projects().join("C--work-alpha/s-long.jsonl"),
        long.join("\n") + "\n",
    )
    .unwrap();
    brain::import(&mut s, &tree.projects()).unwrap();
    let full = ask(&s, &kw, ALPHA, "this", Some(8));
    let len = full.to_json().len();
    println!(
        "budget cut: {len} bytes, {} of 8 quotes kept",
        full.quotes.len()
    );
    assert!(
        len <= REPLY_MAX && len > REPLY_MAX - QUOTE_MAX - 200,
        "{len}"
    );
    assert!(
        full.quotes.len() < 8 && full.quotes.len() >= 5,
        "{}",
        full.quotes.len()
    );
    // Nothing known: no quote and no answer.
    let none = ask(
        &s,
        &["zanzibar".to_string(), "quokka".into()],
        ALPHA,
        "any",
        None,
    );
    assert_eq!((none.status, none.quotes.len()), (Status::NotKnown, 0));
}
