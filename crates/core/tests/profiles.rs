//! Agent profiles: the nine Claude Code subagent files in `.claude/agents/`, read with the flat front-matter parser, and a
//! repo's own files overriding them by name. Every repo here is a temp folder; nothing of the person's is opened.
use sequence_core::profiles::{self, Profiles, Source};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

// Count-only: the three persona reviewers join the nine, so the list is twelve (the name NINE is kept for the original set).
const NINE: [&str; 12] = [
    "proposer",
    "lane",
    "council",
    "builder",
    "builder-small",
    "builder-hard",
    "checker",
    "reviewer",
    "screenshot-checker",
    "ux-reviewer",
    "security-reviewer",
    "perf-reviewer",
];

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqprofiles-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join(".claude/agents")).unwrap();
        Tmp(p)
    }
    fn put(&self, file: &str, text: &str) {
        std::fs::write(self.0.join(".claude/agents").join(file), text.as_bytes()).unwrap();
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn agents_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude/agents")
}

fn names(p: &Profiles) -> Vec<&str> {
    p.profiles.iter().map(|x| x.name.as_str()).collect()
}

#[test]
fn a_present_empty_tools_list_is_a_problem() {
    let t = Tmp::new();
    t.put(
        "empty.md",
        &good("empty").replace("tools: Read, Grep", "tools:"),
    );
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems.len(), 1);
    assert_eq!(
        p.problems[0].message,
        "tools: an empty list is ambiguous: omit the key for no limit, or name a tool"
    );
}

/// A file that is valid in every way; each planted file below breaks exactly one thing in it.
fn good(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Factory only. A test profile.\ntools: Read, Grep\nmodel: sonnet\nseq-effort: high\nseq-budget-min: 10\nseq-budget-usd: 1.5\nseq-reads: a.md, b.md\n---\nDo the thing.\n"
    )
}

#[test]
fn the_nine_built_ins_load_clean_in_the_routed_order() {
    let p = profiles::builtin();
    assert_eq!(p.problems, vec![], "{:?}", p.problems);
    assert_eq!(names(&p), NINE);
    assert!(p.profiles.iter().all(|x| x.source == Source::BuiltIn));
    let by = |n: &str| p.profiles.iter().find(|x| x.name == n).unwrap();
    for (n, model, effort) in [
        ("builder", "sonnet", "high"),
        ("builder-small", "sonnet", "high"),
        ("builder-hard", "opus", "xhigh"),
        ("reviewer", "opus", "medium"),
        ("council", "opus", "high"),
        ("lane", "sonnet", "high"),
        ("proposer", "haiku", "medium"),
        ("checker", "haiku", "medium"),
        ("screenshot-checker", "haiku", "medium"),
    ] {
        assert_eq!(
            (by(n).model.as_str(), by(n).effort.as_deref()),
            (model, Some(effort)),
            "{n}"
        );
    }
    for x in &p.profiles {
        assert!(
            x.budget_min.is_some() && x.budget_usd.is_some(),
            "{}",
            x.name
        );
        assert!(!x.tools.is_empty(), "{}", x.name);
        assert!(x.description.starts_with("Factory only"), "{}", x.name);
    }
}

#[test]
fn every_factory_builder_profile_uses_the_scoped_deferred_gate() {
    let profiles = profiles::builtin();
    let expected = "node scripts/verify.mjs touched --base <branch point> --defer-big --ticket N";
    let builders: Vec<_> = profiles
        .profiles
        .iter()
        .filter(|p| p.name == "builder" || p.name.starts_with("builder-"))
        .collect();
    assert!(!builders.is_empty());
    for profile in builders {
        let name = &profile.name;
        assert!(profile.body().contains(expected), "{name}");
        for forbidden in [
            "npm test",
            "cargo test --workspace",
            "node scripts/verify.mjs all",
            "node scripts/verify.mjs fast",
            "node scripts/verify.mjs ui",
        ] {
            assert!(
                profile.body().contains(forbidden),
                "{name} must forbid {forbidden}"
            );
        }
    }
}

#[test]
fn the_built_ins_are_exactly_the_files_in_the_agents_folder_and_round_trip_byte_for_byte() {
    // The set comes from the directory, not from a list here: a tenth file that is not registered fails this.
    let mut on_disk: Vec<String> = std::fs::read_dir(agents_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut registered: Vec<String> = profiles::builtin()
        .profiles
        .iter()
        .map(|x| format!("{}.md", x.name))
        .collect();
    registered.sort();
    assert_eq!(on_disk, registered);
    for f in &on_disk {
        let bytes = std::fs::read(agents_dir().join(f)).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let p = profiles::parse(&text, Source::BuiltIn).unwrap_or_else(|e| panic!("{f}: {e}"));
        assert_eq!(p.render().as_bytes(), text.as_bytes(), "{f} round trip");
        assert_eq!(
            format!("{}.md", p.name),
            *f,
            "the file is named for its profile"
        );
        assert!(!text.contains("{{"), "{f} has no placeholders");
        let body_lines = p.body().lines().count();
        assert!(body_lines < 40, "{f} body has {body_lines} lines");
        let built = profiles::builtin();
        let b = built.profiles.iter().find(|x| x.name == p.name).unwrap();
        assert_eq!(b.render(), text, "{f}: the compiled copy is the file");
    }
}

/// Every file a built-in profile sends its agent to read (`seq-reads`, and a `docs/` or `.claude/skills/` file its body names)
/// is in this repo: a profile pointing at a file that is gone sends the agent hunting for it.
#[test]
fn every_file_a_built_in_profile_reads_exists() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut missing = vec![];
    for p in profiles::builtin().profiles {
        let named = p
            .body()
            .split(|c: char| c.is_whitespace() || "`(),".contains(c))
            .map(|w| w.trim_end_matches(['.', ':', ';']))
            .filter(|w| w.starts_with(".claude/skills/") || w.starts_with("docs/"))
            // A path with a placeholder is one the agent writes, not one it reads.
            .filter(|w| !w.contains('<'))
            .map(str::to_string)
            .collect::<Vec<_>>();
        for f in p.reads.iter().chain(&named) {
            if !repo.join(f).is_file() {
                missing.push(format!("{}: {f}", p.name));
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn unknown_keys_comments_blank_lines_and_crlf_round_trip_byte_equal() {
    let odd = "---\nname: odd\n# a comment\ndescription:   spaced   value\ntools: Read\nmodel: haiku\n\nseq-future: 3\nx-other: \"q\"\n---\n\nBody with {single} braces\n\n\n";
    let p = profiles::parse(odd, Source::Repo).unwrap();
    assert_eq!(p.render(), odd);
    assert_eq!(p.description, "spaced   value");
    assert_eq!(
        p.extra(),
        vec![("seq-future", "3"), ("x-other", "\"q\"")],
        "unknown keys are kept, not dropped"
    );
    let crlf = good("crlf").replace('\n', "\r\n");
    assert_eq!(profiles::parse(&crlf, Source::Repo).unwrap().render(), crlf);
}

#[test]
fn a_repo_file_overrides_a_built_in_by_name_and_adds_its_own() {
    let t = Tmp::new();
    t.put("builder.md", &good("builder").replace("sonnet", "opus"));
    t.put("scribe.md", &good("scribe"));
    t.put("notes.txt", "not a profile");
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems, vec![]);
    let mut want: Vec<&str> = NINE.to_vec();
    want.push("scribe");
    assert_eq!(
        names(&p),
        want,
        "the built-in keeps its place; a new name goes last"
    );
    let b = p.profiles.iter().find(|x| x.name == "builder").unwrap();
    assert_eq!((b.source, b.model.as_str()), (Source::Repo, "opus"));
    assert_eq!(b.reads, vec!["a.md", "b.md"]);
    let s = p.profiles.iter().find(|x| x.name == "scribe").unwrap();
    assert_eq!(s.source, Source::Repo);
    let others = p
        .profiles
        .iter()
        .filter(|x| x.source == Source::BuiltIn)
        .count();
    assert_eq!(others, 11);
}

#[test]
fn without_a_repo_folder_the_built_ins_stand() {
    let dir = std::env::temp_dir().join(format!("seqprofiles-none-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = profiles::load(Some(&dir));
    assert_eq!((names(&p), p.problems.len()), (NINE.to_vec(), 0));
    assert_eq!(names(&profiles::load(None)), NINE);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each planted file breaks one rule; each must report that one problem, once, naming the file, and must not replace the
/// built-in of the same name.
#[test]
fn four_planted_bad_files_each_report_exactly_their_one_problem() {
    let t = Tmp::new();
    t.put("builder.md", &good("x").replacen("name: x\n", "", 1));
    t.put(
        "lane.md",
        &good("lane").replace("model: sonnet", "model: claude-sonnet-5-5"),
    );
    t.put(
        "checker.md",
        &good("checker").replace(
            "seq-budget-min: 10\n",
            "seq-budget:\n  minutes: 10\n  usd: 2\n",
        ),
    );
    t.put(
        "reviewer.md",
        &good("reviewer").replace("Do the thing.", "Review {{ticket.title}}."),
    );
    t.put("fine.md", &good("fine"));
    let p = profiles::load(Some(&t.0));
    let mut got: Vec<(String, String)> = p
        .problems
        .iter()
        .map(|x| (x.file.clone(), x.message.clone()))
        .collect();
    got.sort();
    assert_eq!(got.len(), 4, "{got:?}");
    let msg = |f: &str| {
        let m: Vec<&String> = got
            .iter()
            .filter(|(file, _)| file == &format!(".claude/agents/{f}.md"))
            .map(|(_, m)| m)
            .collect();
        assert_eq!(m.len(), 1, "{f}: {got:?}");
        m[0].clone()
    };
    assert!(msg("builder").contains("name"), "{}", msg("builder"));
    let m = msg("lane");
    assert!(
        m.contains("claude-sonnet-5-5") && m.contains("sonnet, opus, haiku, fable"),
        "{m}"
    );
    assert!(msg("checker").contains("nested"), "{}", msg("checker"));
    assert!(msg("reviewer").contains("{{"), "{}", msg("reviewer"));
    assert_eq!(
        names(&p).len(),
        // Count-only: twelve built-ins plus fine.md.
        13,
        "the four built-ins stay; fine.md is added"
    );
    for n in ["builder", "lane", "checker", "reviewer"] {
        let x = p.profiles.iter().find(|x| x.name == n).unwrap();
        assert_eq!(
            x.source,
            Source::BuiltIn,
            "{n} is not replaced by its bad file"
        );
    }
}

#[test]
fn other_flat_rules_are_one_problem_each_too() {
    let cases: Vec<(String, &str)> = vec![
        (good("a").replace("model: sonnet\n", ""), "model"),
        (good("a").replace("tools: Read, Grep\n", ""), "tools"),
        (
            good("a").replace("description: Factory only. A test profile.\n", ""),
            "description",
        ),
        (
            good("a").replace("seq-effort: high", "seq-effort: huge"),
            "effort",
        ),
        (
            good("a").replace("seq-budget-usd: 1.5", "seq-budget-usd: lots"),
            "seq-budget-usd",
        ),
        (
            good("a").replace("seq-budget-min: 10", "seq-budget-min: 0"),
            "seq-budget-min",
        ),
        (good("a").replace("a.md, b.md", "1, 2, 3, 4, 5, 6"), "reads"),
        (good("a").replace("name: a", "name: Bad Name"), "name"),
        (
            good("a").replace("model: sonnet", "model: [sonnet]"),
            "nested",
        ),
        (good("a").replace("Do the thing.\n", ""), "instructions"),
        (
            good("a").replace("name: a\n", "name: a\nname: b\n"),
            "twice",
        ),
        ("just text\n".to_string(), "front matter"),
        ("---\nname: a\n".to_string(), "front matter"),
        (
            good("a").replace("model: sonnet\n", "model: sonnet\nseq-alt-model: gpt\n"),
            "seq-alt-model",
        ),
    ];
    for (text, word) in cases {
        let e = profiles::parse(&text, Source::Repo).unwrap_err();
        assert!(e.contains(word), "wanted {word:?} in {e:?} for\n{text}");
        assert!(!e.contains('\n'), "one sentence: {e:?}");
    }
    // The negative control for all of them.
    assert!(profiles::parse(&good("a"), Source::Repo).is_ok());
}

#[test]
fn a_huge_or_unreadable_repo_file_is_one_problem_and_does_not_stop_the_rest() {
    let t = Tmp::new();
    t.put("big.md", &format!("{}{}", good("big"), "x".repeat(200_000)));
    std::fs::write(t.0.join(".claude/agents/bin.md"), [0xff, 0xfe, 0x00]).unwrap();
    t.put("ok.md", &good("ok"));
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems.len(), 2, "{:?}", p.problems);
    assert!(names(&p).contains(&"ok"));
}

#[test]
fn a_repo_copy_of_a_built_in_is_still_the_built_in() {
    // This repo carries the nine files it ships; listing them there must not turn every row into "repo".
    let t = Tmp::new();
    for (name, text) in profiles::BUILTIN {
        t.put(&format!("{name}.md"), text);
    }
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems, vec![]);
    assert_eq!(names(&p), NINE);
    assert!(p.profiles.iter().all(|x| x.source == Source::BuiltIn));
    t.put("builder.md", &format!("{}\n", profiles::BUILTIN[3].1));
    let p = profiles::load(Some(&t.0));
    let b = p.profiles.iter().find(|x| x.name == "builder").unwrap();
    assert_eq!(b.source, Source::Repo, "an edited copy is the repo's");
}

mod approval {
    use super::good;
    use sequence_core::approval::Mode;
    use sequence_core::profiles::{effective_mode, parse, Source};
    use sequence_core::teammates::Teammate;

    #[test]
    fn a_setup_can_never_loosen_a_chat_all_nine_combos() {
        use Mode::{Ask, Auto, Skip};
        let table = [
            (Ask, Ask, Ask),
            (Ask, Auto, Ask),
            (Ask, Skip, Ask),
            (Auto, Ask, Ask),
            (Auto, Auto, Auto),
            (Auto, Skip, Auto),
            (Skip, Ask, Ask),
            (Skip, Auto, Auto),
            (Skip, Skip, Skip),
        ];
        for (chat, setup, want) in table {
            assert_eq!(
                effective_mode(chat, Some(setup)),
                want,
                "{chat:?} {setup:?}"
            );
            assert_eq!(effective_mode(chat, None), chat);
        }
    }

    #[test]
    fn a_profile_reads_seq_approval_and_rejects_other_values() {
        let text = good("rev").replace("seq-effort", "seq-approval: ask\nseq-effort");
        let p = parse(&text, Source::Repo).unwrap();
        assert_eq!(p.approval, Some(Mode::Ask));
        assert_eq!(p.render(), text);
        assert!(p.extra().is_empty());
        assert_eq!(parse(&good("b"), Source::Repo).unwrap().approval, None);
        let bad = good("rev").replace("seq-effort", "seq-approval: yolo\nseq-effort");
        assert!(parse(&bad, Source::Repo)
            .unwrap_err()
            .contains("seq-approval"));
    }

    #[test]
    fn a_teammate_row_without_approval_loads_unchanged_and_keeps_extra() {
        let old = serde_json::json!({
            "id": "pixel", "name": "Pixel", "agent": "claude", "future": { "key": "abc" }
        });
        let t: Teammate = serde_json::from_value(old).unwrap();
        assert_eq!(t.approval, None);
        assert_eq!(t.extra["future"]["key"], "abc");
        let back = serde_json::to_value(&t).unwrap();
        assert!(back.get("approval").is_none());
        assert_eq!(back["future"]["key"], "abc");
        let mut t = t;
        t.approval = Some(Mode::Ask);
        let again: Teammate = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(again.approval, Some(Mode::Ask));
        assert_eq!(again.extra["future"]["key"], "abc");
    }
}

#[test]
fn seq_max_agents_parses_one_to_twenty_and_out_of_range_is_one_problem() {
    let t = Tmp::new();
    let with = |name: &str, extra: &str| {
        good(name).replace(
            "seq-effort: high\n",
            &format!("seq-effort: high\n{extra}\n"),
        )
    };
    t.put("ok.md", &with("ok", "seq-max-agents: 20\nseq-max-depth: 2"));
    t.put("zero.md", &with("zero", "seq-max-agents: 0"));
    t.put("big.md", &with("big", "seq-max-agents: 21"));
    t.put("word.md", &with("word", "seq-max-agents: many"));
    t.put("deep.md", &with("deep", "seq-max-depth: 0"));
    let p = profiles::load(Some(&t.0));
    let ok = p.profiles.iter().find(|x| x.name == "ok").unwrap();
    assert_eq!((ok.max_agents, ok.max_depth), (Some(20), Some(2)));
    assert!(ok.render().contains("seq-max-agents: 20"));
    assert!(ok.extra().is_empty(), "{:?}", ok.extra());
    for bad in ["zero", "big", "word", "deep"] {
        assert!(!names(&p).contains(&bad), "{bad}");
    }
    let msgs: Vec<_> = p.problems.iter().map(|x| x.message.as_str()).collect();
    assert_eq!(
        msgs.iter().filter(|m| m.contains("seq-max-")).count(),
        4,
        "{msgs:?}"
    );
}

#[test]
fn seq_skills_parses_into_a_loadout_and_render_stays_byte_equal() {
    let text = good("loadout").replace(
        "seq-reads: a.md, b.md\n",
        "seq-skills: test-first, design-review\n",
    );
    let p = profiles::parse(&text, Source::Repo).unwrap();
    assert_eq!(p.skills, vec!["test-first", "design-review"]);
    assert_eq!(p.render(), text);
    assert!(p.extra().is_empty());
    let none = profiles::parse(&good("plain"), Source::Repo).unwrap();
    assert!(none.skills.is_empty());
}

#[test]
fn an_unknown_skill_is_one_problem_and_other_files_still_load() {
    let t = Tmp::new();
    t.put(
        "bad.md",
        &good("bad").replace("seq-reads: a.md, b.md\n", "seq-skills: test-first, nope\n"),
    );
    t.put(
        "ok.md",
        &good("ok").replace("seq-reads: a.md, b.md\n", "seq-skills: test-first\n"),
    );
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems.len(), 1, "{:?}", p.problems);
    assert_eq!(p.problems[0].file, ".claude/agents/bad.md");
    assert_eq!(p.problems[0].message, "seq-skills: unknown skill nope");
    assert!(!names(&p).contains(&"bad"));
    let ok = p.profiles.iter().find(|x| x.name == "ok").unwrap();
    assert_eq!(ok.skills, vec!["test-first"]);
}

#[test]
fn a_repo_skill_counts_as_known() {
    let t = Tmp::new();
    let d = t.0.join(".claude/skills/mine");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("SKILL.md"),
        "---\nname: mine\ndescription: x\n---\nbody\n",
    )
    .unwrap();
    t.put(
        "a.md",
        &good("a").replace("seq-reads: a.md, b.md\n", "seq-skills: mine\n"),
    );
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems, vec![], "{:?}", p.problems);
}

#[test]
fn ui_polish_loadout_resolves_for_ux_reviewer() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let loaded = profiles::load(Some(&repo));
    assert!(
        loaded
            .problems
            .iter()
            .all(|p| p.file != ".claude/agents/ux-reviewer.md"),
        "{:?}",
        loaded.problems
    );
    let reviewer = profiles::resolve_profile(&repo, "ux-reviewer").unwrap();
    assert_eq!(reviewer.name, "ux-reviewer");
    for skill in ["ux-heuristics", "ui-polish"] {
        assert!(reviewer.skills.iter().any(|s| s == skill), "{skill}");
    }
    for name in ["builder", "builder-small", "builder-hard"] {
        let builder = profiles::resolve_profile(&repo, name).unwrap();
        assert!(!builder.skills.iter().any(|s| s == "ui-polish"), "{name}");
    }
}

#[test]
fn a_reviewer_profile_listing_a_write_tool_is_a_problem() {
    let t = Tmp::new();
    for (file, tools) in [
        ("a-reviewer", "Read, Write"),
        ("b-reviewer", "Read, Bash"),
        ("c-reviewer", "Read, Grep, Glob"),
        ("d-reviewer", "Read, PowerShell"),
        ("e-reviewer", "Read, pwsh"),
    ] {
        t.put(
            &format!("{file}.md"),
            &good(file).replace("tools: Read, Grep", &format!("tools: {tools}")),
        );
    }
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems.len(), 4, "{:?}", p.problems);
    assert!(p.problems.iter().all(|x| x.message.contains("read-only")));
    assert!(
        names(&p).contains(&"c-reviewer")
            && !names(&p).contains(&"a-reviewer")
            && !names(&p).contains(&"d-reviewer")
            && !names(&p).contains(&"e-reviewer")
    );
}

/// A persona reviewer lists only read tools, in any case: a tool that is not a read (a shell under another name, a
/// sub-agent, an MCP server's tool, a write tool in other case) is a problem, and so is a reviewer with no tools key,
/// which would otherwise get every tool. Controls: the read tools in any case load.
#[test]
fn a_reviewer_profile_lists_only_read_tools() {
    let t = Tmp::new();
    let bad = [
        ("a-reviewer", "Read, BASH"),
        ("b-reviewer", "Read, Powershell"),
        ("c-reviewer", "Read, KillShell"),
        ("d-reviewer", "Read, Task"),
        ("e-reviewer", "Read, mcp__github__create_issue"),
        ("f-reviewer", "Read, cmd"),
    ];
    for (file, tools) in bad {
        t.put(
            &format!("{file}.md"),
            &good(file).replace("tools: Read, Grep", &format!("tools: {tools}")),
        );
    }
    t.put(
        "g-reviewer.md",
        &good("g-reviewer").replace("tools: Read, Grep\n", ""),
    );
    t.put(
        "h-reviewer.md",
        &good("h-reviewer").replace(
            "tools: Read, Grep",
            "tools: read, GREP, Glob, LS, WebFetch, WebSearch",
        ),
    );
    let p = profiles::load(Some(&t.0));
    assert_eq!(p.problems.len(), bad.len() + 1, "{:?}", p.problems);
    let loaded: Vec<&str> = names(&p)
        .into_iter()
        .filter(|n| n.len() == "a-reviewer".len() && n.ends_with("-reviewer"))
        .collect();
    assert_eq!(loaded, ["h-reviewer"]);
}

#[test]
fn resolve_profile_uses_the_callers_project() {
    let first = Tmp::new();
    let second = Tmp::new();
    first.put("builder.md", &good("builder").replace("sonnet", "opus"));
    first.put("custom.md", &good("custom"));
    let selected = profiles::resolve_profile(&first.0, "builder").unwrap();
    assert_eq!(
        (selected.source, selected.model.as_str()),
        (Source::Repo, "opus")
    );
    assert_eq!(
        profiles::resolve_profile(&second.0, "builder")
            .unwrap()
            .source,
        Source::BuiltIn
    );
    assert_eq!(
        profiles::resolve_profile(&first.0, "custom").unwrap().name,
        "custom"
    );
    assert!(profiles::resolve_profile(&second.0, "custom").is_err());
    std::fs::remove_dir_all(second.0.join(".claude/agents")).unwrap();
    assert_eq!(
        profiles::resolve_profile(&second.0, "builder")
            .unwrap()
            .source,
        Source::BuiltIn
    );
}

#[test]
fn resolve_profile_rejects_unknown_and_invalid() {
    let t = Tmp::new();
    for name in ["", "unknown"] {
        assert!(profiles::resolve_profile(&t.0, name)
            .unwrap_err()
            .contains(if name.is_empty() { "empty" } else { "unknown" }));
    }
    for file in ["builder.md", "unrelated.md"] {
        t.put(file, "invalid");
        let error = profiles::resolve_profile(&t.0, "builder").unwrap_err();
        assert!(
            error.contains(file) && error.contains("front matter"),
            "{error}"
        );
        std::fs::remove_file(t.0.join(".claude/agents").join(file)).unwrap();
    }
    t.put("a.md", &good("builder"));
    t.put("b.md", &good("builder"));
    let error = profiles::resolve_profile(&t.0, "builder").unwrap_err();
    assert!(
        error.contains("b.md") && error.contains("already used"),
        "{error}"
    );
}

#[test]
fn resolve_profile_rejects_incomplete_listing() {
    let t = Tmp::new();
    let dir = t.0.join(".claude/agents");
    for i in 0..201 {
        t.put(&format!("{i:03}.md"), &good(&format!("profile-{i}")));
    }
    let error = profiles::resolve_profile(&t.0, "builder").unwrap_err();
    assert!(
        error.contains("200") && error.contains(".claude/agents"),
        "{error}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "not a directory").unwrap();
    assert!(profiles::resolve_profile(&t.0, "builder")
        .unwrap_err()
        .contains(".claude/agents"));
    #[cfg(unix)]
    {
        std::fs::remove_file(&dir).unwrap();
        std::os::unix::fs::symlink(t.0.join("missing"), &dir).unwrap();
        assert!(profiles::resolve_profile(&t.0, "builder")
            .unwrap_err()
            .contains(".claude/agents"));
    }
}
