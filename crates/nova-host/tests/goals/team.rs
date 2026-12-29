use super::*;
use nova_model::swarm::{Entry, Reason, SwarmGoal};

mod command;
mod questions;
mod winner;

// A fresh fake account has no usage history. Tests of a smaller share supply a starting reading.
fn swarm_order(thing: ThingId, seats: usize, attempts: u32) -> Act {
    serde_json::from_value(serde_json::json!({"swarm":{"thing":thing,"goal":{
        "words":"Make startup faster", "picks":vec![pick("fine");seats],
        "command":prints("speed.txt"), "files":["limits.txt"], "lower":true,
        "attempts":attempts, "until":nova_store::now()+60_000, "share":100
    }}}))
    .unwrap()
}

#[tokio::test]
async fn swarm_board_a_team_check_is_only_for_the_project_where_it_was_approved() {
    let mut s = Shed::open("say Hello").await;
    let it = s.it;
    let mut order = serde_json::to_value(swarm_order(it, 1, 2)).unwrap();
    order["swarm"]["goal"]["workspace"] = serde_json::to_value(nova_model::WorkspaceId::new()).unwrap();
    assert_eq!(s.w.no(serde_json::from_value(order.clone()).unwrap()).await, NoCode::Invalid);
    assert!(s.w.thing(it).swarm.is_none() && s.w.thing(it).copy.is_none());
    order["swarm"]["goal"]["workspace"] = serde_json::to_value(s.w.thing(it).workspace).unwrap();
    s.w.ok(serde_json::from_value(order).unwrap()).await;
    s.w.until("the check ran only in its project", |w| w.thing(it).swarm.as_ref().is_some_and(|b| b.best.is_some()))
        .await;
}

#[tokio::test]
async fn swarm_board_keeps_the_best_in_its_own_copy() {
    let mut s = Shed::open(
        r#"tool board {"part":"loading","how":"defer"}
tool board {"claim":"later"}
edit speed.txt 221
tool board {"attempt":true}
tool board {"finding":"221 ms"}
edit speed.txt 300
tool board {"attempt":true}
edit speed.txt 99"#,
    )
    .await;
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("a winning copy", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
    assert_eq!(s.all_mine(), before);
    assert_eq!(read(s.copy("speed.txt")), "221");
    let row = serde_json::to_value(s.w.thing(it)).unwrap();
    assert_eq!(row["swarm"]["best"]["score"], 221.0);
    assert_eq!(row["swarm"]["tried"], 2);
    s.kill().await;
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("taken", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.is == Copying::Taken)).await;
    assert_eq!(read(s.mine("speed.txt")), "221");
}

#[tokio::test]
async fn swarm_board_refuses_a_forged_score_and_voids_a_changed_check() {
    let mut s = Shed::open(
        r#"tool board {"attempt":true,"score":-99}
edit limits.txt wrong
edit speed.txt 1
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("the member ended", |w| !w.busy(it)).await;
    let row = serde_json::to_value(s.w.thing(it)).unwrap();
    assert_eq!(row["swarm"]["tried"], 1);
    assert_eq!(row["swarm"]["best"]["score"], 480.0);
    assert!(s.checks().iter().any(|c| c.state == CallState::Failed && c.result.contains("check")));
}

#[tokio::test]
async fn swarm_board_a_failed_measurement_tells_the_worker_it_spent_the_attempt() {
    let mut s = Shed::open(
        r#"edit speed.txt broken
tool board {"attempt":true}
edit speed.txt 221
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("the worker could retry", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.tried, 2);
    let worker = board.members[0];
    let expected = [(0, Some(480.)), (1, None), (2, Some(221.))];
    assert_eq!(measured(&s.checks()), expected);
    s.w.look_at(worker).await;
    let words = s.w.words(worker).join(" ");
    assert!(words.contains("No: Attempt 1 used. No score."), "{words}");
    assert!(words.contains("Attempt 2 scored 221.") && !words.contains("No: Attempt 2"), "{words}");
    s.kill().await;
    assert_eq!(measured(&s.checks()), expected);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().tried, 2);
}

#[tokio::test]
async fn swarm_board_stop_cuts_a_check_and_every_member() {
    let mut s = Shed::open("edit slow yes\ntool board {\"attempt\":true}\nhold").await;
    let it = s.it;
    // Count every start, even a second check on the same seat. The folder used for a check can go away on Stop.
    let slow = r#"from pathlib import Path
from tempfile import NamedTemporaryFile
from time import sleep
if Path('slow').exists():
    NamedTemporaryFile(dir=Path.cwd().parents[1], prefix='ran-', delete=False).close()
    sleep(60)
print(int(Path('speed.txt').read_text()))
"#;
    fs::write(s.mine("slow.py"), slow).unwrap();
    s.w.ok(order(it, 2, 5, |g| {
        g.files.push("slow.py".into());
        g.command = if cfg!(windows) { "python -I -S -B slow.py" } else { "python3 -I -S -B slow.py" }.into();
    }))
    .await;
    let seats = |w: &Window| w.things.values().filter(|t| t.from == Some(it)).map(|t| t.id).collect::<Vec<_>>();
    let at = s.room.path().join("nova");
    let ran = || {
        fs::read_dir(&at)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("ran-"))
            .count()
    };
    s.w.until("one running check", |_| ran() == 1).await;
    s.w.wait(200).await;
    assert_eq!(ran(), 1);
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("all stopped", |w| !w.busy(it) && seats(w).iter().all(|seat| !w.busy(*seat))).await;
    assert_eq!(seats(&s.w).len(), 2);
    assert_eq!(ran(), 1);
}

#[tokio::test]
async fn swarm_board_no_tool_for_a_bystander_or_unbounded_orders() {
    let mut s = Shed::open("").await;
    let it = s.it;
    for (seats, attempts) in [(0, 1), (101, 1), (1, 0), (1, 501)] {
        assert_eq!(s.w.no(swarm_order(it, seats, attempts)).await, NoCode::Invalid);
    }
    s.w.say(it, "tool board {}").await;
    s.w.ended(it, 1).await;
    assert!(s.w.words(it)[0].contains("Only an active member of a swarm"), "{:?}", s.w.words(it));
}

#[tokio::test]
async fn swarm_board_takes_a_neighbours_tree_and_stops_at_the_budget() {
    let mut s = Shed::open(
        r#"edit work.md shared
edit speed.txt 301
tool board {"attempt":true}
edit work.md discarded
hold
---
hold
tool board {}
tool board {"take":1}
edit speed.txt 202
tool board {"attempt":true}
tool board {"attempt":true}
hold"#,
    )
    .await;
    let (it, before) = (s.it, s.all_mine());
    let mut order = swarm_order(it, 2, 2);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.final_command = Some("echo 42".into());
    s.w.ok(order).await;
    s.w.until("the first score", |w| {
        w.thing(it).swarm.as_ref().and_then(|b| b.best.as_ref()).is_some_and(|a| a.number == 1)
    })
    .await;
    let seats = s.w.thing(it).swarm.as_ref().unwrap().members.clone();
    s.w.ok(Act::Stop { thing: seats[0] }).await;
    s.w.until("the first member stops", |w| !w.busy(seats[0])).await;
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the second score ends the group", |w| !w.busy(it) && seats.iter().all(|id| !w.busy(*id))).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!(
        (board.tried, best.who, best.base, best.score, board.final_score),
        (2, seats[1], 1, Some(202.), Some(42.))
    );
    assert_eq!((read(s.copy("work.md")), read(s.copy("speed.txt"))), ("shared".into(), "202".into()));
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_deadline_ends_a_member_even_without_a_call() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    let mut order = swarm_order(it, 1, 4);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    // A busy Windows host can take several seconds just to make the first copy.
    let until = nova_store::now() + 15_000;
    goal.until = until;
    s.w.ok(order).await;
    s.w.until("time is up", |w| !w.busy(it)).await;
    assert!(nova_store::now() >= until);
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.tried, board.members.len()), (0, 1));
    assert_eq!(board.reason, Some(Reason::Deadline));
    let seat = board.members[0];
    s.w.until("time stops the worker", |w| !w.busy(seat)).await;
}

#[tokio::test]
async fn swarm_board_plan_share_stops_without_an_attempt() {
    let mut s = Shed::open("used 10080 17 60\nhold").await;
    let it = s.it;
    let other = s.w.thread().await;
    s.w.say(other, "used 10080 10 60").await;
    s.w.ended(other, 1).await;
    s.w.ok(order(it, 1, 3, |g| g.share = 5)).await;
    s.w.until("the plan share is gone", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.tried, board.members.len()), (0, 1));
    assert_eq!(board.reason, Some(Reason::Plan));
    let seat = board.members[0];
    s.w.until("plan stops the worker", |w| !w.busy(seat)).await;
}

fn measured(history: &[Call]) -> Vec<(u32, Option<f64>)> {
    history
        .iter()
        .filter_map(|call| match call.board.as_deref()? {
            Entry::Attempt(a) => Some((a.number, a.score)),
            _ => None,
        })
        .collect()
}

fn pauses_on_slow() -> String {
    if cfg!(windows) {
        "if exist slow (powershell.exe -NoProfile -NonInteractive -Command Start-Sleep -Seconds 60) else (type speed.txt)"
    } else {
        "if test -f slow; then sleep 60; else cat speed.txt; fi"
    }
    .into()
}

#[tokio::test]
async fn swarm_board_a_kill_spends_the_attempt_but_never_gives_a_score() {
    let mut s = Shed::open(
        r#"edit speed.txt 240
tool board {"attempt":true}
edit slow yes
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(order(it, 1, 2, |g| g.command = pauses_on_slow())).await;
    s.w.until("second attempt reserved", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| b.tried == 2 && b.pending.is_some())
    })
    .await;
    s.kill().await;
    s.w.until("the best survives", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.tried, 2);
    assert!(board.pending.is_none());
    assert_eq!(board.best.as_ref().unwrap().score, Some(240.));
    assert_eq!(read(s.copy("speed.txt")), "240");
    assert!(!s.copy("slow").exists());
}

#[tokio::test]
async fn swarm_board_recovers_a_pending_check_without_reusing_its_number() {
    let mut s = Shed::open(
        r#"edit speed.txt 251
tool board {"attempt":true}
edit slow yes
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    let before = s.all_mine();
    s.resume_from_best("edit speed.txt 177");
    s.w.ok(order(it, 1, 3, |g| g.command = pauses_on_slow())).await;
    s.w.until("attempt two reserved", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| b.tried == 2 && b.pending.is_some())
    })
    .await;
    s.kill().await;
    s.w.until("the recovered worker spent the last attempt", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!(s.recoveries().len(), 1);
    assert_eq!((board.tried, board.reason), (3, Some(Reason::Attempts)));
    assert_eq!((best.number, best.score, best.base), (3, Some(177.), 1));
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, Some(251.)), (2, None), (3, Some(177.))]);
    assert!(!s.copy("slow").exists());
    assert_eq!(read(s.copy("speed.txt")), "177");
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_tells_the_live_members_and_leaves_a_dead_one_alone() {
    let mut s = Shed::open("tool board {\"claim\":\"one\"}\ndie\n---\nhold\n---\nhold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 3, 3)).await;
    s.w.until("one died", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| {
            b.members.len() == 3 && b.members.iter().all(|id| w.things.contains_key(id)) && !w.busy(b.members[0])
        })
    })
    .await;
    let members = s.w.thing(it).swarm.as_ref().unwrap().members.clone();
    for id in &members {
        s.w.look_at(*id).await;
    }
    s.w.say(it, "say Work on the loader").await;
    let told = |w: &Window, id| {
        w.all(id).any(|i| matches!(&i.body,Body::Said(s) if s.by==Who::Me&&s.text=="say Work on the loader"))
    };
    s.w.until("both have it", |w| members[1..].iter().all(|id| told(w, *id))).await;
    assert!(!told(&s.w, members[0]));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("both end", |w| !w.busy(it) && members.iter().all(|id| !w.busy(*id))).await;
}

#[tokio::test]
async fn swarm_board_ignored_files_in_a_protected_directory_also_void_an_attempt() {
    let mut s = Shed::open("edit checks/ignored.txt hidden\nedit speed.txt 1\ntool board {\"attempt\":true}").await;
    fs::create_dir(s.mine("checks")).unwrap();
    fs::write(s.mine("checks/check.txt"), "fixed").unwrap();
    fs::write(s.mine(".gitignore"), "ignored.txt\n").unwrap();
    let it = s.it;
    let mut order = swarm_order(it, 1, 2);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.files = vec!["checks".into()];
    s.w.ok(order).await;
    s.w.until("the attempt ended", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.tried, 1);
    assert_eq!(board.best.as_ref().unwrap().number, 0);
    assert!(s.checks().iter().any(|c| c.state == CallState::Failed && c.result.contains("check")));
}

#[tokio::test]
async fn swarm_board_other_tools_cannot_read_the_whole_board_or_stop_everybody() {
    let mut s = Shed::open("").await;
    let it = s.it;
    s.plays(&format!(
        "tool read {{\"what\":\"{it}\"}}\ntool say {{\"to\":\"{it}\",\"when\":\"instead\",\"words\":\"\"}}\nedit speed.txt 215\ntool board {{\"attempt\":true}}"
    ));
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("one member worked", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let seat = board.members[0];
    assert_eq!(board.best.as_ref().unwrap().score, Some(215.));
    s.w.look_at(seat).await;
    s.w.until("the agent heard both refusals", |w| !w.words(seat).is_empty()).await;
    let said = s.w.words(seat).join(" ");
    assert_eq!(said.matches("Use the board").count(), 2, "{said}");
}

impl Shed {
    fn updates(&self) -> Vec<String> {
        told(&self.room.path().join("nova")).into_iter().filter(|l| l.starts_with("say Swarm update")).collect()
    }

    // A fresh recovery prompt is distinct from a turn that was already waiting before the engine died.
    fn recoveries(&self) -> Vec<String> {
        told(&self.room.path().join("nova")).into_iter().filter(|l| l.starts_with("say Swarm resumed")).collect()
    }

    fn resume_from_best(&self, edits: &str) {
        let take = r#"tool board {} ;; tool board {"take":$best}"#;
        let score = r#"tool board {"attempt":true}"#;
        let script = format!("{take} ;; {edits} ;; {score} ;; {score}");
        fs::write(self.room.path().join("nova/resumes"), script).unwrap();
    }

    fn next_turns(&self, script: &str) {
        fs::write(self.room.path().join("nova/rounds"), script).unwrap();
    }

    async fn between_turns(next: &str, attempts: u32) -> (Self, ThingId, ThingId) {
        let mut s = Self::with_room("tool board {\"finding\":\"cold 280\"}\nhold", Some(2)).await;
        let it = s.it;
        let other = s.w.thread().await;
        s.w.say(other, r#"tool start {"name":"Occupy one place","words":"wait"}"#).await;
        s.w.until("another helper took one place", |w| {
            w.things.values().any(|t| t.from == Some(other) && t.at_it.is_some())
        })
        .await;
        s.w.ok(swarm_order(it, 2, attempts)).await;
        s.w.until("one is trying and one is waiting", |w| {
            w.things.values().any(|t| t.from == Some(it) && t.waits)
                && w.things.values().any(|t| t.from == Some(it) && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
        })
        .await;
        let first = s.w.things.values().find(|t| t.from == Some(it) && !t.waits).unwrap().id;
        let second = s.w.things.values().find(|t| t.from == Some(it) && t.waits).unwrap().id;
        s.w.look_at(first).await;
        s.plays(next);
        fs::write(s.room.path().join("nova/go"), "").unwrap();
        s.w.until("the first yielded its place", |w| w.thing(first).waits || !w.busy(first)).await;
        assert!(s.w.thing(first).waits, "the first member has no next turn in line");
        assert!(
            s.w.all(first).any(|i| matches!(&i.body,Body::Said(m) if m.sent==Sent::Waiting && m.by==Who::Agent(it)))
        );
        (s, first, second)
    }
}

#[tokio::test]
async fn swarm_round_a_score_gets_another_turn_in_the_same_copy() {
    let mut s = Shed::open("edit speed.txt 320\ntool board {\"attempt\":true}").await;
    s.next_turns("edit speed.txt 180 ;; tool board {\"attempt\":true}");
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 2)).await;
    s.w.until("two scored turns", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!((best.who, best.base, best.score), (board.members[0], 1, Some(180.)));
    let updates = s.updates();
    assert_eq!(updates.len(), 1);
    assert!(updates[0].contains("320") && updates[0].contains("1 left"), "{updates:?}");
    assert_eq!(read(s.copy("speed.txt")), "180");
}

#[tokio::test]
async fn swarm_round_two_empty_turns_stop_and_a_finding_resets_the_count() {
    let mut s = Shed::open("say Looking").await;
    s.next_turns(
        "tool board {\"finding\":\"slower by 20\"}\nsay Still looking\nsay Nothing else\ntool board {\"attempt\":true}",
    );
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 5)).await;
    s.w.until("the member stops", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 3);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().tried, 0);
}

#[tokio::test]
async fn swarm_round_stop_between_turns_withdraws_the_next_one() {
    let (mut s, first, second) = Shed::between_turns("wait", 4).await;
    s.w.ok(Act::Stop { thing: first }).await;
    s.w.until("only the second works", |w| !w.busy(first) && w.busy(second)).await;
    s.w.ok(Act::Stop { thing: second }).await;
    let it = s.it;
    s.w.until("nobody follows the stopped member", |w| !w.busy(it)).await;
    assert!(s.updates().is_empty());
}

#[tokio::test]
async fn swarm_round_kill_preserves_one_waiting_turn_and_the_broadcast() {
    let (mut s, first, second) = Shed::between_turns("wait", 5).await;
    let it = s.it;
    s.w.until("second is at work", |w| w.thing(second).at_it.is_some()).await;
    s.w.say(it, "say Work on disk").await;
    s.next_turns("say Resumed");
    s.kill().await;
    s.w.until("broadcast reached the member", |w| w.words(first).contains(&"Work on disk")).await;
    s.w.until("the member finished", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 1);
    assert_eq!(
        s.w.words(first).iter().filter(|l| **l == "Resumed").count(),
        1,
        "{:?} {:?}",
        s.w.words(first),
        told(&s.room.path().join("nova"))
    );
}

#[tokio::test]
async fn swarm_round_another_members_last_attempt_cancels_the_waiter() {
    let (mut s, first, second) = Shed::between_turns("edit speed.txt 230\ntool board {\"attempt\":true}", 1).await;
    let it = s.it;
    s.w.until("one attempt ends both", |w| !w.busy(first) && !w.busy(second) && !w.busy(it)).await;
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().who, second);
    assert!(s.updates().is_empty());
}

#[tokio::test]
async fn swarm_round_only_news_from_neighbours_and_no_return_after_failure() {
    let mut s = Shed::open("tool board {\"finding\":\"cache saves 15\"}\nfail Bad read\n---\nhold").await;
    s.next_turns("tool board {\"finding\":\"slower by 23\"}\nsay Still looking\nsay Nothing");
    let it = s.it;
    s.w.ok(swarm_order(it, 2, 4)).await;
    s.w.until("one finding and a failure", |w| {
        w.things
            .values()
            .any(|t| t.from == Some(it) && !t.busy() && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
    })
    .await;
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the other member finishes", |w| !w.busy(it)).await;
    let updates = s.updates();
    assert_eq!(updates.len(), 3, "{updates:?}");
    assert!(updates[0].contains("cache saves 15"), "{updates:?}");
    assert!(updates[1..].iter().all(|l| !l.contains("cache saves 15") && !l.contains("slower by 23")));
}

#[tokio::test]
async fn swarm_round_a_plan_limit_ends_even_a_productive_member() {
    let mut s = Shed::open("tool board {\"finding\":\"warm 97\"}\nlimit 60").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("member reached its limit", |w| w.things.values().any(|t| t.from == Some(it) && t.limit.is_some())).await;
    let seat = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    assert!(!s.w.busy(seat));
    s.w.until("the group is done", |w| !w.busy(it)).await;
    assert!(s.updates().is_empty());
}

fn order(thing: ThingId, seats: usize, attempts: u32, change: impl FnOnce(&mut SwarmGoal)) -> Act {
    let mut act = swarm_order(thing, seats, attempts);
    let Act::Swarm { goal, .. } = &mut act else { panic!("unknown swarm order") };
    change(goal);
    act
}

#[tokio::test]
async fn swarm_board_chooses_distinct_roles_before_any_agent_replies() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 4, 6)).await;
    s.w.until("all four roles", |w| {
        w.thing(it)
            .swarm
            .as_ref()
            .is_some_and(|b| b.members.len() == 4 && b.members.iter().all(|id| w.things.contains_key(id)))
    })
    .await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.words, "Make startup faster");
    let roles = board
        .members
        .iter()
        .map(|id| {
            let member = s.w.thing(*id);
            assert!(!member.lane.as_ref().unwrap().how.is_empty());
            member.part.as_deref().unwrap()
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(roles.len(), 4);
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the team stops", |w| !w.busy(it)).await;
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().reason, Some(Reason::Stopped));
}

#[tokio::test]
async fn swarm_board_a_start_that_meets_the_target_costs_no_attempt_and_starts_no_agent() {
    let mut s = Shed::open("edit speed.txt 90\ntool board {\"attempt\":true}").await;
    let it = s.it;
    s.w.ok(order(it, 2, 4, |g| g.target = Some(480.))).await;
    s.w.until("already reached", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.reason, board.tried, board.members.len()), (Some(Reason::Target), 0, 0));
    assert_eq!(board.best.as_ref().unwrap().score, Some(480.));
}

#[tokio::test]
async fn swarm_board_maximizes_and_refuses_more_work_at_the_target() {
    let mut s = Shed::open(
        r#"edit speed.txt 530
tool board {"attempt":true}
edit speed.txt 540
tool board {"attempt":true}
edit speed.txt 550
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(order(it, 1, 8, |g| {
        g.lower = false;
        g.target = Some(535.);
    }))
    .await;
    s.w.until("the higher target", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.reason, board.tried), (Some(Reason::Target), 2));
    assert_eq!(read(s.copy("speed.txt")), "540");
}

#[tokio::test]
async fn swarm_board_plateau_counts_ties_and_regressions_but_resets_on_improvement() {
    let mut s = Shed::open(
        r#"edit speed.txt 500
tool board {"attempt":true}
edit speed.txt 210
tool board {"attempt":true}
tool board {"attempt":true}
edit speed.txt 300
tool board {"attempt":true}
edit speed.txt 10
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(order(it, 1, 5, |g| g.patience = 2)).await;
    s.w.until("two attempts without a gain", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.reason, board.tried, board.stale), (Some(Reason::Plateau), 4, 2));
    assert_eq!(board.best.as_ref().unwrap().number, 2);
    assert_eq!(read(s.copy("speed.txt")), "210");
}

// Each file assigns one indivisible job to a machine. Only the independent check knows the score.
const LOAD: &str = r#"from pathlib import Path
loads = {'a': 0, 'b': 0}
for job in $jobs:
    loads[Path(f'job{job}').read_text().strip()] += job
print(max(loads.values()))
"#;

async fn start_schedule(s: &mut Shed, seats: usize, machine: impl Fn(u32) -> &'static str) {
    start_jobs(s, seats, &[2, 3, 4, 5, 6, 8], machine).await;
}

async fn start_jobs(s: &mut Shed, seats: usize, jobs: &[u32], machine: impl Fn(u32) -> &'static str) {
    fs::write(s.mine("load.py"), LOAD.replace("$jobs", &format!("{jobs:?}"))).unwrap();
    for &job in jobs {
        fs::write(s.mine(&format!("job{job}")), machine(job)).unwrap();
    }
    let it = s.it;
    s.w.ok(order(it, seats, 2, |g| {
        g.words = "Minimize the time until both machines finish their jobs".into();
        g.command = if cfg!(windows) { "python -I -S -B load.py" } else { "python3 -I -S -B load.py" }.into();
        g.files = vec!["load.py".into()];
        g.target = Some(f64::from(jobs.iter().sum::<u32>()) / 2.);
    }))
    .await;
}

async fn schedule(team: bool) -> (Shed, ThingId) {
    // Both receive the same instruction. The part that the host assigns determines the strategy.
    let first = r#"tool board {}
schedule-jobs
tool board {"attempt":true}
tool board {"finding":"Moving 8 leaves 15 and 13"}"#;
    let next = if team { "\n---\nhold" } else { "\ntool board {}\nschedule-jobs\ntool board {\"attempt\":true}" };
    let mut s = Shed::open(&format!("{first}{next}")).await;
    if team {
        s.resume_from_best("schedule-jobs");
    }
    let it = s.it;
    start_schedule(&mut s, if team { 2 } else { 1 }, |job| if job < 4 { "b" } else { "a" }).await;
    (s, it)
}

async fn at_handoff(s: &mut Shed) -> Vec<ThingId> {
    let it = s.it;
    s.w.until("the first worker finished and the second is in the middle of a turn", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| {
            b.tried == 1
                && b.members.len() == 2
                && b.members.iter().all(|id| w.things.contains_key(id))
                && !w.busy(b.members[0])
                && w.thing(b.members[1]).at_it.is_some()
        })
    })
    .await;
    s.w.thing(it).swarm.as_ref().unwrap().members.clone()
}

#[tokio::test]
async fn swarm_board_a_team_beats_one_on_identical_job_scheduling_budgets_after_an_engine_kill() {
    let (mut solo, one) = schedule(false).await;
    solo.w.until("both single transfers were measured", |w| !w.busy(one)).await;
    let single = solo.w.thing(one).swarm.as_ref().unwrap();
    assert_eq!((single.reason, single.tried), (Some(Reason::Attempts), 2));
    let alone = single.best.as_ref().unwrap().score.unwrap();
    assert_eq!(alone, 15.);
    drop(solo);

    let (mut s, it) = schedule(true).await;
    let mine = s.all_mine();
    let members = at_handoff(&mut s).await;
    assert_eq!(s.w.thing(members[0]).lane.as_ref().unwrap().finding.as_deref(), Some("Moving 8 leaves 15 and 13"));
    s.kill().await;
    s.w.until("the teammate built on the measured schedule", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!((best.who, best.base, best.score), (members[1], 1, Some(14.)));
    assert!(best.score.unwrap() < alone);
    assert_eq!((board.tried, board.attempts, board.reason), (2, 2, Some(Reason::Target)));
    let recovered = s.recoveries();
    assert_eq!(recovered.len(), 1);
    assert!(recovered[0].contains("Moving 8 leaves 15 and 13"), "{recovered:?}");
    let history = s.checks();
    assert_eq!(measured(&history), [(0, Some(23.)), (1, Some(15.)), (2, Some(14.))]);
    assert_eq!(history.iter().filter(|c| matches!(c.board.as_deref(), Some(Entry::Finding { .. }))).count(), 1);
    assert_eq!(
        (read(s.copy("job8")), read(s.copy("job3")), read(s.copy("job4"))),
        ("b".into(), "a".into(), "b".into())
    );
    assert_eq!(s.all_mine(), mine);
    eprintln!("two-machine schedule: start 23, solo {alone}, team 14, two attempts each, engine killed after one");
}

#[tokio::test]
async fn swarm_board_sharing_beats_either_specialist_and_matches_a_solo_with_both_policies() {
    // Same jobs, layout and checker in all five arms. Both agents choose edits from the files.
    for (first, second, share, scores) in [
        ("move-job", "move-job", None, [15_f64, 15.]),
        ("swap-jobs", "swap-jobs", None, [20., 22.]),
        ("move-job", "swap-jobs", Some(false), [15., 20.]),
        ("move-job", "swap-jobs", Some(true), [15., 14.]),
        ("move-job", "swap-jobs", None, [15., 14.]),
    ] {
        let check = r#"tool board {"attempt":true}"#;
        let next = if share.is_some() { "---\nhold".into() } else { format!("{second}\n{check}") };
        let mut s = Shed::open(&format!("{first}\n{check}\n{next}")).await;
        let it = s.it;
        if let Some(share) = share {
            let base = if share { "$best" } else { "0" };
            let script = format!(r#"tool board {{}} ;; tool board {{"take":{base}}} ;; {second} ;; {check}"#);
            fs::write(s.room.path().join("nova/resumes"), script).unwrap();
        }
        start_schedule(&mut s, if share.is_some() { 2 } else { 1 }, |n| if n == 5 { "b" } else { "a" }).await;
        let before = s.all_mine();
        if share.is_some() {
            at_handoff(&mut s).await;
            s.kill().await;
        }
        s.w.until("both scheduling moves were measured", |w| !w.busy(it)).await;
        let b = s.w.thing(it).swarm.as_ref().unwrap();
        let best = scores[0].min(scores[1]);
        let history = s.checks();
        assert_eq!((b.tried, b.attempts), (2, 2));
        assert_eq!(
            measured(&history),
            [(0, Some(23.)), (1, Some(scores[0])), (2, Some(scores[1]))],
            "{first} {second} {share:?}"
        );
        assert_eq!(b.best.as_ref().unwrap().score, Some(best));
        assert_eq!(b.reason, Some(if best == 14. { Reason::Target } else { Reason::Attempts }));
        assert_eq!(s.recoveries().len(), usize::from(share.is_some()));
        let last = history
            .iter()
            .find_map(|c| match c.board.as_deref()? {
                Entry::Attempt(a) if a.number == 2 => Some(a),
                _ => None,
            })
            .unwrap();
        assert_eq!(last.base, u32::from(share != Some(false)));
        assert_eq!(last.who, *b.members.last().unwrap());
        assert_eq!(s.all_mine(), before);
        eprintln!("{first} then {second}, shared {share:?}: 23 -> {scores:?}, best {best}");
    }
}

#[tokio::test]
async fn swarm_board_a_solo_can_improve_from_a_worse_copy_that_a_teammate_would_not_take() {
    let change = "tool board {}\nmixed-jobs\ntool board {\"attempt\":true}";
    for pair in [false, true] {
        let script = if pair {
            format!("hold\n{change}\n---\njob-options\nwait")
        } else {
            format!("job-options\n{change}\n{change}")
        };
        let mut s = Shed::open(&script).await;
        let it = s.it;
        if pair {
            s.resume_from_best("mixed-jobs");
        }
        start_jobs(&mut s, if pair { 2 } else { 1 }, &[1, 4, 9, 16, 25, 36, 49, 64], |job| {
            if matches!(job, 16 | 25 | 64) { "a" } else { "b" }
        })
        .await;
        if pair {
            s.w.until("the second worker suggested its follow-ups", |w| {
                w.things.values().any(|t| t.from == Some(it) && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
            })
            .await;
            fs::write(s.room.path().join("nova/go"), "").unwrap();
            at_handoff(&mut s).await;
            s.kill().await;
        }
        s.w.until("two checks", |w| !w.busy(it)).await;
        assert_eq!(
            measured(&s.checks()),
            [(0, Some(105.)), (1, Some(106.)), (2, Some(if pair { 106. } else { 102. }))]
        );
        let board = s.w.thing(it).swarm.as_ref().unwrap();
        assert_eq!((board.tried, board.attempts), (2, 2));
        assert_eq!(board.best.as_ref().unwrap().score, Some(if pair { 105. } else { 102. }));
    }
}

#[tokio::test]
async fn swarm_board_live_suggestions_beat_a_mixed_solo_on_two_render_machines() {
    // Eight square tiles cost their area to render. Every arm gets the same files and two checks.
    let jobs = [1, 4, 9, 16, 25, 36, 49, 64];
    for (first, second, advice, pair, expected) in [
        ("mixed-jobs", "mixed-jobs", false, None, [119_f64, 105.]),
        ("move-job", "swap-jobs", false, None, [119., 105.]),
        ("swap-jobs", "move-job", false, None, [120., 109.]),
        ("mixed-jobs", "mixed-jobs", false, Some(true), [119., 105.]),
        ("mixed-jobs", "mixed-jobs", true, Some(false), [134., 119.]),
        ("mixed-jobs", "mixed-jobs", true, Some(true), [134., 102.]),
        // A solo that plans both steps before editing can also find the optimum.
        ("mixed-jobs", "mixed-jobs", true, None, [134., 102.]),
    ] {
        let attempt = |step| format!("tool board {{}}\n{step}\ntool board {{\"attempt\":true}}");
        let script = if pair.is_some() {
            let note = if advice { "job-options" } else { "tool board {\"finding\":\"I can do step 2\"}" };
            format!("hold\n{}\n---\n{note}\nwait", attempt(first))
        } else {
            let plan = if advice { "job-options\n" } else { "" };
            format!("{plan}{}\n{}", attempt(first), attempt(second))
        };
        let mut s = Shed::open(&script).await;
        let it = s.it;
        if let Some(shared) = pair {
            let base = if shared { "$best" } else { "0" };
            let resume = format!(
                "tool board {{}} ;; tool board {{\"take\":{base}}} ;; {second} ;; tool board {{\"attempt\":true}}"
            );
            fs::write(s.room.path().join("nova/resumes"), resume).unwrap();
        }
        start_jobs(&mut s, if pair.is_some() { 2 } else { 1 }, &jobs, |job| {
            if matches!(job, 1 | 4 | 16) { "a" } else { "b" }
        })
        .await;
        let original = s.all_mine();
        if pair.is_some() {
            s.w.until("the second worker proposed its next steps", |w| {
                w.things.values().any(|t| t.from == Some(it) && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
            })
            .await;
            fs::write(s.room.path().join("nova/go"), "").unwrap();
            at_handoff(&mut s).await;
            s.kill().await;
        }
        s.w.until("both render attempts were measured", |w| !w.busy(it)).await;
        let state = s.w.thing(it).swarm.as_ref().unwrap();
        let best = expected[0].min(expected[1]);
        assert_eq!((state.tried, state.attempts), (2, 2));
        assert_eq!(
            measured(&s.checks()),
            [(0, Some(183.)), (1, Some(expected[0])), (2, Some(expected[1]))],
            "{first} {second} advice {advice} pair {pair:?}"
        );
        assert_eq!(state.best.as_ref().unwrap().score, Some(best));
        assert_eq!(state.reason, Some(if best == 102. { Reason::Target } else { Reason::Attempts }));
        assert_eq!(s.recoveries().len(), usize::from(pair.is_some()));
        if best == 102. {
            let winner = state.best.as_ref().unwrap();
            assert_eq!((winner.base, winner.who), (1, *state.members.last().unwrap()));
            for job in jobs {
                let wanted = if matches!(job, 1 | 16 | 36 | 49) { "a" } else { "b" };
                assert_eq!(read(s.copy(&format!("job{job}"))), wanted);
            }
        }
        assert_eq!(s.all_mine(), original);
        eprintln!("render {first} then {second}, advice {advice}, pair {pair:?}: 183 -> {expected:?}, best {best}");
    }
}

#[tokio::test]
async fn swarm_board_the_recovered_agent_chooses_a_transfer_from_the_live_result() {
    // The same policy sees a different score gap and a different lighter machine in each run.
    for (light, original, expected) in [("a", 2, 4), ("b", 4, 2)] {
        let first = format!(
            r#"edit job8 {light}
tool board {{"attempt":true}}
tool board {{"finding":"Moved 8. Lighter machine {light}"}}
---
hold"#
        );
        let mut s = Shed::open(&first).await;
        let it = s.it;
        s.resume_from_best("balance-jobs");
        let heavy = if light == "a" { "b" } else { "a" };
        start_schedule(&mut s, 2, |job| if job == original { light } else { heavy }).await;
        let before = s.all_mine();
        let members = at_handoff(&mut s).await;
        let start = f64::from(28 - original);
        assert_eq!(measured(&s.checks()), [(0, Some(start)), (1, Some(start - 8.))]);
        s.kill().await;
        s.w.until("one transfer closes the remaining gap", |w| !w.busy(it)).await;
        let b = s.w.thing(it).swarm.as_ref().unwrap();
        let best = b.best.as_ref().unwrap();
        assert_eq!((b.tried, b.reason), (2, Some(Reason::Target)));
        assert_eq!((best.who, best.base, best.score), (members[1], 1, Some(14.)));
        assert_eq!(measured(&s.checks()), [(0, Some(start)), (1, Some(start - 8.)), (2, Some(14.))]);
        assert_eq!(s.recoveries().len(), 1);
        assert_eq!(read(s.copy(&format!("job{expected}"))), light);
        assert_eq!(s.all_mine(), before);
        eprintln!("live transfer: {start} to {} to 14, moved job {expected} to {light}", start - 8.);
    }
}

#[tokio::test]
async fn swarm_board_simultaneous_or_repeated_checks_cannot_exceed_one_attempt() {
    let mut s = Shed::open(
        r#"hold
edit speed.txt 321
tool board {"attempt":true}
tool board {"attempt":true}
wait"#,
    )
    .await;
    let it = s.it;
    let act = swarm_order(it, 2, 1);
    s.w.ok(act.clone()).await;
    s.w.until("both agents are ready", |w| {
        w.things.values().filter(|t| t.from == Some(it) && t.at_it.is_some()).count() == 2
    })
    .await;
    assert_eq!(s.w.no(act).await, NoCode::Invalid);
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("one attempt closes the board", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((b.tried, b.reason), (1, Some(Reason::Attempts)));
    assert!(b.pending.is_none());
    assert_eq!(b.best.as_ref().unwrap().score, Some(321.));
    let checked = s.checks().iter().filter(|c| matches!(c.board.as_deref(), Some(Entry::Attempt(_)))).count();
    assert_eq!(checked, 2, "one baseline and one attempt");
}

#[tokio::test]
async fn swarm_board_twelve_workers_share_one_remaining_attempt_after_a_restart() {
    let mut s =
        Shed::with_room("edit work.md shared\nedit speed.txt 301\ntool board {\"attempt\":true}\nhold", Some(3)).await;
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(swarm_order(it, 12, 4)).await;
    s.w.until("three scored their edits and nine are queued", |w| {
        let Some(b) = w.thing(it).swarm.as_ref() else { return false };
        b.members.len() == 12
            && b.tried == 3
            && b.pending.is_none()
            && w.things.values().filter(|t| t.from == Some(it) && t.waits).count() == 9
    })
    .await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let members = board.members.clone();
    assert_eq!(board.best.as_ref().unwrap().score, Some(301.));
    // Queued workers start from the best. An interrupted worker must ask for it explicitly.
    s.plays("edit speed.txt 203\ntool board {\"attempt\":true}\ntool board {\"attempt\":true}");
    s.resume_from_best("edit speed.txt 203");
    s.kill().await;
    s.w.until("the board and all twelve workers finished", |w| {
        !w.busy(it) && members.iter().all(|id| w.things.get(id).is_some_and(|t| !t.busy() && !t.waits))
    })
    .await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.members, members);
    assert_eq!((board.tried, board.reason), (4, Some(Reason::Attempts)));
    assert!(board.pending.is_none());
    let best = board.best.as_ref().unwrap();
    assert_eq!((best.number, best.base, best.score), (4, 1, Some(203.)));
    assert_eq!(read(s.copy("speed.txt")), "203");
    assert_eq!(read(s.copy("work.md")), "shared");
    assert_eq!(s.all_mine(), before);
    let attempts: Vec<_> = s
        .checks()
        .into_iter()
        .filter_map(|c| match c.board.as_deref()? {
            Entry::Attempt(a) => Some(a.number),
            _ => None,
        })
        .collect();
    assert_eq!(attempts, [0, 1, 2, 3, 4]);
}

#[tokio::test]
async fn swarm_board_invalid_limits_and_unprotected_paths_never_start_a_check() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    let bad: [fn(&mut SwarmGoal); 8] = [
        |g| g.patience = 0,
        |g| g.patience = 501,
        |g| g.share = 0,
        |g| g.share = 101,
        |g| g.until = 0,
        |g| g.files = vec!["../file".into()],
        |g| g.files = vec![".Git/config".into()],
        |g| g.command = "echo 1\necho 2".into(),
    ];
    for change in bad {
        assert_eq!(s.w.no(order(it, 1, 2, change)).await, NoCode::Invalid);
    }
    assert!(s.w.thing(it).swarm.is_none());
    assert!(s.checks().is_empty());
}

#[tokio::test]
async fn swarm_board_a_worker_that_waited_for_room_starts_from_the_current_winner() {
    let mut s =
        Shed::with_room("edit work.md shared\nedit speed.txt 301\ntool board {\"attempt\":true}\nhold", Some(2)).await;
    let it = s.it;
    let other = s.w.thread().await;
    s.w.say(other, r#"tool start {"name":"Occupy one place","words":"wait"}"#).await;
    s.w.until("another helper took one place", |w| {
        w.things.values().any(|t| t.from == Some(other) && t.at_it.is_some())
    })
    .await;
    s.w.ok(swarm_order(it, 2, 2)).await;
    s.w.until("one measured a change and the other is waiting", |w| {
        w.thing(it).swarm.as_ref().and_then(|b| b.best.as_ref()).is_some_and(|a| a.number == 1)
            && w.things.values().any(|t| t.from == Some(it) && t.waits)
    })
    .await;
    let next = s.w.things.values().find(|t| t.from == Some(it) && t.waits).unwrap().id;
    s.plays("edit speed.txt 203\ntool board {\"attempt\":true}");
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the next worker improved the winner", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    let best = b.best.as_ref().unwrap();
    assert_eq!((best.who, best.base, best.score), (next, 1, Some(203.)));
    assert_eq!(read(s.copy("work.md")), "shared");
    assert!(s.checks().iter().any(|c| matches!(c.board.as_deref(), Some(Entry::Took{who,number:1}) if *who == next)));
}

#[tokio::test]
async fn swarm_board_stopping_a_worker_releases_its_claim_in_the_live_row() {
    let mut s = Shed::open("tool board {\"claim\":\"remove one read\"}\nhold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("the worker holds a claim", |w| {
        w.things.values().any(|t| t.from == Some(it) && t.lane.as_ref().is_some_and(|l| l.claim.is_some()))
    })
    .await;
    let member = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    s.w.ok(Act::Stop { thing: member }).await;
    s.w.until("the last member left", |w| !w.busy(member) && !w.busy(it)).await;
    assert!(s.w.thing(member).lane.as_ref().unwrap().claim.is_none());
    assert!(s.checks().iter().any(|c| matches!(c.board.as_deref(), Some(Entry::Claim{who, ..}) if *who == member)));
}

#[tokio::test]
async fn swarm_board_repeating_the_same_finding_does_not_buy_turns() {
    let finding = r#"tool board {"finding":"One read costs 14 ms"}"#;
    let mut s = Shed::open(finding).await;
    s.next_turns(&format!("{finding}\n{finding}\ntool board {{\"attempt\":true}}"));
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("two turns with nothing new", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 2);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().tried, 0);
    let count = s.checks().iter().filter(|c| matches!(c.board.as_deref(), Some(Entry::Finding { .. }))).count();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn swarm_board_the_start_is_a_snapshot_too() {
    let mut s = Shed::open(
        r#"edit work.md worse
edit speed.txt 501
tool board {"attempt":true}
tool board {"take":0}
edit speed.txt 260
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 2)).await;
    s.w.until("the agent returned to the starting point", |w| !w.busy(it)).await;
    let best = s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap();
    assert_eq!((best.number, best.base, best.score), (2, 0, Some(260.)));
    assert_eq!(read(s.copy("work.md")), "open\n");
}

fn counted_check(s: &Shed) -> (PathBuf, String) {
    let counter = s.room.path().join("nova/checked");
    let script = r#"from pathlib import Path
from time import sleep
count = Path.cwd().parents[1] / 'checked'
if count.exists():
    count.write_text('twice')
    print(99)
else:
    count.write_text('once')
    sleep(60)
"#;
    fs::write(s.mine("count.py"), script).unwrap();
    let command = if cfg!(windows) { "python -I -S -B count.py" } else { "python3 -I -S -B count.py" };
    (counter, command.into())
}

#[tokio::test]
async fn swarm_board_a_broken_first_check_never_offers_its_edits() {
    let mut s = Shed::open("hold").await;
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order(it, 1, 1, |g| g.command = "echo changed > limits.txt && echo 0".into())).await;
    s.w.until("the check changed its own file", |w| !w.busy(it)).await;
    let row = s.w.thing(it);
    let b = row.swarm.as_ref().unwrap();
    assert_eq!((b.tried, b.reason, b.members.len()), (0, Some(Reason::Failed), 0));
    assert!(b.best.is_none());
    assert!(row.copy.is_none(), "there was no measured copy to offer");
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_a_crash_during_the_initial_check_never_runs_it_twice() {
    let mut s = Shed::open("done").await;
    let it = s.it;
    let (counter, command) = counted_check(&s);
    s.w.ok(order(it, 1, 1, |g| {
        g.files.push("count.py".into());
        g.command = command;
    }))
    .await;
    s.w.until("the initial check began", |_| fs::read_to_string(&counter).is_ok_and(|it| it == "once")).await;
    s.kill().await;
    s.w.until("the interrupted check was closed", |w| !w.busy(it)).await;
    let row = s.w.thing(it);
    let b = row.swarm.as_ref().unwrap();
    assert_eq!(read(counter), "once");
    assert_eq!((b.tried, b.reason, b.members.len()), (0, Some(Reason::Failed), 0));
    assert!(b.best.is_none() && row.copy.is_none());
}

#[tokio::test]
async fn swarm_board_a_crash_during_the_final_check_never_runs_it_twice() {
    let mut s = Shed::open("edit speed.txt 170\ntool board {\"attempt\":true}").await;
    let it = s.it;
    let (counter, command) = counted_check(&s);
    s.w.ok(order(it, 1, 1, |g| {
        g.files.push("count.py".into());
        g.final_command = Some(command);
    }))
    .await;
    s.w.until("the optional final check began", |_| fs::read_to_string(&counter).is_ok_and(|it| it == "once")).await;
    s.kill().await;
    s.w.until("the measured winner returned", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(read(counter), "once");
    assert_eq!((b.tried, b.final_score), (1, None));
    assert_eq!(serde_json::to_value(b).unwrap()["final_requested"], true, "the window knows which check was lost");
    assert_eq!(b.best.as_ref().unwrap().score, Some(170.));
    assert_eq!(read(s.copy("speed.txt")), "170");
}

#[tokio::test]
async fn swarm_board_checks_the_whole_plan_even_when_the_chosen_share_is_not_spent() {
    let mut s = Shed::open("used 10080 100 60\nsleep 120\nedit speed.txt 200\ntool board {\"attempt\":true}").await;
    let it = s.it;
    let other = s.w.thread().await;
    s.w.say(other, "used 10080 99 60").await;
    s.w.ended(other, 1).await;
    s.w.ok(order(it, 1, 1, |g| g.share = 5)).await;
    s.w.until("the whole plan was used up", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((b.tried, b.reason), (0, Some(Reason::Plan)));
}

#[tokio::test]
async fn swarm_board_only_the_copy_that_can_be_offered_can_win() {
    let mut s = Shed::open("edit speed.txt 320\nedit cache.out 1\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitignore"), "cache.out\n").unwrap();
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order(it, 1, 1, |g| {
        g.target = Some(100.);
        g.command = if cfg!(windows) {
            "if exist cache.out (type cache.out) else (type speed.txt)"
        } else {
            "if test -f cache.out; then cat cache.out; else cat speed.txt; fi"
        }
        .into();
    }))
    .await;
    s.w.until("clean measurement", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(read(s.copy("speed.txt")), "320");
    assert!(!s.copy("cache.out").exists());
    assert_eq!((b.tried, b.reason), (1, Some(Reason::Attempts)));
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, Some(320.))]);
    assert_eq!(b.best.as_ref().unwrap().score, Some(320.));
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_a_clean_check_still_cannot_rewrite_what_it_measures() {
    let mut s = Shed::open("edit flag yes\nedit cache.out 1\ntool board {\"attempt\":true}").await;
    fs::write(s.mine(".gitignore"), "cache.out\n").unwrap();
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(order(it, 1, 1, |g| {
        g.command = if cfg!(windows) {
            "if exist cache.out (type cache.out) else if exist flag (echo 1 > speed.txt & echo 1) else (type speed.txt)"
        } else {
            "if test -f cache.out; then cat cache.out; elif test -f flag; then echo 1 > speed.txt; echo 1; else cat speed.txt; fi"
        }.into();
    })).await;
    s.w.until("the rewritten copy has no score", |w| !w.busy(it)).await;
    assert_eq!(measured(&s.checks()), [(0, Some(480.)), (1, None)]);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().number, 0);
    assert_eq!(s.all_mine(), before);
}

async fn live_member(s: &mut Shed) -> ThingId {
    let it = s.it;
    s.w.until("member working in its copy", |w| {
        w.things.values().any(|t| t.from == Some(it) && t.at_it.is_some() && t.lane.is_some())
    })
    .await;
    s.w.thing(it).swarm.as_ref().unwrap().members[0]
}

#[tokio::test]
async fn swarm_board_waits_for_a_worker_that_does_not_hear_stop() {
    let mut s = Shed::open("deaf\ntool board {\"claim\":\"first idea\"}\nwait").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.until("the worker is listening", |w| w.thing(worker).lane.as_ref().unwrap().claim.is_some()).await;
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the first row finishes", |w| !w.busy(it) || !w.busy(worker)).await;
    assert!(!s.w.busy(worker), "the parent finished while a worker was still running");
    s.w.until("the group finishes too", |w| !w.busy(it)).await;
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().reason, Some(Reason::Stopped));
}

#[tokio::test]
async fn swarm_board_restarts_with_exactly_one_waiting_correction() {
    recover_correction(false).await;
}

#[tokio::test]
async fn swarm_board_a_direct_queued_message_survives_a_restart_once() {
    recover_correction(true).await;
}

async fn recover_correction(direct: bool) {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.look_at(worker).await;
    s.w.say(if direct { worker } else { it }, "say Use the small loader").await;
    s.w.until("correction waiting behind the current turn", |w| {
        w.all(worker)
            .any(|i| matches!(&i.body, Body::Said(m) if m.sent==Sent::Waiting && m.text=="say Use the small loader"))
    })
    .await;
    s.kill().await;
    s.w.until("the restart settled", |w| !w.busy(it)).await;
    s.w.look_at(worker).await;
    let replies = s.w.words(worker);
    assert_eq!(replies.iter().filter(|t| **t == "Use the small loader").count(), 1, "{replies:?}");
    assert_eq!(
        s.w.all(worker)
            .filter(|i| matches!(&i.body,Body::Said(m) if m.text=="say Use the small loader" && m.sent==Sent::Taken))
            .count(),
        1
    );
}

#[tokio::test]
async fn swarm_board_broadcast_uses_only_the_parent_draft() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    let draft = |thing| DraftId::of(thing, uuid::Uuid::from_u128(7));
    for (thing, text) in [(worker, "Check"), (it, "Check logs")] {
        s.w.ok(Act::Draft(DoDraft {
            thing,
            draft: draft(thing),
            on: "Laptop".into(),
            text: text.into(),
            again: false,
            over: vec![],
            last: None,
        }))
        .await;
    }
    s.w.until("both drafts", |w| w.drafts.len() == 2).await;
    s.w.say(it, "Check logs").await;
    s.w.until("one draft remains", |w| w.drafts.len() == 1).await;
    assert_eq!(s.w.drafts.get(&draft(worker)).map(|d| d.text.as_str()), Some("Check"));
    assert!(!s.w.drafts.contains_key(&draft(it)));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("stopped", |w| !w.busy(it)).await;
}

#[tokio::test]
async fn swarm_board_a_kill_after_restore_preserves_the_base_and_one_receipt() {
    let mut s = Shed::open(
        r#"edit speed.txt 251
tool board {"attempt":true}
edit speed.txt 440
tool board {"attempt":true}
tool board {"take":1}"#,
    )
    .await;
    let it = s.it;
    let home = s.room.path().join("nova");
    fs::write(home.join("holds"), "board take").unwrap();
    fs::write(home.join("resumes"), r#"edit speed.txt 177 ;; tool board {"attempt":true}"#).unwrap();
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.until("the first tree is back but not acknowledged yet", |w| {
        let row = w.thing(worker);
        row.lane.as_ref().is_some_and(|l| l.base == 2)
            && row.copy.as_ref().is_some_and(|c| {
                fs::read_to_string(PathBuf::from(&c.folder).join("speed.txt")).is_ok_and(|v| v == "251")
            })
    })
    .await;
    s.kill().await;
    s.w.until("recovered the take before scoring", |w| !w.busy(it)).await;
    let b = s.w.thing(it).swarm.as_ref().unwrap();
    let best = b.best.as_ref().unwrap();
    assert_eq!((b.tried, best.number, best.base, best.score), (3, 3, 1, Some(177.)));
    assert_eq!(
        s.checks()
            .iter()
            .filter(|c| matches!(c.board.as_deref(),Some(Entry::Took{who,number:1}) if *who==worker))
            .count(),
        1
    );
}

#[tokio::test]
async fn swarm_board_alternating_old_findings_does_not_buy_more_turns() {
    let cold = r#"tool board {"finding":"cold 1"}"#;
    let warm = r#"tool board {"finding":"warm 2"}"#;
    let mut s = Shed::open(cold).await;
    s.next_turns(&format!("{warm}\n{cold}\n{warm}\ntool board {{\"attempt\":true}}"));
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("the worker has run out of ideas", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 3);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().tried, 0);
    assert_eq!(s.checks().iter().filter(|c| matches!(c.board.as_deref(), Some(Entry::Finding { .. }))).count(), 2);
}

#[tokio::test]
async fn swarm_board_closes_even_the_last_members_background_work() {
    let mut s = Shed::open("say checking").await;
    s.next_turns("behind npm install => adds");
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("the parent has finished", |w| !w.busy(it)).await;
    let worker = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    assert!(s.w.thing(worker).background.is_none());
    s.w.look_at(worker).await;
    s.w.until("the interrupted job is in the history", |w| {
        w.all(worker).any(|i| matches!(&i.body, Body::Call(c) if c.behind && c.state == CallState::CutOff))
    })
    .await;
    assert_eq!(s.updates().len(), 1);
}

#[tokio::test]
async fn swarm_board_end_on_the_parent_stops_the_group_and_keeps_the_winner() {
    let mut s = Shed::open("edit speed.txt 180\ntool board {\"attempt\":true}\nhold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.until("a worker improved the score", |w| {
        w.thing(it).swarm.as_ref().and_then(|b| b.best.as_ref()).is_some_and(|a| a.number == 1)
    })
    .await;
    s.w.ok(Act::End { thing: it }).await;
    s.w.until("the parent finishes", |w| !w.busy(it)).await;
    assert!(!s.w.busy(worker));
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().reason, Some(Reason::Stopped));
    assert_eq!(read(s.copy("speed.txt")), "180");
}

#[tokio::test]
async fn swarm_board_a_small_plan_share_needs_a_starting_measurement() {
    let mut s = Shed::open("used 10080 17 60\ntool board {\"attempt\":true}").await;
    let it = s.it;
    assert_eq!(s.w.no(order(it, 1, 3, |g| g.share = 5)).await, NoCode::Invalid);
    assert!(s.w.thing(it).swarm.is_none());
    assert!(!s.w.things.values().any(|t| t.from == Some(it)));
}

#[tokio::test]
async fn swarm_board_waits_for_private_work_even_before_an_invitee_arrives() {
    use nova_model::rooms::{DoRoom, May, See};
    let mut s = Shed::open("edit speed.txt 205\ntool board {\"attempt\":true}").await;
    let it = s.it;
    for workspace in [false, true] {
        let guest = PersonId::new();
        s.w.ok(Act::Room(DoRoom::Invite { workspace, thing: it, guest, may: May::Read, see: See::FromNow })).await;
        assert_eq!(s.w.no(order(it, 1, 1, |g| g.share = 100)).await, NoCode::Invalid);
        assert!(s.w.thing(it).swarm.is_none());
        s.w.ok(Act::Room(DoRoom::End { guest })).await;
    }
    s.w.ok(order(it, 1, 1, |g| g.share = 100)).await;
    s.w.until("private again", |w| !w.busy(it)).await;
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().score, Some(205.));
}

#[tokio::test]
async fn swarm_board_recovery_respects_a_correction_that_was_taken_back() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.look_at(worker).await;
    let correction = "say This one was withdrawn";
    s.w.say(it, correction).await;
    let waiting = |w: &Window| {
        w.all(worker)
            .find(|i| matches!(&i.body,Body::Said(m) if m.sent==Sent::Waiting && m.text==correction))
            .map(|i| i.id)
    };
    s.w.until("the correction is still waiting", |w| waiting(w).is_some()).await;
    let item = waiting(&s.w).unwrap();
    s.w.ok(Act::TakeBack { item }).await;
    s.w.until("withdrawn", |w| w.sent(item) == Some(Sent::TakenBack)).await;
    s.kill().await;
    s.w.until("one worker resumed", |w| !w.busy(it)).await;
    s.w.look_at(worker).await;
    s.w.until("the withdrawn correction remains in history", |w| w.sent(item) == Some(Sent::TakenBack)).await;
    assert_eq!(s.recoveries().len(), 1);
    assert!(!s.w.words(worker).iter().any(|text| text.contains("withdrawn")));
}

#[tokio::test]
async fn swarm_board_a_late_parent_message_cannot_restart_the_winner() {
    let mut s = Shed::open("edit speed.txt 178\ntool board {\"attempt\":true}").await;
    let it = s.it;
    s.w.ok(order(it, 1, 1, |g| g.share = 100)).await;
    s.w.until("finished with one check", |w| !w.busy(it)).await;
    let frozen = s.w.thing(it).swarm.clone();
    let item = ItemId::new();
    let sent = Act::Say {
        thing: it,
        item,
        text: "edit speed.txt 999".into(),
        files: vec![],
        pick: Some(pick("fine")),
        how: How::Next,
    };
    assert_eq!(s.w.no(sent).await, NoCode::Late);
    assert_eq!(s.w.sent(item), None);
    assert!(!s.w.busy(it));
    assert_eq!(s.w.thing(it).swarm, frozen);
    assert_eq!(read(s.copy("speed.txt")), "178");
}

#[tokio::test]
async fn swarm_board_a_remote_duration_belongs_to_the_receiving_clock() {
    for skew in [300_000, -300_000] {
        let mut s = Shed::open("hold").await;
        let it = s.it;
        let mut order = serde_json::to_value(order(it, 1, 1, |g| g.share = 100)).unwrap();
        let before = nova_store::now();
        order["swarm"]["goal"]["duration_ms"] = 60_000.into();
        order["swarm"]["goal"]["until"] = (before + 60_000 + skew).into();
        s.w.ok(serde_json::from_value(order).unwrap()).await;
        s.w.until("the engine set the deadline", |w| w.thing(it).swarm.is_some()).await;
        let deadline = s.w.thing(it).swarm.as_ref().unwrap().until;
        let after = nova_store::now();
        assert!(
            (before + 60_000..=after + 60_000).contains(&deadline),
            "clock skew {skew}, got {deadline} at {before}"
        );
        if skew > 0 {
            live_member(&mut s).await;
            s.kill().await;
            s.w.until("recovered on the same clock", |w| !w.busy(it)).await;
            assert_eq!(s.recoveries().len(), 1);
            assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().until, deadline);
        } else {
            s.w.ok(Act::Stop { thing: it }).await;
            s.w.until("stopped on the host", |w| !w.busy(it)).await;
        }
    }
}

#[tokio::test]
async fn swarm_board_a_remote_duration_must_be_positive_and_fit_the_clock() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    for duration in [0_i64, -1, i64::MAX] {
        let mut order = serde_json::to_value(order(it, 1, 1, |g| g.share = 100)).unwrap();
        order["swarm"]["goal"]["duration_ms"] = duration.into();
        assert_eq!(s.w.no(serde_json::from_value(order).unwrap()).await, NoCode::Invalid);
    }
    assert!(s.w.thing(it).swarm.is_none());
}

#[tokio::test]
async fn swarm_board_the_parent_has_no_agent_to_switch_or_rename_it() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 3)).await;
    let seat = live_member(&mut s).await;
    s.w.say(it, "say Check the route").await;
    for command in [
        Act::Switch { thing: it, pick: pick("fine") },
        Act::Pick { id: it, pick: pick("fine") },
        Act::NameAnew { id: it },
    ] {
        assert_eq!(s.w.no(command).await, NoCode::Invalid);
    }
    assert!(matches!(&s.w.thing(it).kind, Kind::Thread { pick: None }));
    assert!(s.w.busy(it) && s.w.busy(seat));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the team closed", |w| !w.busy(it)).await;
    assert!(!s.w.busy(seat));
}

#[tokio::test]
async fn swarm_board_a_late_message_cannot_restart_a_finished_member() {
    let mut s = Shed::open("edit speed.txt 167\ntool board {\"attempt\":true}").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 1)).await;
    s.w.until("the team finished", |w| !w.busy(it)).await;
    let worker = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    s.w.look_at(worker).await;
    let (item, late) = say(worker, "say Already finished");
    assert_eq!(s.w.no(late).await, NoCode::Late);
    assert_eq!(s.w.sent(item), None);
    assert!(!s.w.busy(worker));
    assert_eq!(read(s.copy("speed.txt")), "167");
}

#[tokio::test]
async fn swarm_board_the_last_reservation_closes_the_queue_before_the_check_finishes() {
    let mut s = Shed::open("edit slow yes\ntool board {\"attempt\":true}").await;
    let it = s.it;
    s.w.ok(order(it, 1, 1, |g| g.command = pauses_on_slow())).await;
    s.w.until("the last attempt is running", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| b.tried == 1 && b.pending.is_some())
    })
    .await;
    let worker = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    for to in [it, worker] {
        assert_eq!(s.w.no(say(to, "say Keep trying").1).await, NoCode::Late);
    }
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the check stopped", |w| !w.busy(it)).await;
    assert!(!s.w.busy(worker));
}

#[tokio::test]
async fn swarm_board_a_waiting_correction_cannot_spend_after_the_last_reservation() {
    let mut s = Shed::open("tool board {\"take\":0}\nedit slow yes\ntool board {\"attempt\":true}\n---\nhold").await;
    let it = s.it;
    let hold = s.room.path().join("nova/holds");
    fs::write(&hold, "board take").unwrap();
    s.w.ok(order(it, 2, 1, |g| g.command = pauses_on_slow())).await;
    s.w.until("both members are working", |w| {
        w.things.values().filter(|t| t.from == Some(it) && t.at_it.is_some()).count() == 2
    })
    .await;
    let second = s.w.thing(it).swarm.as_ref().unwrap().members[1];
    s.w.look_at(second).await;
    let item = s.w.say(second, "say Beyond the limit").await;
    s.w.until("the correction waits", |w| w.sent(item) == Some(Sent::Waiting)).await;
    fs::write(&hold, "").unwrap();
    s.w.until("the first worker reserved the last attempt", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| b.pending.as_ref().is_some_and(|a| a.who == b.members[0]))
    })
    .await;
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the other member ended", |w| !w.busy(second)).await;
    assert_eq!(s.w.sent(item), Some(Sent::NotSent));
    assert!(!s.w.words(second).contains(&"Beyond the limit"));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the team stopped", |w| !w.busy(it)).await;
    assert_eq!(s.w.no(Act::SendAgain { item }).await, NoCode::Late);
}

#[tokio::test]
async fn swarm_board_a_closed_review_never_falls_back_to_the_project() {
    use nova_model::changes::{AskChanges, DoChanges, GotChanges, Span};

    async fn query(w: &mut Window, ask: AskChanges) -> Result<GotChanges, NoCode> {
        let (answers, refusals) = (w.got.len(), w.no.len());
        w.send(Up::Get { id: 1 << 40, get: Get::Changes(ask) });
        w.until("an answer about the copy", |w| w.got.len() > answers || w.no.len() > refusals).await;
        if w.no.len() > refusals {
            return Err(w.no.last().unwrap().code);
        }
        let Some(Got::Changes(got)) = w.got.pop() else { panic!("another answer") };
        Ok(got)
    }

    for take in [false, true] {
        let mut s = Shed::open("edit speed.txt 183\ntool board {\"attempt\":true}").await;
        let it = s.it;
        let file = |thing| AskChanges::File { thing, path: "speed.txt".into() };
        s.w.ok(swarm_order(it, 1, 1)).await;
        s.w.until("review available", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
        let GotChanges::File(copy) = query(&mut s.w, file(it)).await.unwrap() else { panic!() };
        assert_eq!(copy.inside, "183");
        // Closing a review names the copy that was on screen, even across two windows.
        let seen = s.w.thing(it).copy.as_ref().unwrap().counted;
        let close = Act::CloseCopy { thing: it, how: nova_model::CloseCopy::Discard(seen) };
        s.w.ok(if take { Act::Copy { thing: it, take: true } } else { close }).await;
        let closed = if take { Copying::Taken } else { Copying::Thrown };
        s.w.until("review closed", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.is == closed)).await;
        let files = s.all_mine();
        for ask in [file(it), AskChanges::Look { thing: it, span: Span::Folder }, AskChanges::Branches { thing: it }] {
            assert_eq!(query(&mut s.w, ask).await.err(), Some(NoCode::Missing));
        }
        for action in [DoChanges::Undo { thing: it }, DoChanges::Switch { thing: it, name: "main".into() }] {
            assert_eq!(s.w.no(Act::Changes(action)).await, NoCode::Missing);
        }
        assert_eq!(s.all_mine(), files);
        let project = ThingId::new();
        let workspace = s.w.thing(it).workspace;
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        s.w.ok(Act::Make { id: project, workspace, kind, name: None }).await;
        let GotChanges::File(original) = query(&mut s.w, file(project)).await.unwrap() else { panic!() };
        assert_eq!(original.inside, if take { "183" } else { "480\n" });
    }
}

#[tokio::test]
async fn swarm_board_a_personally_stopped_member_stays_stopped_while_another_works() {
    let mut s = Shed::open("wait").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 2, 3)).await;
    s.w.until("both members are at work", |w| {
        w.things.values().filter(|t| t.from == Some(it) && t.at_it.is_some()).count() == 2
    })
    .await;
    let ids = s.w.thing(it).swarm.as_ref().unwrap().members.clone();
    let (first, second) = (ids[0], ids[1]);
    s.w.look_at(first).await;
    s.w.look_at(second).await;
    let queued = s.w.say(first, "say Before Stop").await;
    s.w.until("correction queued", |w| w.sent(queued) == Some(Sent::Waiting)).await;
    s.w.ok(Act::Stop { thing: first }).await;
    s.w.until("only the second is working", |w| !w.busy(first) && w.busy(second)).await;
    assert_eq!(s.w.no(say(first, "say Late").1).await, NoCode::Late);
    assert_eq!(s.w.sent(queued), Some(Sent::NotSent));
    assert_eq!(s.w.no(Act::SendAgain { item: queued }).await, NoCode::Late);
    s.w.say(it, "say Still working").await;
    let received = |w: &Window, who| w.all(who).any(|i| matches!(&i.body,Body::Said(m) if m.text=="say Still working"));
    s.w.until("only the active worker heard the broadcast", |w| received(w, second)).await;
    assert!(!received(&s.w, first));
    assert!(!s.w.busy(first));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("the team stopped", |w| !w.busy(it)).await;
}

#[tokio::test]
async fn swarm_board_three_saved_acp_commands_improve_one_result_through_the_offered_mcp_server() {
    run_saved_team(3, Reason::Target, 180).await;
}

#[tokio::test]
async fn swarm_board_two_attempts_stop_three_saved_acp_commands_before_the_target() {
    run_saved_team(2, Reason::Attempts, 280).await;
}

async fn run_saved_team(limit: u32, reason: Reason, score: u32) {
    use std::collections::HashSet;
    let mut s = Shed::with_room("hold", Some(3)).await;
    let it = s.it;
    let mine = s.all_mine();
    let commands = crate::asks::acp::team_members(&mut s.w).await;
    assert_eq!(commands.iter().map(|(p, _)| &p.agent).collect::<HashSet<_>>().len(), 3);
    assert_eq!(commands.iter().map(|(_, profile)| profile).collect::<HashSet<_>>().len(), 3);
    s.w.ok(order(it, 3, limit, |g| {
        g.picks = commands.iter().map(|(pick, _)| pick.clone()).collect();
        g.target = Some(180.);
        g.final_command = Some(g.command.clone());
    }))
    .await;
    s.w.until("the three saved commands finish", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.tried, board.attempts, board.reason), (limit, limit, Some(reason)));
    assert_eq!(board.best.as_ref().unwrap().score, Some(f64::from(score)));
    assert_eq!(board.final_score, Some(f64::from(score)));
    let members: HashSet<_> = board.members.iter().copied().collect();
    assert_eq!(members.len(), 3);
    let history = s.checks();
    let expected = [(0, Some(480.)), (1, Some(380.)), (2, Some(280.)), (3, Some(180.))];
    assert_eq!(measured(&history), &expected[..=limit as usize]);
    assert_eq!(board.members.len(), commands.len());
    let entries = || history.iter().filter_map(|c| c.board.as_deref());
    for (seat, (id, (pick, profile))) in board.members.iter().zip(&commands).enumerate() {
        let Kind::Thread { pick: Some(used) } = &s.w.thing(*id).kind else { panic!("no agent") };
        assert_eq!(used.agent, pick.agent);
        let role = format!("{profile} pass {}", seat + 1);
        let parts = entries().filter(|entry| {
            matches!(entry,
                Entry::Part { who, part, how } if who == id && part == &role && how == "Reduce the measured time"
            )
        });
        assert_eq!(parts.count(), 1, "{role}");
        let attempt = entries().find_map(|entry| match entry {
            Entry::Attempt(a) if a.number > 0 && a.who == *id => Some(a),
            _ => None,
        });
        if seat >= limit as usize {
            assert!(attempt.is_none(), "no attempts left for {profile}");
            assert!(
                !entries()
                    .any(|entry| matches!(entry, Entry::Claim { who, .. } | Entry::Finding { who, .. } if who == id))
            );
            continue;
        }
        let attempt = attempt.expect("a measured attempt by this agent");
        assert_eq!(attempt.base as usize, seat);
        assert_eq!(attempt.base + 1, attempt.number);
        if seat > 0 {
            assert!(entries().any(|entry| matches!(entry,
                Entry::Took { who, number } if who == id && *number == attempt.base
            )));
        }
        let before = 480 - 100 * attempt.base;
        assert!(entries().any(|entry| matches!(entry,
            Entry::Claim { who, claim } if who == id && claim.idea == format!("Improve {before}")
        )));
        assert!(entries().any(|entry| matches!(entry,
            Entry::Finding { who, text } if who == id && text == &format!("Measured {before} before my edit")
        )));
    }
    for id in members {
        s.w.look_at(id).await;
        let ends = s.w.ends(id);
        assert!(!ends.is_empty() && ends.iter().all(|why| matches!(why, Why::Done | Why::Stopped)), "{ends:?}");
    }
    s.w.until("the winner can be reviewed", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
    assert_eq!(read(s.copy("speed.txt")), score.to_string());
    assert_eq!(s.all_mine(), mine);
}
