use super::*;
use nova_model::changes::{AskChanges, GotChanges};

fn check(s: &Shed, script: &str, target: f64) -> Act {
    fs::write(s.mine("measure.py"), format!("from pathlib import Path\n{script}\n")).unwrap();
    order(s.it, 1, 1, |g| {
        g.files.push("measure.py".into());
        g.command = if cfg!(windows) { "python -I -S -B measure.py" } else { "python3 -I -S -B measure.py" }.into();
        g.target = Some(target);
    })
}

#[tokio::test]
async fn swarm_board_a_score_cannot_depend_on_bytes_git_will_drop() {
    let mut s = Shed::open("hold\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitattributes"), "speed.txt text eol=lf\n").unwrap();
    let order = check(&s, "print(abs(len(Path('speed.txt').read_bytes()) - 3))", 0.);
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order).await;
    let worker = live_member(&mut s).await;
    s.w.until("the worker has the starting files", |w| {
        w.thing(worker).copy.as_ref().is_some_and(|c| c.is == Copying::There)
    })
    .await;
    let at = PathBuf::from(&s.w.thing(worker).copy.as_ref().unwrap().folder);
    assert_eq!(read(at.join("speed.txt")), "480\n");
    fs::write(at.join("speed.txt"), b"1\r\n").unwrap();
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the attempt finished", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(measured(&s.checks()), [(0, Some(1.)), (1, None)]);
    assert_eq!((board.reason, board.best.as_ref().unwrap().number), (Some(Reason::Attempts), 0));
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_take_keeps_the_measured_endings_and_undo_keeps_mine() {
    let mut s = Shed::open("edit speed.txt 1\\n\ntool board {\"attempt\":true}").await;
    for (setting, value) in [("core.autocrlf", "true"), ("core.safecrlf", "false")] {
        let done = Command::new("git").args(["config", setting, value]).current_dir(s.mine("")).status().unwrap();
        assert!(done.success());
    }
    fs::write(s.mine("speed.txt"), b"480\r\n").unwrap();
    let order = check(&s, "print(abs(len(Path('speed.txt').read_bytes()) - 2))", 0.);
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order).await;
    s.w.until("the measured copy", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
    assert_eq!(measured(&s.checks()), [(0, Some(3.)), (1, Some(0.))]);
    assert_eq!(fs::read(s.copy("speed.txt")).unwrap(), b"1\n");
    assert_eq!(s.all_mine(), before);
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("the winner is in the project", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.undoes())).await;
    assert_eq!(fs::read(s.mine("speed.txt")).unwrap(), b"1\n");
    s.kill().await;
    let taken = s.w.thing(it).copy.as_ref().unwrap().taken.unwrap();
    s.w.ok(close(it, serde_json::json!({"undo": taken}))).await;
    s.w.until("the copy is back", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.waits() && c.counted > 0)).await;
    assert_eq!(fs::read(s.copy("speed.txt")).unwrap(), b"1\n");
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_an_expanded_git_ident_cannot_change_the_winning_score() {
    let mut s = Shed::open("edit version.txt $Id$\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitattributes"), "version.txt ident\n").unwrap();
    fs::write(s.mine("version.txt"), "original\n").unwrap();
    let order = check(&s, "print(0 if Path('version.txt').read_bytes() == b'$Id$' else 1)", 0.);
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order).await;
    s.w.until("the attempt finished", |w| !w.busy(it)).await;
    assert_eq!(measured(&s.checks()), [(0, Some(1.)), (1, None)]);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().number, 0);
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_checks_keep_git_history_and_untouched_mixed_endings() {
    let mut s = Shed::open("edit speed.txt 320\nedit cache.out 1\ntool board {\"attempt\":true}").await;
    for (setting, value) in [("core.autocrlf", "true"), ("core.safecrlf", "false")] {
        let done = Command::new("git").args(["config", setting, value]).current_dir(s.mine("")).status().unwrap();
        assert!(done.success());
    }
    fs::write(s.mine(".gitignore"), "cache.out\n").unwrap();
    fs::write(s.mine("mixed.txt"), b"one\r\ntwo\n").unwrap();
    let script = r#"from subprocess import check_output
assert check_output(['git', 'show', 'HEAD:speed.txt']) == b'480\n'
assert Path('mixed.txt').read_bytes() == b'one\r\ntwo\n'
assert not Path('cache.out').exists()
print(int(Path('speed.txt').read_text()))"#;
    let order = check(&s, script, 100.);
    let (it, before) = (s.it, s.all_mine());
    let index = fs::read(s.mine(".git/index")).unwrap();
    s.w.ok(order).await;
    s.w.until("the attempt finished", |w| !w.busy(it)).await;
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, Some(320.))]);
    assert_eq!(read(s.copy("mixed.txt")), "one\r\ntwo\n");
    assert_eq!(read(s.copy("speed.txt")), "320");
    assert_eq!(fs::read(s.mine(".git/index")).unwrap(), index);
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_neither_check_leaves_a_cache_in_the_winner() {
    let mut s = Shed::open("edit speed.txt 180\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitignore"), "cache.out\n").unwrap();
    let script = r#"cache = Path('cache.out')
if not cache.exists():
    cache.write_bytes(Path('speed.txt').read_bytes())
print(int(cache.read_text()))"#;
    let mut order = check(&s, script, 180.);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.final_command = Some(goal.command.clone());
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order).await;
    s.w.until("the winner can be reviewed", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits()))
        .await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, Some(180.))]);
    assert_eq!((board.reason, board.final_score), (Some(Reason::Target), Some(180.)));
    assert_eq!(read(s.copy("speed.txt")), "180");
    assert!(!s.copy("cache.out").exists(), "a check left stale data in the winning copy");
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_an_ignored_file_cannot_hide_git_from_the_check() {
    let mut s = Shed::open("edit speed.txt 320\nedit cache.out 1\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitignore"), "cache.out\n").unwrap();
    let order = check(&s, "print(int(Path('speed.txt').read_text()) if Path('.git').exists() else 0)", 100.);
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order).await;
    s.w.until("the attempt finished", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, Some(320.))]);
    assert_eq!((board.reason, board.best.as_ref().unwrap().score), (Some(Reason::Attempts), Some(320.)));
    assert!(s.copy(".git").exists());
    assert_eq!(read(s.copy("speed.txt")), "320");
    assert!(!s.copy("cache.out").exists());
    assert_eq!(s.all_mine(), before);
}

async fn winner() -> Shed {
    let mut s = Shed::open("edit speed.txt 183\ntool board {\"attempt\":true}").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 1)).await;
    s.w.until("the winner can be reviewed", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits()))
        .await;
    assert_eq!(read(s.copy("speed.txt")), "183");
    s
}

fn close(thing: ThingId, how: serde_json::Value) -> Act {
    serde_json::from_value(serde_json::json!({"close_copy": {"thing": thing, "how": how}})).unwrap()
}

#[tokio::test]
async fn swarm_board_an_old_undo_cannot_discard_the_returned_copy() {
    let mut s = winner().await;
    let (it, before) = (s.it, s.all_mine());
    let seen = s.w.thing(it).copy.as_ref().unwrap().counted;
    let discard = close(it, serde_json::json!({"discard": seen}));
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("taken", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.undoes())).await;
    let taken = s.w.thing(it).copy.as_ref().unwrap().taken.unwrap();
    let undo = close(it, serde_json::json!({"undo": taken}));
    assert_eq!(s.w.no(discard.clone()).await, NoCode::Late, "a stale discard must not undo");
    assert_eq!(s.w.no(close(it, serde_json::json!({"undo": taken - 1}))).await, NoCode::Late);
    assert_eq!(read(s.mine("speed.txt")), "183");
    s.w.ok(undo.clone()).await;
    s.w.until("the copy has come back", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.waits() && c.counted > 0))
        .await;
    s.kill().await;
    assert_eq!(s.w.no(undo).await, NoCode::Late, "a delayed second undo must not discard");
    assert_eq!(s.w.no(discard).await, NoCode::Late, "a returned copy needs a fresh confirmation");
    assert_eq!(s.w.no(Act::Copy { thing: it, take: false }).await, NoCode::Late, "an old window lacks intent");
    assert!(s.w.thing(it).copy.as_ref().unwrap().waits());
    assert_eq!(read(s.copy("speed.txt")), "183");
    assert_eq!(s.all_mine(), before);
    let seen = s.w.thing(it).copy.as_ref().unwrap().counted;
    assert_eq!(s.w.no(close(it, serde_json::json!({"discard": seen - 1}))).await, NoCode::Late);
    s.w.ok(close(it, serde_json::json!({"discard": seen}))).await;
    s.w.until("discarded deliberately", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.is == Copying::Thrown)).await;
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_only_the_measured_parent_can_put_files_in_the_project() {
    let mut s = Shed::open(
        r#"edit speed.txt 221
tool board {"attempt":true}
edit speed.txt 300
tool board {"attempt":true}
edit speed.txt 99"#,
    )
    .await;
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("the measured winner", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
    let worker = s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().who;
    s.w.until("the worker also has edits", |w| w.thing(worker).copy.as_ref().is_some_and(|c| c.waits())).await;
    let at = PathBuf::from(&s.w.thing(worker).copy.as_ref().unwrap().folder);
    assert_eq!(read(at.join("speed.txt")), "99");
    assert_eq!(s.w.no(Act::Copy { thing: worker, take: true }).await, NoCode::Invalid);
    assert_eq!(s.all_mine(), before);
    assert_eq!(read(s.copy("speed.txt")), "221");
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("the measured result was taken", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.undoes())).await;
    assert_eq!(read(s.mine("speed.txt")), "221");
    assert_eq!(read(at.join("speed.txt")), "99");

    let offered = |w: &Window| {
        w.decisions
            .iter()
            .find(|d| d.about == Some((worker, None)) && d.choices.iter().any(|c| c.label == "Throw away"))
            .cloned()
    };
    s.w.until("the Inbox choice about the worker", |w| offered(w).is_some()).await;
    let card = offered(&s.w).unwrap();
    assert_eq!(card.choices.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Keep it", "Throw away"]);
    s.w.ok(card.press(1).unwrap()).await;
    s.w.until("only the worker copy is gone", |w| {
        w.thing(worker).copy.as_ref().is_some_and(|c| c.is == Copying::Thrown)
    })
    .await;
    assert!(s.w.thing(it).copy.as_ref().unwrap().undoes());
    assert_eq!(read(s.mine("speed.txt")), "221");
}

#[tokio::test]
async fn swarm_board_a_clash_stays_open_for_review_and_discard_after_restart() {
    let mut s = winner().await;
    let it = s.it;
    fs::write(s.mine("speed.txt"), "310\n").unwrap();
    let before = s.all_mine();
    let clash = |w: &Window| w.thing(it).copy.as_ref().is_some_and(|c| c.waits() && c.stuck.is_some());
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("the conflict is visible", clash).await;
    s.kill().await;
    s.w.until("the conflict survived a restart", clash).await;
    let copy = s.w.thing(it).copy.as_ref().unwrap();
    assert!(copy.stuck.as_deref().unwrap().contains("speed.txt"));
    assert!(copy.back.is_none());
    assert!(!s.w.busy(it) && s.w.ends(it).is_empty());
    let ask = AskChanges::File { thing: it, path: "speed.txt".into() };
    let before_review = s.w.got.len();
    s.w.send(Up::Get { id: 1 << 40, get: Get::Changes(ask) });
    s.w.until("review shows both versions", |w| w.got.len() > before_review).await;
    let Some(Got::Changes(GotChanges::File(file))) = s.w.got.pop() else { panic!() };
    for part in ["<<<<<<<", "310", "=======", "183", ">>>>>>>"] {
        assert!(file.inside.contains(part), "{}", file.inside);
    }
    assert_eq!(s.all_mine(), before);
    let seen = s.w.thing(it).copy.as_ref().unwrap().counted;
    s.w.ok(close(it, serde_json::json!({"discard": seen}))).await;
    s.w.until("discarded", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.is == Copying::Thrown)).await;
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_take_and_undo_stay_in_the_original_project() {
    let mut s = winner().await;
    let it = s.it;
    let other = s.room.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("speed.txt"), "250\n").unwrap();
    for args in ["init -q -b main", "add speed.txt", "-c user.name=Kim -c user.email=kim@example.com commit -qm First"]
    {
        assert!(Command::new("git").args(args.split(' ')).current_dir(&other).status().unwrap().success());
    }
    let workspace = WorkspaceId::new();
    s.w.ok(Act::MakeWorkspace { id: workspace, name: "Other".into(), folder: Some(other.display().to_string()) }).await;
    let (home, before) = (s.w.thing(it).workspace, s.all_mine());
    for take in [true, false] {
        assert_eq!(s.w.no(Act::Move { id: it, workspace }).await, NoCode::Invalid);
        assert_eq!(s.w.thing(it).workspace, home);
        let action = if take {
            Act::Copy { thing: it, take: true }
        } else {
            let taken = s.w.thing(it).copy.as_ref().unwrap().taken.unwrap();
            close(it, serde_json::json!({"undo": taken}))
        };
        s.w.ok(action).await;
        s.w.until("the change can be reversed", |w| {
            w.thing(it).copy.as_ref().is_some_and(|c| if take { c.undoes() } else { c.waits() })
        })
        .await;
        assert_eq!(read(s.mine("speed.txt")), if take { "183" } else { "480\n" });
        assert_eq!(read(other.join("speed.txt")), "250\n");
    }
    assert_eq!(s.all_mine(), before);
}
