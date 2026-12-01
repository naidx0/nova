//! `seqd corpus add|list|sync|search|read|remove` end to end: each call is its own process on a temp data folder
//! (`--data`), over three sources written to temp folders (a wiki, a Zoom transcript, a Slack export with a private
//! channel), so the person's own data is never opened.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-corpus-{tag}-{}", std::process::id()));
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

fn seqd(data: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env_remove("SEQUENCE_DATA")
        .env_remove("SEQUENCE_DB")
        .arg("corpus")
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

fn sources(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let wiki = root.join("wiki");
    let meets = root.join("meets");
    let slack = root.join("slack");
    for d in [&wiki, &meets, &slack.join("general"), &slack.join("leads")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(
        wiki.join("refunds.md"),
        "# Refund policy\nRefunds are paid within five business days.",
    )
    .unwrap();
    std::fs::write(
        meets.join("GMT20261115-160000_Pricing.transcript.vtt"),
        "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\nAnn Lee: We decided the refund window becomes ten days.\n",
    )
    .unwrap();
    std::fs::write(
        slack.join("users.json"),
        r#"[{"id":"U1","name":"ann","real_name":"Ann Lee"}]"#,
    )
    .unwrap();
    std::fs::write(
        slack.join("channels.json"),
        r#"[{"id":"C1","name":"general"},{"id":"C2","name":"leads","is_private":true}]"#,
    )
    .unwrap();
    std::fs::write(
        slack.join("general/2026-11-12.json"),
        r#"[{"user":"U1","text":"refund questions go to support","ts":"1794470400.0"}]"#,
    )
    .unwrap();
    std::fs::write(
        slack.join("leads/2026-11-12.json"),
        r#"[{"user":"U1","text":"refund budget cut by half, keep quiet","ts":"1794470400.0"}]"#,
    )
    .unwrap();
    (wiki, meets, slack)
}

#[test]
fn three_sources_sync_search_behind_their_tags_and_stay_idempotent() {
    let t = Tmp::new("e2e");
    let data = t.0.join("data");
    let (wiki, meets, slack) = sources(&t.0);
    for (kind, name, dir) in [
        ("folder", "wiki", &wiki),
        ("transcripts", "meetings", &meets),
        ("slack_export", "slack", &slack),
    ] {
        json(&seqd(
            &data,
            &[
                "add",
                "--kind",
                kind,
                "--name",
                name,
                "--path",
                dir.to_str().unwrap(),
                "--json",
            ],
        ));
    }
    let list = json(&seqd(&data, &["list", "--json"]));
    assert_eq!(list["sources"].as_array().unwrap().len(), 3, "{list}");

    let first = json(&seqd(&data, &["sync", "--json"]));
    let new: u64 = first["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["new"].as_u64().unwrap())
        .sum();
    assert_eq!(new, 4, "{first}"); // wiki 1, meeting 1, two slack channel days
    assert_eq!(first["summarized"], 4);

    // A seat with no tag reads the wiki, the meeting and the public channel, never the private one.
    let open = json(&seqd(&data, &["search", "--query", "refund", "--json"]));
    let titles: Vec<&str> = open["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 3, "{open}");
    assert!(!titles.iter().any(|t| t.contains("leads")), "{titles:?}");
    let lead = json(&seqd(
        &data,
        &[
            "search",
            "--query",
            "refund",
            "--tag",
            "slack:leads",
            "--json",
        ],
    ));
    assert_eq!(lead["hits"].as_array().unwrap().len(), 4, "{lead}");

    // The owner's `--all` reads everything; the private document opens only behind its tag.
    let private_id = lead["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["title"].as_str().unwrap().contains("leads"))
        .unwrap()["id"]
        .as_i64()
        .unwrap()
        .to_string();
    let denied = seqd(&data, &["read", "--id", &private_id, "--json"]);
    assert!(!denied.status.success());
    let doc = json(&seqd(
        &data,
        &["read", "--id", &private_id, "--all", "--json"],
    ));
    assert!(doc["text"].as_str().unwrap().contains("keep quiet"));

    // Nothing new: nothing changes. An edited file changes one document only.
    let again = json(&seqd(&data, &["sync", "--json"]));
    assert!(
        again["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["new"] == 0 && s["changed"] == 0),
        "{again}"
    );
    assert_eq!(again["summarized"], 0);
    std::fs::write(
        wiki.join("refunds.md"),
        "# Refund policy\nRefunds are now paid in two days.",
    )
    .unwrap();
    let edited = json(&seqd(&data, &["sync", "--name", "wiki", "--json"]));
    assert_eq!(edited["sources"][0]["changed"], 1, "{edited}");

    // Removing a source removes what it brought.
    assert!(seqd(&data, &["remove", "--name", "wiki"]).status.success());
    let after = json(&seqd(
        &data,
        &["search", "--query", "two days", "--all", "--json"],
    ));
    // (A machine with Ollama also ranks by meaning, so other sources may answer; the wiki's text must be gone.)
    assert!(
        after["hits"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["source"] != "wiki" && !h["text"].as_str().unwrap().contains("two days")),
        "{after}"
    );
}

/// `corpus grant|grants`: a teammate's hex key gets a tag list, lists and revokes — bad input refuses before touching the store.
#[test]
fn grant_sets_lists_and_revokes_a_computers_tags() {
    let t = Tmp::new("grants");
    let data = t.0.join("data");
    let key = "ab".repeat(32);
    // Missing/short/uppercase keys and a grant with no tags all refuse.
    for args in [
        vec!["grant"],
        vec!["grant", "--key", "abc"],
        vec!["grant", "--key", &"AB".repeat(32)],
        vec!["grant", "--key", &key],
    ] {
        let o = seqd(&data, &args);
        assert!(
            !o.status.success(),
            "{args:?} unexpectedly passed: {}",
            String::from_utf8_lossy(&o.stdout)
        );
    }
    let g = json(&seqd(
        &data,
        &["grant", "--key", &key, "--tag", "slack:leads", "--json"],
    ));
    assert_eq!(g["tags"], serde_json::json!(["slack:leads"]));
    let list = json(&seqd(&data, &["grants", "--json"]))["grants"].clone();
    assert_eq!(
        list,
        serde_json::json!([{ "key": key, "tags": ["slack:leads"] }])
    );
    // Re-grant replaces the list; revoke reports the removal.
    seqd(&data, &["grant", "--key", &key, "--tag", "hr"]);
    let r = json(&seqd(
        &data,
        &["grant", "--key", &key, "--revoke", "--json"],
    ));
    assert_eq!(r["revoked"], true);
    assert!(json(&seqd(&data, &["grants", "--json"]))["grants"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn a_bad_source_is_refused_at_add_and_a_missing_one_fails_the_sync_with_its_reason() {
    let t = Tmp::new("bad");
    let data = t.0.join("data");
    let nope = seqd(
        &data,
        &[
            "add",
            "--kind",
            "zoom",
            "--name",
            "z",
            "--path",
            t.0.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(!nope.status.success());
    assert!(String::from_utf8_lossy(&nope.stdout).contains("unknown source kind"));
    let missing = seqd(
        &data,
        &[
            "add",
            "--kind",
            "folder",
            "--name",
            "m",
            "--path",
            "/nonexistent/x",
            "--json",
        ],
    );
    assert!(!missing.status.success());
    // A source whose folder is deleted after it was added: the sync exits non-zero and names the source.
    let (wiki, _, _) = sources(&t.0);
    json(&seqd(
        &data,
        &[
            "add",
            "--kind",
            "folder",
            "--name",
            "w",
            "--path",
            wiki.to_str().unwrap(),
            "--json",
        ],
    ));
    std::fs::remove_dir_all(&wiki).unwrap();
    let sync = seqd(&data, &["sync", "--json"]);
    assert!(!sync.status.success());
    let v: Value = serde_json::from_slice(&sync.stdout).unwrap();
    assert!(
        !v["sources"][0]["error"].as_str().unwrap().is_empty(),
        "{v}"
    );
}
