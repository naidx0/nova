// Uses Unix fake bins and permissions; Windows coverage is the lib build.
#![cfg(unix)]
//! seqd JSON subcommands and the delegation demo, against fixtures and fake binaries only.
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn seqd() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    // A throwaway home: without it `usage summary` also reads the real ~/.codex and ~/.claude logs of whoever runs the
    // test and ranks their projects ahead of the fixture's.
    let home = std::env::temp_dir().join(format!("seqd-cli-home-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    c.env("HOME", &home).env_remove("CODEX_HOME");
    c
}
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn json(c: &mut Command) -> Value {
    let o = c.output().unwrap();
    assert!(
        o.status.success(),
        "{:?}: {}{}",
        c,
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

#[test]
fn accounts_and_usage_over_fixtures() {
    let d = std::env::temp_dir().join(format!("seqd-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let data = d.to_string_lossy().to_string();
    let a = json(seqd().args(["accounts", "add", "claude", "Work", "--data", &data]));
    assert_eq!(a["id"], "acc_claude_work");
    let env = json(seqd().args(["accounts", "env", "acc_claude_work", "--data", &data]));
    assert_eq!(env["env"][0][0], "CLAUDE_CONFIG_DIR");
    let home = PathBuf::from(a["home"].as_str().unwrap());
    let st = json(
        seqd()
            .args(["accounts", "status", "--data", &data])
            .arg("--bin-dir")
            .arg(root().join("tests/fixtures/fake-bins")),
    );
    assert_eq!(st[0]["state"], "signed_out");
    std::fs::create_dir_all(home.join("projects/-home-u-app")).unwrap();
    std::fs::copy(
        root().join("tests/fixtures/usage/claude/projects/-home-u-app/s1.jsonl"),
        home.join("projects/-home-u-app/s1.jsonl"),
    )
    .unwrap();
    let s = json(seqd().args([
        "usage",
        "summary",
        "--days",
        "30",
        "--now",
        "2026-10-21T16:45:00Z",
        "--tz",
        "UTC",
        "--data",
        &data,
    ]));
    assert_eq!(s["total_tokens"]["value"], 68200);
    assert_eq!(s["api_equivalent_usd"]["source"], "estimate");
    assert_eq!(s["active_block"]["active"], true);
}

#[test]
fn delegation_demo_runs_end_to_end() {
    let o = seqd()
        .args(["demo", "delegation", "--bins"])
        .arg(root().join("tests/fixtures/fake-bins"))
        .output()
        .unwrap();
    assert!(o.status.success());
    let lines: Vec<Value> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let has = |f: &dyn Fn(&Value) -> bool| lines.iter().any(f);
    assert!(has(
        &|v| v["msg"]["kind"] == "delegated" && v["msg"]["depth"] == 1
    ));
    assert!(
        has(&|v| v["from"] == "human"
            && v["msg"]["approval_for"]
                .as_str()
                .is_some_and(|id| id.starts_with('t') && id.contains("-codex-"))
            && v["msg"]["decision"] == "allow"),
        "sub-agent approval round trip must be keyed by its unique run id"
    );
    assert!(has(
        &|v| v["msg"]["tool"] == "await" && v["msg"]["result"]["status"] == "done"
    ));
    assert!(
        has(&|v| v["msg"]["tool"] == "approve" && v["msg"]["result"]["behavior"] == "deny"),
        "push rejected"
    );
    assert_eq!(lines.last().unwrap()["msg"]["lead"], "done");
    let approvals: Vec<_> = lines
        .iter()
        .filter(|v| {
            v["from"] == "human"
                || matches!(
                    v["msg"]["kind"].as_str(),
                    Some("approval_asked" | "approval_answered")
                )
        })
        .collect();
    assert_eq!(approvals.len(), 9);
    let expected = [
        ("Bash: git status", "allow"),
        ("Bash: git fetch", "allow"),
        ("Bash: git push --force", "deny"),
    ];
    for ([ask, human, answer], (label, decision)) in
        approvals.as_chunks::<3>().0.iter().zip(expected)
    {
        assert_eq!(ask["msg"]["kind"], "approval_asked");
        assert_eq!(human["from"], "human");
        assert_eq!(answer["msg"]["kind"], "approval_answered");
        assert_eq!(ask["msg"]["run_id"], human["msg"]["approval_for"]);
        assert_eq!(ask["msg"]["run_id"], answer["msg"]["run_id"]);
        assert_eq!(ask["msg"]["label"], label);
        assert_eq!(human["msg"]["label"], label);
        assert_eq!(human["msg"]["decision"], decision);
        assert_eq!(answer["msg"]["decision"], decision);
    }
}

#[test]
fn delegation_demo_reports_socket_bind_failure_before_starting_lead() {
    let home = tmpdir("demo-bind");
    // The directory is valid, but the endpoint exceeds the Unix socket path limit.
    let temp = home.join("x".repeat(120));
    std::fs::create_dir(&temp).unwrap();
    let output = seqd()
        .args(["demo", "delegation", "--bins"])
        .arg(home.join("no-fixture-installed"))
        .env("TMPDIR", &temp)
        .output()
        .unwrap();
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("bind demo harness"),
        "{error}"
    );
}

fn failing_demo_lead(tag: &str, script: &str) -> std::process::Output {
    use std::os::unix::fs::PermissionsExt;

    let dir = tmpdir(tag);
    let lead = dir.join("fake-lead");
    std::fs::write(&lead, script).unwrap();
    std::fs::set_permissions(lead, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = seqd()
        .args(["demo", "delegation", "--bins"])
        .arg(&dir)
        .env("TMPDIR", &dir)
        .output()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    output
}

#[test]
fn delegation_demo_reports_failed_lead_exit() {
    let output = failing_demo_lead("lead-exit", "#!/bin/sh\nexit 7\n");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("demo lead exited"), "{stderr}");
    assert!(stderr.contains('7'), "{stderr}");
    assert!(output.stdout.is_empty());
}

#[test]
fn delegation_demo_reports_invalid_lead_stdout() {
    let output = failing_demo_lead("lead-io", "#!/bin/sh\nprintf '\\377\\n'\n");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("read demo lead stdout"), "{stderr}");
    assert!(output.stdout.is_empty());
}

fn lines(c: &mut Command) -> Vec<Value> {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seqd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn watch_emits_status_ingest_limit_and_limit_hit_events() {
    let d = tmpdir("watch");
    let data = d.join("data").to_string_lossy().to_string();
    let a = json(seqd().args(["accounts", "add", "claude", "Work", "--data", &data]));
    let home = PathBuf::from(a["home"].as_str().unwrap());
    std::fs::write(home.join(".signed-in"), "").unwrap();
    std::fs::write(
        home.join(".fake-status.json"),
        r#"{"email":"ana@example.com","subscriptionType":"pro"}"#,
    )
    .unwrap();
    // A Codex rollout at 100 % of the 5 h window.
    let cx = d.join("codex/sessions/2026/10/21");
    std::fs::create_dir_all(&cx).unwrap();
    std::fs::write(
        cx.join("rollout-x.jsonl"),
        concat!(
            r#"{"timestamp":"2026-10-21T16:00:00.000Z","type":"session_meta","payload":{"id":"x","cwd":"/home/u/app"}}"#, "\n",
            r#"{"timestamp":"2026-10-21T16:00:01.000Z","type":"turn_context","payload":{"model":"gpt-5-codex"}}"#, "\n",
            r#"{"timestamp":"2026-10-21T16:00:09.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":10},"last_token_usage":{"input_tokens":5,"cached_input_tokens":0,"output_tokens":5}},"rate_limits":{"primary":{"used_percent":100.0,"window_minutes":300,"resets_in_seconds":3600}}}}"#, "\n",
        ),
    )
    .unwrap();
    let hold = json(seqd().args([
        "usage",
        "hold",
        "acc_codex_default",
        "7",
        "--now",
        "2026-10-21T16:30:00Z",
        "--data",
        &data,
    ]));
    assert_eq!(hold.as_array().unwrap().len(), 0, "nothing ingested yet");
    let ev = lines(
        seqd()
            .args([
                "watch",
                "--once",
                "--now",
                "2026-10-21T16:30:00Z",
                "--data",
                &data,
            ])
            .arg("--codex-dir")
            .arg(format!("acc_codex_default={}", d.join("codex").display()))
            .arg("--bin-dir")
            .arg(root().join("tests/fixtures/fake-bins")),
    );
    let names: Vec<&str> = ev.iter().map(|e| e["event"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "accounts://status",
            "usage://ingested",
            "usage://limits",
            "usage://threshold",
            "usage://limit_hit"
        ]
    );
    assert_eq!(ev[0]["payload"]["identity"], "ana@example.com");
    assert_eq!(ev[0]["payload"]["plan"]["name"], "Claude Pro");
    assert_eq!(ev[3]["payload"]["pct"], 100);
    assert_eq!(ev[4]["payload"]["waiting_chats"], 1);
    assert!(ev.iter().all(|e| e["at"].is_i64()));
    let listed = json(seqd().args(["accounts", "list", "--data", &data]));
    assert_eq!(listed[0]["plan"], "Claude Pro");
    let s = json(seqd().args([
        "usage",
        "summary",
        "--now",
        "2026-10-21T16:30:00Z",
        "--data",
        &data,
    ]));
    // Changed contract (docs/CORE-API.md, ProjectRow): `project` is the friendly name, the full path is `project_path`.
    assert_eq!(s["by_project"][0]["project"], "app");
    assert_eq!(s["by_project"][0]["project_path"], "/home/u/app");
    assert_eq!(s["limit_hits"][0]["waiting_chats"], 1);
    assert_eq!(
        json(seqd().args(["usage", "release", "7", "--data", &data])),
        true
    );
}

#[test]
fn accounts_detect_login_and_cancel() {
    let d = tmpdir("acct");
    let data = d.join("data").to_string_lossy().to_string();
    json(seqd().args(["accounts", "add", "claude", "Work", "--data", &data]));
    let f = json(seqd().args(["accounts", "login", "acc_claude_work", "--data", &data]));
    assert_eq!(f["argv"], serde_json::json!(["claude", "auth", "login"]));
    let bins = root().join("tests/fixtures/fake-bins");
    let st = json(
        seqd()
            .args(["accounts", "status", "acc_claude_work", "--data", &data])
            .arg("--bin-dir")
            .arg(&bins),
    );
    assert_eq!(st[0]["state"], "signing_in");
    let c = json(
        seqd()
            .args([
                "accounts",
                "login-cancel",
                "acc_claude_work",
                "--data",
                &data,
            ])
            .arg("--bin-dir")
            .arg(&bins),
    );
    assert_eq!(c["state"], "signed_out");
    let r = json(seqd().args(["accounts", "detect", "--data", &data]));
    assert!(r["searched"].as_array().unwrap().len() >= 2);
    assert_eq!(r["api_keys"].as_array().unwrap().len(), 2);
}

#[test]
fn clis_update_streams_progress_then_history_policy_release() {
    let d = tmpdir("clis");
    let data = d.join("data").to_string_lossy().to_string();
    // npm-style claude 2.1.290 under a fake prefix, fake npm on PATH.
    let prefix = d.join("npm");
    let pkg = prefix.join("lib/node_modules/@anthropic-ai/claude-code");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::write(pkg.join("VERSION"), "2.1.290 (Claude Code)\n").unwrap();
    std::fs::write(
        pkg.join("cli"),
        "#!/bin/sh\ncat \"$(dirname \"$(readlink -f \"$0\")\")/VERSION\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(pkg.join("cli"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(pkg.join("cli"), prefix.join("bin/claude")).unwrap();
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        prefix.join("bin").display(),
        root().join("tests/fixtures/fake-bins").display()
    );
    let ev = lines(
        seqd()
            .args([
                "clis", "update", "claude", "--to", "2.1.300", "--path", &path, "--data", &data,
            ])
            .env("FAKE_PREFIX", &prefix),
    );
    assert!(ev.iter().any(
        |e| e["event"] == "clis://update_progress" && e["payload"]["line"] == "added 1 package"
    ));
    let last = ev.last().unwrap();
    assert_eq!(last["event"], "clis://updated");
    assert_eq!(last["payload"]["status"], "updated");
    let h = json(seqd().args(["clis", "history", "--data", &data, "--path", &path]));
    assert_eq!(h[0]["to"], "2.1.300");
    assert_eq!(h[0]["method"], "npm");
    let p = json(seqd().args([
        "clis",
        "policy",
        "--untested",
        "never",
        "--data",
        &data,
        "--path",
        &path,
    ]));
    assert_eq!(
        p,
        serde_json::json!({"tested": "auto", "untested": "never"})
    );
    let scan = json(seqd().args(["clis", "scan", "--path", &path, "--data", &data]));
    let claude = scan
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["tool"] == "claude")
        .unwrap();
    assert_eq!(claude["package"], "@anthropic-ai/claude-code");
    assert_eq!(claude["method_label"], "npm global");
    let r = json(
        seqd()
            .args([
                "clis",
                "release",
                "codex",
                "--version",
                "0.163.0",
                "--github",
                "https://gh",
                "--path",
                &path,
            ])
            .arg("--http-fixtures")
            .arg(root().join("tests/fixtures/http")),
    );
    assert_eq!(
        r["notes"],
        serde_json::json!(["Faster resume", "Fix sandbox on macOS"])
    );
    assert_eq!(r["source"], "github");
    let plat = json(seqd().args(["clis", "platform", "--path", &path]));
    assert!(plat.is_string());
}

#[test]
fn statusline_stores_claude_window_and_gh_auth_status() {
    let d = tmpdir("sl");
    let data = d.join("data").to_string_lossy().to_string();
    let mut c = seqd()
        .args([
            "statusline",
            "--account",
            "acc_claude_work",
            "--now",
            "2026-10-21T16:00:00Z",
            "--data",
            &data,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    c.stdin
        .take()
        .unwrap()
        .write_all(
            br#"{"rate_limits":{"five_hour":{"used_percentage":42,"resets_at":1792630000}}}"#,
        )
        .unwrap();
    let o = c.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "5h 42%");
    let l = json(seqd().args([
        "usage",
        "limits",
        "--now",
        "2026-10-21T16:01:00Z",
        "--data",
        &data,
    ]));
    assert_eq!(l[0]["via"], "statusline");
    assert_eq!(l[0]["source"], "server");
    let b = d.join("bin");
    std::fs::create_dir_all(&b).unwrap();
    std::os::unix::fs::symlink(
        root().join("tests/fixtures/fake-bins/fake-gh"),
        b.join("gh"),
    )
    .unwrap();
    let path = format!("{}:/usr/bin:/bin", b.display());
    let a = json(
        seqd()
            .args(["clis", "auth", "gh", "--path", &path])
            .env("FAKE_GH_AUTH", "ok"),
    );
    assert_eq!(
        (a["state"].as_str(), a["identity"].as_str()),
        (Some("signed_in"), Some("octocat"))
    );
    let scan = json(seqd().args(["clis", "scan", "--path", &path, "--data", &data]));
    let gh = scan
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["tool"] == "gh")
        .unwrap();
    assert_eq!(
        (gh["version"].as_str(), gh["package"].as_str()),
        (Some("2.81.0"), Some("gh"))
    );
}

#[test]
fn members_and_session_location_over_loopback() {
    let d = std::env::temp_dir().join(format!("seqd-r2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let data = d.to_string_lossy().to_string();
    let run = |a: &[&str]| {
        let mut c = seqd();
        c.env_remove("SEQUENCE_DB").args(a).args(["--data", &data]);
        c
    };
    json(&mut run(&[
        "members", "init", "proj", "--by", "ana", "--name", "Ana",
    ]));
    // With no relay `seqd members invite` refuses (an_invite_without_a_relay_says_it_was_not_sent); the invite Kim
    // accepts here is made on this one store, as a test may.
    let code = {
        let s = sequence_core::Store::open(d.join("sequence.db")).unwrap();
        let role = sequence_core::members::Role::Member;
        s.invite(
            &sequence_core::members::Loopback::default(),
            "proj",
            "ana",
            "kim",
            role,
        )
        .unwrap()
        .code
    };
    let ok = json(&mut run(&[
        "members", "accept", &code, "--as", "kim", "--name", "Kim",
    ]));
    assert_eq!(ok["member"]["role"], "member");
    let list = json(&mut run(&["members", "list", "proj"]));
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(
        json(&mut run(&["members", "agents", "proj"])),
        serde_json::json!([])
    );
    let o = run(&["members", "remove", "proj", "ana", "--by", "ana"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    let e: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(e["error"]["code"], "last_owner");
    json(&mut run(&[
        "members", "remove", "proj", "kim", "--by", "ana",
    ]));

    let s = sequence_core::Store::open(d.join("sequence.db")).unwrap();
    let t = s.create_thread("x", "claude", None).unwrap().to_string();
    drop(s);
    assert_eq!(
        json(&mut run(&["session", "location", &t]))["location"],
        "local"
    );
    let o = run(&["session", "location", &t, "cloud"]).output().unwrap();
    assert!(!o.status.success());
    let e: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(e["error"]["code"], "coming_soon");
    assert_eq!(
        json(&mut run(&["session", "location", &t, "local"]))["location"],
        "local"
    );
}

/// D: two instances (two data dirs) and `seqd member-relay` on 127.0.0.1: Ana invites Kim, Kim syncs and accepts with
/// a teammate, Ana syncs and sees Kim and her teammate. A contact alone opens nothing.
#[test]
fn two_instances_invite_over_the_member_relay() {
    let base = std::env::temp_dir().join(format!("seqd-d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let relay = format!("127.0.0.1:{port}");
    let mut server = seqd()
        .args(["member-relay", "--listen", &relay])
        .spawn()
        .unwrap();
    let mut up = false;
    for _ in 0..1200 {
        up = std::net::TcpStream::connect(&relay).is_ok();
        if up {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(up, "the member relay never listened");
    let as_ = |who: &str, a: &[&str]| {
        let d = base.join(who).to_string_lossy().to_string();
        let mut c = seqd();
        c.env_remove("SEQUENCE_DB").args(a).args(["--data", &d]);
        c
    };
    let ana_box = json(&mut as_("ana", &["contacts", "new-box"]))["box"]
        .as_str()
        .unwrap()
        .to_string();
    let kim_new = json(&mut as_("kim", &["contacts", "new-box"]));
    let kim_box = kim_new["box"].as_str().unwrap().to_string();
    // Ana gets only Kim's post address: Kim's box secret never leaves Kim (H5).
    let kim_post = kim_new["post"].as_str().unwrap().to_string();
    assert!(kim_post.starts_with("pbx_") && kim_post != kim_box);
    json(&mut as_(
        "ana",
        &[
            "contacts", "add", "kim", "--name", "Kim", "--box", &kim_post,
        ],
    ));
    json(&mut as_("ana", &["members", "init", "proj", "--by", "ana"]));
    assert_eq!(
        json(&mut as_("ana", &["members", "access", "proj", "kim"]))["role"],
        Value::Null
    );
    let r = |b: &str| {
        vec![
            "--relay".to_string(),
            relay.clone(),
            "--box".into(),
            b.to_string(),
        ]
    };
    let inv =
        json(as_("ana", &["members", "invite", "proj", "kim", "--by", "ana"]).args(r(&ana_box)));
    let code = inv["code"].as_str().unwrap().to_string();

    let got = json(as_("kim", &["members", "sync"]).args(r(&kim_box)));
    assert_eq!(got[0]["applied"], true, "{got}");
    // Kim's own teammate, shared on accept.
    let kim_db = base.join("kim/sequence.db");
    let s = sequence_core::Store::open(&kim_db).unwrap();
    s.put_teammate(
        &serde_json::from_value(serde_json::json!({"id": "bo", "name": "Bo", "agent": "claude"}))
            .unwrap(),
    )
    .unwrap();
    drop(s);
    json(
        as_(
            "kim",
            &["members", "accept", &code, "--as", "kim", "--share", "bo"],
        )
        .args(r(&kim_box)),
    );

    let back = json(as_("ana", &["members", "sync"]).args(r(&ana_box)));
    assert_eq!(back[0]["applied"], true, "{back}");
    assert_eq!(
        json(&mut as_("ana", &["members", "access", "proj", "kim"]))["role"],
        "member"
    );
    let agents = json(&mut as_("ana", &["members", "agents", "proj"]));
    assert_eq!(agents[0]["teammate"]["id"], "bo");
    assert_eq!(agents[0]["owner"], "kim");
    let _ = server.kill();
    let _ = server.wait();
}

#[test]
fn workspaces_over_the_cli() {
    let d = std::env::temp_dir().join(format!("seqd-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let data = d.to_string_lossy().to_string();
    let run = |a: &[&str]| {
        let mut c = seqd();
        c.env_remove("SEQUENCE_DB").args(a).args(["--data", &data]);
        c
    };
    let ws = json(&mut run(&[
        "workspaces",
        "create",
        "Acme Team",
        "--by",
        "ana",
    ]));
    assert_eq!(ws["id"], "acme-team");
    json(&mut run(&[
        "workspaces",
        "rename",
        "acme-team",
        "Acme",
        "--by",
        "ana",
    ]));
    json(&mut run(&[
        "workspaces",
        "link",
        "acme-team",
        "project",
        "site",
        "--by",
        "ana",
    ]));
    let ws = json(&mut run(&[
        "workspaces",
        "link",
        "acme-team",
        "repo",
        "/src/site",
        "--by",
        "ana",
    ]));
    assert_eq!(
        (
            ws["name"].as_str(),
            ws["projects"][0].as_str(),
            ws["repos"][0].as_str()
        ),
        (Some("Acme"), Some("site"), Some("/src/site"))
    );
    // The workspace invite is made on this one store (with no relay `seqd workspaces invite` refuses); Kim accepts
    // it through the CLI.
    let code = {
        let s = sequence_core::Store::open(d.join("sequence.db")).unwrap();
        let role = sequence_core::members::Role::Member;
        let net = sequence_core::members::Loopback::default();
        s.workspace_invite(&net, "acme-team", "ana", "kim", role)
            .unwrap()
            .code
    };
    json(&mut run(&["members", "accept", &code, "--as", "kim"]));
    assert_eq!(
        json(&mut run(&["members", "access", "site", "kim"]))["role"],
        "member"
    );
    assert_eq!(
        json(&mut run(&["workspaces", "list", "--for", "kim"]))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let o = run(&["workspaces", "rename", "acme-team", "x", "--by", "kim"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert_eq!(
        json(&mut run(&[
            "workspaces",
            "unlink",
            "acme-team",
            "project",
            "site",
            "--by",
            "ana"
        ]))["unlinked"],
        true
    );
    assert_eq!(
        json(&mut run(&["members", "access", "site", "kim"]))["role"],
        Value::Null
    );
}

#[test]
fn version_answers_without_a_store() {
    let d = tmpdir("ver");
    let o = seqd()
        .arg("--version")
        .env("SEQUENCE_DATA", &d)
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("seqd "));
    assert!(
        !d.join("sequence.db").exists(),
        "no store is made to print a version"
    );
}

/// An invite with no `--relay` never left this computer: `seqd members invite` and `seqd workspaces invite` refuse with
/// `not_sent` (reason `no_relay`) and the app's own sentence, and make no invite.
#[test]
fn an_invite_without_a_relay_says_it_was_not_sent() {
    let d = std::env::temp_dir().join(format!("seqd-norelay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let data = d.to_string_lossy().to_string();
    let run = |a: &[&str]| {
        let mut c = seqd();
        c.env_remove("SEQUENCE_DB").args(a).args(["--data", &data]);
        c
    };
    json(&mut run(&["members", "init", "proj", "--by", "ana"]));
    json(&mut run(&["workspaces", "create", "Acme", "--by", "ana"]));
    for (cmd, scope) in [
        (["members", "invite", "proj", "kim", "--by", "ana"], "proj"),
        (
            ["workspaces", "invite", "acme", "kim", "--by", "ana"],
            "workspace:acme",
        ),
    ] {
        let o = run(&cmd).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{cmd:?} exits 1");
        let e: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(e["error"]["code"], "not_sent", "{cmd:?}: {e}");
        assert_eq!(e["error"]["detail"]["reason"], "no_relay", "{cmd:?}: {e}");
        assert_eq!(
            e["error"]["message"],
            sequence_core::members::NO_RELAY_SENTENCE,
            "{cmd:?} says the app's sentence"
        );
        let s = sequence_core::Store::open(d.join("sequence.db")).unwrap();
        assert!(
            s.invites(scope).unwrap().is_empty(),
            "{cmd:?} made no invite"
        );
    }
}
