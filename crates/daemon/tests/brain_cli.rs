//! `seqd brain import|query` end to end (ticket 85): each call is its own process on a temp data folder (`--data`) and
//! the synthetic `~/.claude` of the core eval (`--from`), so the person's own history and folders are never opened.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-brain-{tag}-{}", std::process::id()));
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

fn projects() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/brain/claude/projects")
}

fn seqd(data: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env_remove("SEQUENCE_DATA")
        .env_remove("SEQUENCE_DB")
        .arg("brain")
        .args(args)
        .arg("--data")
        .arg(data)
        .output()
        .unwrap()
}

fn json(o: &Output) -> Value {
    assert!(
        o.status.success(),
        "exit {:?}: {}{}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

#[test]
fn import_writes_brain_db_in_the_data_folder_and_a_second_run_adds_nothing() {
    let t = Tmp::new("import");
    let data = t.0.join("data");
    let from = projects();
    let from = from.to_str().unwrap();
    let first = json(&seqd(&data, &["import", "--from", from, "--json"]));
    assert!(
        first["report"]["chunks_added"].as_u64().unwrap() > 40,
        "{first}"
    );
    assert_eq!(
        first["report"]["authors"]["curated"]
            .as_u64()
            .map(|n| n > 0),
        Some(true)
    );
    assert!(first["bytes"].as_u64().unwrap() > 0);
    let db = data.join("brain.db");
    assert!(db.is_file());
    assert_eq!(first["db"].as_str().map(PathBuf::from), Some(db.clone()));
    // The store is not the brain: nothing else is made in the data folder.
    assert!(!data.join("sequence.db").exists());
    let again = json(&seqd(&data, &["import", "--from", from, "--json"]));
    assert_eq!(again["report"]["chunks_added"], 0, "{again}");
    assert_eq!(again["report"]["unchanged"], again["report"]["files"]);
    assert_eq!(again["chunks"], first["chunks"]);
    // The plain text form says what happened.
    let o = seqd(&data, &["import", "--from", from]);
    assert!(o.status.success());
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(
        text.contains("0 new chunks") && text.contains("brain.db"),
        "{text}"
    );
}

#[test]
fn query_answers_as_the_persons_own_seat_for_a_project() {
    let t = Tmp::new("query");
    let data = t.0.join("data");
    let from = projects();
    json(&seqd(
        &data,
        &["import", "--from", from.to_str().unwrap(), "--json"],
    ));
    let ask = |project: &str, extra: &[&str]| {
        let mut a = vec![
            "query",
            "--question",
            "button style for destructive actions",
            "--keyword",
            "destructive",
            "--keyword",
            "outline",
            "--keyword",
            "red",
            "--project",
            project,
            "--json",
        ];
        a.extend_from_slice(extra);
        json(&seqd(&data, &a))
    };
    let r = ask(r"C:\work\alpha", &[]);
    assert_eq!(r["status"], "answered", "{r}");
    assert_eq!(r["quotes"][0]["author"], "human");
    assert_eq!(
        r["quotes"][0]["path"],
        "projects/C--work-alpha/s-alpha-1.jsonl"
    );
    // Another project's thread is not told it; asked for any project, it is, marked with the project.
    assert_eq!(ask(r"C:\work\beta", &[])["status"], "not_known");
    assert_eq!(ask(r"C:\work\beta", &["--any"])["status"], "answered");
}

#[test]
fn a_missing_source_or_brain_is_an_error_not_an_empty_answer() {
    let t = Tmp::new("missing");
    let data = t.0.join("data");
    let gone = t.0.join("nowhere");
    let o = seqd(
        &data,
        &["import", "--from", gone.to_str().unwrap(), "--json"],
    );
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["error"]["code"], "no_source", "{v}");
    assert!(!data.join("brain.db").exists());
    let o = seqd(&data, &["query", "--question", "anything", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["error"]["code"], "no_brain", "{v}");
    let o = seqd(&data, &["frobnicate"]);
    assert_eq!(o.status.code(), Some(1));
}
