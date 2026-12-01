//! `seqd factory use|show` end to end (ticket 93): every call is its own process on a temp data folder (`--data`), so the
//! setting file is the only thing written and the person's own folder and database are never opened.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-factory-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
    /// A factory database the way the orchestrator makes one: `seqd ticket new` on its own `$SEQUENCE_DB`.
    fn factory_db(&self, name: &str) -> PathBuf {
        let db = self.0.join(name);
        let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut c);
        let o = c
            .env("SEQUENCE_DB", &db)
            .env_remove("SEQUENCE_DATA")
            .args([
                "ticket", "new", "--type", "ui", "--title", "T", "--spec", "S",
            ])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        db
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// seqd on the temp data folder; `$SEQUENCE_DATA` and `$SEQUENCE_DB` point at throwaways so nothing of the person's is
/// reachable even if a flag were dropped.
fn seqd(t: &Tmp, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("SEQUENCE_DATA", t.0.join("decoy-data"))
        .env("SEQUENCE_DB", t.0.join("decoy.db"))
        .args(args)
        .arg("--data")
        .arg(t.data());
    c.output().unwrap()
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).trim().to_string()
}
fn json(t: &Tmp, args: &[&str]) -> Value {
    let mut a = args.to_vec();
    a.push("--json");
    let o = seqd(t, &a);
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("{a:?}: {e}: {}{}", text(&o), err(&o)))
}
fn nothing_else_written(t: &Tmp) {
    assert!(
        !t.data().join("sequence.db").exists() && !t.0.join("decoy.db").exists(),
        "a factory command never opens a store"
    );
    assert!(
        !t.0.join("decoy-data").exists(),
        "--data won over the environment"
    );
}

#[test]
fn use_saves_a_checked_path_and_show_and_clear_follow_it() {
    let t = Tmp::new("roundtrip");
    let o = seqd(&t, &["factory", "show"]);
    assert!(o.status.success());
    assert!(
        text(&o).contains("default store is the factory"),
        "{}",
        text(&o)
    );
    let v = json(&t, &["factory", "show"]);
    assert_eq!(
        (&v["configured"], &v["path"]),
        (&false.into(), &Value::Null)
    );

    let db = t.factory_db("factory.db");
    let o = seqd(&t, &["factory", "use", db.to_str().unwrap()]);
    assert!(o.status.success(), "{}{}", text(&o), err(&o));
    assert!(
        text(&o).starts_with("Factory store set to "),
        "{}",
        text(&o)
    );
    assert!(
        t.data().join("factory.json").is_file(),
        "next to the other settings"
    );
    let shown = text(&seqd(&t, &["factory", "show"]));
    assert!(
        Path::new(&shown).is_absolute() && shown.ends_with("factory.db"),
        "{shown}"
    );
    let v = json(&t, &["factory", "show"]);
    assert_eq!(v["configured"], true);
    assert_eq!(v["error"], Value::Null);
    assert!(v["path"].as_str().unwrap().ends_with("factory.db"));
    nothing_else_written(&t);

    let o = seqd(&t, &["factory", "use", "--clear"]);
    assert!(o.status.success());
    assert!(text(&o).contains("cleared"), "{}", text(&o));
    assert!(!t.data().join("factory.json").exists());
    assert!(text(&seqd(&t, &["factory", "show"])).contains("default store"));
    let v = json(&t, &["factory", "use", "--clear"]);
    assert_eq!(
        (v["configured"].clone(), v["cleared"].clone()),
        (false.into(), false.into())
    );
    let o = seqd(&t, &["factory", "use", "--clear"]);
    assert!(
        text(&o).contains("No factory store was set"),
        "{}",
        text(&o)
    );
}

#[test]
fn use_refuses_a_path_that_is_not_a_readable_sequence_store_and_saves_nothing() {
    let t = Tmp::new("refuse");
    let missing = t.0.join("nope.db");
    let o = seqd(&t, &["factory", "use", missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("does not exist"), "{}", err(&o));
    assert!(!missing.exists(), "the path was not created");
    let text_file = t.0.join("notes.txt");
    std::fs::write(&text_file, "hello").unwrap();
    let o = seqd(&t, &["factory", "use", text_file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("not a Sequence store"), "{}", err(&o));
    let a = seqd(
        &t,
        &["factory", "use", text_file.to_str().unwrap(), "--json"],
    );
    let v: Value = serde_json::from_slice(&a.stdout).unwrap();
    assert_eq!(v["error"]["code"], "invalid_factory_store");
    assert_eq!(
        seqd(&t, &["factory", "use"]).status.code(),
        Some(1),
        "no path"
    );
    assert_eq!(
        seqd(&t, &["factory", "use", "x.db", "--clear"])
            .status
            .code(),
        Some(1),
        "--clear takes no path"
    );
    assert_eq!(seqd(&t, &["factory"]).status.code(), Some(1));
    assert!(
        !t.data().join("factory.json").exists(),
        "every refusal saved nothing"
    );
    nothing_else_written(&t);
}

#[test]
fn show_names_a_path_that_stopped_working_and_a_broken_setting_exits_1() {
    let t = Tmp::new("broken");
    let db = t.factory_db("factory.db");
    assert!(seqd(&t, &["factory", "use", db.to_str().unwrap()])
        .status
        .success());
    std::fs::remove_file(&db).unwrap();
    let o = seqd(&t, &["factory", "show"]);
    assert!(o.status.success(), "the setting itself was read");
    assert!(text(&o).ends_with("factory.db"), "{}", text(&o));
    assert!(err(&o).contains("does not exist"), "{}", err(&o));
    let v = json(&t, &["factory", "show"]);
    assert_eq!(v["configured"], true);
    assert!(v["error"].as_str().unwrap().contains("does not exist"));

    std::fs::write(t.data().join("factory.json"), "{ nope").unwrap();
    let o = seqd(&t, &["factory", "show"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("factory.json") && err(&o).contains("--clear"),
        "{}",
        err(&o)
    );
    // The way out works on the broken file.
    assert!(seqd(&t, &["factory", "use", "--clear"]).status.success());
    assert!(text(&seqd(&t, &["factory", "show"])).contains("default store"));
}

#[test]
fn profiles_lists_the_nine_and_a_repo_file_overrides_one_by_name() {
    let t = Tmp::new("profiles");
    let v = json(&t, &["factory", "profiles"]);
    let names: Vec<&str> = v["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "proposer",
            "lane",
            "council",
            "builder",
            "builder-small",
            "builder-hard",
            "checker",
            "reviewer",
            "screenshot-checker",
            // Count-only: the three persona reviewers ship too.
            "ux-reviewer",
            "security-reviewer",
            "perf-reviewer"
        ]
    );
    let hard = &v["profiles"][5];
    assert_eq!(
        (
            &hard["model"],
            &hard["effort"],
            &hard["budget_min"],
            &hard["budget_usd"],
            &hard["source"]
        ),
        (
            &Value::from("opus"),
            &Value::from("xhigh"),
            &Value::from(120),
            &Value::from(20.0),
            &Value::from("built-in")
        )
    );
    assert_eq!(v["problems"], serde_json::json!([]));
    nothing_else_written(&t);

    let repo = t.0.join("repo");
    std::fs::create_dir_all(repo.join(".claude/agents")).unwrap();
    let good = "---\nname: builder\ndescription: Mine.\ntools: Read\nmodel: opus\nseq-effort: low\n---\nBuild.\n";
    std::fs::write(repo.join(".claude/agents/builder.md"), good).unwrap();
    std::fs::write(repo.join(".claude/agents/bad.md"), "no front matter").unwrap();
    let r = repo.to_str().unwrap();
    let v = json(&t, &["factory", "profiles", "--repo", r]);
    let b = &v["profiles"][3];
    assert_eq!(
        (&b["name"], &b["model"], &b["effort"], &b["source"]),
        (
            &Value::from("builder"),
            &Value::from("opus"),
            &Value::from("low"),
            &Value::from("repo")
        )
    );
    assert_eq!(v["profiles"].as_array().unwrap().len(), 12);
    assert_eq!(v["problems"].as_array().unwrap().len(), 1);
    assert_eq!(v["problems"][0]["file"], ".claude/agents/bad.md");

    // Plain text: one row per profile, the problems on stderr, exit 0.
    let o = seqd(&t, &["factory", "profiles", "--repo", r]);
    assert!(o.status.success());
    let rows = text(&o);
    assert_eq!(rows.lines().count(), 13, "a header and twelve rows: {rows}");
    let row = rows.lines().find(|l| l.starts_with("builder ")).unwrap();
    assert!(row.contains("opus") && row.contains("repo"), "{row}");
    let row = rows
        .lines()
        .find(|l| l.starts_with("builder-hard"))
        .unwrap();
    assert!(
        row.contains("xhigh")
            && row.contains("120 min")
            && row.contains("$20")
            && row.contains("built-in"),
        "{row}"
    );
    assert!(err(&o).contains("bad.md"), "{}", err(&o));
}

/// `seqd ticket` from a folder that is not the repo, without `--data` or `$SEQUENCE_DB`: the configured factory store,
/// never a new `sequence.db` in that folder (T-184).
#[test]
fn ticket_without_data_uses_the_configured_store_from_any_cwd() {
    let t = Tmp::new("ticket-store");
    let db = t.factory_db("factory.db");
    assert!(seqd(&t, &["factory", "use", db.to_str().unwrap()])
        .status
        .success());
    let cwd = t.0.join("outside-the-repo");
    std::fs::create_dir_all(&cwd).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .current_dir(&cwd)
        .env_remove("SEQUENCE_DB")
        .env("SEQUENCE_DATA", t.data())
        .args(["ticket", "list", "--json"])
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v[0]["title"], "T");
    assert!(
        !cwd.join("sequence.db").exists(),
        "ticket must not create a store in the cwd"
    );
}

/// The current PATH without any folder that holds the fake agent CLIs.
fn path_without_fake_bins() -> std::ffi::OsString {
    let old = std::env::var_os("PATH").unwrap_or_default();
    let kept: Vec<std::path::PathBuf> = std::env::split_paths(&old)
        .filter(|d| !d.components().any(|c| c.as_os_str() == "fake-bins"))
        .collect();
    std::env::join_paths(kept).unwrap_or(old)
}

#[test]
fn ticket_without_data_or_setting_errors_and_writes_nothing() {
    let t = Tmp::new("ticket-unset");
    let cwd = t.0.join("outside-the-repo");
    std::fs::create_dir_all(&cwd).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    let o = c
        .current_dir(&cwd)
        .env_remove("SEQUENCE_DB")
        // This is the no-fakes case. A gate or QA run puts fake CLIs on PATH or sets these switches, and a fake run
        // with its own data folder is allowed the default store (fake_run_guard.rs), so clear every fake signal.
        .env_remove("SEQ_FAKES")
        .env_remove("SEQUENCE_FAKE_AGENT")
        .env("PATH", path_without_fake_bins())
        .env("SEQUENCE_DATA", t.data())
        .args(["ticket", "list", "--json"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["error"]["code"], "store");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("factory use"),
        "{}",
        v
    );
    assert!(!cwd.join("sequence.db").exists());
    assert!(!t.data().join("sequence.db").exists());
}
