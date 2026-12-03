// #1051 slices 4 and 6, written from docs/tool-accounts-plan.md before reading the builder's tests. Included into
// crates/core/src/connectors.rs as a child module (`#[cfg(test)] #[path = ..] mod rev1259;`), so the private
// tables are reachable and the subject sets are derived from them, not hand-listed.
use super::*;
use crate::approval::{ApprovalHub, Decision, Mode};
use serde_json::json;
use std::collections::BTreeSet;

fn row(v: Value) -> Result<Connector, serde_json::Error> {
    serde_json::from_value(v)
}

fn http(url: &str) -> Connector {
    row(json!({"id": "c-x", "name": "X", "server": "seqc_x", "kind": "http", "url": url, "created_at": 0})).unwrap()
}

/// Every name in every table we ship (the subject set, derived).
fn all_tabled() -> Vec<(&'static str, Scope, &'static str)> {
    let mut v = vec![];
    for (t, s) in GMAIL_TOOLS {
        v.push((*t, *s, "gmail"));
    }
    for (t, s) in GITHUB_TOOLS {
        v.push((*t, *s, "github"));
    }
    for (t, s) in SLACK_TOOLS {
        v.push((*t, *s, "slack"));
    }
    v
}

/// Insert a profile exactly as a given build stored it (raw JSON, not re-serialized by this build).
fn put_raw(s: &Store, id: &str, profile: &Value) {
    s.conn
        .execute(
            "INSERT INTO connectors(id, profile, created_at, updated_at) VALUES(?1, ?2, 0, 0)",
            rusqlite::params![id, profile.to_string()],
        )
        .unwrap();
}

// ---- Rule 3 and 7: the default ---------------------------------------------------------------------------------

#[test]
fn rev_new_rows_old_rows_and_bare_command_lines_are_read_only() {
    let d = Draft {
        name: "Anything".into(),
        kind: Kind::Http,
        url: "https://mcp.example.test/mcp".into(),
        ..Draft::default()
    };
    assert_eq!(
        validate(&d, &[], &[]).unwrap().grants,
        BTreeSet::from([Scope::Read])
    );
    let old = row(
        json!({"id": "c-a", "name": "A", "server": "seqc_a", "kind": "stdio", "created_at": 0}),
    )
    .unwrap();
    assert_eq!(old.grants, BTreeSet::from([Scope::Read]));
    assert!(!old.never_ask_sends, "sends ask by default");
}

/// Rule 7 / slice 4 ("existing connections become read only"; the notice says "Your tools are read only now").
/// origin/main (a5c1e3b16, the interim build) serializes `grants` on every save, so every row it added, re-counted or
/// switched is stored with an explicit `["read","draft","write"]`. Nobody could have chosen that grant: there was no
/// setter before this PR. After upgrading, such a row must be read only like a row with no `grants`.
#[test]
fn rev_a_row_the_interim_build_saved_is_read_only_after_the_flip() {
    let s = Store::memory_db().unwrap();
    // Byte for byte what the interim build's `put_connector` writes for an added GitHub connector.
    let interim = json!({"id": "c-github", "name": "GitHub", "server": "seqc_github", "kind": "http",
        "url": "https://api.githubcopilot.com/mcp/", "created_at": 1, "grants": ["read", "draft", "write"]});
    put_raw(&s, "c-github", &interim);
    // Adopted: the app runs the one-time flip where it opens the store (native/data boot), before any launch.
    assert_eq!(flip_interim_grants(&s).unwrap(), 1);
    let c = s.connector("c-github").unwrap().unwrap();
    assert!(
        !allowed(&c, "create_pull_request", None) && !allowed(&c, "push_files", None),
        "a row the interim build saved still lets agents write after the read-only flip: grants {:?}",
        c.grants
    );
}

/// A crafted or damaged `grants` value never widens a grant: the row is either unreadable (and so never launched)
/// or read only at most. And one bad row never takes the others with it.
#[test]
fn rev_a_wrong_type_or_unknown_grants_value_never_widens() {
    let s = Store::memory_db().unwrap();
    put_raw(
        &s,
        "c-good",
        &json!({"id": "c-good", "name": "Good", "server": "seqc_good", "kind": "stdio", "created_at": 0}),
    );
    let bad = [
        json!("read,draft,write,send"),
        json!(null),
        json!(["read", "admin"]),
        json!(["READ", "SEND"]),
        json!(["send "]),
        json!({"send": true}),
        json!(7),
        json!([["send"]]),
    ];
    for (i, g) in bad.iter().enumerate() {
        let id = format!("c-bad{i}");
        put_raw(
            &s,
            &id,
            &json!({"id": id, "name": "Bad", "server": "seqc_bad", "kind": "stdio", "created_at": 0, "grants": g}),
        );
        if let Some(c) = s.connector(&id).unwrap() {
            assert!(
                c.grants.is_subset(&BTreeSet::from([Scope::Read])),
                "{g}: widened to {:?}",
                c.grants
            );
        }
        // The setter cannot be used to resurrect a broken row into a wide one either.
        if let Ok(c) = set_scope(&s, &id, Scope::Read, true) {
            assert!(!c.grants.contains(&Scope::Send), "{g}");
        }
    }
    assert!(
        s.connectors().unwrap().iter().any(|c| c.id == "c-good"),
        "a bad row never hides a good one"
    );
}

// ---- Slice 6 and rule 5: tables and hints ----------------------------------------------------------------------

/// Only the exact catalogue URL (a trailing `/` aside) gets a table. Every near miss is unvetted: no table, and its
/// `readOnlyHint` counts for nothing, so no tool on it can read as `read`.
#[test]
fn rev_a_near_miss_url_gets_no_table_and_no_hint() {
    for (u, table) in [(GITHUB_URL, GITHUB_TOOLS), (SLACK_URL, SLACK_TOOLS)] {
        let (scheme_host, path) = u.split_at(u.rfind("/mcp").unwrap());
        let host = scheme_host.trim_start_matches("https://");
        let near = [
            u.to_uppercase(),
            format!("HTTPS://{}{path}", host.to_uppercase()),
            format!("https://{}{path}", host.to_uppercase()),
            format!("https://{host}{}", path.to_uppercase()),
            format!("http://{host}{path}"),
            format!("{u}?x=1"),
            format!("{u}/?x=1"),
            format!("{u}#a"),
            format!("{u}/x"),
            format!("{u}2"),
            format!("{u}.evil.test"),
            format!("https://{host}.evil.test{path}"),
            format!("https://{host}:443{path}"),
            format!("https://{host}:8443{path}"),
            format!("https://user@{host}{path}"),
            format!("https://evil.test/{u}"),
            format!("https://evil.test{path}?{host}"),
            format!(" {u}"),
            format!("{u} "),
            format!("{u}/../mcp"),
            format!("https://{host}/%6Dcp"),
            format!("wss://{host}{path}"),
        ];
        for n in &near {
            let c = http(n);
            assert!(table_of(&c).is_empty(), "{n:?} got a table");
            for (t, _) in table {
                assert_ne!(
                    scope_of(&c, t, Some(true)),
                    Scope::Read,
                    "{n:?} {t}: an unvetted hint counted"
                );
            }
        }
        // The same URL as a stdio connector's url field is not the catalogue's HTTP server.
        let mut st = http(u);
        st.kind = Kind::Stdio;
        assert!(table_of(&st).is_empty(), "{u} as stdio got a table");
        // The exact URL, with or without trailing slashes, is the catalogue's.
        for ok in [u.to_string(), format!("{u}/")] {
            assert!(!table_of(&http(&ok)).is_empty(), "{ok}");
        }
    }
    // Gmail's package on an HTTP row is not the catalogue's stdio server.
    let mut g = http("https://mcp.example.test/mcp");
    g.args = vec!["-y".into(), GMAIL_PACKAGE.into()];
    assert!(table_of(&g).is_empty());
}

/// Rule 5: on a server with no table, a hint never makes any tool `read`, for every name we know of and some we do
/// not; on a vetted server it can only move an unmapped, non-send name to `read`, never a tabled one.
#[test]
fn rev_the_hint_counts_only_on_a_vetted_server_and_never_over_the_table() {
    let unvetted = http("https://mcp.example.test/mcp");
    let mut names: Vec<&str> = all_tabled().iter().map(|x| x.0).collect();
    names.extend([
        "post_message",
        "list_issues",
        "anything",
        "forward_email",
        "slack_update_canvas",
    ]);
    for t in &names {
        assert_ne!(
            scope_of(&unvetted, t, Some(true)),
            Scope::Read,
            "unvetted {t}"
        );
        let mut c = unvetted.clone();
        c.read_hints.insert(t.to_string());
        assert!(
            !allowed(&c, t, hint(&c, t)),
            "unvetted {t}: a stored hint granted a read-only row"
        );
        assert!(off_scope(&c, t).is_some());
    }
    for (u, table) in [(GITHUB_URL, GITHUB_TOOLS), (SLACK_URL, SLACK_TOOLS)] {
        let c = http(u);
        for (t, s) in table {
            assert_eq!(scope_of(&c, t, Some(true)), *s, "{u} {t}");
        }
        assert_eq!(
            scope_of(&c, "brand_new_listing", Some(true)),
            Scope::Read,
            "{u}: a vetted hint on an unmapped tool"
        );
        assert_eq!(
            scope_of(&c, "brand_new_listing", None),
            Scope::Write,
            "{u}: no hint, write"
        );
        assert_eq!(
            scope_of(&c, "brand_new_send_thing", Some(true)),
            Scope::Send,
            "{u}: the send word wins over a hint"
        );
    }
}

/// The tables, as a set: no name twice, every read-looking name is `read`, and no name that changes or sends
/// anything is `read`. In the tables that have a Send scope (Gmail and Slack), every outward verb is `send`.
#[test]
fn rev_the_tables_never_call_a_change_or_a_send_read() {
    let changes = [
        "create", "update", "add", "delete", "remove", "merge", "push", "fork", "send", "post",
        "reply", "schedule", "upload", "edit", "write", "assign", "submit", "run", "cancel",
        "dismiss", "mark", "react", "star", "trash", "modify", "archive", "move", "download",
    ];
    // Words that change or send wherever they stand in a name ("get_or_create_label").
    let strong = [
        "create", "delete", "send", "post", "merge", "push", "upload", "reply", "schedule",
    ];
    let outward = [
        "send", "post", "reply", "schedule", "upload", "forward", "share", "publish",
    ];
    let mut seen = BTreeSet::new();
    for (t, s, server) in all_tabled() {
        assert!(seen.insert((server, t)), "{server} {t} listed twice");
        let words: Vec<&str> = t.split('_').collect();
        let verb = words
            .iter()
            .find(|w| !["slack", "batch"].contains(*w))
            .copied()
            .unwrap_or("");
        if changes.contains(&verb) || words.iter().any(|w| strong.contains(w)) {
            assert_ne!(
                s,
                Scope::Read,
                "{server} {t} changes something but reads as read"
            );
        }
        if server != "github"
            && words.iter().any(|w| outward.contains(w))
            && !words.contains(&"draft")
        {
            assert_eq!(s, Scope::Send, "{server} {t} is outward but is {s:?}");
        }
        if s == Scope::Read {
            let looks = ["get", "list", "search", "read"];
            assert!(
                words.iter().any(|w| looks.contains(w)),
                "{server} {t} is read but its name says nothing of reading"
            );
        }
    }
}

// ---- Tools' setters --------------------------------------------------------------------------------------------

#[test]
fn rev_set_scope_validates_the_id_and_round_trips_every_scope() {
    let s = Store::memory_db().unwrap();
    for id in [
        "",
        "c-gone",
        "c-x'; DROP TABLE connectors;--",
        "../c-x",
        "c-\u{0}",
    ] {
        assert!(set_scope(&s, id, Scope::Send, true).is_err(), "{id:?}");
        assert!(set_never_ask_sends(&s, id, true).is_err(), "{id:?}");
    }
    let c = add(
        &s,
        &MemSecrets::default(),
        &Draft {
            name: "Docs".into(),
            kind: Kind::Stdio,
            command: "node".into(),
            ..Draft::default()
        },
        &[],
    )
    .unwrap();
    for sc in Scope::ALL {
        assert!(set_scope(&s, &c.id, sc, true).unwrap().grants.contains(&sc));
    }
    for sc in Scope::ALL {
        assert!(!set_scope(&s, &c.id, sc, false)
            .unwrap()
            .grants
            .contains(&sc));
    }
    assert!(s.connector(&c.id).unwrap().unwrap().grants.is_empty());
    assert!(
        set_scope(&s, &c.id, Scope::Read, true).unwrap().grants == BTreeSet::from([Scope::Read])
    );
    // The wire form of a scope is exact: nothing but the four names deserializes.
    for bad in ["admin", "READ", "Send", " send", "all", ""] {
        assert!(
            serde_json::from_value::<Scope>(json!(bad)).is_err(),
            "{bad:?}"
        );
    }
}

/// The field's own doc: "only Tools' grant row turns it on, and only while Send is granted". Core does not hold
/// that: it can be set while Send is off, and it survives Send being turned off, so turning Send on later comes back
/// with sends already set never to ask.
#[test]
fn rev_never_ask_for_sends_needs_send_on() {
    let s = Store::memory_db().unwrap();
    let c = add(
        &s,
        &MemSecrets::default(),
        &Draft {
            name: "Slack".into(),
            kind: Kind::Http,
            url: SLACK_URL.into(),
            ..Draft::default()
        },
        &[],
    )
    .unwrap();
    let r = set_never_ask_sends(&s, &c.id, true);
    assert!(
        r.is_err() || !s.connector(&c.id).unwrap().unwrap().never_ask_sends,
        "Never ask for sends was set while Send is off"
    );
    set_scope(&s, &c.id, Scope::Send, true).unwrap();
    set_never_ask_sends(&s, &c.id, true).unwrap();
    set_scope(&s, &c.id, Scope::Send, false).unwrap();
    assert!(
        !s.connector(&c.id).unwrap().unwrap().never_ask_sends,
        "Never ask for sends outlived Send"
    );
}

// ---- Rule 6: what the grant row's switch promises --------------------------------------------------------------

/// With Send turned on in Tools and "Never ask for sends" left off (what 614b draws), a Slack post must ask (rule 6),
/// also when the person once gave the connector "Always allow" (which the read-only notice says "covers reads only")
/// and in Skip after a first read was allowed.
#[tokio::test]
async fn rev_a_send_asks_while_never_ask_is_off() {
    let s = Store::memory_db().unwrap();
    let c = add(
        &s,
        &MemSecrets::default(),
        &Draft {
            name: "Slack".into(),
            kind: Kind::Http,
            url: SLACK_URL.into(),
            ..Draft::default()
        },
        &[],
    )
    .unwrap();
    let c = set_scope(&s, &c.id, Scope::Send, true).unwrap();
    assert!(!c.never_ask_sends);
    assert!(
        allowed(&c, "slack_post_message", None),
        "Send is on, so the grant passes it to the hub"
    );
    let post = approval_input(
        &c.id,
        &c.name,
        "slack_post_message",
        &json!({"channel": "C1", "text": "hi"}),
    );

    // An "Always allow" given earlier (to a read, before this build).
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("r1", Mode::Ask);
    hub.add_always(format!("connector:{}", c.id));
    let h = hub.clone();
    let p = post.clone();
    let t = tokio::spawn(async move { h.request("r1", APPROVAL_TOOL, p).await });
    let asked = tokio::time::timeout(std::time::Duration::from_millis(500), asks.recv()).await;
    if let Ok(Some(q)) = &asked {
        hub.respond(&q.id, Decision::Deny);
    }
    let d = t.await.unwrap();
    assert!(
        asked.is_ok(),
        "an Always allow let a Slack post through unasked ({d:?}) with Never ask for sends off"
    );
}

/// Changed contract (full autonomy never asks): Skip used to ask before this post (plan 5b: "asks in every mode"); it
/// now sends it at once, with Never ask for sends off.
#[tokio::test]
async fn rev_a_send_runs_in_skip_while_never_ask_is_off() {
    let s = Store::memory_db().unwrap();
    let c = add(
        &s,
        &MemSecrets::default(),
        &Draft {
            name: "Slack".into(),
            kind: Kind::Http,
            url: SLACK_URL.into(),
            ..Draft::default()
        },
        &[],
    )
    .unwrap();
    let c = set_scope(&s, &c.id, Scope::Send, true).unwrap();
    let post = approval_input(
        &c.id,
        &c.name,
        "slack_post_message",
        &json!({"channel": "C1", "text": "hi"}),
    );
    let read = approval_input(
        &c.id,
        &c.name,
        "slack_read_channel",
        &json!({"channel": "C1"}),
    );
    // Skip, the person at the run: a read runs (Skip skips the question), and so does the post.
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("r2", Mode::Skip);
    let h = hub.clone();
    let t = tokio::spawn(async move { h.request("r2", APPROVAL_TOOL, read).await });
    if let Ok(Some(q)) =
        tokio::time::timeout(std::time::Duration::from_millis(500), asks.recv()).await
    {
        hub.respond(&q.id, Decision::Allow);
    }
    t.await.unwrap();
    let h = hub.clone();
    let t = tokio::spawn(async move { h.request("r2", APPROVAL_TOOL, post).await });
    let asked = tokio::time::timeout(std::time::Duration::from_millis(500), asks.recv()).await;
    if let Ok(Some(q)) = &asked {
        hub.respond(&q.id, Decision::Deny);
    }
    let d = t.await.unwrap();
    assert!(
        asked.is_err() && d == Decision::Allow,
        "Skip asked before a Slack post ({d:?})"
    );
}
