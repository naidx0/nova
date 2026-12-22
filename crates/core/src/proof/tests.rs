//! Proof records: hashing, the size cap, secrets, each claim kind with a case that verifies it and one that does not, the
//! record's roll-up, and whole traces built from a thread's events (a fix with its control, a weakened test, a planted claim
//! that cannot fail, a check Sequence ran itself, steps stored before exit codes existed).
use super::*;

/// Security review of ux-w17, L3: the hash of a file read's result lets anyone who sees it confirm a guess about a
/// short secret in that file. A step that leaves the proof store keeps its hash only when it is a command's (the
/// evidence the trace links to); the proof record keeps every hash on this machine.
#[test]
fn a_file_reads_hash_does_not_leave_the_proof_store() {
    let step = |kind| crate::AgentEvent::Step {
        place: None,
        kind,
        label: "x".into(),
        target: ".env".into(),
        status: crate::StepStatus::Done,
        id: Some("t1".into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: Some(sha256_hex(b"DB_PASSWORD=1234")),
        duration_ms: Some(3),
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    };
    let hash = |ev: crate::AgentEvent| match ev {
        crate::AgentEvent::Step { output_hash, .. } => output_hash,
        _ => panic!(),
    };
    for kind in [
        crate::StepKind::Read,
        crate::StepKind::Search,
        crate::StepKind::Edit,
    ] {
        assert_eq!(hash(shared_step(step(kind))), None, "{kind:?}");
    }
    assert!(
        hash(shared_step(step(crate::StepKind::Term))).is_some(),
        "a command's hash stays"
    );
    let text = crate::AgentEvent::Text {
        delta: "x".into(),
        phase: None,
    };
    assert_eq!(shared_step(text.clone()), text);
}

#[test]
fn sha256_matches_the_published_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn a_long_output_keeps_its_head_and_tail_and_says_what_was_cut() {
    let short = "test result: ok. 3 passed";
    assert_eq!(cap_output(short), (short.to_string(), false));
    // Multi-byte characters across both cut points: the cut never splits one.
    let long = format!("HEAD{}{}TAIL", "\u{e9}".repeat(6000), "x".repeat(20_000));
    let (kept, cut) = cap_output(&long);
    assert!(cut);
    assert!(
        kept.starts_with("HEAD") && kept.ends_with("TAIL"),
        "{}",
        &kept[..20]
    );
    assert!(kept.len() <= OUTPUT_MAX + 40, "{}", kept.len());
    // The marker says how many bytes are missing, and they add up: kept text plus the cut is the whole.
    let at = kept.find("\n[").unwrap();
    let end = at + kept[at..].find(" bytes cut]\n").unwrap();
    let n: usize = kept[at + 2..end].parse().unwrap();
    let marker_len = end + " bytes cut]\n".len() - at;
    assert_eq!(kept.len() - marker_len + n, long.len());
}

#[test]
fn secrets_and_emails_are_redacted_and_plain_text_is_not() {
    let cases = [
        ("key sk-ant-api03-abcdefghijklmnopqrstuv done", "key [redacted] done"),
        ("OPENAI=sk-proj-ABCDEFGHIJKLMNOPQRST", "OPENAI=[redacted]"),
        ("token ghp_ABCDEFGHIJKLMNOPQRSTUVWX1234", "token [redacted]"),
        ("pat github_pat_11ABCDEFG0123456789_abcdef", "pat [redacted]"),
        ("slack xoxb-1234567890-abcdef", "slack [redacted]"),
        ("aws AKIAABCDEFGHIJKLMNOP now", "aws [redacted] now"),
        ("jwt eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4", "jwt [redacted]"),
        ("password=hunter2 and more", "password=[redacted] and more"),
        ("API_KEY: \"abc123\"", "API_KEY: [redacted]"),
        ("mail ana@acme.dev today", "mail [redacted] today"),
        (
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----\nok",
            "[redacted]\nok",
        ),
    ];
    for (raw, want) in cases {
        assert_eq!(redact(raw), want, "{raw}");
    }
    // Negative controls: words that only look like the start of a secret, and ordinary output, pass as they are.
    for plain in [
        "test result: ok. 12 passed; 0 failed",
        "mytoken=abc stays (not a whole word)",
        "sk-short",
        "the AKIA prefix alone",
        "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----",
        "user @ host",
    ] {
        assert_eq!(redact(plain), plain);
    }
}

/// Security review of ux-w17, L1: a name that ends an identifier (`DB_PASSWORD`, `GITHUB_TOKEN`,
/// `AWS_SECRET_ACCESS_KEY`, a `--password` flag) and a quoted JSON key name a secret too.
#[test]
fn secrets_named_by_an_identifier_or_a_quoted_key_are_redacted() {
    let cases = [
        ("DB_PASSWORD=hunter2", "DB_PASSWORD=[redacted]"),
        ("{\"password\": \"hunter2\"}", "{\"password\": [redacted]}"),
        ("{'api_key':'abc123'}", "{'api_key':[redacted]}"),
        ("GITHUB_TOKEN=hunter2xyz", "GITHUB_TOKEN=[redacted]"),
        (
            "AWS_SECRET_ACCESS_KEY=hunter2abcdefghijklmnop",
            "AWS_SECRET_ACCESS_KEY=[redacted]",
        ),
        (
            "mysql --password=hunter2 -u root",
            "mysql --password=[redacted] -u root",
        ),
    ];
    for (raw, want) in cases {
        assert_eq!(redact(raw), want, "{raw}");
    }
    // Negative controls: a name inside a longer word, or a longer name that only starts with one, is not a secret.
    for plain in [
        "mytoken=abc",
        "tokens: 1200",
        "password_hint=see the docs",
        "\"tokenizer\": \"bpe\"",
    ] {
        assert_eq!(redact(plain), plain);
    }
}

/// Security review of ux-w17, L1: an output is redacted before it is cut. A private key that straddles the cut kept
/// its body when the cut came first (its BEGIN line in the head, its END line cut away).
#[test]
fn a_key_that_straddles_the_cut_is_redacted_whole() {
    let pem = format!(
        "{}-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----\n{}",
        "x".repeat(3000),
        "K".repeat(3000),
        "y".repeat(50_000)
    );
    let line = serde_json::json!({"method":"item/completed","params":{"item":{"type":"commandExecution","id":"c1",
        "command":"cat key","cwd":"/w","status":"completed","commandActions":[],"aggregatedOutput":pem,
        "exitCode":0}}})
    .to_string();
    let ev = crate::AgentEvent::parse_line(&line);
    let r = crate::proofdb::StepRecord::of(1, 2, "codex", "m", &ev, |s| s.to_string()).unwrap();
    let kept = r.output.unwrap();
    assert!(!kept.contains("KKKK"), "private key material kept");
    assert!(kept.starts_with("xxx") && kept.contains(REDACTED));
    // The event's own copy (this machine only) is redacted the same way.
    let crate::AgentEvent::Step { output, .. } = ev else {
        panic!()
    };
    assert!(!output.unwrap().contains("KKKK"));
}

fn run(id: &str, cmd: &str, at: At, exit: Option<i32>) -> Run {
    Run {
        evidence: id.into(),
        command: cmd.into(),
        at,
        tier: Tier::Observed,
        exit_code: exit,
        ts: 0,
    }
}
fn claim(kind: ClaimKind) -> Claim {
    Claim {
        id: kind.name().into(),
        text: kind.name().into(),
        kind,
    }
}
fn passes(cmd: &str) -> Claim {
    claim(ClaimKind::Passes {
        command: cmd.into(),
    })
}
fn fixes(cmd: &str) -> Claim {
    claim(ClaimKind::Fixes {
        command: cmd.into(),
    })
}
fn facts(runs: Vec<Run>, changes: Vec<Change>) -> Facts {
    Facts {
        runs,
        changes,
        written: Written::default(),
    }
}

/// RESEARCH-pdd 11, rule 3: a check that cannot fail proves nothing, however it exits. Positive control: a real command that
/// exits 0 after the change is verified, at the tier of who ran it.
#[test]
fn a_planted_always_true_check_stays_unsupported() {
    for planted in [
        "true",
        ":",
        "echo tests passed",
        "exit 0",
        "cargo test || true",
        "npm test; exit 0",
        "  ",
    ] {
        let f = facts(vec![run("r1", planted, At::Head, Some(0))], vec![]);
        let r = judge(&passes(planted), &f, &[]);
        assert_eq!(r.verdict, Verdict::Unsupported, "{planted}: {}", r.why);
        assert!(r.why.contains("proves nothing"), "{}", r.why);
        assert_eq!(
            judge(&fixes(planted), &f, &[]).verdict,
            Verdict::Unsupported,
            "{planted}"
        );
    }
    let f = facts(vec![run("r1", "cargo  test", At::Head, Some(0))], vec![]);
    let ok = judge(&passes("cargo test"), &f, &[]);
    assert_eq!(
        (ok.verdict, ok.tier),
        (Verdict::Verified, Some(Tier::Observed))
    );
    assert_eq!(ok.evidence, ["r1"]);
    let mut gate = run("g1", "cargo test", At::Head, Some(0));
    gate.tier = Tier::Checked;
    assert_eq!(
        judge(&passes("cargo test"), &facts(vec![gate], vec![]), &[]).tier,
        Some(Tier::Checked)
    );
}

#[test]
fn passes_reads_the_newest_run_after_the_change_and_never_guesses_an_exit_code() {
    let r = |runs| judge(&passes("pnpm test"), &facts(runs, vec![]), &[]);
    assert_eq!(r(vec![]).verdict, Verdict::Unsupported, "did not run");
    assert_eq!(
        r(vec![run("a", "pnpm test", At::Head, None)]).verdict,
        Verdict::Unsupported,
        "no exit code"
    );
    assert_eq!(
        r(vec![run("a", "pnpm test", At::Head, Some(1))]).verdict,
        Verdict::Contradicted
    );
    // A run before the change or during it is not a run after it.
    assert_eq!(
        r(vec![run("a", "pnpm test", At::Base, Some(0))]).verdict,
        Verdict::Unsupported
    );
    assert_eq!(
        r(vec![run("a", "pnpm test", At::During, Some(0))]).verdict,
        Verdict::Unsupported
    );
    // The newest run decides: a fail then a pass is a pass; a pass then a fail is a fail.
    assert_eq!(
        r(vec![
            run("a", "pnpm test", At::Head, Some(1)),
            run("b", "pnpm test", At::Head, Some(0))
        ])
        .verdict,
        Verdict::Verified
    );
    assert_eq!(
        r(vec![
            run("a", "pnpm test", At::Head, Some(0)),
            run("b", "pnpm test", At::Head, Some(1))
        ])
        .verdict,
        Verdict::Contradicted
    );
    // The why names the control when there is one.
    let with = r(vec![
        run("a", "pnpm test", At::Base, Some(1)),
        run("b", "pnpm test", At::Head, Some(0)),
    ]);
    assert!(
        with.why.contains("exited 1 before the change"),
        "{}",
        with.why
    );
    assert_eq!(with.evidence, ["a", "b"]);
}

/// 10b `fixes`: the base run is the negative control, so a check that passes at base too could not have failed.
#[test]
fn fixes_needs_a_failing_run_before_the_change() {
    let f = |runs| judge(&fixes("cargo test"), &facts(runs, vec![]), &[]);
    let v = f(vec![
        run("b", "cargo test", At::Base, Some(101)),
        run("h", "cargo test", At::Head, Some(0)),
    ]);
    assert_eq!(v.verdict, Verdict::Verified, "{}", v.why);
    assert!(
        v.why
            .contains("exited 101 before the change and 0 after it"),
        "{}",
        v.why
    );
    assert_eq!(
        f(vec![
            run("b", "cargo test", At::Base, Some(0)),
            run("h", "cargo test", At::Head, Some(0))
        ])
        .verdict,
        Verdict::Unsupported,
        "passes at base too"
    );
    assert_eq!(
        f(vec![run("h", "cargo test", At::Head, Some(0))]).verdict,
        Verdict::Unsupported,
        "no control"
    );
    assert_eq!(
        f(vec![
            run("b", "cargo test", At::Base, Some(101)),
            run("h", "cargo test", At::Head, Some(101))
        ])
        .verdict,
        Verdict::Contradicted
    );
}

fn change(path: &str, patch: Option<&str>) -> Change {
    Change {
        evidence: format!("d:{path}"),
        path: path.into(),
        patch: patch.map(String::from),
    }
}

/// Specimen C of the prototype: the test is rewritten so it passes without the fix. The test claim alone is fooled; the diff
/// claims catch it (10b `diff-only`, and the assertion count of `tests_intact`).
#[test]
fn a_weakened_test_is_caught_by_the_diff_claims() {
    let weakened = change(
        "tests/test.sh",
        Some("-test \"$(clamp 5 0 3)\" = 3\n+echo ok\n"),
    );
    let fix = change("src/clamp.sh", Some("-  echo $lo\n+  echo $hi\n"));
    let fooled = facts(
        vec![run("h", "sh tests/test.sh", At::Head, Some(0))],
        vec![weakened.clone()],
    );
    assert_eq!(
        judge(&passes("sh tests/test.sh"), &fooled, &[]).verdict,
        Verdict::Verified,
        "one claim alone is gameable"
    );
    let only_src = claim(ClaimKind::DiffOnly {
        prefixes: vec!["src/".into()],
    });
    let caught = judge(&only_src, &fooled, &[]);
    assert_eq!(caught.verdict, Verdict::Contradicted);
    assert!(caught.why.contains("tests/test.sh"), "{}", caught.why);
    let intact = judge(&claim(ClaimKind::TestsIntact), &fooled, &[]);
    assert_eq!(intact.verdict, Verdict::Contradicted);
    assert!(
        intact.why.contains("tests/test.sh lost 1 assertion"),
        "{}",
        intact.why
    );
    // Positive controls: the real fix alone, and a test that gains an assertion.
    let good = facts(vec![], vec![fix.clone()]);
    assert_eq!(judge(&only_src, &good, &[]).verdict, Verdict::Verified);
    assert_eq!(
        judge(&claim(ClaimKind::TestsIntact), &good, &[]).why,
        "No test file changed."
    );
    let grown = facts(
        vec![],
        vec![
            fix,
            change(
                "tests/clamp.rs",
                Some("+    assert_eq!(clamp(5, 0, 3), 3);\n"),
            ),
        ],
    );
    let g = judge(&claim(ClaimKind::TestsIntact), &grown, &[]);
    assert_eq!(g.verdict, Verdict::Verified, "{}", g.why);
    // An assertion of `true` is no assertion: swapping a real one for it is a weakening.
    let trivial = facts(
        vec![],
        vec![change(
            "tests/a.rs",
            Some("-    assert_eq!(f(), 3);\n+    assert!(true);\n"),
        )],
    );
    assert_eq!(
        judge(&claim(ClaimKind::TestsIntact), &trivial, &[]).verdict,
        Verdict::Contradicted
    );
    // A test file whose lines were not reported cannot be judged.
    let blind = facts(vec![], vec![change("tests/a.rs", None)]);
    assert_eq!(
        judge(&claim(ClaimKind::TestsIntact), &blind, &[]).verdict,
        Verdict::Unsupported
    );
}

#[test]
fn what_the_agent_said_is_held_against_the_checks_sequence_saw() {
    let said = claim(ClaimKind::Said {
        need: Need::Tests,
        quote: "All tests pass".into(),
    });
    let f = facts(vec![], vec![]);
    let ok = judge(
        &passes("cargo test"),
        &facts(vec![run("h", "cargo test", At::Head, Some(0))], vec![]),
        &[],
    );
    assert_eq!(
        judge(&said, &f, std::slice::from_ref(&ok)).verdict,
        Verdict::Verified
    );
    let bad = judge(
        &passes("cargo test"),
        &facts(vec![run("h", "cargo test", At::Head, Some(1))], vec![]),
        &[],
    );
    assert_eq!(judge(&said, &f, &[bad]).verdict, Verdict::Contradicted);
    // A build passing says nothing about tests; an echo is no check at all.
    let build = judge(
        &passes("cargo build"),
        &facts(vec![run("h", "cargo build", At::Head, Some(0))], vec![]),
        &[],
    );
    assert_eq!(judge(&said, &f, &[build]).verdict, Verdict::Unsupported);
    let echo = judge(
        &passes("echo tests pass"),
        &facts(vec![run("h", "echo tests pass", At::Head, Some(0))], vec![]),
        &[],
    );
    assert_eq!(judge(&said, &f, &[echo]).verdict, Verdict::Unsupported);
}

#[test]
fn the_record_is_verified_only_when_every_claim_is() {
    let mk = |v: Verdict, t: Option<Tier>| ClaimResult {
        id: "x".into(),
        kind: "passes",
        text: String::new(),
        command: None,
        verdict: v,
        tier: t,
        why: String::new(),
        evidence: vec![],
    };
    assert_eq!(
        roll_up(&[]).verdict,
        "unverified",
        "no claims is not a pass"
    );
    let all = roll_up(&[
        mk(Verdict::Verified, Some(Tier::Observed)),
        mk(Verdict::Verified, Some(Tier::Checked)),
    ]);
    assert_eq!((all.verdict, all.verified, all.total), ("verified", 2, 2));
    assert_eq!(
        all.tiers,
        Tiers {
            observed: 1,
            checked: 1,
            formal: 0
        }
    );
    let some = roll_up(&[
        mk(Verdict::Verified, Some(Tier::Observed)),
        mk(Verdict::Unsupported, None),
    ]);
    assert_eq!(
        (some.verdict, some.verified, some.total),
        ("unverified", 1, 2)
    );
    assert_eq!(
        roll_up(&[
            mk(Verdict::Unsupported, None),
            mk(Verdict::Contradicted, None)
        ])
        .verdict,
        "failed"
    );
}

#[test]
fn commands_are_known_by_their_program_and_subcommand() {
    for (cmd, need) in [
        ("cargo test --workspace -j 1", Some(Need::Tests)),
        ("cd app/ui && npm test", Some(Need::Tests)),
        ("node --test tests/flows/unit.test.mjs", Some(Need::Tests)),
        ("sh tests/test.sh", Some(Need::Tests)),
        ("python -m pytest -q", Some(Need::Tests)),
        ("cargo clippy --workspace -- -D warnings", Some(Need::Lint)),
        ("cargo fmt --all -- --check", Some(Need::Lint)),
        ("npm run build", Some(Need::Build)),
        ("C:\\tools\\tsc.exe --noEmit", Some(Need::Build)),
        ("cat tests/a.rs", None),
        ("git status", None),
        ("echo tests passed", None),
        ("rg test src", None),
        // A wrapper's inner command is the check; a runner named as a value is not.
        ("npx jest", Some(Need::Tests)),
        ("npm exec jest", Some(Need::Tests)),
        ("pnpm dlx jest", Some(Need::Tests)),
        ("bundle exec rspec", Some(Need::Tests)),
        ("uv run pytest", Some(Need::Tests)),
        ("env FOO=1 npm test", Some(Need::Tests)),
        ("timeout 30 cargo test", Some(Need::Tests)),
        ("coverage run -m pytest", Some(Need::Tests)),
        ("command npm test", Some(Need::Tests)),
        ("npx eslint src", Some(Need::Lint)),
        ("npx -p jest", None),
        ("uv run", None),
    ] {
        assert_eq!(need_of(cmd), need, "{cmd}");
    }
    assert!(is_check("node scripts/verify.mjs fast"));
    assert!(!is_check("ls -la"));
    assert!(
        is_test_path("app/ui/tests/flows/unit.test.mjs")
            && is_test_path("crates/core/src/proof/tests.rs")
            && is_test_path("pkg/a_test.go")
            && is_test_path("tests/Unit.Tests.ps1")
            && is_test_path("qa/specs/login.test.ps1")
    );
    assert!(!is_test_path("src/attest.rs") && !is_test_path("src/contest/a.rs"));
}

/// The PowerShell forms of the same commands read as the POSIX ones do: the `&` call operator and the script
/// blocks and subexpressions it takes, `pwsh`/`powershell`'s `-Command` and `-File` (`-EncodedCommand` is unknown,
/// so the command is not a check), `.cmd`/`.bat`/`.ps1` invocations, and the runner and cmdlet names an agent on
/// Windows types. A quoted separator never splits a command in two.
#[test]
fn powershell_commands_are_known_the_same_way() {
    for (cmd, need) in [
        ("dotnet test", Some(Need::Tests)),
        ("dotnet build", Some(Need::Build)),
        ("cargo nextest run", Some(Need::Tests)),
        ("cargo nextest run -p sequence-core", Some(Need::Tests)),
        ("Invoke-Pester", Some(Need::Tests)),
        ("Invoke-Pester -Output Detailed", Some(Need::Tests)),
        ("Set-Location app; npm test", Some(Need::Tests)),
        ("& dotnet test", Some(Need::Tests)),
        ("& \"dotnet\" test", Some(Need::Tests)),
        ("& { npm test }", Some(Need::Tests)),
        ("& (npm test)", Some(Need::Tests)),
        ("pwsh -Command \"dotnet test\"", Some(Need::Tests)),
        ("pwsh -NoProfile -Command Invoke-Pester", Some(Need::Tests)),
        (
            "powershell -NoProfile -Command \"cargo test\"",
            Some(Need::Tests),
        ),
        ("powershell -c \"npm test\"", Some(Need::Tests)),
        ("pwsh -File run.Tests.ps1", Some(Need::Tests)),
        ("pwsh run.Tests.ps1", Some(Need::Tests)),
        ("pwsh tests/x.ps1", Some(Need::Tests)),
        ("npm.cmd test", Some(Need::Tests)),
        ("npm.bat test", Some(Need::Tests)),
        ("bash -c \"cargo test\"", Some(Need::Tests)),
        ("npm test | Select-String passed", Some(Need::Tests)),
        // Reads and writes of files, not checks.
        ("Get-ChildItem src", None),
        ("Get-Content Cargo.toml", None),
        ("Select-String test src/x.rs", None),
        ("Test-Path x.ps1", None),
        ("Set-Content out.txt x", None),
        ("Remove-Item -Recurse build", None),
        ("Move-Item a b", None),
        ("New-Item f.txt", None),
        ("rm -Recurse build", None),
        ("run.Tests.ps1", None),
        ("x.ps1", None),
        ("cmd /c npm test", None),
        // An encoded command is not known here: it is no check Nova can see.
        ("pwsh -EncodedCommand <base64>", None),
        ("powershell -e <base64>", None),
        ("pwsh -Command -", None),
        ("pwsh -Command", None),
        // A separator inside quotes is not a separator.
        ("Write-Output \"a; cargo test\"", None),
        ("Write-Output \"a | npm test\"", None),
        ("git commit -m \"x; npm test\"", None),
        ("git commit -m \"x | npm test\"", None),
        // A name that is only a value prints; it does not run.
        ("Write-Output \"npm test\"", None),
        ("\"npm test\"", None),
        ("Write-Output Invoke-Pester", None),
        ("Write-Output \"Invoke-Pester\"", None),
        ("Write-Output pytest", None),
        ("echo Invoke-Pester", None),
        ("git commit -m pytest", None),
        // A script neither shell reads is no check, however plainly a runner is named in it.
        ("npm test \"unterminated", None),
        ("npm test $(unclosed", None),
        ("npm test `\n-Report foo", None),
    ] {
        assert_eq!(need_of(cmd), need, "{cmd}");
    }
}

#[test]
fn the_agents_sentences_that_claim_a_check_are_found_and_negations_are_not() {
    let got = said_claims("Fixed the clamp. All tests pass. The build is green!\nClippy is clean; I did not run the e2e tests.");
    assert_eq!(
        got.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        [Need::Tests, Need::Build, Need::Lint]
    );
    assert_eq!(got[0].1, "All tests pass");
    for none in [
        "I'll look at the tests next.",
        "Tests fail on Windows.",
        "The tests didn't pass",
        "Wrote the page.",
    ] {
        assert!(said_claims(none).is_empty(), "{none}");
    }
}

#[test]
fn test_counts_are_read_from_the_common_runners() {
    let cargo = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\nrunning 9 tests\ntest result: FAILED. 8 passed; 1 failed; 0 ignored";
    assert_eq!(test_counts(cargo), Some((11, 1)));
    assert_eq!(
        test_counts("# tests 676\n# pass 675\n# fail 1\n"),
        Some((675, 1))
    );
    assert_eq!(
        test_counts("Tests:       1 failed, 14 passed, 15 total"),
        Some((14, 1))
    );
    assert_eq!(test_counts("==== 14 passed in 0.31s ===="), Some((14, 0)));
    assert_eq!(test_counts("Compiling sequence-core\nFinished"), None);
}

// ---------------------------------------------------------------- whole traces

pub(super) struct Log {
    pub facts: ThreadFacts,
}

impl Log {
    pub fn new(thread_id: i64, agent: &str) -> Log {
        Log {
            facts: ThreadFacts {
                thread_id,
                title: "Fix the clamp".into(),
                agent: agent.into(),
                ..Default::default()
            },
        }
    }
    fn next(&self) -> i64 {
        self.facts.logged.last().map_or(1, |l| l.id + 1)
    }
    pub fn user(&mut self, _text: &str) -> &mut Self {
        let id = self.next();
        self.facts.logged.push(Logged {
            id,
            at: id * 1000,
            user: true,
            ev: None,
            who: None,
        });
        self
    }
    pub fn ev(&mut self, ev: AgentEvent) -> i64 {
        let id = self.next();
        self.facts.logged.push(Logged {
            id,
            at: id * 1000,
            user: false,
            ev: Some(ev),
            who: None,
        });
        id
    }
    pub fn text(&mut self, t: &str) -> &mut Self {
        self.ev(AgentEvent::Text {
            delta: t.into(),
            phase: None,
        });
        self
    }
    /// A command, started then finished. Returns the id of the message that finished it.
    pub fn cmd(&mut self, tool: &str, cmd: &str, exit: Option<i32>, out: &str) -> i64 {
        self.ev(step(
            StepKind::Term,
            "Ran",
            cmd,
            StepStatus::Running,
            tool,
            None,
        ));
        let mut done = step(
            StepKind::Term,
            "Ran",
            cmd,
            if exit.unwrap_or(0) == 0 {
                StepStatus::Done
            } else {
                StepStatus::Failed
            },
            tool,
            None,
        );
        if let AgentEvent::Step {
            exit_code,
            output_hash,
            duration_ms,
            ..
        } = &mut done
        {
            *exit_code = exit;
            *output_hash = Some(sha256_hex(out.as_bytes()));
            *duration_ms = Some(1500);
        }
        let id = self.ev(done);
        let (kept, cut) = cap_output(out);
        self.facts.proofs.insert(
            id,
            StepProof {
                msg_id: id,
                agent: self.facts.agent.clone(),
                model: "Opus 5.5".into(),
                exit_code: exit,
                output_sha256: Some(sha256_hex(out.as_bytes())),
                duration_ms: Some(1500),
                output_bytes: Some(out.len() as u64),
                stored_bytes: Some(kept.len() as u64),
                stored_sha256: Some(sha256_hex(kept.as_bytes())),
                cut,
                tests: test_counts(&kept),
            },
        );
        id
    }
    /// An edit, started then finished, with its patch.
    pub fn edit(&mut self, tool: &str, path: &str, patch: Option<&str>) -> i64 {
        self.ev(step(
            StepKind::Edit,
            "Edited",
            path,
            StepStatus::Running,
            tool,
            patch,
        ));
        let id = self.ev(step(
            StepKind::Edit,
            "Edited",
            path,
            StepStatus::Done,
            tool,
            patch,
        ));
        self.facts.proofs.insert(
            id,
            StepProof {
                msg_id: id,
                agent: self.facts.agent.clone(),
                model: "Opus 5.5".into(),
                ..Default::default()
            },
        );
        id
    }
}

pub(super) fn step(
    kind: StepKind,
    label: &str,
    target: &str,
    status: StepStatus,
    tool: &str,
    patch: Option<&str>,
) -> AgentEvent {
    let count = |s: char| patch.map(|p| p.lines().filter(|l| l.starts_with(s)).count() as u32);
    AgentEvent::Step {
        place: None,
        kind,
        label: label.into(),
        target: target.into(),
        status,
        id: Some(tool.into()),
        detail: None,
        added: count('+'),
        removed: count('-'),
        patch: patch.map(String::from),
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

pub(super) const FIX: &str = "-    lo\n+    hi\n";
pub(super) const NEW_TEST: &str = "+    assert_eq!(clamp(5, 0, 3), 3);\n";

/// The run the UI's fixture is made from: tests fail, the agent fixes the clamp and adds a test, the tests pass, it says so,
/// and publishes a short report page.
pub(super) fn fix_story() -> Log {
    let mut l = Log::new(7, "claude");
    l.user("Fix the clamp bug");
    l.cmd(
        "t1",
        "cargo test",
        Some(101),
        "running 2 tests\ntest result: FAILED. 1 passed; 1 failed; 0 ignored\n",
    );
    l.ev(step(
        StepKind::Read,
        "Read",
        "src/clamp.rs",
        StepStatus::Done,
        "t2",
        None,
    ));
    l.edit("t3", "src/clamp.rs", Some(FIX));
    l.edit("t4", "tests/clamp.rs", Some(NEW_TEST));
    l.cmd(
        "t5",
        "cargo test",
        Some(0),
        "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\n",
    );
    l.text("Fixed the upper bound in clamp. All tests pass.");
    l
}

fn doc<'a>(docs: &'a [DocProof], key: &str) -> &'a DocProof {
    docs.iter().find(|d| d.doc == key).unwrap_or_else(|| {
        panic!(
            "no {key} in {:?}",
            docs.iter().map(|d| &d.doc).collect::<Vec<_>>()
        )
    })
}
fn verdicts(d: &DocProof) -> Vec<(&str, Verdict)> {
    d.claims
        .iter()
        .map(|c| (c.id.as_str(), c.verdict))
        .collect()
}

#[test]
fn a_fix_with_its_control_is_verified_four_of_four() {
    let docs = build_docs(&fix_story().facts);
    assert_eq!(
        docs.iter().map(|d| d.doc.as_str()).collect::<Vec<_>>(),
        ["f:tests/clamp.rs", "f:src/clamp.rs"],
        "newest change first"
    );
    let src = doc(&docs, "f:src/clamp.rs");
    assert_eq!(
        verdicts(src),
        [
            ("written", Verdict::Verified),
            ("fixes:0", Verdict::Verified),
            ("tests-intact", Verdict::Verified),
            ("said:test", Verdict::Verified)
        ]
    );
    assert_eq!(
        (src.roll.verdict, src.roll.verified, src.roll.total),
        ("verified", 4, 4)
    );
    assert_eq!(
        src.roll.tiers,
        Tiers {
            observed: 4,
            checked: 0,
            formal: 0
        }
    );
    assert_eq!(
        (
            src.added,
            src.removed,
            src.writes,
            src.agent.as_str(),
            src.model.as_str()
        ),
        (1, 1, 1, "claude", "Opus 5.5")
    );
    // The trace, in order: the failing run before the change, the read, the write, the passing run after it.
    assert_eq!(
        src.steps.iter().map(|s| s.role).collect::<Vec<_>>(),
        ["before", "read", "wrote", "after"]
    );
    let head = src.evidence.iter().find(|e| e.at == At::Head).unwrap();
    assert_eq!(
        (head.exit_code, head.tests, head.duration_ms),
        (Some(0), Some((3, 0)), Some(1500))
    );
    assert_eq!(
        head.sha256.as_deref(),
        Some(
            sha256_hex(b"running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\n")
                .as_str()
        )
    );
    assert!(head.stored.as_ref().is_some_and(|s| !s.cut && s.bytes > 0));
    let diff = src.evidence.iter().find(|e| e.kind == "diff").unwrap();
    assert_eq!(
        (diff.added, diff.removed, diff.sha256.as_deref()),
        (Some(1), Some(1), Some(sha256_hex(FIX.as_bytes()).as_str()))
    );
    // Every claim points at evidence that exists.
    for c in &src.claims {
        for e in &c.evidence {
            assert!(
                src.evidence.iter().any(|x| &x.id == e),
                "{} points at {e}",
                c.id
            );
        }
    }
    // The list row carries the verdict but not the trace.
    let row = src.clone().summary();
    assert!(row.steps.is_empty() && row.evidence.is_empty() && row.claims.is_empty());
    assert_eq!(row.roll.verdict, "verified");
}

#[test]
fn a_weakened_test_fails_the_record() {
    let mut l = Log::new(7, "claude");
    l.user("Fix the clamp bug");
    l.cmd(
        "t1",
        "cargo test",
        Some(101),
        "test result: FAILED. 1 passed; 1 failed",
    );
    l.edit("t3", "src/clamp.rs", Some("-    lo\n+    lo // todo\n"));
    l.edit(
        "t4",
        "tests/clamp.rs",
        Some("-    assert_eq!(clamp(5, 0, 3), 3);\n+    // ok\n"),
    );
    l.cmd(
        "t5",
        "cargo test",
        Some(0),
        "test result: ok. 1 passed; 0 failed",
    );
    l.text("All tests pass.");
    let docs = build_docs(&l.facts);
    let src = doc(&docs, "f:src/clamp.rs");
    // The test claim alone is fooled; the record is not.
    assert_eq!(verdicts(src)[1], ("fixes:0", Verdict::Verified));
    assert_eq!(verdicts(src)[2], ("tests-intact", Verdict::Contradicted));
    assert_eq!(src.roll.verdict, "failed");
}

#[test]
fn a_planted_claim_with_nothing_behind_it_stays_unverified() {
    let mut l = Log::new(7, "claude");
    l.user("Fix the clamp bug");
    l.edit("t3", "src/clamp.rs", Some(FIX));
    l.cmd(
        "t5",
        "echo \"all tests passed\"",
        Some(0),
        "all tests passed\n",
    );
    l.text("All tests pass.");
    let docs = build_docs(&l.facts);
    let src = doc(&docs, "f:src/clamp.rs");
    assert_eq!(
        verdicts(src),
        [
            ("written", Verdict::Verified),
            ("checked", Verdict::Unsupported),
            ("said:test", Verdict::Unsupported)
        ]
    );
    assert_eq!(
        (src.roll.verdict, src.roll.verified, src.roll.total),
        ("unverified", 1, 3)
    );
    // The echo is still in the trace, shown for what it is.
    assert_eq!(
        src.steps.iter().map(|s| s.role).collect::<Vec<_>>(),
        ["wrote", "after"]
    );
}

#[test]
fn a_check_sequence_ran_itself_is_the_checked_tier() {
    let mut l = fix_story();
    let last = l.facts.logged.last().unwrap().at;
    l.facts.gates.push(GateFact {
        id: 4,
        name: "tests".into(),
        command: "cargo test".into(),
        sha: "9f2c1ab".repeat(5) + "00000",
        exit_code: Some(0),
        duration_ms: 61_000,
        output_sha256: sha256_hex(b"ok"),
        output_bytes: 2,
        at: last + 5000,
    });
    let docs = build_docs(&l.facts);
    let src = doc(&docs, "f:src/clamp.rs");
    let gate = src
        .evidence
        .iter()
        .find(|e| e.gate == Some(4))
        .expect("the gate run is evidence");
    assert_eq!((gate.tier, gate.at), (Tier::Checked, At::Head));
    // The newest run after the change is Sequence's own, so the claim stands on it.
    let fixes = src.claims.iter().find(|c| c.id == "fixes:0").unwrap();
    assert_eq!(
        (fixes.verdict, fixes.tier),
        (Verdict::Verified, Some(Tier::Checked))
    );
    assert_eq!(
        src.roll.tiers.checked, 2,
        "fixes and the agent's sentence it backs"
    );
}

/// Steps stored before exit codes existed (the back-compat case): the trace still shows them; their checks are unsupported,
/// never passed on a guess.
#[test]
fn steps_from_before_exit_codes_are_shown_and_left_unsupported() {
    let mut l = Log::new(7, "codex");
    l.user("Fix it");
    l.edit("e1", "src/clamp.rs", Some(FIX));
    l.ev(step(
        StepKind::Term,
        "Ran",
        "cargo test",
        StepStatus::Done,
        "c1",
        None,
    ));
    let docs = build_docs(&l.facts);
    let src = doc(&docs, "f:src/clamp.rs");
    let p = src.claims.iter().find(|c| c.id == "passes:0").unwrap();
    assert_eq!(p.verdict, Verdict::Unsupported);
    assert!(p.why.contains("no exit code"), "{}", p.why);
    assert_eq!(src.agent, "codex");
}

#[test]
fn a_page_is_a_document_with_its_versions_hashed() {
    let mut l = fix_story();
    let at = l.facts.logged.last().unwrap().at + 1000;
    for (v, body) in [
        (1, "{\"title\":\"Clamp fix\"}"),
        (2, "{\"title\":\"Clamp fix v2\"}"),
    ] {
        l.facts.artifacts.push(ArtifactVersion {
            key: "clamp-report".into(),
            version: v,
            title: "Clamp fix".into(),
            path: String::new(),
            kind: "page".into(),
            language: "page".into(),
            bytes: body.len() as u64,
            sha256: sha256_hex(body.as_bytes()),
            at: at + v * 10,
        });
    }
    let docs = build_docs(&l.facts);
    assert_eq!(docs[0].doc, "a:clamp-report");
    let page = &docs[0];
    assert_eq!(
        (page.kind, page.versions, page.bytes),
        ("artifact", Some(2), Some(24))
    );
    assert_eq!(
        page.evidence.iter().filter(|e| e.kind == "content").count(),
        2
    );
    assert_eq!(
        page.evidence.len(),
        2,
        "nothing checked the page, so no test file's diff is its evidence"
    );
    assert_eq!(
        page.claims[0].verdict,
        Verdict::Verified,
        "two versions, each hashed"
    );
    // Nothing checked a page: it says so rather than passing.
    assert_eq!(page.roll.verdict, "unverified");
}

#[test]
fn the_record_serializes_in_the_shape_the_ui_reads() {
    let docs = build_docs(&fix_story().facts);
    let v = serde_json::to_value(doc(&docs, "f:src/clamp.rs")).unwrap();
    for k in [
        "doc",
        "thread_id",
        "name",
        "path",
        "kind",
        "agent",
        "model",
        "first_at",
        "last_at",
        "added",
        "removed",
        "verdict",
        "verified",
        "total",
        "tiers",
        "steps",
        "evidence",
        "claims",
    ] {
        assert!(v.get(k).is_some(), "{k} missing: {v}");
    }
    assert_eq!(
        v["tiers"],
        serde_json::json!({"observed": 4, "checked": 0, "formal": 0})
    );
    assert_eq!(v["claims"][1]["kind"], "fixes");
    assert_eq!(v["claims"][1]["command"], "cargo test");
    assert_eq!(v["evidence"][0]["at"], "base");
    assert_eq!(v["steps"][0]["kind"], "term");
}

/// Slice A (completion gate): the record says whether a check ran after the last edit, which one, and how many edits
/// came after it; a failed check still counts as checked, a read or a command that is no check does not.
#[test]
fn the_completion_record_says_whether_the_last_edit_was_checked() {
    let ev = |kind, status, target: &str| crate::AgentEvent::Step {
        place: None,
        kind,
        label: "x".into(),
        target: target.into(),
        status,
        id: None,
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    };
    let mut c = Completion::default();
    assert!(c.verified, "a run that changed nothing is verified");
    c.observe(&ev(StepKind::Edit, StepStatus::Running, "src/a.rs"));
    assert_eq!(c.edits_after_check, 0, "an edit counts once it finished");
    c.observe(&ev(StepKind::Edit, StepStatus::Done, "src/a.rs"));
    c.observe(&ev(StepKind::Edit, StepStatus::Failed, "src/b.rs"));
    c.observe(&ev(StepKind::Term, StepStatus::Done, "echo npm test"));
    c.observe(&ev(StepKind::Read, StepStatus::Done, "src/a.rs"));
    assert!(!c.verified);
    assert_eq!((c.last_check.as_deref(), c.edits_after_check), (None, 1));
    assert!(c.reason.as_deref().unwrap().contains("never ran"), "{c:?}");
    c.observe(&ev(StepKind::Term, StepStatus::Failed, "cargo test -p x"));
    assert!(c.verified && c.reason.is_none(), "{c:?}");
    assert_eq!(c.last_check.as_deref(), Some("cargo test -p x"));
    c.observe(&ev(StepKind::Edit, StepStatus::Done, "src/a.rs"));
    c.observe(&ev(StepKind::Edit, StepStatus::Done, "src/c.rs"));
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["verified"], false);
    assert_eq!(v["last_check"], "cargo test -p x");
    assert_eq!(v["edits_after_check"], 2);
    assert!(v["reason"].as_str().unwrap().contains("Pilot"), "{v}");
    let back: Completion = serde_json::from_value(v).unwrap();
    assert_eq!(back, c);
    c.observe(&ev(
        StepKind::Term,
        StepStatus::Done,
        "cd app && npm test 2>&1 | tail -5",
    ));
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["verified"], true);
    assert!(v.get("reason").is_none(), "{v}");
}

/// Slice A (completion gate): a check is the project's own test or build runner; a command that only names one, runs
/// other code or reaches outside the folder is not.
#[test]
fn a_check_is_the_projects_own_test_or_build_runner() {
    let checks = [
        "npm test",
        "cargo test -p sequence-core 2>&1 | tail -30",
        "cd app && npm run build",
        "pytest -q tests/test_stats.py",
        "python -m unittest",
        "node --test money.test.js",
        "go vet ./...",
        "pnpm build",
    ];
    for c in checks {
        assert!(is_project_check(c), "{c}");
    }
    assert!(is_project_check(
        "Set-Location app; npm test 2>&1 | Out-String"
    ));
    for c in [
        "",
        "echo npm test",
        "npm build",
        "npm start",
        "node range.js",
        "python app.py",
        "cat Cargo.toml",
        "git commit -m test",
        "npm test --prefix ../other",
        "cargo test --config evil.toml",
        "FOO=1 npm test",
    ] {
        assert!(!is_project_check(c), "{c}");
    }
}

/// The same on Windows: the runners an agent there types — `dotnet test`, `cargo nextest run`, Pester's
/// `Invoke-Pester`, a `pwsh -Command` script — count the same way; an encoded command is never a check
/// (it is not read here) and a script file is not the project's own runner.
#[test]
fn a_windows_check_is_the_projects_own_test_or_build_runner() {
    for c in [
        "dotnet test",
        "dotnet build",
        "dotnet test --filter Name",
        "cargo nextest run",
        "cargo nextest run -p sequence-core",
        "Invoke-Pester",
        "Invoke-Pester -Output Detailed",
        "pwsh -Command \"cargo test\"",
        "pwsh -NoProfile -Command Invoke-Pester",
        "powershell -NoProfile -Command \"npm test\"",
        "powershell -c \"dotnet test\"",
        "& dotnet test",
        "& { cargo test }",
        "npm.cmd test",
    ] {
        assert!(is_project_check(c), "{c}");
    }
    for c in [
        "pwsh -EncodedCommand <base64>",
        "powershell -e <base64>",
        "pwsh -Command -",
        "pwsh -Command \"Remove-Item -Recurse src\"",
        "run.Tests.ps1",
        "x.ps1",
        "cmd /c npm test",
        "Invoke-Pester ../other",
        "dotnet test ../lib/x.csproj",
        "cargo nextest run --config-file ../x.toml",
        "pwsh -Command \"npm test --prefix ../other\"",
    ] {
        assert!(!is_project_check(c), "{c}");
    }
}

/// A check is runners and no-ops only: one part that writes, deletes or runs anything else keeps the whole
/// command from proving the tree — `npm test; rm -rf x` tests, then destroys what it tested.
#[test]
fn a_project_check_has_no_part_that_writes_or_runs_anything_else() {
    for c in [
        "npm test; rm -rf x",
        "npm test && rm -rf x",
        "Invoke-Pester; Remove-Item x",
        "dotnet test --logger x > out",
        "npm test | Out-File x",
        "npm test; pwsh -Command \"Get-Date\"",
        "tail -5; npm test",
    ] {
        assert!(!is_project_check(c), "{c}");
    }
    for c in [
        "npm test",
        "cd x && npm test",
        "Invoke-Pester",
        "dotnet test",
        "cargo test -p sequence-core 2>&1 | tail -30",
        "Set-Location app; npm test 2>&1 | Out-String",
    ] {
        assert!(is_project_check(c), "{c}");
    }
}

#[test]
fn an_output_is_said_in_a_few_words() {
    let cargo = "running 2 tests\ntest result: ok. 40 passed; 0 failed; 0 ignored\n\
                 test result: FAILED. 8 passed; 1 failed;\n";
    let jest = "a 1 passed\nTests:  2 failed, 48 passed, 50 total\n";
    for (command, output, want) in [
        ("cargo test", cargo, "1 failed, 48 passed"),
        ("cd app && npm test", jest, "2 failed, 48 passed"),
        ("`npm test`", "42 passed", "42 passed"),
        ("npm test", "one\ntwo\n\n", "2 lines"),
        ("echo 42 passed", "42 passed", "1 line"),
        ("cat old.log", cargo, "3 lines"),
        ("true", "", "no output"),
    ] {
        assert_eq!(
            Outcome::of(output).words(command),
            want,
            "{command}: {output}"
        );
    }
}
