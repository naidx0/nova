//! What a window learns of changes, from the real host with an agent that really writes files.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    changes::{What, *},
    *,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

fn git(folder: &Path, args: &[&str]) -> String {
    let said = Command::new("git").args(args).current_dir(folder).output().unwrap();
    assert!(said.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&said.stderr));
    String::from_utf8_lossy(&said.stdout).into_owned()
}

/// A repository with one commit, and a thread in it.
async fn begin(room: &Path) -> (Engine, Window, ThingId) {
    let work = room.join("shop");
    fs::create_dir(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    fs::write(work.join("pay.ts"), "export function pay(cart) {\n  return charge(cart.total)\n}\n").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-qm", "First"]);
    let engine = Engine::start(&room.join("nova"));
    let mut w = Window::open(&room.join("nova"));
    let (workspace, thing) = (WorkspaceId::new(), ThingId::new());
    let folder = Some(work.to_string_lossy().into_owned());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Shop".into(), folder }).await;
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    w.ok(Act::Make { id: thing, workspace, kind, name: Some("Never charge twice".into()) }).await;
    w.look_at(thing).await;
    (engine, w, thing)
}

async fn ask(w: &mut Window, ask: AskChanges) -> GotChanges {
    let before = w.got.len();
    w.send(Up::Get { id: 1 << 40, get: Get::Changes(ask) });
    w.until("an answer about changes", |w| w.got.len() > before).await;
    let Some(Got::Changes(got)) = w.got.pop() else { panic!("another answer") };
    got
}

async fn look(w: &mut Window, thing: ThingId) -> Look {
    let GotChanges::Look(look) = ask(w, AskChanges::Look { thing, span: Span::Last }).await else { panic!() };
    *look
}

fn locks(of: usize) -> String {
    (0..20_000).map(|n| format!("package {} is at version {n}\n", n * of)).collect()
}

/// A thread in a folder where a program wrote its lock file of 20,000 lines anew. Nova lets go of a look after `idle`.
async fn large(room: &Path, idle: Duration) -> (desk::puppet::Here, ThingId) {
    let (engine, w, thing) = begin(room).await;
    w.close().await;
    drop(engine);
    fs::write(room.join("shop/yarn.lock"), locks(3)).unwrap();
    git(&room.join("shop"), &["add", "-A"]);
    git(&room.join("shop"), &["commit", "-qm", "Locks"]);
    fs::write(room.join("shop/yarn.lock"), locks(7)).unwrap();
    let limits = nova_host::Limits { idle, ..Default::default() };
    (desk::puppet::Here::with(&room.join("nova"), &[], limits), thing)
}

/// On a slow computer git takes its time for a large change, and the look is there only after Nova looked for old ones.
#[tokio::test]
async fn a_look_that_took_longer_to_make_than_nova_waits_is_let_go_too() {
    let room = tempfile::tempdir().unwrap();
    let (_here, thing) = large(room.path(), Duration::from_millis(1)).await;
    let mut w = Window::open(&room.path().join("nova"));
    w.look_at(thing).await;
    w.wait(500).await;
    let before = crate::HELD.current_usage();
    ask(&mut w, AskChanges::Look { thing, span: Span::Folder }).await;
    let more = || crate::HELD.current_usage().saturating_sub(before) >> 10;
    w.until("nothing of it is left in memory", |_| more() < 700).await;
}

/// Such a lock file took 3 MB for each time that somebody looked, for as long as the engine ran.
#[tokio::test]
async fn what_somebody_looked_at_is_let_go_when_nobody_reads_on_and_is_there_when_they_do() {
    let room = tempfile::tempdir().unwrap();
    let (_here, thing) = large(room.path(), Duration::from_millis(500)).await;
    let mut w = Window::open(&room.path().join("nova"));
    w.look_at(thing).await;
    w.wait(500).await;
    let before = crate::HELD.current_usage();
    let GotChanges::Look(look) = ask(&mut w, AskChanges::Look { thing, span: Span::Folder }).await else { panic!() };
    let lines = async |w: &mut Window| {
        let lines = AskChanges::Lines { look: look.id.clone(), file: 0, from: 39_000, count: 20 };
        let GotChanges::Lines(lines) = ask(w, lines).await else { panic!("no lines") };
        lines
    };
    let first = lines(&mut w).await;
    assert_eq!(first.len(), 20);
    let more = || crate::HELD.current_usage().saturating_sub(before) >> 10;
    assert!(more() > 1_000, "while somebody reads it is in memory, or this shows nothing: {} KB", more());
    w.until("nothing of it is left in memory", |_| more() < 500).await;
    assert_eq!(lines(&mut w).await, first, "whoever reads on finds it as it was");
    // Another window, or a phone, that has the same look open. It asks when it was let go once more.
    let mut other = Window::open(&room.path().join("nova"));
    other.look_at(thing).await;
    w.until("nothing of it is left in memory again", |_| more() < 700).await;
    assert_eq!(lines(&mut other).await, first, "and so does everybody else who has it open");
    // The file is another one now. Nobody gets lines of that under the numbers of the old one: the window asks anew.
    fs::write(room.path().join("shop/yarn.lock"), locks(11)).unwrap();
    w.until("nothing of it is left in memory at last", |_| more() < 700).await;
    let old = AskChanges::Lines { look: look.id.clone(), file: 0, from: 39_000, count: 20 };
    for w in [&mut w, &mut other] {
        w.send(Up::Get { id: 1 << 41, get: Get::Changes(old.clone()) });
        w.until("a no", |w| !w.no.is_empty()).await;
        assert_eq!(w.no.pop().unwrap().code, NoCode::Late);
    }
    let GotChanges::Look(new) = ask(&mut w, AskChanges::Look { thing, span: Span::Folder }).await else { panic!() };
    assert_ne!(new.id, look.id);
}

/// An agent names files in its own way, also some that nobody changed.
#[tokio::test]
async fn a_window_reads_a_file_that_an_agent_named() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    fs::create_dir(work.join("web")).unwrap();
    fs::write(work.join("web/50% off.html"), "<h1>Half</h1>").unwrap();
    fs::write(work.join("till.PNG"), [0x89, b'P', b'N', b'G', 0]).unwrap();
    fs::write(work.join("till.bin"), [1, 0, 2]).unwrap();
    fs::write(work.join("long.log"), vec![b'x'; (2 << 20) + 1]).unwrap();
    fs::write(room.path().join("beside.txt"), "one\ntwo\n").unwrap();
    let mut see = async |path: String| {
        let GotChanges::File(it) = ask(&mut w, AskChanges::File { thing, path }).await else { panic!("no file") };
        *it
    };
    let it = see("./pay.ts".into()).await;
    assert_eq!((&*it.path, it.holds), ("pay.ts", Holds::Text));
    assert!(it.inside.starts_with("export function pay(cart) {\n"));
    let it = see(work.join("web/50% off.html").display().to_string()).await;
    assert_eq!(it.path, "web/50% off.html", "from the root of the disk it is the same file");
    assert!(it.url.starts_with("file:///") && it.url.ends_with("/shop/web/50%25%20off.html"), "{}", it.url);
    let it = see("till.PNG".into()).await;
    assert_eq!((it.holds, &*it.inside), (Holds::Picture, "iVBORwA="));
    let it = see("till.bin".into()).await;
    assert_eq!((it.holds, it.size, &*it.inside), (Holds::Binary, 3, ""));
    let it = see("long.log".into()).await;
    assert_eq!((it.holds, &*it.inside), (Holds::Large, ""));
    let it = see("../beside.txt".into()).await;
    assert!(it.path.ends_with("/beside.txt") && it.inside == "one\ntwo\n", "{}", it.path);

    for (path, words) in [
        ("web/gone.ts", "There is no file gone.ts there."),
        ("web", "web is a folder."),
        ("//till.example/share/pay.ts", "There is no file pay.ts there."),
        (r"\\till.example\share\pay.ts", "There is no file pay.ts there."),
    ] {
        let before = w.no.len();
        w.send(Up::Get { id: 1 << 40, get: Get::Changes(AskChanges::File { thing, path: path.into() }) });
        w.until("a no", |w| w.no.len() > before).await;
        assert_eq!(w.no.last().unwrap().words, words);
    }
}

/// A phone shows it in a place of 140 by 76.
#[tokio::test]
async fn the_first_look_of_a_file_is_small() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    // No two dots are the same, as in a photo.
    let dot = |x: u32, y: u32| {
        x.wrapping_mul(7919).wrapping_add(y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761).to_le_bytes()
    };
    let whole = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([dot(x, y)[2], dot(x, y)[3], if x < 800 { 0 } else { 255 }])
    });
    whole.save(work.join("shop.png")).unwrap();
    let sign = image::RgbaImage::from_fn(900, 900, |x, y| {
        image::Rgba([dot(x, y)[2], dot(x, y)[3], 0, if x < 450 { 0 } else { 255 }])
    });
    sign.save(work.join("sign.png")).unwrap();
    whole.save(work.join("shop.jpg")).unwrap();
    whole.save(work.join("shop.webp")).unwrap();
    fs::write(work.join("broken.png"), vec![7; 40_000]).unwrap();
    fs::write(work.join("till.svg"), "<svg/>").unwrap();
    fs::write(work.join("large.svg"), "<svg/>".repeat(9000)).unwrap();
    fs::write(work.join("report.md"), "# Sold\n\nTea sold best.").unwrap();
    fs::write(work.join("shop.html"), "<h1>Shop</h1>".repeat(9000)).unwrap();
    let mut see = async |path: &str| {
        let GotChanges::File(it) = ask(&mut w, AskChanges::Small { thing, path: path.into() }).await else {
            panic!("no file")
        };
        *it
    };
    for name in ["shop.png", "shop.jpg", "shop.webp"] {
        let it = see(name).await;
        let small = STANDARD.decode(&it.inside).unwrap();
        assert!(it.size > 400_000 && small.len() < 60_000, "{name}: {} of {}", small.len(), it.size);
        let seen = image::load_from_memory(&small).unwrap().to_rgb8();
        assert_eq!(seen.dimensions(), (420, 228));
        assert!(
            seen.get_pixel(20, 100).0[2] < 60 && seen.get_pixel(400, 100).0[2] > 195,
            "{name}: left and right stay where they are"
        );
    }
    let small = image::load_from_memory(&STANDARD.decode(see("sign.png").await.inside).unwrap()).unwrap().to_rgba8();
    assert_eq!((small.get_pixel(9, 9).0[3], small.get_pixel(400, 9).0[3]), (0, 255), "one sees through it as before");
    for none in ["broken.png", "large.svg", "pay.ts", "report.md"] {
        assert_eq!(see(none).await.inside, "", "{none}");
    }
    assert_eq!(see("till.svg").await.inside, "<svg/>");
    assert_eq!(see("shop.html").await.inside.len(), 32 << 10);
}

#[tokio::test]
async fn a_window_reads_what_a_turn_changed_and_why_and_commits_what_it_kept() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    fs::write(work.join("mine.txt"), "half a thought\n").unwrap();
    let script = "say Each payment gets an id of its own, so a second press charges nothing:\n\
                  edit pay.ts charge(cart.total) => charge(cart.total, cart.id)\n\
                  quiet made.txt by a command\\n\nsay Done. Nobody pays twice now.";
    w.say(thing, script).await;
    w.ended(thing, 1).await;
    let seen = look(&mut w, thing).await;
    let files: Vec<_> = seen.files.iter().map(|f| (f.path.as_str(), f.parts[0].by)).collect();
    assert_eq!(files, [("pay.ts", By::Agent), ("made.txt", By::Unclear)], "{seen:#?}");
    let why = &seen.files[0].whys[seen.files[0].parts[0].why.unwrap() as usize];
    assert_eq!(why.words, "Each payment gets an id of its own, so a second press charges nothing");
    assert!(why.item.is_some());
    assert_eq!(seen.commit.message, "Never charge twice\n\nDone. Nobody pays twice now.");
    let lines = AskChanges::Lines { look: seen.id.clone(), file: 0, from: 0, count: 100 };
    let GotChanges::Lines(lines) = ask(&mut w, lines).await else { panic!() };
    assert_eq!(lines.iter().filter(|l| l.is != Is::Same).count(), 2);
    assert_eq!(&lines[2].text[lines[2].marks[0].0 as usize..lines[2].marks[0].1 as usize], ", cart.id");

    let span = Span::Last;
    let what = |f: &FileChange| What { path: f.path.clone(), ids: vec![f.id.clone()], lines: None };
    let drop = Act::Changes(DoChanges::Drop { thing, span, what: what(&seen.files[1]) });
    let id = ActId::new();
    assert_eq!(w.act_as(id, drop.clone()).await, Outcome::Ok);
    assert!(!work.join("made.txt").exists());
    // The same act again, say after a break, is not done again.
    fs::write(work.join("made.txt"), "by a command\n").unwrap();
    assert_eq!(w.act_as(id, drop).await, Outcome::Ok);
    assert!(work.join("made.txt").exists());

    w.ok(Act::Changes(DoChanges::Keep { thing, span, what: what(&seen.files[0]), kept: true })).await;
    w.ok(Act::Changes(DoChanges::Commit { thing, span, message: "Never charge twice".into(), kept: 1 })).await;
    assert_eq!(git(&work, &["show", "--name-only", "--format=%an %s"]), "Kim Never charge twice\n\npay.ts\n");
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? made.txt\n?? mine.txt\n");
}

/// GitHub is a file here. An answer goes out once, also when the window says it twice because it heard nothing.
#[tokio::test]
async fn a_window_reads_a_pull_request_and_answers_once() {
    let room = tempfile::tempdir().unwrap();
    let nova = room.path().join("nova");
    fs::create_dir(&nova).unwrap();
    let url = "https://example.com/shop/pull/7";
    let said = |words: &str| serde_json::json!({"author": {"login": "sam"}, "body": words, "createdAt": "2026-12-23T09:00:00Z", "diffHunk": "@@ -1 +1 @@\n+  return charge(cart.total)"});
    let pull = serde_json::json!({"url": url, "number": 7, "title": "Pay once", "state": "OPEN", "headRefName": "pay", "baseRefName": "main",
        "comments": {"totalCount": 0, "nodes": []},
        "reviewThreads": {"totalCount": 1, "nodes": [{"id": "T1", "path": "pay.ts", "line": 9, "viewerCanReply": true, "viewerCanResolve": true,
            "comments": {"totalCount": 1, "nodes": [said("Why?")]}}]}});
    fs::write(nova.join("gh.json"), serde_json::json!({"data": {}, "pulls": [pull]}).to_string()).unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    let read = async |w: &mut Window, fresh| {
        let GotChanges::Pull(it) = ask(w, AskChanges::Pull { thing, fresh }).await else {
            panic!("no answer about it")
        };
        it
    };
    assert_eq!(read(&mut w, true).await, None, "from the branch that all start from there is none");
    git(room.path(), &["init", "-q", "--bare", "-b", "main", "far.git"]);
    git(&work, &["remote", "add", "origin", &room.path().join("far.git").to_string_lossy()]);
    git(&work, &["push", "-q", "origin", "main"]);
    git(&work, &["switch", "-q", "-c", "pay"]);
    let it = read(&mut w, true).await.unwrap();
    assert_eq!((it.number, it.talks.len(), it.talks[0].line), (7, 1, Some(2)));
    let answer =
        Act::Changes(DoChanges::Answer { thing, url: url.into(), talk: Some("T1".into()), words: "Because.".into() });
    let id = ActId::new();
    assert_eq!(w.act_as(id, answer.clone()).await, Outcome::Ok);
    assert_eq!(w.act_as(id, answer).await, Outcome::Ok);
    w.ok(Act::Changes(DoChanges::Settle { thing, url: url.into(), talk: "T1".into(), settled: true })).await;
    assert_eq!(read(&mut w, false).await.unwrap().talks[0].said.len(), 1, "nobody asked GitHub yet");
    let talk = read(&mut w, true).await.unwrap().talks.remove(0);
    let words: Vec<_> = talk.said.iter().map(|it| (it.words.as_str(), it.mine)).collect();
    assert_eq!((words, talk.settled), (vec![("Why?", false), ("Because.", true)], true));
}

/// Why a check failed, a second try, and the merge, each of them once. And who works on what is open beside it.
#[tokio::test]
async fn a_window_reads_why_a_check_failed_and_merges_what_it_saw() {
    let room = tempfile::tempdir().unwrap();
    let nova = room.path().join("nova");
    fs::create_dir(&nova).unwrap();
    let url = "https://example.com/shop/pull/7";
    let check = serde_json::json!({"__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://example.com/shop/actions/runs/1/job/91"});
    let pull = serde_json::json!({"url": url, "number": 7, "title": "Pay once", "state": "OPEN", "headRefName": "pay", "baseRefName": "main", "headRefOid": "abc",
        "mergeStateStatus": "CLEAN", "repository": {"viewerPermission": "ADMIN", "viewerDefaultMergeMethod": "SQUASH"},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"totalCount": 1, "nodes": [check]}}}}]}});
    let open = |number: u32, from: &str, into: &str| serde_json::json!({"url": format!("https://example.com/shop/pull/{number}"), "number": number, "title": from, "state": "OPEN", "headRefName": from, "baseRefName": into});
    let all = serde_json::json!({"data": {}, "pulls": [pull], "logs": {"91": "##[group]Run npm test\n##[endgroup]\nnot ok\n##[error]Process completed with exit code 1."},
        "open": [open(8, "pay-later", "pay"), open(7, "pay", "main"), open(6, "other", "main")]});
    fs::write(nova.join("gh.json"), all.to_string()).unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    git(room.path(), &["init", "-q", "--bare", "-b", "main", "far.git"]);
    git(&work, &["remote", "add", "origin", &room.path().join("far.git").to_string_lossy()]);
    git(&work, &["push", "-q", "origin", "main"]);
    git(&work, &["switch", "-q", "-c", "pay"]);
    let read = async |w: &mut Window| {
        let GotChanges::Pull(Some(it)) = ask(w, AskChanges::Pull { thing, fresh: true }).await else {
            panic!("no pull request")
        };
        it
    };
    let it = read(&mut w).await;
    assert_eq!((it.checks[0].job, it.next), (Some(91), Some(Next::Merge)));
    let GotChanges::Log(log) = ask(&mut w, AskChanges::Log { thing, job: 91 }).await else { panic!("no log") };
    assert_eq!(log, "not ok");
    let GotChanges::Pulls(open) = ask(&mut w, AskChanges::Pulls { thing }).await else { panic!("not what is open") };
    let open: Vec<_> = open.iter().map(|it| (it.number, it.thing)).collect();
    assert_eq!(open, [(7, Some(thing)), (8, None), (6, None)], "one is worked on here, and one stands on it");
    w.ok(Act::Changes(DoChanges::Again { thing, job: 91 })).await;
    assert_eq!(read(&mut w).await.checks[0].is, CheckIs::Runs);
    let merge = Act::Changes(DoChanges::Next { thing, head: "abc".into(), next: Next::Merge });
    let id = ActId::new();
    assert_eq!(w.act_as(id, merge.clone()).await, Outcome::Ok);
    assert_eq!(w.act_as(id, merge).await, Outcome::Ok);
    let it = read(&mut w).await;
    assert_eq!((it.is, it.next), (PullIs::Merged, None));
    let went = fs::read_to_string(nova.join("gh.log")).unwrap();
    assert_eq!(went, format!("rerun 91\nmerge {url} --squash --match-head-commit abc\n"));
}

#[tokio::test]
async fn a_session_goes_on_in_another_branch_and_not_while_an_agent_works_there() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let work = room.path().join("shop");
    git(&work, &["branch", "pay"]);
    let GotChanges::Branches(mut all) = ask(&mut w, AskChanges::Branches { thing }).await else {
        panic!("no branches")
    };
    all.sort();
    assert_eq!(all, ["main", "pay"]);
    let to = |name: &str| Act::Changes(DoChanges::Switch { thing, name: name.into() });
    w.say(thing, "say so far\nwait").await;
    w.until("it works", |w| w.words(thing) == ["so far"]).await;
    let Outcome::No(no) = w.act_as(ActId::new(), to("pay")).await else { panic!("under its hands") };
    assert!(no.words.contains("An agent works"), "{no:?}");
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    w.ok(to("pay")).await;
    w.until("the line under the box", |w| w.thing(thing).branch.as_deref() == Some("pay")).await;
}

/// Real agents often write with a command, and then no step names the file.
#[tokio::test]
async fn what_a_command_wrote_is_told_with_the_end_of_the_turn() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let wrote = |w: &Window, n: usize| {
        let ends =
            w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.wrote.clone()) } else { None });
        ends.collect::<Vec<_>>()[n].iter().map(|f| (f.path.clone(), f.added, f.removed)).collect::<Vec<_>>()
    };
    w.say(thing, "edit name.txt shop\\n\nran make => ok\nquiet made/prices.txt bread\\nsalt\\n\nsay Done.").await;
    w.ended(thing, 1).await;
    assert_eq!(wrote(&w, 0), [("made/prices.txt".into(), 2, 0)]);
    // It ran nothing, so somebody else wrote this.
    w.say(thing, "say I only look.\nquiet mine.txt by the person\\n\nsay Done.").await;
    w.ended(thing, 2).await;
    assert_eq!(wrote(&w, 1), []);
}

/// "Nobody knows" is another thing than "nothing": where two worked in one folder, and where git said nothing.
#[tokio::test]
async fn a_turn_says_whether_nova_saw_all_that_its_commands_changed() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let seen = |w: &Window, thing: ThingId| {
        let ends = w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.seen) } else { None });
        ends.last().unwrap()
    };
    w.say(thing, "edit name.txt shop\\n\nran make => ok\nsay Done.").await;
    w.ended(thing, 1).await;
    assert_eq!(seen(&w, thing), Some(true));
    w.say(thing, "edit name.txt till\\n\nsay Done.").await;
    w.ended(thing, 2).await;
    assert_eq!(seen(&w, thing), None, "no command ran, so nothing was asked");
    // Another one in the same folder, that is at work all the time.
    let workspace = w.thing(thing).workspace;
    let other = ThingId::new();
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    w.ok(Act::Make { id: other, workspace, kind, name: Some("Beside it".into()) }).await;
    w.look_at(other).await;
    w.say(other, "edit other.txt one\\n\nsleep 60000").await;
    w.until("the other one is at work", |_| room.path().join("shop/other.txt").exists()).await;
    w.look_at(thing).await;
    w.say(thing, "edit name.txt week\\n\nran make => ok\nsay Done.").await;
    w.ended(thing, 3).await;
    assert_eq!(seen(&w, thing), Some(false));
}

/// The same command before the first change and after the last one. Kept with the end, so an old session and another computer have
/// it too.
#[tokio::test]
async fn a_turn_ends_with_what_its_commands_measured_before_and_after() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let ended = |w: &Window, n: usize| {
        let ends = w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.clone()) } else { None });
        ends.collect::<Vec<_>>()[n].clone()
    };
    let words = "ran node print.js => Print a week 1840 ms\nedit pay.ts charge(cart.total) => charge(cart.total, cart.id)\nran node print.js => Print a week 410 ms\nsay Done.";
    w.say(thing, words).await;
    w.ended(thing, 1).await;
    let it = ended(&w, 0);
    let numbers = it.numbers.iter().map(|it| (&*it.name, &*it.before, &*it.after, &*it.unit)).collect::<Vec<_>>();
    assert_eq!(numbers, [("Print a week", "1840", "410", "ms")]);
    assert!(it.changed_at.is_some_and(|at| at > 0), "the folder knows when the code was changed");
    // It ran once: there is nothing to set beside it.
    w.say(thing, "edit pay.ts cart.id => cart.key\nran node print.js => Print a week 400 ms\nsay Done.").await;
    w.ended(thing, 2).await;
    assert_eq!(ended(&w, 1).numbers, []);
}

/// The one thing to look at, and not all that was changed for it.
#[tokio::test]
async fn what_came_out_of_a_turn_is_what_its_last_words_name() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let made = |w: &Window, n: usize| {
        let ends =
            w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.made.clone()) } else { None });
        ends.collect::<Vec<_>>()[n].iter().map(|it| it.rsplit_once("/shop/").unwrap().1.to_owned()).collect::<Vec<_>>()
    };
    w.say(thing, "edit pay.ts shop\\n\nedit notes.md mine\\n\nquiet out/report.md bread\\n\nsay It is in [the report](out/report.md).").await;
    w.ended(thing, 1).await;
    assert_eq!(made(&w, 0), ["out/report.md"]);
    // Named again, but it is no work of this turn. It is only just older than the second that Nova allows: a much older
    // one would be left out as well when Nova counted from the first turn on.
    fs::File::options()
        .write(true)
        .open(room.path().join("shop/out/report.md"))
        .and_then(|it| it.set_modified(std::time::SystemTime::now() - std::time::Duration::from_millis(1_001)))
        .unwrap();
    w.say(thing, "say As it says in out/report.md.").await;
    w.ended(thing, 2).await;
    assert_eq!(made(&w, 1), [""; 0]);
}

/// What the end of turn `n` says came out of it, by its place in the project.
fn made(w: &Window, thing: ThingId, n: usize) -> Vec<String> {
    let ends = w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.made.clone()) } else { None });
    let place = |it: &String| it.rsplit_once("/shop/").map_or(it.clone(), |it| it.1.to_owned());
    ends.collect::<Vec<_>>()[n].iter().map(place).collect()
}

/// The cards that stand in the middle of the turn that goes on, as a window gets them.
fn cards(w: &Window, thing: ThingId) -> Vec<Vec<String>> {
    let urls = |i: &Item| {
        let it = serde_json::to_value(i).unwrap();
        let all: Vec<_> =
            it["body"]["words"]["made"]["urls"].as_array()?.iter().map(|it| it.as_str().unwrap().to_owned()).collect();
        (!all.is_empty()).then_some(all)
    };
    let place = |it: String| it.rsplit_once("/shop/").map_or(it.clone(), |it| it.1.to_owned());
    w.all(thing).filter_map(urls).map(|all| all.into_iter().map(place).collect()).collect()
}

/// The owner's page lay in `target/proof`. It was opened beside them and linked, and had no card at all.
#[tokio::test]
async fn what_was_opened_or_linked_on_purpose_counts_wherever_it_lies() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let page = "target/proof/index.html";
    let open =
        |more: &str| format!("quiet {page} <h1>Tea</h1>\ntool open {{\"what\":\"{page}\"{more}}}\nsay It is there.");
    for (n, (says, counts, why)) in [
        (format!("quiet {page} <h1>Tea</h1>\nsay It is in [the page]({page})."), true, "linked"),
        (open(""), true, "opened for the person"),
        (format!("quiet {page} <h1>Tea</h1>\nsay The log of it is {page}."), false, "it only lay on the way"),
        (open(",\"read\":true"), false, "its agent worked on it"),
        (
            "quiet target/run.log x\nsay See [the log](target/run.log) and [pay](pay.ts).".into(),
            false,
            "only for programs",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        w.say(thing, &says).await;
        w.ended(thing, n + 1).await;
        assert_eq!(made(&w, thing, n), if counts { vec![page] } else { vec![] }, "{why}");
    }
}

/// What a helper made before, or what an agent shows once more, had none either.
#[tokio::test]
async fn what_was_opened_or_linked_on_purpose_counts_however_old_it_is() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let page = "out/index.html";
    let at = room.path().join("shop").join(page);
    fs::create_dir(at.parent().unwrap()).unwrap();
    let file = fs::File::create(&at).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3_600)).unwrap();
    for (n, (says, counts, why)) in [
        (format!("say Look at {page} once more."), false, "only named"),
        (format!("say It stands there: ![the page]({page})."), false, "a picture stands there itself"),
        (format!("say Look at [the page]({page}) once more."), true, "linked"),
        (format!("tool open {{\"what\":\"{page}\"}}\nsay It is there."), true, "opened for the person"),
    ]
    .into_iter()
    .enumerate()
    {
        w.say(thing, &says).await;
        w.ended(thing, n + 1).await;
        assert_eq!(made(&w, thing, n), if counts { vec![page] } else { vec![] }, "{why}");
    }
}

/// A turn of a lead runs for hours, and what it showed in the middle stood in a line that folds away.
#[tokio::test]
async fn what_is_shown_in_the_middle_of_a_turn_has_its_card_at_once_and_goes_under_its_end() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let go = |name: &str| fs::write(room.path().join("nova").join(name), "").unwrap();
    w.say(
        thing,
        "quiet out/a.md tea\nsay I wrote [the report](out/a.md).\nran ls => ok\nhold one\n\
         quiet target/b.html <h1>Tea</h1>\ntool open {\"what\":\"target/b.html\"}\nran ls => ok\nhold two\n\
         say I wrote out/a.md again.\nran ls => ok\nhold three\nsay All is done.",
    )
    .await;
    w.until("a card for what it linked", |w| cards(w, thing) == [["out/a.md"]]).await;
    go("one");
    w.until("a card for what it opened", |w| cards(w, thing) == [["out/a.md"], ["target/b.html"]]).await;
    go("two");
    w.until("its words", |w| w.words(thing).iter().any(|it| it.contains("again"))).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(cards(&w, thing), [["out/a.md"], ["target/b.html"]], "named again it has the same card");
    go("three");
    w.ended(thing, 1).await;
    assert_eq!(cards(&w, thing), Vec::<Vec<String>>::new(), "nothing stands there twice");
    let mut all = made(&w, thing, 0);
    all.sort();
    assert_eq!(all, ["out/a.md", "target/b.html"]);
}

/// Also when the agent is through before anybody looked, and when its program died.
#[tokio::test]
async fn what_a_turn_showed_is_under_its_end_however_that_comes() {
    let room = tempfile::tempdir().unwrap();
    let (mut engine, mut w, thing) = begin(room.path()).await;
    w.say(thing, "quiet out/a.md tea\nsay I wrote [the report](out/a.md).\nran ls => ok\nsay Done.").await;
    w.ended(thing, 1).await;
    assert_eq!(made(&w, thing, 0), ["out/a.md"]);
    w.say(thing, "quiet out/b.md tea\nsay I wrote [it](out/b.md).\nran ls => ok\nhold").await;
    w.until("its card", |w| cards(w, thing) == [["out/b.md"]]).await;
    engine.kill_and_start();
    w.until("the host is back", |w| w.starts.len() == 2).await;
    // Its agent goes on then, and that is a turn of its own, which may be over before one looks.
    w.until("the end of what was cut off", |w| w.ends(thing).len() >= 2).await;
    assert_eq!((made(&w, thing, 1), cards(&w, thing).len()), (vec!["out/b.md".to_owned()], 0));
}

/// Answers for a page at `/`, and as a program does at `/mcp`.
fn serves(title: &'static str) -> u16 {
    use std::io::{Read, Write};
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut one in door.incoming().flatten() {
            let mut asked = [0; 1024];
            let n = one.read(&mut asked).unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
            let is = |path: &str| asked.starts_with(&format!("GET {path} "));
            let says = if is("/mcp") || is("/orders") {
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{}".to_owned()
            } else if is("/gone") {
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\n\r\n<title>No</title>".to_owned()
            } else {
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<title>{title}</title>")
            };
            _ = one.write_all(says.as_bytes());
        }
    });
    port
}

/// The addresses under one answer that the owner saw as five cards.
#[tokio::test]
async fn one_server_is_one_thing_however_often_and_however_it_was_named() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let made = |w: &Window, n: usize| {
        let ends =
            w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.made.clone()) } else { None });
        ends.collect::<Vec<_>>()[n].clone()
    };
    let (at, shut) =
        (serves("Training"), std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port());
    let named = format!(
        "http://127.0.0.1:{at}/#project/1/training http://127.0.0.1:{at}/#home/2 http://localhost:{at} http://127.0.0.1:{at} \
         http://127.0.0.1:{at}/mcp http://127.0.0.1:{at}/orders http://127.0.0.1:{at}/gone http://localhost:{shut}/"
    );
    w.say(thing, &format!("ran npm start => Listening on {at}\nsay It runs: {named}")).await;
    w.ended(thing, 1).await;
    assert_eq!(made(&w, 0), [format!("http://localhost:{at}/")]);
    // Only named on the way: nothing of this turn made or changed it.
    w.say(thing, &format!("say It is still at {named}")).await;
    w.ended(thing, 2).await;
    assert_eq!(made(&w, 1), [""; 0]);
}

#[tokio::test]
async fn what_a_turn_changed_is_known_after_the_engine_was_killed() {
    let room = tempfile::tempdir().unwrap();
    let (mut engine, mut w, thing) = begin(room.path()).await;
    fs::write(room.path().join("shop/mine.txt"), "mine\n").unwrap();
    w.say(thing, "say I name it.\nedit name.txt shop\\n\nsay Then it gets a price.\nedit price.txt 7\\n").await;
    w.ended(thing, 1).await;
    engine.kill_and_start();
    w.until("the host is back", |w| w.starts.len() == 2).await;
    let seen = look(&mut w, thing).await;
    assert_eq!(seen.files.iter().map(|f| &*f.path).collect::<Vec<_>>(), ["name.txt", "price.txt"]);
    assert_eq!(seen.files[0].whys[0].words, "I name it.");
    assert_eq!(seen.files[1].whys[0].words, "Then it gets a price.");
}

/// A workspace without a folder gets an empty one of its own, which is no repository.
#[tokio::test]
async fn also_a_folder_without_git_shows_what_an_agent_made() {
    let room = tempfile::tempdir().unwrap();
    let _engine = Engine::start(room.path());
    let mut w = Window::open(room.path());
    let thing = w.thread().await;
    w.say(thing, "edit a/b.txt one\\ntwo\\n").await;
    w.ended(thing, 1).await;
    let seen = look(&mut w, thing).await;
    assert_eq!((seen.count, seen.added, seen.files[0].path.as_str()), (1, 2, "a/b.txt"));
    assert!(seen.commit.no.is_some() && seen.out.is_none());
}

/// The first picture of a folder is the dear one, so it is taken while the program starts. The one that counts is taken
/// when that is ready: what the person did meanwhile is theirs.
#[tokio::test]
async fn the_folder_is_looked_at_while_the_agent_starts_and_again_before_it_is_told() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let (work, data) = (room.path().join("shop"), room.path().join("nova"));
    let (_, mut act) = say(thing, "edit pay.ts charge(cart.total) => charge(cart.total, cart.id)");
    if let Act::Say { pick: to, .. } = &mut act {
        *to = Some(pick("slow"));
    }
    w.ok(act).await;
    // Each engine has an index of its own name; one that is still being written ends in `.lock`.
    let index =
        |it: fs::DirEntry| it.file_name().to_str().is_some_and(|it| it.starts_with("index") && !it.ends_with(".lock"));
    let within = |at: PathBuf| fs::read_dir(at).into_iter().flatten().flatten();
    let known = || within(data.join("changes")).any(|d| within(d.path()).any(index));
    w.until("a first look, and nobody was told", |_| known()).await;
    assert_eq!(times_told(&data, "edit"), 0);
    fs::write(work.join("mine.txt"), "written while it started\n").unwrap();
    let mine = "// Mine.\nexport function pay(cart) {\n  return charge(cart.total)\n}\n";
    fs::write(work.join("pay.ts"), mine).unwrap();
    fs::write(data.join("go"), "").unwrap();
    w.ended(thing, 1).await;
    let seen = look(&mut w, thing).await;
    assert_eq!(seen.files.iter().map(|f| (&*f.path, f.added, f.removed)).collect::<Vec<_>>(), [("pay.ts", 1, 1)]);
}

/// Numbers, by hand: `cargo test --release -p nova-host --test changes from_send -- --ignored --nocapture`. The large
/// repository has 100,000 files and stays in the target folder for the next time.
#[tokio::test]
#[ignore = "numbers, by hand"]
async fn from_send_to_the_agent() {
    let large = Path::new(env!("CARGO_TARGET_TMPDIR")).join("large");
    if !large.join("done").exists() {
        fs::create_dir_all(large.join("shop")).unwrap();
        for folder in 0..1_000 {
            let place = large.join(format!("shop/src/{}/{folder}", folder % 20));
            fs::create_dir_all(&place).unwrap();
            for file in 0..100 {
                fs::write(place.join(format!("{file}.ts")), format!("export const n = {folder}{file}\n")).unwrap();
            }
        }
        let work = large.join("shop");
        git(&work, &["init", "-q", "-b", "main"]);
        git(&work, &["config", "user.name", "Kim"]);
        git(&work, &["config", "user.email", "kim@example.com"]);
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-qm", "First"]);
        fs::write(large.join("done"), "").unwrap();
    }
    for (name, work) in [("small", None), ("large", Some(large.join("shop")))] {
        let room = tempfile::tempdir().unwrap();
        let (mut engine, mut w, thing) = begin(room.path()).await;
        let data = room.path().join("nova");
        let mut to = thing;
        if let Some(work) = &work {
            let (workspace, folder) = (WorkspaceId::new(), Some(work.to_string_lossy().into_owned()));
            w.ok(Act::MakeWorkspace { id: workspace, name: "Large".into(), folder }).await;
            to = ThingId::new();
            let kind = Kind::Thread { pick: Some(pick("fine")) };
            w.ok(Act::Make { id: to, workspace, kind, name: Some("Large".into()) }).await;
            w.look_at(to).await;
        }
        let mine = work.unwrap_or_else(|| room.path().join("shop")).join("mine.txt");
        let (mut turns, mut starts) = (0, 1);
        for what in ["the first after a start", "nothing changed", "I changed a file"] {
            let mut all = vec![];
            for n in 0..5 {
                if what == "the first after a start" {
                    engine.kill_and_start();
                    starts += 1;
                    w.until("the host is back", |w| w.starts.len() == starts).await;
                } else if what == "I changed a file" {
                    fs::write(&mine, format!("{n} {turns}\n")).unwrap();
                }
                let text = format!("round {turns}.");
                let (_, act) = say(to, &format!("say {text}"));
                let begun = std::time::Instant::now();
                w.send(Up::Do(Do { id: ActId::new(), act }));
                while times_told(&data, &format!("say {text}")) == 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                all.push(begun.elapsed().as_millis());
                turns += 1;
                w.ended(to, turns).await;
            }
            all.sort_unstable();
            println!("{name}, {what}: {} ms ({} to {}, 5 runs)", all[2], all[0], all[4]);
        }
        let _ = fs::remove_file(mine);
    }
}

/// Switching branch and sending a message right after must run the switch first and start the turn on the new branch.
#[tokio::test]
async fn switching_branch_then_sending_runs_on_the_new_branch() {
    use desk::puppet::{Here, Puppet, pick_of};
    use std::time::Duration;

    let room = tempfile::tempdir().unwrap();
    let work = room.path().join("shop");
    fs::create_dir(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    fs::write(work.join("branch.txt"), "main").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-qm", "Main"]);
    git(&work, &["checkout", "-qb", "feat"]);
    fs::write(work.join("branch.txt"), "feat").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-qm", "Feat"]);
    git(&work, &["checkout", "-q", "main"]);

    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(&room.path().join("nova"), &[&agent]);
    let mut w = Window::open(&room.path().join("nova"));
    let space = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(work.to_string_lossy().into_owned()) })
        .await;
    let thing = ThingId::new();
    w.ok(Act::Make {
        id: thing,
        workspace: space,
        kind: Kind::Thread { pick: Some(pick_of("a")) },
        name: Some("Work".into()),
    })
    .await;
    w.look_at(thing).await;

    // Warm up the live session so the next turn starts immediately without waiting on process startup.
    w.say(thing, "warm up").await;
    let mut p = programs.next().await;
    p.answer("ready").await;
    w.ended(thing, 1).await;

    // Switch branch and immediately send on the same stream.
    let switch_id = ActId::new();
    let say_id = ActId::new();
    let (_, say_act) = say(thing, "check branch");
    w.send(Up::Do(Do { id: switch_id, act: Act::Changes(DoChanges::Switch { thing, name: "feat".into() }) }));
    w.send(Up::Do(Do { id: say_id, act: say_act }));

    let key = p.begin().await;
    let on_disk = fs::read_to_string(work.join("branch.txt")).unwrap();
    let head = git(&work, &["rev-parse", "--abbrev-ref", "HEAD"]);
    p.words(&key, &on_disk).await;
    p.end(key, Why::Done).await;

    w.until("both answered", |w| {
        w.done.iter().any(|(id, _)| *id == switch_id) && w.done.iter().any(|(id, _)| *id == say_id)
    })
    .await;
    let outcome = |w: &Window, id| w.done.iter().find(|(it, _)| *it == id).unwrap().1.clone();
    assert_eq!(outcome(&w, switch_id), Outcome::Ok, "switch sent before say must succeed");
    assert_eq!(outcome(&w, say_id), Outcome::Ok);
    assert_eq!(head.trim(), "feat", "turn must start on the switched branch");
    assert_eq!(on_disk, "feat", "working tree must already be on the switched branch");
    w.ended(thing, 2).await;

    // Reverse order: send first, then switch on the same stream -> switch must be refused while the turn works.
    let say2_id = ActId::new();
    let switch2_id = ActId::new();
    let (_, say2_act) = say(thing, "keep working");
    w.send(Up::Do(Do { id: say2_id, act: say2_act }));
    w.send(Up::Do(Do { id: switch2_id, act: Act::Changes(DoChanges::Switch { thing, name: "main".into() }) }));
    let key2 = p.begin().await;
    w.until("second switch answered", |w| w.done.iter().any(|(id, _)| *id == switch2_id)).await;
    assert!(matches!(outcome(&w, switch2_id), Outcome::No(No { code: NoCode::Invalid, .. })));
    p.end(key2, Why::Done).await;
    w.ended(thing, 3).await;
}

/// Two sessions of a folder wait for their plan, which can take days, and nothing runs there. The plan opens while the branch is
/// changed: both begin when that is done, and from then on the folder is theirs again.
#[cfg(unix)]
#[tokio::test]
async fn while_messages_wait_for_their_plan_the_branch_can_be_changed_and_they_begin_after_it() {
    use desk::puppet::{Here, Puppet, pick_of};
    use std::{os::unix::fs::PermissionsExt, sync::atomic::Ordering::Relaxed, time::Duration};

    let room = tempfile::tempdir().unwrap();
    let work = room.path().join("shop");
    fs::create_dir(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    fs::write(work.join("list.txt"), "main").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-qm", "Main"]);
    git(&work, &["branch", "feat"]);
    let (hook, go) = (work.join(".git/hooks/post-checkout"), work.join(".git/go"));
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n", go.display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(&room.path().join("nova"), &[&agent]);
    let mut w = Window::open(&room.path().join("nova"));
    let space = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(work.to_string_lossy().into_owned()) })
        .await;
    let (until, mut both) = (nova_store::now() + 3 * 3_600_000, vec![]);
    for name in ["One", "Two"] {
        let id = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        w.ok(Act::Make { id, workspace: space, kind, name: Some(name.into()) }).await;
        w.look_at(id).await;
        w.say(id, name).await;
        both.push(id);
        if name == "One" {
            let mut p = programs.next().await;
            let key = p.begin().await;
            p.end(key, Why::Limit { until: Some(until) }).await;
        }
        w.until("it waits for its plan", |w| w.thing(id).waits && w.thing(id).limit.is_some()).await;
    }
    let to = |name: &str| Act::Changes(DoChanges::Switch { thing: both[0], name: name.into() });
    let switch = ActId::new();
    w.send(Up::Do(Do { id: switch, act: to("feat") }));
    w.wait(300).await;
    let answer = |w: &Window| w.done.iter().find(|(id, _)| *id == switch).map(|it| it.1.clone());
    assert_eq!(answer(&w), None, "its script still runs");
    nova_store::AHEAD.fetch_add(3 * 3_600_000, Relaxed);
    w.until("their plan is open", |w| both.iter().all(|id| !w.thing(*id).waits)).await;
    w.wait(300).await;
    assert!(programs.none(), "no agent works in a folder whose branch changes");
    fs::write(&go, "").unwrap();
    let (mut one, mut two) = (programs.next().await, programs.next().await);
    let keys = (one.begin().await, two.begin().await);
    assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "feat");
    w.until("the switch is answered", |w| answer(w) == Some(Outcome::Ok)).await;
    let Outcome::No(no) = w.act_as(ActId::new(), to("main")).await else { panic!("under their hands") };
    assert!(no.words.contains("An agent works"), "{no:?}");
    one.end(keys.0, Why::Done).await;
    two.end(keys.1, Why::Done).await;
}

/// A script of the project may take minutes after a switch. Only what would work in that folder waits for it.
#[cfg(unix)]
#[tokio::test]
async fn a_slow_switch_holds_up_nothing_but_the_turns_in_its_folder() {
    use desk::puppet::{Here, Puppet, pick_of};
    use std::{os::unix::fs::PermissionsExt, time::Duration};

    let room = tempfile::tempdir().unwrap();
    let work = room.path().join("shop");
    fs::create_dir(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    fs::write(work.join("list.txt"), "main").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-qm", "Main"]);
    git(&work, &["branch", "feat"]);
    let (hook, go) = (work.join(".git/hooks/post-checkout"), work.join(".git/go"));
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n", go.display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(&room.path().join("nova"), &[&agent]);
    let mut w = Window::open(&room.path().join("nova"));
    let (space, thing) = (WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(work.to_string_lossy().into_owned()) })
        .await;
    let kind = Kind::Thread { pick: Some(pick_of("a")) };
    w.ok(Act::Make { id: thing, workspace: space, kind, name: Some("Work".into()) }).await;
    w.look_at(thing).await;

    let switch = ActId::new();
    w.send(Up::Do(Do { id: switch, act: Act::Changes(DoChanges::Switch { thing, name: "feat".into() }) }));
    let (_, mut act) = say(thing, "check the list");
    if let Act::Say { files, .. } = &mut act {
        files.push(work.join("list.txt").to_string_lossy().into_owned());
    }
    w.ok(act).await;
    w.ok(Act::Rename { id: thing, name: "Still quick".into() }).await;
    assert!(!w.done.iter().any(|(id, _)| *id == switch), "the script of the project still runs");
    assert!(programs.none(), "no agent works in a folder whose branch changes");

    fs::write(&go, "").unwrap();
    let mut p = programs.next().await;
    let key = p.begin().await;
    assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "feat");
    p.end(key, Why::Done).await;
    w.until("the switch is answered", |w| w.done.iter().any(|(id, it)| *id == switch && *it == Outcome::Ok)).await;
}

/// A git that does nothing as long as there is a file `held`.
#[cfg(unix)]
fn holds_git(nova: &Path) -> std::path::PathBuf {
    let (git, held) = (nova.join("git"), nova.join("held"));
    let lines =
        format!("#!/bin/sh\nwhile [ -e '{}' ]; do sleep 0.05; done\nexec /usr/bin/env git \"$@\"\n", held.display());
    fs::create_dir_all(nova).unwrap();
    fs::write(&git, lines).unwrap();
    fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    fs::write(&held, "").unwrap();
    held
}

/// Whether this stands in what Nova remembers of changes.
fn keeps(nova: &Path, words: &str) -> bool {
    let books = fs::read_dir(nova.join("changes")).into_iter().flatten().flatten();
    // What a turn adds stands beside the whole, one line each.
    let files = books.flat_map(|it| ["state.json", "steps.jsonl"].map(|name| it.path().join(name)));
    files.filter_map(|it| fs::read_to_string(it).ok()).any(|it| it.contains(words))
}

/// First a message waited until its turn was on the disk, and only then for git. Both can be done at once: it goes when both are
/// through.
#[tokio::test]
async fn git_looks_while_the_turn_goes_to_the_disk() {
    let room = tempfile::tempdir().unwrap();
    let nova = room.path().join("nova");
    let (_engine, mut w, thing) = begin(room.path()).await;
    fs::write(nova.join("holds-claims"), thing.to_string()).unwrap();
    let item = w.say(thing, "edit pay.ts free\\n").await;
    w.until("its turn is about to go to the disk", |_| nova.join("held-claims").exists()).await;
    w.until("git has looked", |_| keeps(&nova, "\"before\"")).await;
    assert_eq!((w.sent(item), times_told(&nova, "edit")), (Some(Sent::Waiting), 0), "nobody was told before that");
    fs::remove_file(nova.join("holds-claims")).unwrap();
    w.ended(thing, 1).await;
    let look = look(&mut w, thing).await;
    assert_eq!((look.files.len(), &*look.files[0].path, look.notes.len()), (1, "pay.ts", 0), "{:?}", look.notes);
}

/// A message is taken back in the moment in which its turn begins. Git has looked already, and that turn never was: what the person
/// writes then is theirs, and no agent's to step back from.
#[tokio::test]
async fn what_a_person_writes_as_a_message_is_taken_back_is_no_turn_of_an_agent() {
    let room = tempfile::tempdir().unwrap();
    let nova = room.path().join("nova");
    let (_engine, mut w, thing) = begin(room.path()).await;
    // A turn before it, or the thread shows all that is in no commit.
    w.say(thing, "edit first.ts free\\n").await;
    w.ended(thing, 1).await;
    let first = look(&mut w, thing).await.files;
    assert_eq!((first.len(), &*first[0].path), (1, "first.ts"));
    let befores = || {
        let books = fs::read_dir(nova.join("changes")).into_iter().flatten().flatten();
        let files = books.flat_map(|it| fs::read_dir(it.path()).into_iter().flatten().flatten().map(|it| it.path()));
        files.filter_map(|it| fs::read_to_string(it).ok()).map(|it| it.matches("\"before\"").count()).sum::<usize>()
    };
    let was = befores();
    fs::write(nova.join("holds-claims"), thing.to_string()).unwrap();
    let item = w.say(thing, "edit pay.ts free\\n").await;
    w.until("its turn is about to go to the disk", |_| nova.join("held-claims").exists()).await;
    // Where git looks only behind the disk, it never does here.
    let until = std::time::Instant::now() + Duration::from_secs(3);
    while befores() == was && std::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    w.ok(Act::TakeBack { item }).await;
    fs::write(room.path().join("shop/pay.ts"), "of the person\n").unwrap();
    fs::remove_file(nova.join("holds-claims")).unwrap();
    // Git looks once more when that turn is let go, and nobody says when that is over.
    let mut paths = vec![];
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        paths = look(&mut w, thing).await.files.into_iter().map(|it| it.path).collect();
    }
    assert!(paths.contains(&"first.ts".to_owned()), "its last turn is not shown any more, only {paths:?}");
    assert_eq!(times_told(&nova, "edit"), 1, "nobody was told");
}

/// Every turn waited 20 s for it, and "Waiting for the model" stood there.
#[cfg(unix)]
#[tokio::test]
async fn a_git_that_never_comes_back_holds_no_turn() {
    let room = tempfile::tempdir().unwrap();
    let held = holds_git(&room.path().join("nova"));
    let (_engine, mut w, thing) = begin(room.path()).await;
    w.say(thing, "hold\nedit pay.ts free\\n\nran make => ok\nsay Done.").await;
    w.until("what it waits for", |w| w.thing(thing).line == "Looking at the project").await;
    w.until("the turn begins", |w| w.thing(thing).line == "Waiting for the model").await;
    fs::write(room.path().join("nova/go"), "").unwrap();
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["Done."]);
    assert!(held.exists(), "git has not come back yet");
    let ends = w.all(thing).filter_map(|i| if let Body::Ended(it) = &i.body { Some(it.seen) } else { None });
    assert_eq!(ends.last(), Some(Some(false)), "nobody knows what its command changed");
    fs::remove_file(held).unwrap();
    // With the end of a turn that was late and changed nothing, so that the look shows all that is in no commit.
    w.until("git is back", |_| keeps(&room.path().join("nova"), "\"ends\":[")).await;
    let look = look(&mut w, thing).await;
    assert!(look.notes[0].starts_with("Nova could not note how this folder was"), "{:?}", look.notes);
    assert_eq!(look.files.iter().map(|it| &*it.path).collect::<Vec<_>>(), ["pay.ts"]);
    // The next turn is noted as ever.
    w.say(thing, "edit b.ts two\\n").await;
    w.ended(thing, 2).await;
    let look = self::look(&mut w, thing).await;
    assert_eq!((look.files.len(), &*look.files[0].path, look.notes.len()), (1, "b.ts", 0), "{:?}", look.notes);
}

/// The note is finished beside a turn that has begun, and is good when that has changed nothing yet.
#[cfg(unix)]
#[tokio::test]
async fn a_note_that_comes_while_the_agent_only_thinks_is_from_the_beginning() {
    let room = tempfile::tempdir().unwrap();
    let nova = room.path().join("nova");
    let held = holds_git(&nova);
    let (_engine, mut w, thing) = begin(room.path()).await;
    fs::write(room.path().join("shop/mine.ts"), "of the person\n").unwrap();
    w.say(thing, "say I think.\nhold\nedit pay.ts free\\n").await;
    w.until("the turn begins", |w| !w.words(thing).is_empty()).await;
    fs::remove_file(held).unwrap();
    w.until("it is noted", |_| keeps(&nova, "\"before\"")).await;
    // What comes right behind it could have been done before it.
    w.wait(1_000).await;
    fs::write(nova.join("go"), "").unwrap();
    w.ended(thing, 1).await;
    let look = look(&mut w, thing).await;
    assert_eq!((look.files.len(), &*look.files[0].path, look.notes.len()), (1, "pay.ts", 0), "{:?}", look.notes);
}

/// Once all steps are done the last turn says what the whole plan came to: how long it worked and which files are surely its own.
/// Another session writes into the same folder meanwhile, and a command writes something that nobody said.
#[tokio::test]
async fn a_plan_that_is_through_says_once_what_is_surely_its_own() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let workspace = w.things[&thing].workspace;
    let other = ThingId::new();
    w.ok(Act::Make { id: other, workspace, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None }).await;
    // The first and the last one change nothing, as in most plans: one reads first and tests at the end.
    let steps = [
        "say I read it",
        "edit pay.ts charge(cart.total) => charge(cart.total, cart.id)\nhold one\nsay One",
        "edit id.ts export const id = 1\\n\nquiet by-hand.txt half a thought\\n\nsay Two",
        "say Three",
    ];
    let steps: Vec<_> = steps.iter().map(|it| serde_json::json!({ "words": it })).collect();
    w.say(thing, &format!("tool plan {}", serde_json::json!({"title": "Pay once", "steps": steps}))).await;
    w.ended(thing, 1).await;
    let id = PlanId::of(thing);
    w.ok(Act::Plan(w.plans[&id].start())).await;
    let work = room.path().join("shop");
    w.until("it wrote", |_| fs::read_to_string(work.join("pay.ts")).unwrap().contains("cart.id")).await;
    w.look_at(other).await;
    w.say(other, "edit theirs.txt by the other\\n\nsay Mine").await;
    w.ended(other, 1).await;
    fs::write(room.path().join("nova/one"), "").unwrap();
    let through =
        |w: &Window| w.all(thing).find_map(|it| if let Body::Ended(it) = &it.body { it.plan.clone() } else { None });
    w.until("what the plan came to", |w| through(w).is_some()).await;
    let it = through(&w).unwrap();
    assert_eq!((it.steps, it.helpers, it.unsure), (4, 0, 1), "{it:?}");
    let files: Vec<_> = it.files.iter().map(|f| (&*f.path, f.added, f.removed, f.new)).collect();
    assert_eq!(files, [("pay.ts", 1, 1, false), ("id.ts", 1, 0, true)]);
    let ends: Vec<_> = w.all(thing).filter(|it| matches!(it.body, Body::Ended(_))).cloned().collect();
    let Body::Ended(last) = &ends.last().unwrap().body else { panic!() };
    assert!(last.plan.is_some() && ends.len() == 5, "it stands under the last step, and once");
    let took: i64 = ends[1..].iter().map(|it| if let Body::Ended(it) = &it.body { it.took } else { 0 }).sum();
    assert_eq!(it.took, took);

    // The page of changes reads it as one, from the line under the last step on.
    let ask_it = AskChanges::Look { thing, span: Span::At(ends.last().unwrap().id) };
    let GotChanges::Look(seen) = ask(&mut w, ask_it).await else { panic!() };
    let files = |it: &Look| it.files.iter().map(|it| it.path.clone()).collect::<Vec<_>>();
    assert_eq!(files(&seen), ["pay.ts", "id.ts", "by-hand.txt"], "{seen:#?}");
    // A window from before 0.0.13 knows no plan. It reads a turn, and can keep and commit it by that name.
    assert_eq!((seen.span, seen.plan), (Span::Job(RunId(ends.last().unwrap().id.0)), true));
    assert!(seen.commit.message.starts_with("Pay once"), "it is called as the plan is: {}", seen.commit.message);
    // What the session does after it is not of the plan.
    w.say(thing, "edit later.txt one\\n\nsay Later").await;
    w.ended(thing, 6).await;
    let ask_it = AskChanges::Look { thing, span: seen.span };
    let GotChanges::Look(again) = ask(&mut w, ask_it).await else { panic!() };
    assert_eq!(files(&again), files(&seen));
}

/// A step that stopped and ran again belongs to its plan from its first try on: what that one changed is not lost.
#[tokio::test]
async fn what_the_first_try_of_a_step_changed_is_of_the_plan_too() {
    let room = tempfile::tempdir().unwrap();
    let (_engine, mut w, thing) = begin(room.path()).await;
    let stops = "edit id.ts export const id = 1\\n\ncall plan {\"state\": \"stopped\", \"came\": \"The bank is closed\"}\nsay No.";
    let steps = serde_json::json!([{ "words": stops }, { "words": "say Two" }]);
    w.say(thing, &format!("tool plan {}", serde_json::json!({"title": "Pay once", "steps": steps}))).await;
    w.ended(thing, 1).await;
    let id = PlanId::of(thing);
    w.ok(Act::Plan(w.plans[&id].start())).await;
    w.until("it stopped", |w| matches!(w.plans[&id].steps[0].state, nova_model::plans::State::Stopped(_))).await;
    let (step, was) = (w.plans[&id].steps[0].id, w.plans[&id].steps[0].words.clone());
    let words = "edit pay.ts charge(cart.total) => charge(cart.total, cart.id)\nsay One".into();
    let set = nova_model::plans::Set::Words { words, was };
    w.ok(Act::Plan(nova_model::plans::DoPlan::Step { thing, step, set })).await;
    w.ok(Act::Plan(nova_model::plans::DoPlan::Again { thing, step, times: 0 })).await;
    let through =
        |w: &Window| w.all(thing).find_map(|it| if let Body::Ended(it) = &it.body { it.plan.clone() } else { None });
    w.until("what the plan came to", |w| through(w).is_some()).await;
    let mut files: Vec<_> = through(&w).unwrap().files.into_iter().map(|it| it.path).collect();
    files.sort();
    assert_eq!(files, ["id.ts", "pay.ts"]);
}
