//! The pull request of a branch, read from a pretend GitHub, and what a person answers there.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, changes::*};
use serde_json::{Value, json};
use std::fs;
use world::*;

const URL: &str = "https://example.com/shop/pull/7";

fn said(who: &str, at: &str, words: &str) -> Value {
    json!({"author": {"login": who}, "createdAt": at, "body": words, "viewerDidAuthor": who == "kim", "url": format!("{URL}#{at}")})
}

fn some(nodes: Value) -> Value {
    json!({"totalCount": nodes.as_array().unwrap().len(), "nodes": nodes})
}

fn talk(id: &str, line: u32, hunk: &str, words: &str) -> Value {
    let mut first = said("sam", "2026-12-23T09:00:00Z", words);
    first["diffHunk"] = hunk.into();
    json!({"id": id, "isResolved": false, "isOutdated": false, "viewerCanReply": true, "viewerCanResolve": true, "viewerCanUnresolve": false,
        "path": "a.txt", "line": line, "originalLine": line, "diffSide": "RIGHT", "comments": some(json!([first]))})
}

fn pull() -> Value {
    let run = |name: &str, status: &str, end: Value| {
        json!({"__typename": "CheckRun", "name": name, "status": status, "conclusion": end,
        "detailsUrl": "https://example.com/run/1", "title": "3 failed", "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}}})
    };
    let checks = json!([run("test", "COMPLETED", "FAILURE".into()), run("lint", "COMPLETED", "SUCCESS".into()), run("mac", "IN_PROGRESS", Value::Null),
        {"__typename": "StatusContext", "context": "preview", "state": "SUCCESS", "targetUrl": "javascript:alert(1)", "description": "Ready"}]);
    let mut review = said("sam", "2026-12-23T10:00:00Z", "Nearly there.");
    review["state"] = "CHANGES_REQUESTED".into();
    let mut empty = said("sam", "2026-12-23T10:00:01Z", "");
    empty["state"] = "COMMENTED".into();
    let mut mine = said("kim", "2026-12-23T10:00:02Z", "Not sent yet");
    mine["state"] = "PENDING".into();
    json!({"number": 7, "title": "Pay once", "body": "Why.<!-- a robot's own note -->", "url": URL, "state": "OPEN", "isDraft": false,
        "headRefOid": "abc", "headRefName": "pay", "baseRefName": "main", "mergeable": "CONFLICTING",
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": some(checks)}}}]},
        "reviewThreads": some(json!([talk("T1", 3, "@@ -1,2 +1,3 @@\n 1\n+two", "Why two?"), talk("T2", 9, "@@ -9 +9 @@\n+gone", "And this?")])),
        "reviews": some(json!([review, empty, mine])),
        "comments": some(json!([said("kim", "2026-12-23T08:00:00Z", "Please look.\r\nThanks.")]))})
}

fn world(it: &Value) -> World {
    let w = World::new();
    run(w.room.path(), &["init", "-q", "--bare", "-b", "main", "far.git"]);
    w.git(&["remote", "add", "origin", &w.room.path().join("far.git").to_string_lossy()]);
    w.git(&["push", "-q", "origin", "main"]);
    w.git(&["checkout", "-q", "-b", "pay"]);
    knows(&w, it);
    w
}

fn knows(w: &World, it: &Value) {
    fs::write(w.room.path().join("gh.pull.json"), json!({"data": {"resource": it}}).to_string()).unwrap();
}

fn does(w: &World, what: &str) {
    fs::write(w.room.path().join("gh.does"), what).unwrap();
}

fn log(w: &World) -> String {
    fs::read_to_string(w.room.path().join("gh.log")).unwrap_or_default()
}

#[test]
fn a_pull_request_that_somebody_opened_elsewhere_is_found_with_its_checks_and_its_talks() {
    let w = world(&pull());
    w.write("a.txt", "0\n1\nmore\ntwo\n");
    assert_eq!(w.book.pull(false).unwrap(), None, "nobody was asked yet");
    assert_eq!(log(&w), "");
    let it = w.book.pull(true).unwrap().unwrap();
    assert_eq!(
        (it.number, it.title.as_str(), it.text.as_str(), it.is, it.clashes),
        (7, "Pay once", "Why.", PullIs::Open, true)
    );
    let checks: Vec<_> = it.checks.iter().map(|c| (c.name.as_str(), c.is, c.url.is_some())).collect();
    let all = [
        ("CI, test", CheckIs::Failed, true),
        ("CI, lint", CheckIs::Passed, true),
        ("CI, mac", CheckIs::Runs, true),
        ("preview", CheckIs::Passed, false),
    ];
    assert_eq!(checks, all, "an address that is none on the web is not one");
    let talks: Vec<_> =
        it.talks.iter().map(|t| (t.said[0].who.as_str(), t.said[0].words.as_str(), t.verdict, t.line)).collect();
    // The line stands somewhere else here by now, and the other one is gone.
    let all = [
        ("kim", "Please look.\nThanks.", None, None),
        ("sam", "Nearly there.", Some(Verdict::Changes), None),
        ("sam", "Why two?", None, Some(4)),
        ("sam", "And this?", None, None),
    ];
    assert_eq!(talks, all);
    assert_eq!(
        (it.talks[0].said[0].mine, it.talks[2].quote.as_str(), it.talks[3].quote.as_str()),
        (true, "two", "gone")
    );
    assert_eq!(it.talks[0].said[0].at, 1_798_012_800_000);
    // From now on its place is known, and the bar goes there.
    assert_eq!(w.look(Span::Folder).out.unwrap().url.as_deref(), Some(URL));
    // Without asking again the places are those of now.
    let asked = log(&w);
    w.write("a.txt", "two\n");
    assert_eq!(w.book.pull(false).unwrap().unwrap().talks[2].line, Some(1));
    assert_eq!(log(&w), asked);
}

#[test]
fn an_answer_goes_to_the_talk_that_was_seen_and_nowhere_else() {
    let w = world(&pull());
    let no = |it: nova_model::No| it.code;
    assert_eq!(w.book.answer(URL, Some("T1"), "Yes").map_err(no), Err(NoCode::Late), "nothing was seen yet");
    w.book.pull(true).unwrap();
    let before = log(&w);
    assert_eq!(w.book.answer(URL, Some("T9"), "Yes").map_err(no), Err(NoCode::Late));
    assert_eq!(w.book.answer("https://example.com/other/pull/1", None, "Yes").map_err(no), Err(NoCode::Late));
    assert_eq!(w.book.settle(URL, "T9", true).map_err(no), Err(NoCode::Late));
    assert_eq!(w.book.answer(URL, Some("T1"), " \n").map_err(no), Err(NoCode::Invalid));
    assert_eq!(log(&w), before, "nothing went out");
    w.book.answer(URL, Some("T1"), "Because \"one\" is @not enough.\n").unwrap();
    w.book.settle(URL, "T1", true).unwrap();
    w.book.settle(URL, "T1", false).unwrap();
    w.book.answer(URL, None, "All done.").unwrap();
    let went = log(&w).split_off(before.len());
    let api = "api|graphql|--hostname|example.com|-f|";
    let all = format!(
        "{api}addPullRequestReviewThreadReply|-f|talk=T1|-F|words=@-\nBecause \"one\" is @not enough.\n\
        {api}resolveReviewThread|-f|talk=T1\n\n{api}unresolveReviewThread|-f|talk=T1\n\n\
        pr|comment|{URL}|--body-file|-\nAll done.\n"
    );
    assert_eq!(went, all);
    does(&w, "no");
    let words = w.book.answer(URL, None, "Once more").unwrap_err().words;
    assert!(words.contains("Resource not accessible"), "{words}");
}

/// With a check that failed in a job of GitHub's own, and in what state a merge is.
fn ready(state: &str) -> Value {
    let mut it = pull();
    it["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]["detailsUrl"] =
        "https://example.com/shop/actions/runs/5/job/91?pr=7".into();
    it["mergeStateStatus"] = state.into();
    it["repository"] = json!({"viewerPermission": "WRITE", "viewerDefaultMergeMethod": "SQUASH"});
    it
}

#[test]
fn why_a_job_failed_is_the_end_of_the_step_that_failed() {
    let w = world(&ready("BLOCKED"));
    assert_eq!(w.book.log(91).unwrap_err().code, NoCode::Late, "nothing was seen yet");
    let it = w.book.pull(true).unwrap().unwrap();
    assert_eq!(it.checks.iter().map(|c| c.job).collect::<Vec<_>>(), [Some(91), None, None, None]);
    let steps = [
        "##[group]Run actions/checkout@v5",
        "with:",
        "##[endgroup]",
        "Fetching",
        "##[group]Run npm test",
        "npm test",
        "shell: /usr/bin/bash -e {0}",
        "##[endgroup]",
        "##[group]Prices",
        "\u{1b}[32mok\u{1b}[0m 1 of 2",
        "##[endgroup]",
        "\u{1b}[31;1mnot ok\u{1b}[0m 2 of 2 at 12:00:00Z",
        "##[error]src/pay.ts: expected 1, got 2",
        "##[error]Process completed with exit code 1.",
        "Post job cleanup.",
        "##[group]Run after",
        "##[endgroup]",
        "git version 2",
    ];
    let log: String = steps.iter().map(|it| format!("2026-12-24T09:00:00.1234567Z {it}\r\n")).collect();
    fs::write(w.room.path().join("gh.job.txt"), format!("\u{feff}{log}")).unwrap();
    let before = self::log(&w);
    let why = "Prices\nok 1 of 2\nnot ok 2 of 2 at 12:00:00Z\nsrc/pay.ts: expected 1, got 2";
    assert_eq!(w.book.log(91).unwrap(), why);
    assert_eq!(self::log(&w).split_off(before.len()), "api|repos/shop/actions/jobs/91/logs|--hostname|example.com\n\n");
    assert_eq!(w.book.log(92).unwrap_err().code, NoCode::Late, "one that nobody saw");
    // Of a long one the end. What says nothing about an error is all of it.
    let mut many: Vec<String> = (0..5000).map(|n| format!("line {n}")).collect();
    many[4990] = "x".repeat(9000);
    fs::write(w.room.path().join("gh.job.txt"), many.join("\n")).unwrap();
    let it = w.book.log(91).unwrap();
    assert!(it.ends_with("line 4998\nline 4999") && it.lines().count() == 120, "{}", it.lines().count());
    assert_eq!(it.lines().map(|it| it.chars().count()).max(), Some(401), "one line is no whole file");
    does(&w, "no");
    assert!(w.book.log(91).unwrap_err().words.contains("Resource not accessible"));
}

#[test]
fn what_one_can_do_next_is_what_github_would_take_and_only_that_is_done() {
    let w = world(&ready("CLEAN"));
    assert_eq!(w.book.next("abc", Next::Merge).unwrap_err().code, NoCode::Late, "nothing was seen yet");
    let next = |it: &Value| {
        knows(&w, it);
        w.book.pull(true).unwrap().unwrap().next
    };
    assert_eq!([next(&ready("CLEAN")), next(&ready("HAS_HOOKS"))], [Some(Next::Merge); 2]);
    assert_eq!([next(&ready("BLOCKED")), next(&ready("UNSTABLE")), next(&ready("DIRTY")), next(&pull())], [None; 4]);
    let with = |state: &str, name: &str, is: Value| {
        let mut it = ready(state);
        it[name] = is;
        it
    };
    assert_eq!(next(&with("CLEAN", "repository", json!({"viewerPermission": "READ"}))), None);
    assert_eq!(next(&with("CLEAN", "state", "MERGED".into())), None);
    let (draft, later) =
        (with("BLOCKED", "isDraft", true.into()), with("BLOCKED", "viewerCanEnableAutoMerge", true.into()));
    let mut waits = with("BLOCKED", "autoMergeRequest", json!({"enabledAt": "2026-12-24T09:00:00Z"}));
    waits["viewerCanDisableAutoMerge"] = true.into();
    for (it, is, went) in [
        (ready("CLEAN"), Next::Merge, format!("pr|merge|{URL}|--squash|--match-head-commit|abc\n\n")),
        (draft, Next::Ready, format!("pr|ready|{URL}\n\n")),
        (later, Next::Later, format!("pr|merge|{URL}|--auto|--squash|--match-head-commit|abc\n\n")),
        (waits, Next::NotLater, format!("pr|merge|{URL}|--disable-auto\n\n")),
    ] {
        assert_eq!(next(&it), Some(is));
        let before = log(&w);
        assert_eq!(w.book.next("abd", is).unwrap_err().code, NoCode::Late, "somebody sent more meanwhile");
        let other = if is == Next::Merge { Next::Later } else { Next::Merge };
        assert_eq!(w.book.next("abc", other).unwrap_err().code, NoCode::Late, "that was not offered");
        assert_eq!(log(&w), before, "nothing went out");
        w.book.next("abc", is).unwrap();
        assert_eq!(log(&w).split_off(before.len()), went);
    }
    next(&ready("CLEAN"));
    let before = log(&w);
    w.book.again(91).unwrap();
    assert_eq!(
        log(&w).split_off(before.len()),
        "api|repos/shop/actions/jobs/91/rerun|--hostname|example.com|--method|POST\n\n"
    );
    assert_eq!(w.book.again(92).unwrap_err().code, NoCode::Late);
    does(&w, "no");
    assert!(w.book.next("abc", Next::Merge).unwrap_err().words.contains("Resource not accessible"));
}

#[test]
fn all_that_are_open_stand_under_the_one_they_go_into() {
    let w = world(&Value::Null);
    let one = |number: u32, from: &str, into: &str| {
        json!({"number": number, "title": format!("T{number}"), "url": format!("https://example.com/shop/pull/{number}"), "state": "OPEN", "isDraft": number == 4,
            "headRefName": from, "baseRefName": into, "mergeable": "MERGEABLE", "isCrossRepository": number == 6, "headRepositoryOwner": {"login": "guest"},
            "statusCheckRollup": [{"__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": if number == 3 { "FAILURE" } else { "SUCCESS" }}]})
    };
    // The guest's branch is called like the one that all go into. Two that go into each other are not lost.
    let all = json!([
        one(6, "main", "main"),
        one(5, "c", "b"),
        one(4, "d", "main"),
        one(3, "b", "a"),
        one(2, "a", "main"),
        one(8, "x", "y"),
        one(9, "y", "x")
    ]);
    fs::write(w.room.path().join("gh.pulls.json"), all.to_string()).unwrap();
    let it = w.book.pulls().unwrap();
    assert_eq!(it.iter().map(|it| it.number).collect::<Vec<_>>(), [6, 4, 2, 3, 5, 8, 9]);
    assert_eq!((it[0].from.as_str(), it[1].is, it[3].checks[0].is), ("guest:main", PullIs::Draft, CheckIs::Failed));
    // Whoever works on one is found by the folder that its branch lies in, also in one within another.
    w.git(&["worktree", "add", "-q", "-b", "a", "side/a"]);
    fs::create_dir(w.root.join("side/a/src")).unwrap();
    let at = |it: &str| w.root.join(it).to_string_lossy().into_owned();
    let on =
        w.book.branches(&[at("side/a/src"), at(""), at("side/none"), w.room.path().to_string_lossy().into_owned()]);
    assert_eq!(on, [Some("a".into()), Some("pay".into()), None, None]);
    does(&w, "out");
    assert!(w.book.pulls().unwrap_err().words.contains("gh auth login"));
}

#[test]
fn without_a_pull_request_or_a_sign_in_it_says_so_and_nothing_is_forgotten() {
    let w = world(&pull());
    does(&w, "none");
    assert_eq!(w.book.pull(true).unwrap(), None);
    does(&w, "out");
    assert!(w.book.pull(true).unwrap_err().words.contains("gh auth login"));
    does(&w, "");
    assert!(w.book.pull(true).unwrap().is_some());
    does(&w, "out");
    assert!(w.book.pull(true).is_err());
    assert!(w.book.pull(false).unwrap().is_some(), "what it said last is still there");
    // From the branch that all start from there is none, and nobody is asked.
    does(&w, "");
    w.git(&["checkout", "-q", "main"]);
    let before = log(&w);
    assert_eq!(w.book.pull(true).unwrap(), None);
    assert_eq!(log(&w), before);
}

#[test]
fn a_file_outside_and_more_than_github_gives_do_no_harm() {
    let mut it = pull();
    it["reviewThreads"]["nodes"][0]["path"] = "../secret.txt".into();
    it["reviewThreads"]["nodes"][1]["comments"]["nodes"] = json!([]);
    it["comments"]["totalCount"] = 80.into();
    it["comments"]["nodes"][0]["author"] = Value::Null;
    it["comments"]["nodes"][0]["body"] = "x".repeat(9000).into();
    it["commits"]["nodes"][0]["commit"]["statusCheckRollup"] = Value::Null;
    it["state"] = "MERGED".into();
    let w = world(&it);
    fs::write(w.room.path().join("secret.txt"), "two\n").unwrap();
    let it = w.book.pull(true).unwrap().unwrap();
    assert_eq!((it.is, it.more, it.checks.len(), it.talks.len()), (PullIs::Merged, true, 0, 3));
    assert_eq!((it.talks[2].line, it.talks[0].said[0].who.as_str()), (None, "Somebody who left"));
    assert_eq!(it.talks[0].said[0].words.chars().count(), 4001);
    knows(&w, &Value::Null);
    assert_eq!(w.book.pull(true).unwrap(), None);
}
