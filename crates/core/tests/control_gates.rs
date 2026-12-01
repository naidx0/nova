//! Control plane storage, CI style gates (git hooks), skills discovery and the rules files.
//! Git is the real git; the gate commands are plain `exit` / `echo` so no vendor CLI is involved.
use sequence_core::control::{ControlItem, Gate, NewGateRun};
use sequence_core::gatehook::{self, MARKER};
use sequence_core::process::hide_console;
use sequence_core::skills::{list_skills, parse_skill_md};
use sequence_core::{projectfiles, Store};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqtest-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let mut c = Command::new("git");
    hide_console(&mut c);
    let o = c
        .current_dir(dir)
        // Never the machine's global or system git config (signing, hooks path, templates): a test owns its specimen.
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .expect("git must be installed to run these tests");
    (
        o.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    )
}

/// A repo on branch main with one commit, plus a bare remote named origin.
fn repo() -> (Tmp, PathBuf, PathBuf) {
    let t = Tmp::new("repo");
    let work = t.0.join("work");
    let remote = t.0.join("remote.git");
    std::fs::create_dir_all(&work).unwrap();
    assert!(
        git(
            &t.0,
            &["init", "--bare", "-b", "main", remote.to_str().unwrap()]
        )
        .0
    );
    assert!(git(&work, &["init", "-b", "main"]).0);
    std::fs::write(work.join("a.txt"), "a\n").unwrap();
    assert!(git(&work, &["add", "a.txt"]).0);
    assert!(git(&work, &["commit", "-m", "first"]).0);
    assert!(
        git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()]
        )
        .0
    );
    (t, work, remote)
}

fn gate(name: &str, event: &str, branch: &str, command: &str) -> Gate {
    Gate {
        id: String::new(),
        name: name.into(),
        event: event.into(),
        branch: branch.into(),
        command: command.into(),
        timeout_secs: 30,
        blocking: true,
        enabled: true,
        run_on_settle: false,
    }
}

fn item(kind: &str, name: &str) -> ControlItem {
    ControlItem {
        id: String::new(),
        kind: kind.into(),
        name: name.into(),
        detail: String::new(),
        agent: String::new(),
        enabled: true,
        data: json!({}),
        created_at: 0,
        updated_at: 0,
    }
}

// ---- items ----

#[test]
fn control_items_round_trip_update_toggle_delete_and_stay_inside_their_project() {
    let s = Store::memory_db().unwrap();
    let mut a = item("automation", "Nightly tests");
    a.agent = "claude".into();
    a.detail = "Every day at 2:00 AM".into();
    a.data = json!({ "trigger": { "kind": "schedule", "freq": "daily", "time": "02:00" }, "prompt": "Run the tests" });
    let saved = s.control_put("p1", &a).unwrap();
    assert!(!saved.id.is_empty());
    assert_eq!(saved.data["trigger"]["time"], "02:00");
    let other = s.control_put("p1", &item("automation", "Second")).unwrap();
    assert_ne!(saved.id, other.id, "two new items never share an id");
    assert!(
        s.control_items("p2", "automation").unwrap().is_empty(),
        "another project sees nothing"
    );
    assert!(
        s.control_items("p1", "cap").unwrap().is_empty(),
        "another kind sees nothing"
    );

    let mut edit = saved.clone();
    edit.name = "Nightly test run".into();
    edit.enabled = false;
    let again = s.control_put("p1", &edit).unwrap();
    assert_eq!(
        (again.id.as_str(), again.name.as_str(), again.enabled),
        (saved.id.as_str(), "Nightly test run", false)
    );
    assert_eq!(
        again.created_at, saved.created_at,
        "an edit keeps the creation time"
    );
    assert_eq!(s.control_items("p1", "automation").unwrap().len(), 2);

    assert!(s.control_set_enabled("p1", &saved.id, true).unwrap());
    assert!(s.control_items("p1", "automation").unwrap()[0].enabled);
    assert!(!s.control_set_enabled("p1", "nope", true).unwrap());
    assert!(s.control_delete("p1", &saved.id).unwrap());
    assert!(
        !s.control_delete("p1", &saved.id).unwrap(),
        "second delete finds nothing"
    );
    assert_eq!(s.control_items("p1", "automation").unwrap().len(), 1);
}

// ---- one project, several spellings ----

/// The page saves under the folder as picked (`C:\Users\x\proj`); a finished chat looks its gates up by the folder
/// `canonicalize` resolved (`\\?\C:\Users\x\proj`). Both spellings, and a forward-slash one with a trailing slash, are one
/// project (`store::project_key`). Each pair is tried both ways round.
const PLAIN: &str = r"C:\Users\x\proj";
const VERBATIM: &str = r"\\?\C:\Users\x\proj";
const SLASHED: &str = "C:/Users/x/proj/";

fn spellings() -> Vec<(&'static str, &'static str)> {
    let mut pairs = vec![(PLAIN, VERBATIM), (VERBATIM, PLAIN), (PLAIN, SLASHED)];
    if cfg!(windows) {
        // Windows folders ignore case.
        pairs.push((PLAIN, r"\\?\c:\users\X\PROJ"));
    }
    pairs
}

fn run_of(gate_id: &str) -> NewGateRun {
    NewGateRun {
        gate_id: gate_id.into(),
        event: "settle".into(),
        branch: "settle".into(),
        sha: String::new(),
        exit_code: Some(0),
        outcome: "pass".into(),
        blocked: false,
        duration_ms: 1,
        output: String::new(),
        source: "settle".into(),
        at: 1,
    }
}

#[test]
fn gates_saved_for_a_plain_path_are_found_through_the_verbatim_path_and_back() {
    for (saved_as, asked_as) in spellings() {
        let s = Store::memory_db().unwrap();
        let g = s
            .gate_put(
                saved_as,
                &Gate {
                    run_on_settle: true,
                    ..gate("Tests", "push", "main", "exit 0")
                },
            )
            .unwrap();
        assert_eq!(
            s.gates(asked_as).unwrap(),
            vec![g.clone()],
            "saved as {saved_as}, asked as {asked_as}"
        );
        // Negative controls: a sibling folder that shares the prefix, and another project, see nothing.
        assert!(s.gates(r"\\?\C:\Users\x\proj2").unwrap().is_empty());
        assert!(s.gates(r"C:\Users\x\other").unwrap().is_empty());

        // A settle result stored under one spelling is in the other's history, under the gate's own name.
        let id = s.gate_record_run(asked_as, &run_of(&g.id)).unwrap();
        let runs = s.gate_runs(saved_as, 5).unwrap();
        assert_eq!(
            runs.iter()
                .map(|r| (r.id, r.gate_name.as_str(), r.command.as_str()))
                .collect::<Vec<_>>(),
            vec![(id, "Tests", "exit 0")],
            "saved as {saved_as}, recorded as {asked_as}"
        );

        // An edit and a delete through the other spelling change the one row: never a second gate with the same id.
        let edited = s
            .gate_put(
                asked_as,
                &Gate {
                    command: "exit 1".into(),
                    ..g.clone()
                },
            )
            .unwrap();
        assert_eq!(s.gates(saved_as).unwrap(), vec![edited.clone()]);
        assert_eq!(s.gates(asked_as).unwrap(), vec![edited]);
        assert!(s.gate_delete(asked_as, &g.id).unwrap());
        assert!(s.gates(saved_as).unwrap().is_empty());
    }
}

/// "Fail over to another agent" is the other setting the page saves under the picked folder and a turn reads under the
/// canonical one (`start_turn`).
#[test]
fn failover_saved_for_a_plain_path_is_found_through_the_verbatim_path_and_back() {
    for (saved_as, asked_as) in spellings() {
        let s = Store::memory_db().unwrap();
        s.set_failover(saved_as, true).unwrap();
        assert!(
            s.failover_enabled(asked_as).unwrap(),
            "saved as {saved_as}, asked as {asked_as}"
        );
        assert!(!s.failover_enabled(r"C:\Users\x\proj2").unwrap());
        s.set_failover(asked_as, false).unwrap();
        assert!(!s.failover_enabled(saved_as).unwrap());
        s.set_failover(asked_as, true).unwrap();
        assert!(s.failover_enabled(saved_as).unwrap());
    }
}

#[test]
fn control_put_rejects_bad_input_and_cannot_change_another_kinds_row() {
    let s = Store::memory_db().unwrap();
    assert!(s.control_put("p", &item("bogus", "x")).is_err());
    assert!(s.control_put("p", &item("cap", "   ")).is_err());
    let cap = s
        .control_put("p", &item("cap", "Always ask before"))
        .unwrap();
    let mut hijack = item("automation", "Not a cap");
    hijack.id = cap.id.clone();
    assert!(
        s.control_put("p", &hijack).is_err(),
        "the id belongs to a cap"
    );
    assert_eq!(
        s.control_items("p", "cap").unwrap()[0].name,
        "Always ask before"
    );
}

// ---- gates ----

#[test]
fn gate_definition_schema_accepts_valid_input() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas/gate.json");
    let schema: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["type"], "object");
    assert_eq!(
        schema["required"],
        json!(["name", "event", "branch", "command"])
    );
    for field in ["id", "name", "event", "branch", "command"] {
        assert_eq!(schema["properties"][field]["type"], "string");
    }
    for field in ["blocking", "enabled", "run_on_settle"] {
        assert_eq!(schema["properties"][field]["type"], "boolean");
    }
    assert_eq!(
        schema["properties"]["timeout_secs"],
        json!({"type": "integer", "minimum": 0, "maximum": 4294967295_u64})
    );
    let value =
        json!({"name": "Lint", "event": "push", "branch": "main", "command": "true", "extra": 1});
    let g = sequence_core::control::validate_gate_definition(&value).unwrap();
    assert_eq!(g.id, "");
    assert_eq!(g.timeout_secs, 120);
    assert!(g.blocking && g.enabled && !g.run_on_settle);
    let saved = Store::memory_db().unwrap().gate_put("p", &g).unwrap();
    assert_eq!(saved.name, "Lint");
}

#[test]
fn gate_definition_schema_names_invalid_fields() {
    let valid = json!({"name": "Lint", "event": "push", "branch": "main", "command": "true"});
    for field in ["name", "event", "branch", "command"] {
        let mut value = valid.clone();
        value.as_object_mut().unwrap().remove(field);
        assert!(sequence_core::control::validate_gate_definition(&value)
            .unwrap_err()
            .contains(field));
    }
    for (field, bad) in [
        ("id", json!(1)),
        ("name", json!(false)),
        ("event", json!(null)),
        ("branch", json!(1)),
        ("command", json!([])),
        ("timeout_secs", json!(-1)),
        ("timeout_secs", json!(4294967296_u64)),
        ("timeout_secs", json!(1.5)),
        ("timeout_secs", json!("120")),
        ("blocking", json!(1)),
        ("enabled", json!(null)),
        ("run_on_settle", json!("true")),
    ] {
        let mut value = valid.clone();
        value[field] = bad;
        assert!(
            sequence_core::control::validate_gate_definition(&value)
                .unwrap_err()
                .contains(field),
            "{field}"
        );
    }
    assert!(sequence_core::control::validate_gate_definition(&json!(null)).is_err());
    let mut value = valid;
    value["event"] = json!("invalid");
    let g = sequence_core::control::validate_gate_definition(&value).unwrap();
    assert!(Store::memory_db()
        .unwrap()
        .gate_put("p", &g)
        .unwrap_err()
        .contains("event"));
}

#[test]
fn gate_validation_names_what_is_wrong() {
    let s = Store::memory_db().unwrap();
    for (g, why) in [
        (gate("", "push", "main", "true"), "name"),
        (gate("x", "tag", "main", "true"), "event"),
        (gate("x", "push", "", "true"), "branch"),
        (gate("x", "push", "a b", "true"), "branch"),
        (gate("x", "push", "main", ""), "command"),
        (gate("x", "push", "main", "a\nb"), "command"),
        (gate("x", "push", "main", "a\tb"), "command"),
    ] {
        assert!(s.gate_put("p", &g).is_err(), "{why} should be refused");
    }
    let mut g = gate("x", "push", "main", "true");
    g.timeout_secs = 0;
    assert!(s.gate_put("p", &g).is_err());
    // A merge cannot be stopped after the fact, so it never claims to block.
    let m = s
        .gate_put("p", &gate("after merge", "merge", "main", "true"))
        .unwrap();
    assert!(!m.blocking);
    assert_eq!(s.gates("p").unwrap(), vec![m.clone()]);
    assert!(s.gate_delete("p", &m.id).unwrap());
    assert!(s.gates("p").unwrap().is_empty());
}

#[test]
fn settle_checks_are_opt_in_and_summary_records_round_trip() {
    let s = Store::memory_db().unwrap();
    let default = s
        .gate_put("p", &gate("Typecheck", "push", "main", "npm test"))
        .unwrap();
    assert!(!default.run_on_settle, "existing gate behavior is opt-out");
    let opted = Gate {
        run_on_settle: true,
        ..default
    };
    s.gate_put("p", &opted).unwrap();
    assert!(s.gates("p").unwrap()[0].run_on_settle);
    let execution = NewGateRun {
        gate_id: opted.id.clone(),
        event: "settle".into(),
        branch: "settle".into(),
        sha: String::new(),
        exit_code: Some(0),
        outcome: "pass".into(),
        blocked: false,
        duration_ms: 1,
        output: String::new(),
        source: "settle".into(),
        at: 1,
    };
    let mut changed = opted.clone();
    changed.command = "npm run test:next".into();
    s.gate_put("p", &changed).unwrap();
    let gate_run_id = s
        .gate_record_run_with_snapshot("p", &execution, Some((&opted.name, &opted.command)))
        .unwrap();
    assert_eq!(s.gate_runs("p", 1).unwrap()[0].id, gate_run_id);
    assert_eq!(s.gate_runs("p", 1).unwrap()[0].command, "npm test");

    let summary = sequence_core::settle::SettleSummary::build(
        sequence_core::settle::RunStatus::Finished,
        vec![sequence_core::settle::CheckEvidence {
            id: "gate-1".into(),
            name: "Typecheck".into(),
            status: sequence_core::settle::CheckStatus::Passed,
            exit_code: Some(0),
            evidence_id: Some("gate-run:1".into()),
            detail: None,
        }],
        vec![],
        vec![],
    );
    let thread = s.create_thread("settle", "claude", None).unwrap();
    let saved = s.record_settle_summary(thread, "run-1", &summary).unwrap();
    assert_eq!(saved.summary, summary);
    assert_eq!(
        s.settle_summary(thread, "run-1").unwrap(),
        Some(saved.clone())
    );
    assert_eq!(s.latest_settle_summary(thread).unwrap(), Some(saved));
}

#[test]
fn a_gate_id_is_one_plain_token() {
    let s = Store::memory_db().unwrap();
    for bad in [
        "a
b",
        "a	b",
        "a b",
        "a/b",
        "..",
        "a.b",
        "é",
        &"x".repeat(65),
        "lint
push	*	30	1	Injected	echo injected",
    ] {
        let mut g = gate("Lint", "push", "main", "true");
        g.id = bad.into();
        assert!(s.gate_put("p", &g).is_err(), "{bad:?} must be refused");
    }
    assert!(s.gates("p").unwrap().is_empty());
    for good in ["lint", "gate-1a2b", "Lint_2", &"x".repeat(64)] {
        let mut g = gate("Lint", "push", "main", "true");
        g.id = good.into();
        assert_eq!(s.gate_put("p", &g).unwrap().id, good);
    }
}

#[test]
fn gate_config_lists_only_enabled_gates_on_one_line_each() {
    let s = Store::memory_db().unwrap();
    let a = s
        .gate_put("p", &gate("Quick\tcheck", "push", "main", "npm test"))
        .unwrap();
    let mut off = gate("Off", "push", "*", "true");
    off.enabled = false;
    s.gate_put("p", &off).unwrap();
    let tsv = gatehook::config_tsv(&s.gates("p").unwrap());
    assert_eq!(tsv.lines().count(), 1);
    assert_eq!(
        tsv,
        format!("{}\tpush\tmain\t30\t1\tQuick check\tnpm test\n", a.id)
    );
}

#[test]
fn hook_scripts_are_lf_only_marked_and_carry_their_event() {
    for (name, event) in gatehook::HOOKS {
        let s = gatehook::hook_script(event);
        assert!(s.starts_with("#!/bin/sh\n"), "{name}");
        assert!(s.lines().nth(1) == Some(MARKER), "{name}: marker on line 2");
        assert!(!s.contains('\r') && !s.contains('\u{b7}'));
        assert!(s.contains(&format!("EVENT=\"{event}\"")));
    }
}

#[test]
fn bounded_hook_install_embeds_the_sidecar_and_keeps_v1_hooks_managed() {
    let (_t, work, _) = repo();
    let helper_dir = Tmp::new("bounded-helper");
    let helper = helper_dir.0.join("seqd'helper");
    std::fs::write(&helper, "fake helper").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let result = gatehook::hook_install_bounded(
        &work,
        &[gate("Check", "push", "main", "exit 0")],
        true,
        &helper,
    )
    .unwrap();
    assert!(result.installed);
    assert!(result.bounded);
    let script = std::fs::read_to_string(work.join(".git/hooks/pre-push")).unwrap();
    assert!(script.lines().nth(1) == Some(gatehook::BOUNDED_MARKER));
    // Git runs hooks under POSIX sh, which on Windows takes the drive path with forward slashes.
    let shown = helper.to_string_lossy();
    #[cfg(windows)]
    let shown = shown.replace('\\', "/");
    let quoted_path = shown.replace('\'', "'\\''");
    assert!(
        script.contains(&format!("SEQD='{quoted_path}'")),
        "{script}"
    );
    assert!(script.contains("gate-hook --project"));
    assert!(script.contains("run_event"));
    assert!(
        !script.contains("gates.tsv") && !script.contains("$CFG"),
        "v2 shell delegates all config reads to seqd"
    );
    assert!(!script.contains("timeout \"$SECS\"") && !script.contains(">\"$LOG\""));
    assert!(gatehook::hook_status(&work).installed);

    // The marker from the old self-contained script remains ours for upgrade and removal.
    let old = work.join(".git/hooks/post-merge");
    std::fs::write(&old, gatehook::hook_script("merge")).unwrap();
    let legacy_mix = gatehook::hook_status(&work);
    assert!(legacy_mix.installed);
    assert!(
        !legacy_mix.bounded,
        "v1 ownership is visible but not reported bounded"
    );
    let removed = gatehook::hook_remove(&work).unwrap();
    assert!(!removed.installed);
}

#[test]
fn bounded_hook_install_refuses_a_missing_sidecar_before_writing_hooks() {
    let (_t, work, _) = repo();
    let missing = std::env::temp_dir().join(format!("seqd-missing-{}", std::process::id()));
    let error = gatehook::hook_install_bounded(
        &work,
        &[gate("Check", "push", "main", "exit 0")],
        true,
        &missing,
    )
    .unwrap_err();
    assert!(error.contains("helper is missing"), "{error}");
    assert!(!work.join(".git/hooks/pre-push").exists());
}

/// Windows: a junction in place of the gate folder (no administrator right needed to make one) is refused before any
/// hook is written, and nothing is written through it.
#[cfg(windows)]
#[test]
fn gate_files_are_never_written_through_a_junction_on_windows() {
    let (_t, work, _) = repo();
    let gates = [gate("Check", "push", "main", "exit 0")];
    let common = work.join(".git");
    let outside = work.with_file_name("gate-junction-outside");
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("gates.tsv"), "outside sentinel").unwrap();
    let mut mklink = std::process::Command::new("cmd");
    sequence_core::process::hide_console(&mut mklink);
    let made = mklink
        .args(["/C", "mklink", "/J"])
        .arg(common.join("sequence-gates"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(gatehook::sync_config(&work, &gates).is_err());
    assert!(gatehook::hook_install(&work, &gates, true).is_err());
    assert!(
        !common.join("hooks/pre-push").exists(),
        "an unsafe gate folder fails before hook installation"
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("gates.tsv")).unwrap(),
        "outside sentinel"
    );
    std::fs::remove_dir(common.join("sequence-gates")).unwrap();
    gatehook::hook_install(&work, &gates, true).unwrap();
    assert!(
        std::fs::read_to_string(common.join("sequence-gates/gates.tsv"))
            .unwrap()
            .contains("exit 0")
    );
    let _ = std::fs::remove_dir_all(outside);
}

#[cfg(unix)]
#[test]
fn gate_config_sync_rejects_parent_symlink_and_atomically_replaces_final_symlink() {
    let (_t, work, _) = repo();
    let gates = [gate("Check", "push", "main", "exit 0")];
    let common = work.join(".git");
    let outside = work.with_file_name("gate-config-outside");
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("gates.tsv"), "outside sentinel").unwrap();

    std::os::unix::fs::symlink(&outside, common.join("sequence-gates")).unwrap();
    assert!(gatehook::sync_config(&work, &gates).is_err());
    assert!(gatehook::hook_install(&work, &gates, true).is_err());
    assert!(
        !common.join("hooks/pre-push").exists(),
        "unsafe gate folder must fail before hook installation"
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("gates.tsv")).unwrap(),
        "outside sentinel"
    );
    std::fs::remove_file(common.join("sequence-gates")).unwrap();
    std::fs::create_dir(common.join("sequence-gates")).unwrap();

    std::os::unix::fs::symlink(
        outside.join("gates.tsv"),
        common.join("sequence-gates/gates.tsv"),
    )
    .unwrap();
    gatehook::sync_config(&work, &gates).unwrap();
    assert_eq!(
        std::fs::read_to_string(outside.join("gates.tsv")).unwrap(),
        "outside sentinel"
    );
    assert!(
        !std::fs::symlink_metadata(common.join("sequence-gates/gates.tsv"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        std::fs::read_to_string(common.join("sequence-gates/gates.tsv"))
            .unwrap()
            .contains("exit 0")
    );
    let _ = std::fs::remove_dir_all(outside);
}

#[test]
fn unfinished_hook_claim_is_reported_and_never_replayed_automatically() {
    let (_t, work, _) = repo();
    let store = Store::memory_db().unwrap();
    let run = NewGateRun {
        gate_id: "fixture".into(),
        event: "push".into(),
        branch: "main".into(),
        sha: "abc".into(),
        exit_code: Some(1),
        outcome: "fail".into(),
        blocked: true,
        duration_ms: 1,
        output: "failure".into(),
        source: "hook".into(),
        at: 1,
    };
    store.gate_record_run("p", &run).unwrap();
    let dir = work.join(".git/sequence-gates/runs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(".gate-ingest-crash.processing"),
        "version=2\ngate=fixture\nevent=push\nbranch=main\nsha=abc\nexit=1\noutcome=fail\nblocked=1\nms=1\n--\nfailure\n",
    )
    .unwrap();
    let error = gatehook::ingest(&store, "p", &work).unwrap_err();
    assert!(error.contains("unfinished gate-result claim"), "{error}");
    let again = gatehook::ingest(&store, "p", &work).unwrap_err();
    assert!(again.contains("unfinished gate-result claim"), "{again}");
    assert_eq!(store.gate_runs("p", 10).unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn gate_ingest_canonicalizes_relative_project_paths_before_descriptor_operations() {
    let (_t, work, _) = repo();
    let store = Store::memory_db().unwrap();
    let gate = store
        .gate_put("relative-project", &gate("Quick", "push", "main", "true"))
        .unwrap();
    gatehook::hook_install(&work, &store.gates("relative-project").unwrap(), true).unwrap();
    let runs = work.join(".git/sequence-gates/runs");
    std::fs::write(
        runs.join(format!("relative-{}.rec", gate.id)),
        format!(
            "version=2\ngate={}\nevent=push\nbranch=main\nsha=abc\nexit=0\noutcome=pass\nblocked=0\nms=1\n--\nfixture\n",
            gate.id
        ),
    )
    .unwrap();

    let cwd = std::env::current_dir().unwrap();
    let from: Vec<_> = cwd
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    let to: Vec<_> = work
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut relative = std::path::PathBuf::new();
    for _ in common..from.len() {
        relative.push("..");
    }
    for part in to.iter().skip(common) {
        relative.push(part);
    }
    assert!(!relative.is_absolute());
    assert_eq!(
        gatehook::ingest(&store, "relative-project", &relative).unwrap(),
        1
    );
    assert_eq!(store.gate_runs("relative-project", 10).unwrap().len(), 1);
}

#[test]
fn install_needs_confirmation_and_never_replaces_a_foreign_hook() {
    let (_t, work, _r) = repo();
    let gates = vec![gate("g", "push", "main", "exit 0")];
    let before = gatehook::hook_status(&work);
    assert!(before.is_repo && !before.installed && before.foreign.is_empty());
    assert_eq!(
        before.files,
        vec![".git/hooks/pre-push", ".git/hooks/post-merge"],
        "paths are shown relative to the repository"
    );
    assert!(
        gatehook::hook_install(&work, &gates, false).is_err(),
        "no confirmation, no files"
    );
    assert!(!work.join(".git/hooks/pre-push").exists());

    std::fs::write(work.join(".git/hooks/pre-push"), "#!/bin/sh\necho mine\n").unwrap();
    let e = gatehook::hook_install(&work, &gates, true).unwrap_err();
    assert!(e.contains("pre-push"), "{e}");
    assert_eq!(
        std::fs::read_to_string(work.join(".git/hooks/pre-push")).unwrap(),
        "#!/bin/sh\necho mine\n"
    );
    assert!(
        !work.join(".git/hooks/post-merge").exists(),
        "nothing is written when one hook is foreign"
    );
    assert_eq!(
        gatehook::hook_status(&work).foreign,
        vec!["pre-push".to_string()]
    );

    // Removing never deletes a hook we did not write.
    gatehook::hook_remove(&work).unwrap();
    assert!(work.join(".git/hooks/pre-push").exists());
}

#[cfg(unix)]
#[test]
fn bounded_install_refuses_marker_bearing_hook_symlink_without_touching_target() {
    let (_t, work, _) = repo();
    let outside = work.with_file_name("foreign-hook-target");
    let sentinel = format!("#!/bin/sh\n{}\ncustom body\n", gatehook::MARKER);
    std::fs::write(&outside, &sentinel).unwrap();
    let hook = work.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, &hook).unwrap();
    let dangling_target = outside.with_file_name("missing-hook-target");
    let dangling = work.join(".git/hooks/post-merge");
    std::os::unix::fs::symlink(&dangling_target, &dangling).unwrap();

    let status = gatehook::hook_status(&work);
    assert_eq!(status.foreign, vec!["pre-push", "post-merge"]);
    let helper_dir = Tmp::new("symlink-hook-sidecar");
    let helper = helper_dir.0.join("seqd");
    std::fs::write(&helper, "fake helper").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(gatehook::hook_install_bounded(&work, &[], true, &helper).is_err());
    assert_eq!(std::fs::read_to_string(outside).unwrap(), sentinel);
    assert_eq!(std::fs::read_link(dangling).unwrap(), dangling_target);
}

#[test]
fn not_a_repo_is_reported_not_crashed() {
    let t = Tmp::new("plain");
    let st = gatehook::hook_status(&t.0);
    assert!(!st.is_repo);
    assert!(gatehook::hook_install(&t.0, &[], true).is_err());
}

#[test]
fn a_failing_blocking_gate_stops_the_push_and_the_result_reaches_the_store() {
    let (_t, work, remote) = repo();
    let s = Store::memory_db().unwrap();
    let bad = s
        .gate_put(
            "p",
            &gate("Typecheck", "push", "main", "echo broken && exit 3"),
        )
        .unwrap();
    let st = gatehook::hook_install(&work, &s.gates("p").unwrap(), true).unwrap();
    assert!(st.installed);

    let (ok, out) = git(&work, &["push", "origin", "main"]);
    assert!(!ok, "the push must be refused: {out}");
    assert!(out.contains("Typecheck") && out.contains("failed"), "{out}");
    let (_, remote_refs) = git(&remote, &["branch", "--list"]);
    assert!(
        remote_refs.trim().is_empty(),
        "nothing reached the remote: {remote_refs}"
    );

    assert_eq!(gatehook::ingest(&s, "p", &work).unwrap(), 1);
    let runs = s.gate_runs("p", 10).unwrap();
    assert_eq!(runs.len(), 1);
    let r = &runs[0];
    assert_eq!(
        (
            r.gate_id.as_str(),
            r.gate_name.as_str(),
            r.event.as_str(),
            r.branch.as_str()
        ),
        (bad.id.as_str(), "Typecheck", "push", "main")
    );
    assert_eq!(
        (
            r.exit_code,
            r.outcome.as_str(),
            r.blocked,
            r.source.as_str()
        ),
        (Some(3), "fail", true, "hook")
    );
    assert!(r.output.contains("broken"), "{:?}", r.output);
    assert_eq!(r.sha.len(), 40);
    assert_eq!(
        gatehook::ingest(&s, "p", &work).unwrap(),
        0,
        "a result is recorded once"
    );

    // Switch the gate to report only: the same failure no longer stops the push.
    let mut soft = bad.clone();
    soft.blocking = false;
    s.gate_put("p", &soft).unwrap();
    gatehook::sync_config(&work, &s.gates("p").unwrap()).unwrap();
    let (ok, out) = git(&work, &["push", "origin", "main"]);
    assert!(ok, "report only does not block: {out}");
    gatehook::ingest(&s, "p", &work).unwrap();
    let newest = &s.gate_runs("p", 1).unwrap()[0];
    assert_eq!((newest.outcome.as_str(), newest.blocked), ("fail", false));
}

#[test]
fn a_passing_gate_lets_the_push_through_and_other_branches_and_disabled_gates_do_not_run() {
    let (_t, work, _r) = repo();
    let s = Store::memory_db().unwrap();
    s.gate_put("p", &gate("Main only", "push", "main", "exit 0"))
        .unwrap();
    s.gate_put("p", &gate("Release only", "push", "release/*", "exit 1"))
        .unwrap();
    let mut off = gate("Disabled", "push", "*", "exit 1");
    off.enabled = false;
    s.gate_put("p", &off).unwrap();
    gatehook::hook_install(&work, &s.gates("p").unwrap(), true).unwrap();

    let (ok, out) = git(&work, &["push", "origin", "main"]);
    assert!(ok, "{out}");
    assert_eq!(
        gatehook::ingest(&s, "p", &work).unwrap(),
        1,
        "only the matching enabled gate ran"
    );
    let r = &s.gate_runs("p", 5).unwrap()[0];
    assert_eq!(
        (
            r.gate_name.as_str(),
            r.outcome.as_str(),
            r.exit_code,
            r.blocked
        ),
        ("Main only", "pass", Some(0), false)
    );

    // Negative control: a branch matching the release pattern runs the failing gate and is refused.
    assert!(git(&work, &["checkout", "-b", "release/1"]).0);
    let (ok, _) = git(&work, &["push", "origin", "release/1"]);
    assert!(!ok);
    gatehook::ingest(&s, "p", &work).unwrap();
    assert_eq!(s.gate_runs("p", 1).unwrap()[0].gate_name, "Release only");
}

#[test]
fn a_merge_gate_runs_after_the_merge_and_only_reports() {
    let (_t, work, _r) = repo();
    let s = Store::memory_db().unwrap();
    s.gate_put("p", &gate("After merge", "merge", "main", "exit 4"))
        .unwrap();
    gatehook::hook_install(&work, &s.gates("p").unwrap(), true).unwrap();
    assert!(git(&work, &["checkout", "-b", "feat"]).0);
    std::fs::write(work.join("b.txt"), "b\n").unwrap();
    assert!(git(&work, &["add", "b.txt"]).0);
    assert!(git(&work, &["commit", "-m", "feat"]).0);
    assert!(git(&work, &["checkout", "main"]).0);
    std::fs::write(work.join("c.txt"), "c\n").unwrap();
    assert!(git(&work, &["add", "c.txt"]).0);
    assert!(git(&work, &["commit", "-m", "main moves"]).0);
    let (ok, out) = git(&work, &["merge", "--no-ff", "-m", "merge feat", "feat"]);
    assert!(ok, "a failing merge gate cannot undo the merge: {out}");
    assert_eq!(gatehook::ingest(&s, "p", &work).unwrap(), 1);
    let r = &s.gate_runs("p", 1).unwrap()[0];
    assert_eq!(
        (
            r.event.as_str(),
            r.branch.as_str(),
            r.outcome.as_str(),
            r.exit_code,
            r.blocked
        ),
        ("merge", "main", "fail", Some(4), false)
    );
}

#[test]
fn removing_the_hooks_deletes_our_files_and_a_later_push_runs_nothing() {
    let (_t, work, _r) = repo();
    let s = Store::memory_db().unwrap();
    s.gate_put("p", &gate("g", "push", "main", "exit 1"))
        .unwrap();
    gatehook::hook_install(&work, &s.gates("p").unwrap(), true).unwrap();
    let st = gatehook::hook_remove(&work).unwrap();
    assert!(!st.installed && st.foreign.is_empty());
    assert!(
        !work.join(".git/hooks/pre-push").exists() && !work.join(".git/hooks/post-merge").exists()
    );
    let (ok, out) = git(&work, &["push", "origin", "main"]);
    assert!(ok, "{out}");
}

#[test]
fn ingest_reads_timeouts_and_leaves_unreadable_files_alone() {
    let (_t, work, _r) = repo();
    let s = Store::memory_db().unwrap();
    let g = s
        .gate_put("p", &gate("Slow", "push", "main", "sleep 99"))
        .unwrap();
    let runs = work.join(".git/sequence-gates/runs");
    std::fs::create_dir_all(&runs).unwrap();
    std::fs::write(runs.join("1-1-a.rec"), format!("gate={}\nevent=push\nbranch=main\nsha=abc\nexit=124\nsecs=30\ntimeout=30\nblock=1\n--\nline one\nline two\n", g.id)).unwrap();
    std::fs::write(runs.join("2-2-b.rec"), "not a record").unwrap();
    assert_eq!(gatehook::ingest(&s, "p", &work).unwrap(), 1);
    let r = &s.gate_runs("p", 5).unwrap()[0];
    assert_eq!(
        (r.outcome.as_str(), r.exit_code, r.blocked, r.duration_ms),
        ("timeout", Some(124), true, 30_000)
    );
    assert_eq!(r.output, "line one\nline two");
    assert!(
        runs.join("2-2-b.rec").exists(),
        "an unreadable file stays for inspection"
    );
    assert!(!runs.join("1-1-a.rec").exists());
}

#[test]
fn gate_ingest_uses_bounded_batches_and_leaves_unread_records_for_the_next_call() {
    let (_t, work, _) = repo();
    let store = Store::memory_db().unwrap();
    let saved = store
        .gate_put("p", &gate("Quick", "push", "main", "exit 0"))
        .unwrap();
    gatehook::hook_install(&work, &store.gates("p").unwrap(), true).unwrap();
    let dir = work.join(".git/sequence-gates/runs");
    for i in 0..205 {
        std::fs::write(
            dir.join(format!("{i:04}-fixture-{}.rec", saved.id)),
            format!(
                "version=2\ngate={}\nevent=push\nbranch=main\nsha=abc\nexit=0\noutcome=pass\nblocked=0\nms=1\n--\nfixture {i}\n",
                saved.id
            ),
        )
        .unwrap();
    }
    assert_eq!(gatehook::ingest(&store, "p", &work).unwrap(), 100);
    assert_eq!(store.gate_runs("p", 500).unwrap().len(), 100);
    assert_eq!(gatehook::ingest(&store, "p", &work).unwrap(), 100);
    assert_eq!(gatehook::ingest(&store, "p", &work).unwrap(), 5);
    assert_eq!(gatehook::ingest(&store, "p", &work).unwrap(), 0);
    assert_eq!(store.gate_runs("p", 500).unwrap().len(), 205);
}

#[test]
fn gate_runs_keep_the_newest_500_and_cap_the_output() {
    let s = Store::memory_db().unwrap();
    let g = s.gate_put("p", &gate("g", "push", "main", "true")).unwrap();
    let mk = |i: i64, out: String| NewGateRun {
        gate_id: g.id.clone(),
        event: "push".into(),
        branch: "main".into(),
        sha: String::new(),
        exit_code: Some(0),
        outcome: "pass".into(),
        blocked: false,
        duration_ms: 1,
        output: out,
        source: "manual".into(),
        at: i,
    };
    s.gate_record_run("p", &mk(0, "x".repeat(20_000))).unwrap();
    assert_eq!(s.gate_runs("p", 1).unwrap()[0].output.len(), 8000);
    for i in 1..=510 {
        s.gate_record_run("p", &mk(i, String::new())).unwrap();
    }
    let all = s.gate_runs("p", 1000).unwrap();
    assert_eq!(all.len(), 500);
    assert_eq!(all[0].at, 510, "newest first");
}

#[test]
fn run_now_records_pass_fail_and_a_timeout_that_stops_the_command() {
    let (_t, work, _r) = repo();
    let s = Store::memory_db().unwrap();
    let pass = s
        .gate_put("p", &gate("ok", "push", "main", "exit 0"))
        .unwrap();
    let r = gatehook::run_gate_now(&s, "p", &work, &pass, "main").unwrap();
    assert_eq!(
        (
            r.outcome.as_str(),
            r.exit_code,
            r.source.as_str(),
            r.blocked
        ),
        ("pass", Some(0), "manual", false)
    );
    assert_eq!(r.sha.len(), 40);
    let fail = s
        .gate_put("p", &gate("bad", "push", "main", "echo nope && exit 5"))
        .unwrap();
    let r = gatehook::run_gate_now(&s, "p", &work, &fail, "main").unwrap();
    assert_eq!((r.outcome.as_str(), r.exit_code), ("fail", Some(5)));
    assert!(r.output.contains("nope"));

    // One spelling on every platform: Run now uses the shell the hook uses (git's sh on Windows), not cmd.
    let mut slow = gate("slow", "push", "main", "sleep 20");
    slow.timeout_secs = 1;
    let slow = s.gate_put("p", &slow).unwrap();
    let t0 = std::time::Instant::now();
    let r = gatehook::run_gate_now(&s, "p", &work, &slow, "main").unwrap();
    assert_eq!(r.outcome, "timeout");
    assert!(
        t0.elapsed().as_secs() < 10,
        "the command was stopped, not waited for"
    );
    assert_eq!(s.gate_runs("p", 10).unwrap().len(), 3);
}

// ---- skills ----

#[test]
fn skill_headers_parse_plain_quoted_and_folded_values() {
    let (n, d) =
        parse_skill_md("---\nname: deploy\ndescription: Ship it. Use when asked.\n---\n# Body\n");
    assert_eq!(
        (n.as_deref(), d.as_str()),
        (Some("deploy"), "Ship it. Use when asked.")
    );
    let (n, d) = parse_skill_md("---\r\nname: \"Quoted\"\r\ndescription: 'single'\r\n---\r\n");
    assert_eq!((n.as_deref(), d.as_str()), (Some("Quoted"), "single"));
    let (_, d) =
        parse_skill_md("---\ndescription: >\n  first line\n  second line\nother: x\n---\n");
    assert_eq!(d, "first line second line");
    let (n, d) = parse_skill_md("---\nname: nodesc\n---\n\n# Heading line\nmore\n");
    assert_eq!((n.as_deref(), d.as_str()), (Some("nodesc"), "Heading line"));
    let (n, d) = parse_skill_md("No header at all\nsecond");
    assert_eq!((n, d.as_str()), (None, "No header at all"));
    let (_, d) = parse_skill_md(&format!("---\ndescription: {}\n---\n", "w".repeat(2000)));
    assert_eq!(d.len(), 600);
}

#[test]
fn skills_come_from_the_two_skill_folders_and_only_their_skill_md_is_read() {
    let t = Tmp::new("skills");
    let project = t.0.join("proj");
    let home = t.0.join("home");
    let mk = |root: &Path, dir: &str, md: Option<&str>| {
        let d = root.join(".claude/skills").join(dir);
        std::fs::create_dir_all(&d).unwrap();
        if let Some(m) = md {
            std::fs::write(d.join("SKILL.md"), m).unwrap();
        }
        // Another file in the folder: a skill listing must never open it. An invalid UTF-8 body would show if it were.
        std::fs::write(d.join("notes.txt"), [0xff, 0xfe, 0x00]).unwrap();
    };
    mk(
        &project,
        "zeta",
        Some("---\ndescription: Last alphabetically\n---\n"),
    );
    mk(
        &project,
        "alpha",
        Some("---\nname: Alpha Skill\ndescription: First\n---\n"),
    );
    mk(&project, "empty-folder", None);
    mk(&home, "personal", Some("---\ndescription: Mine\n---\n"));
    std::fs::create_dir_all(home.join(".claude/skills/.hidden")).unwrap();
    std::fs::write(
        home.join(".claude/skills/stray.md"),
        "---\ndescription: a file, not a folder\n---\n",
    )
    .unwrap();

    let got = list_skills(Some(&project), Some(&home));
    let rows: Vec<(&str, &str, &str, &str)> = got
        .iter()
        .map(|s| {
            (
                s.name.as_str(),
                s.scope.as_str(),
                s.dir.as_str(),
                s.description.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("Alpha Skill", "project", "alpha", "First"),
            ("zeta", "project", "zeta", "Last alphabetically"),
            ("personal", "user", "personal", "Mine")
        ]
    );
    assert!(list_skills(None, None).is_empty());
    assert!(list_skills(Some(&t.0.join("missing")), None).is_empty());
}

// ---- rules files ----

#[test]
fn rules_files_list_known_names_and_save_only_those() {
    let t = Tmp::new("rules");
    std::fs::write(t.0.join("AGENTS.md"), "# Rules\n- one\n").unwrap();
    let all = projectfiles::rule_files(&t.0);
    assert_eq!(
        all.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        projectfiles::RULE_FILES.to_vec()
    );
    assert!(all[0].exists && all[0].text == "# Rules\n- one\n" && all[0].updated_at.is_some());
    assert!(all[1..].iter().all(|f| !f.exists && f.text.is_empty()));

    let saved = projectfiles::save_rule_file(&t.0, "AGENTS.md", "# Rules\n- two\n").unwrap();
    assert_eq!(saved.text, "# Rules\n- two\n");
    assert_eq!(
        std::fs::read_to_string(t.0.join("AGENTS.md")).unwrap(),
        "# Rules\n- two\n"
    );
    let made = projectfiles::save_rule_file(&t.0, ".sequence/rules.md", "- new\n").unwrap();
    assert!(made.exists);
    assert!(t.0.join(".sequence/rules.md").is_file());

    for bad in [
        "../outside.md",
        "src/main.rs",
        ".env",
        "AGENTS.md/../x",
        "/etc/passwd",
        "agents.md.bak",
    ] {
        assert!(
            projectfiles::save_rule_file(&t.0, bad, "x").is_err(),
            "{bad}"
        );
    }
    assert!(!t.0.parent().unwrap().join("outside.md").exists());
    assert!(projectfiles::save_rule_file(&t.0.join("missing"), "AGENTS.md", "x").is_err());
    assert!(
        std::fs::read_dir(&t.0)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".sequence-tmp")),
        "no temp file is left behind"
    );
}

#[test]
fn a_new_skill_is_created_once_with_a_header_the_listing_reads_back() {
    use sequence_core::skills::{create_skill, skill_slug};
    assert_eq!(skill_slug("  Release Notes! v2 "), "release-notes-v2");
    assert_eq!(skill_slug("../etc"), "etc");
    assert_eq!(skill_slug("***"), "");
    let t = Tmp::new("newskill");
    let made = create_skill(
        &t.0,
        "Release Notes",
        "Draft release notes. Use when asked to ship.",
        "project",
    )
    .unwrap();
    assert_eq!(
        (made.dir.as_str(), made.scope.as_str()),
        ("release-notes", "project")
    );
    let listed = list_skills(Some(&t.0), None);
    assert_eq!(listed, vec![made.clone()]);
    assert!(
        create_skill(&t.0, "release notes", "again", "project").is_err(),
        "never overwrites"
    );
    assert!(create_skill(&t.0, "", "x", "project").is_err());
    assert!(create_skill(&t.0, "x", "   ", "project").is_err());
    assert!(!t.0.join(".claude/skills/etc").exists());
    assert!(
        create_skill(&t.0, "../escape", "d", "project").unwrap().dir == "escape",
        "path characters never leave the skills folder"
    );
    assert!(!t.0.join(".claude/escape").exists());
}

#[test]
fn a_skill_description_with_quotes_colons_and_backslashes_reads_back_unchanged() {
    use sequence_core::skills::{create_skill, yaml_quote};
    let t = Tmp::new("skillquote");
    for (i, d) in [
        r#"Say "hi": use C:\temp\x when asked"#,
        "# not a comment",
        "it's fine - really",
        "tab\there and \u{1} control",
    ]
    .iter()
    .enumerate()
    {
        let made = create_skill(&t.0, &format!("S{i}"), d, "project").unwrap();
        let want: String = d.split_whitespace().collect::<Vec<_>>().join(" ");
        let listed = list_skills(Some(&t.0), None)
            .into_iter()
            .find(|s| s.dir == made.dir)
            .unwrap();
        // The tab is folded to a space by create_skill; the control character survives the round trip.
        assert_eq!(listed.description, want, "{d:?}");
    }
    assert_eq!(yaml_quote("a\"b"), r#""a\"b""#);
}

#[test]
fn a_dangling_rules_link_is_written_at_its_target_and_stays_a_link() {
    let t = Tmp::new("dangling");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file("AGENTS.md", t.0.join("CLAUDE.md")).is_ok();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink("AGENTS.md", t.0.join("CLAUDE.md")).is_ok();
    if !made {
        return; // creating links needs Developer Mode on Windows; the live-link test covers the rest
    }
    projectfiles::save_rule_file(&t.0, "CLAUDE.md", "x\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(t.0.join("AGENTS.md")).unwrap(),
        "x\n"
    );
    assert!(std::fs::symlink_metadata(t.0.join("CLAUDE.md"))
        .unwrap()
        .file_type()
        .is_symlink());
}
