//! The Add menu, the person's check, two pretend agents and the score in the window.
use super::tests::thing;
use crate::tests::Screen;
use nova_desk::{HERE, View};
use nova_model::{
    AtLimit, Copied, Copying, Down, Gone, Kind, Mark, Row, Thing, ThingId, Work,
    swarm::{Attempt, Claim, Lane, Reason, State, Swarm},
};
use std::{fs, path::PathBuf, process::Command};
use stencil_ui::{Key, Modifiers};

pub(super) fn shop(script: &str) -> (Screen, ThingId, PathBuf) {
    let mut s = Screen::with(|dir| fs::write(dir.join("goal"), script).unwrap());
    let work = s.folder().join("shop");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("speed.txt"), "480\n").unwrap();
    for args in [
        "init -q -b main",
        "config user.name Kim",
        "config user.email kim@example.com",
        "add speed.txt",
        "commit -qm First",
    ] {
        assert!(Command::new("git").args(args.split(' ')).current_dir(&work).status().unwrap().success());
    }
    let it = thing(&s);
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned()));
        d.choose_project(it, project);
    });
    // A fresh tab has no thread row. Its chosen project lives on the draft until the first send.
    s.until("the folder", |s| {
        let d = &s.window.nova.desk;
        d.project_of(it).and_then(|id| d.project(id)).is_some_and(|p| p.folder.is_some())
    });
    (s, it, work)
}

fn open(s: &mut Screen, it: ThingId) {
    s.press(&format!("#plus-{it}"));
    s.choose("Work as a team");
    s.run(300.0);
}

fn set(s: &mut Screen, id: &str, words: &str) {
    s.press(id);
    s.instead(words);
    s.run(32.0);
}

fn fill(s: &mut Screen) {
    set(s, "#team-goal", "Make startup faster");
    set(s, "#team-check", if cfg!(windows) { "type speed.txt" } else { "cat speed.txt" });
    set(s, "#team-target", "250");
    set(s, "#team-count", "2");
    set(s, "#team-tries", "5");
}

fn show(s: &mut Screen, name: &str) {
    if std::env::var_os("NOVA_PICTURES").is_none() {
        return;
    }
    for frame in ["gray", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        s.shots(&format!("{name}-{frame}"), &[(860.0, 820.0), (1440.0, 900.0)], 400.0);
    }
}

#[test]
fn the_team_shows_the_measured_best_and_leaves_the_project_alone() {
    let (mut s, it, work) = shop("edit speed.txt 221\ntool board {\"attempt\":true}\n---\nhold");
    open(&mut s, it);
    fill(&mut s);
    show(&mut s, "team-begin");
    s.press("#team-start");
    s.until("the winner", |s| {
        s.window.nova.desk.thing(it).and_then(|r| r.swarm.as_deref()).is_some_and(|b| !b.active())
    });
    let team = s.window.nova.desk.thing(it).unwrap().swarm.as_deref().unwrap();
    assert_eq!(team.reason, Some(Reason::Target));
    assert_eq!((team.members.len(), team.attempts, team.tried), (2, 5, 1));
    assert_eq!(team.best.as_ref().unwrap().score, Some(221.0));
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
    s.run(300.0);
    let says = s.says(".team-board");
    for word in ["Make startup faster", "221", "250", "Reached"] {
        assert!(says.contains(word), "{word} in {says}");
    }
    assert_eq!(s.all(".team-member").len(), 2);
    s.until("the measured changes", |s| {
        s.window.nova.desk.thing(it).unwrap().copy.as_ref().is_some_and(|c| c.waits() && c.changed == 1)
    });
    show(&mut s, "team-winner");
    assert_eq!(s.each(".team-board .helper-acts button"), ["Take over", "Review changes", "Throw away"]);
    s.press(".team-board .helper-acts button:nth-child(2)");
    s.until("the measured file in the winning copy", |s| {
        s.window.nova.desk.front() == View::Changes(it) && s.says(".ch-code").contains("221")
    });
    assert!(s.says(".ch-says").contains("This is a copy."));
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
    show(&mut s, "team-review");
    s.window.nova.act(|d| d.end_tool(View::Changes(it)));
    s.run(300.0);
    s.press(".team-board .helper-acts .act:not(.bare)");
    let speed = || fs::read_to_string(work.join("speed.txt")).unwrap();
    s.until("the winner in the project", |s| speed() == "221" && s.says(".team-board .helper-acts") == "Undo");
    assert!(!s.says(".team-board").contains("Review changes"));
    s.press(".team-board .helper-acts button");
    s.until("the same winner back in its copy", |s| {
        speed() == "480\n" && s.says(".team-board").contains("Review changes")
    });
    s.press(&format!("#copy-{it}"));
    s.choose("Keep it");
    assert_eq!(s.window.nova.desk.thing(it).unwrap().copy.as_ref().unwrap().is, Copying::There);
    s.run(300.0);
    s.press(&format!("#copy-{it}"));
    s.choose("Throw away what it changed");
    s.until("the copy goes", |s| s.window.nova.desk.thing(it).unwrap().copy.as_ref().unwrap().is == Copying::Thrown);
    fs::write(work.join("speed.txt"), "Unrelated edit\n").unwrap();
    s.run(300.0);
    assert!(s.says(".team-board").contains("Copy discarded"));
    assert!(!s.says(".team-board").contains("Review changes"));
    assert!(s.all(".team-board .helper-acts").is_empty());
    assert_eq!(speed(), "Unrelated edit\n");
}

#[test]
fn a_team_clash_keeps_review_and_throw_away_on_the_board() {
    let (mut s, it, work) = shop("edit speed.txt 183\ntool board {\"attempt\":true}");
    open(&mut s, it);
    fill(&mut s);
    set(&mut s, "#team-count", "1");
    s.press("#team-start");
    s.until("the winner", |s| s.says(".team-copy").contains("Review changes"));
    fs::write(work.join("speed.txt"), "310\n").unwrap();
    s.press(".team-copy .helper-acts .act:not(.bare)");
    s.until("the conflicting file and the review action", |s| {
        let says = s.says(".team-copy");
        says.contains("speed.txt") && says.contains("Review changes") && says.contains("Throw away")
    });
    show(&mut s, "team-clash");
    s.press(".team-copy .helper-acts button:nth-child(2)");
    s.until("both edits in the copy", |s| {
        let code = s.says(".ch-code");
        s.window.nova.desk.front() == View::Changes(it) && code.contains("310") && code.contains("183")
    });
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "310\n");
    s.window.nova.act(|d| d.end_tool(View::Changes(it)));
    s.run(300.0);
    s.press(&format!("#copy-{it}"));
    s.choose("Throw away what it changed");
    s.until("the team copy is gone", |s| s.says(".team-copy").contains("Copy discarded"));
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "310\n");
}

#[test]
fn a_team_worker_can_show_its_unscored_files_without_offering_take_over() {
    let (mut s, it, work) = shop(
        "edit speed.txt 221\ntool board {\"attempt\":true}\nedit speed.txt 300\ntool board {\"attempt\":true}\nedit speed.txt 99",
    );
    open(&mut s, it);
    fill(&mut s);
    set(&mut s, "#team-target", "100");
    set(&mut s, "#team-count", "1");
    s.press("#team-start");
    s.until("the winning copy is available", |s| s.says(".team-board").contains("Review changes"));
    let row = s.window.nova.desk.thing(it).unwrap();
    let best = row.swarm.as_ref().unwrap().best.as_ref().unwrap();
    assert_eq!(best.score, Some(221.));
    let worker = best.who;
    assert_eq!(s.each(".team-board .helper-acts button"), ["Take over", "Review changes", "Throw away"]);
    s.press(".team-source");
    s.until("the worker's own conversation", |s| s.window.nova.here() == Some(worker));
    s.watch();
    s.until("the worker's copy", |s| !s.all(".crew-glass .helper-acts button").is_empty());
    show(&mut s, "team-worker-copy");
    assert_eq!(s.each(".crew-glass .helper-acts button"), ["Look", "Throw away"]);
    s.press(".crew-glass .helper-acts button:first-child");
    s.until("the unscored edit in the worker's own copy", |s| {
        s.window.nova.desk.front() == View::Changes(worker) && s.says(".ch-code").contains("99")
    });
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
}

#[test]
fn a_running_team_shows_each_role_and_one_press_stops_them_all() {
    let (mut s, it, _) = shop(
        "deaf\ntool board {\"claim\":\"Try a smaller loader\"}\nwait\n---\ntool board {\"claim\":\"Check imports\"}\nwait",
    );
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-start");
    s.until("two agents", |s| s.all(".team-member").len() == 2);
    let agents = s.window.nova.desk.thing(it).unwrap().swarm.as_ref().unwrap().members.clone();
    assert_eq!(agents.len(), 2);
    s.until("both workers have started and claimed work", |s| {
        agents.iter().all(|id| {
            let row = s.window.nova.desk.thing(*id).unwrap();
            row.busy() && row.at_it.is_some() && row.lane.as_ref().unwrap().claim.is_some()
        })
    });
    let who = s.each(".team-member");
    assert!(who[0].contains("Explore") && who[1].contains("Improve"), "{who:?}");
    assert!(s.says(".team-board").contains("480"));
    show(&mut s, "team-running");
    s.until("the stop", |s| s.all(".send.stops").len() == 1);
    s.press(".send.stops");
    s.until("stopped", |s| s.window.nova.desk.thing(it).and_then(|r| r.swarm.as_deref()).is_some_and(|b| !b.active()));
    assert_eq!(s.window.nova.desk.thing(it).unwrap().swarm.as_ref().unwrap().reason, Some(Reason::Stopped));
    for _ in 0..2 {
        for id in &agents {
            let worker = s.window.nova.desk.thing(*id).unwrap();
            assert!(!worker.busy() && worker.at_it.is_none() && !worker.waits && !worker.waits(), "{worker:?}");
        }
        s.run(300.0);
    }
    assert_eq!(s.log().matches("say Swarm seat ").count(), 2);
    assert!(!s.log().contains("say Swarm update"));
    assert!(s.all(".team-board .team-met, .box .send").is_empty());
    assert!(s.says(".team-bar").contains("Stopped"));
    s.press(".team-members > :first-child .team-member");
    s.until("the stopped worker's conversation", |s| s.window.nova.here() == Some(agents[0]));
    s.run(300.0);
    assert!(s.all(".box .send, .box .model, .box .with-plus").is_empty());
}

#[test]
fn a_team_question_keeps_the_goal_and_both_workers_in_sight() {
    let (mut s, it, _) = shop("ask type speed.txt\nhold\n---\nhold");
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-start");
    s.until("the first worker asks here", |s| !s.all(".question-of").is_empty());
    s.run(300.0);
    show(&mut s, "team-question");
    let who = s.each(".team-member");
    assert_eq!(who.len(), 2);
    assert!(who[0].contains("Explore") && who[0].contains("Needs you") && who[1].contains("Improve"), "{who:?}");
    assert!(s.says(".team-board").contains("Make startup faster") && s.says(".team-board").contains("Best 480"));
    let [board, question] = [".team-board", ".question"].map(|it| s.rect(s.one(it)));
    assert!(board[1] > 0.0 && board[1] + board[3] <= question[1] + 1.0, "{board:?} {question:?}");
    s.press(".question .pill.main");
    s.until("the question is answered", |s| s.all(".question, .team-waits").is_empty());
    assert_eq!(s.all(".team-member").len(), 2);
    s.press(".send.stops");
    s.until("the workers stop", |s| !s.window.nova.desk.thing(it).unwrap().busy());
}

#[test]
fn an_interrupted_final_check_cannot_look_like_a_confirmed_winner() {
    let (mut s, it, [worker, _]) = working();
    update(&mut s, it, |row| {
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Done;
        board.reason = Some(Reason::Target);
        board.best = Some(attempt(worker, 1, Some(180.)));
        let mut saved = serde_json::to_value(&*board).unwrap();
        saved["final_requested"] = true.into();
        *board = serde_json::from_value(saved).unwrap();
    });
    assert!(s.says(".team-board").contains("Best 180"));
    assert!(s.says(".team-board").contains("Final check incomplete"));
    assert!(s.all(".team-met").is_empty());
    show(&mut s, "team-incomplete");
    update(&mut s, it, |row| row.swarm.as_mut().unwrap().final_score = Some(175.));
    assert!(s.says(".team-board").contains("Final 175"));
    assert!(!s.says(".team-board").contains("incomplete"));
    assert_eq!(s.all(".team-met").len(), 1);
}

#[test]
fn a_bad_initial_check_is_editable_after_reopening_and_never_runs_by_itself() {
    let (mut s, it, work) = shop("say Hello");
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-limits");
    s.run(300.0);
    let fields = [
        ("#team-goal", "Make startup faster"),
        ("#team-check", "echo no-number"),
        ("#team-minutes", "27"),
        ("#team-patience", "3"),
        ("#team-protect", "speed.txt"),
        ("#team-final", "echo 209"),
    ];
    for (id, value) in &fields[1..] {
        set(&mut s, id, value);
    }
    s.press("#team-start");
    s.until("the first measurement failed", |s| {
        s.window
            .nova
            .desk
            .thing(it)
            .and_then(|r| r.swarm.as_ref())
            .is_some_and(|board| board.reason == Some(Reason::Failed) && !board.active() && board.best.is_none())
    });
    let project = s.window.nova.desk.project_of(it);
    s.run(600.0);
    let mut s = s.again();
    s.until("the failed team returned", |s| !s.all(".team-failed").is_empty());
    assert_eq!(s.all("#team-edit").len(), 1);
    show(&mut s, "team-check-failed");
    s.press("#team-edit");
    s.run(400.0);
    let View::New(new) = s.window.nova.desk.front() else { panic!("no fresh attempt") };
    assert_ne!(new, it);
    assert_eq!(s.window.nova.desk.project_of(new), project);
    assert!(s.window.nova.desk.thing(new).is_none());
    for (id, value) in fields {
        assert_eq!(s.typed(id), value, "{id}");
    }
    assert_eq!(s.typed("#team-count"), "2");
    assert_eq!(s.typed("#team-tries"), "5");
    assert_eq!(s.typed("#team-target"), "250");
    show(&mut s, "team-edit-check");
    set(&mut s, "#team-check", "echo 210");
    s.press("#team-start");
    s.until("a deliberate retry measured the new command", |s| {
        s.window.nova.desk.thing(new).and_then(|r| r.swarm.as_ref()).is_some_and(|board| {
            board.reason == Some(Reason::Target) && board.final_score == Some(209.) && !board.active()
        })
    });
    assert_eq!(s.window.nova.desk.thing(it).unwrap().swarm.as_ref().unwrap().reason, Some(Reason::Failed));
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
}

#[test]
fn a_team_needs_a_finite_target_and_cancel_keeps_the_draft() {
    let (mut s, it, _) = shop("hold");
    s.types("Make startup faster");
    open(&mut s, it);
    assert_eq!(s.typed("#team-goal"), "Make startup faster");
    fill(&mut s);
    for (field, bad, good) in [("#team-count", "0", "2"), ("#team-tries", "501", "5"), ("#team-target", "NaN", "220")] {
        set(&mut s, field, bad);
        s.press("#team-start");
        s.run(150.0);
        assert!(!s.says(".team-error").is_empty());
        assert!(s.window.nova.desk.thing(it).is_none());
        set(&mut s, field, good);
    }
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all("#team-start").is_empty());
    assert_eq!(s.window.nova.desk.paper(it).text, "Make startup faster");
}

#[test]
fn a_higher_start_that_already_wins_needs_no_worker_or_attempt() {
    let (mut s, it, work) = shop("hold");
    // A partial share needs the starting usage that this provider reports for the plan.
    s.window.nova.act_then_type(|d| {
        d.new_tab(nova_desk::Strip::Agent);
    });
    s.run(350.0);
    let other = thing(&s);
    assert_ne!(it, other);
    s.say("used 10080 10 3600\nsay Ready");
    s.until("reported plan usage", |s| {
        s.says(".answer").contains("Ready") && s.window.nova.desk.thing(other).is_some_and(|t| !t.busy())
    });
    s.window.nova.act_then_type(|d| d.go(nova_desk::View::New(it)));
    s.run(350.0);
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-higher");
    s.press("#team-limits");
    s.run(300.0);
    set(&mut s, "#team-minutes", "12");
    set(&mut s, "#team-patience", "3");
    set(&mut s, "#team-share", "7");
    set(&mut s, "#team-protect", "speed.txt");
    set(&mut s, "#team-final", if cfg!(windows) { "type speed.txt" } else { "cat speed.txt" });
    show(&mut s, "team-limits");
    s.press("#team-start");
    s.until("the first check beat the target", |s| {
        s.window.nova.desk.thing(it).and_then(|r| r.swarm.as_deref()).is_some_and(|b| !b.active())
    });
    let team = s.window.nova.desk.thing(it).unwrap().swarm.as_deref().unwrap();
    assert_eq!(team.reason, Some(Reason::Target));
    assert_eq!((team.lower, team.share, team.patience), (false, 7, 3));
    assert_eq!((team.members.len(), team.tried), (0, 0));
    assert_eq!(team.best.as_ref().unwrap().score, Some(480.0));
    assert_eq!(team.final_score, Some(480.0));
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
    assert!(s.says(".team-board").contains("Reached"));
    let results = s.says(".team-results");
    for word in ["Best 480", "Starting copy", "0 of 5 attempts", "Final 480"] {
        assert!(results.contains(word), "{word} in {results}");
    }
    assert!(s.all(".team-board button, .box .send").is_empty());
}

fn attempt(who: ThingId, number: u32, score: Option<f64>) -> Attempt {
    Attempt { who, number, score, tree: String::new(), base: 0 }
}

fn update(s: &mut Screen, id: ThingId, change: impl FnOnce(&mut Thing)) {
    let mut row = s.window.nova.desk.thing(id).unwrap().clone();
    row.rev += 1;
    change(&mut row);
    let news = Down::Rows { rev: row.rev, rows: vec![Row::Thing(row)], anew: false };
    s.window.nova.act(|d| d.hear(HERE, news));
    s.run(100.0);
}

/// A nonempty talk. Only its rows change, with no new words to wake it.
fn working() -> (Screen, ThingId, [ThingId; 2]) {
    let mut s = Screen::new();
    s.say("say Ready");
    let it = thing(&s);
    s.until("a settled conversation", |s| s.says(".answer").contains("Ready") && !s.window.nova.desk.paper(it).works);
    let mut parent = s.window.nova.desk.thing(it).unwrap().clone();
    let agents = [ThingId::new(), ThingId::new()];
    let now = s.window.nova.desk.now();
    parent.rev = 1 << 40;
    parent.mark = Mark::Working { work: Work::Help };
    parent.kind = Kind::Thread { pick: None };
    parent.swarm = Some(Box::new(Swarm {
        words: "Open the project faster".into(),
        members: agents.to_vec(),
        state: State::Working,
        until: now + 1_800_000,
        lower: true,
        attempts: 5,
        tried: 3,
        target: None,
        reason: None,
        patience: 4,
        stale: 2,
        pending: None,
        best: Some(attempt(agents[0], 1, Some(221.0))),
        final_requested: false,
        final_score: None,
        share: 100,
    }));
    let mut rows = vec![];
    for (i, (part, score)) in [("Explore", 300.0), ("Improve", 350.0)].into_iter().enumerate() {
        let mut row = Thing::new(agents[i], parent.workspace, Kind::Thread { pick: None }, part.into(), now);
        row.rev = parent.rev;
        row.from = Some(it);
        row.mark = Mark::Working { work: Work::Run };
        row.part = Some(part.into());
        row.lane = Some(Box::new(Lane {
            how: "Check imports".into(),
            last: Some(attempt(row.id, i as u32 + 2, Some(score))),
            ..Lane::default()
        }));
        rows.push(Row::Thing(row));
    }
    rows.push(Row::Thing(parent));
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 1 << 40, rows, anew: false }));
    s.run(400.0);
    assert_eq!(s.all(".team-member").len(), 2);
    (s, it, agents)
}

#[test]
fn a_new_attempt_and_a_change_of_role_need_no_new_message() {
    let (mut s, it, [first, second]) = working();
    assert!(s.says(".team-results").contains("3 of 5 attempts"));
    update(&mut s, it, |row| {
        let board = row.swarm.as_mut().unwrap();
        board.tried = 4;
        board.pending = Some(attempt(second, 4, None));
    });
    assert!(s.says(".team-bar").contains("Measuring") && s.says(".team-results").contains("4 of 5 attempts"));
    update(&mut s, first, |row| row.part = Some("Simplify".into()));
    assert!(s.each(".team-member")[0].contains("Simplify"));
    update(&mut s, second, |row| row.lane.as_mut().unwrap().finding = Some("One fewer request".into()));
    assert!(s.each(".team-member")[1].contains("One fewer request"));
}

#[test]
fn the_winner_is_named_even_after_the_same_agent_scores_worse() {
    let (mut s, _, [first, _]) = working();
    let results = s.says(".team-results");
    assert!(results.contains("Best 221") && results.contains("Attempt 1 by Explore"), "{results}");
    let who = s.each(".team-member");
    assert!(who[0].contains("300") && who[1].contains("350"), "{who:?}");
    for member in s.all(".team-member") {
        assert_eq!(s.rect(member)[3], 32.0);
    }
    s.press(".team-members > :first-child .team-member");
    s.until("the measured worker", |s| s.window.nova.here() == Some(first));
}

#[test]
fn reaching_a_target_and_pressing_stop_are_not_the_end_yet() {
    let (mut s, it, _) = working();
    for (state, reason, says) in
        [(State::Finishing, Reason::Target, "Checking the winner"), (State::Stopping, Reason::Stopped, "Stopping")]
    {
        update(&mut s, it, |row| {
            let board = row.swarm.as_mut().unwrap();
            board.state = state;
            board.reason = Some(reason);
            row.line = says.into();
        });
        let bar = s.says(".team-bar");
        assert!(bar.contains(says) && !bar.contains("Reached") && !bar.contains("Stopped"), "{bar}");
        assert!(s.all(".team-met, .team-board .helper-acts").is_empty());
    }
    update(&mut s, it, |row| {
        row.fails("The final check returned no number".into());
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Stopped;
        board.reason = Some(Reason::Failed);
    });
    assert!(s.says(".team-board").contains("The final check returned no number"));
    assert!(s.all(".team-met").is_empty());
}

#[test]
fn worker_errors_and_plan_limits_replace_stale_instructions() {
    let (mut s, it, [first, second]) = working();
    update(&mut s, first, |row| row.fails("Cannot read the lockfile".into()));
    update(&mut s, second, |row| {
        row.fails("Out of time".into());
        row.limit = Some(AtLimit::default());
    });
    let who = s.each(".team-member");
    assert!(who[0].contains("Cannot read the lockfile") && who[1].contains("Plan limit"), "{who:?}");
    assert!(!s.says(".team-board").contains("Check imports"));
    update(&mut s, it, |row| {
        row.fails("No agent could finish".into());
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Stopped;
        board.reason = Some(Reason::Failed);
    });
    assert!(s.says(".team-board").contains("No agent could finish"));
    assert!(!s.says(".team-board").contains("Check failed"));
    show(&mut s, "team-failed");
}

#[test]
fn a_queued_worker_shows_what_it_is_waiting_for_before_its_claim_or_finding() {
    let (mut s, _, [first, second]) = working();
    let until = s.window.nova.desk.now() + 300_000;
    for (id, line) in [(first, "Waits, its computer is busy"), (second, "Waits for the limit of its plan")] {
        update(&mut s, id, |row| {
            row.waits = true;
            row.line = line.into();
            let lane = row.lane.as_mut().unwrap();
            lane.claim = Some(Claim { idea: "Bundle the fonts".into(), until });
            lane.finding = Some("One fewer request".into());
        });
    }
    let rows = s.each(".team-member");
    assert!(rows[0].contains("computer is busy") && rows[1].contains("limit of its plan"), "{rows:?}");
    assert!(rows.iter().all(|line| !line.contains("Bundle the fonts") && !line.contains("One fewer request")));
    show(&mut s, "team-queued");
    update(&mut s, first, |row| {
        row.waits = false;
        row.line = "Running".into();
    });
    assert!(s.each(".team-member")[0].contains("Bundle the fonts"));
    // The queue flag can clear before the next progress line arrives.
    update(&mut s, second, |row| row.waits = false);
    assert!(s.each(".team-member")[1].contains("Bundle the fonts"));
}

#[test]
fn an_old_finding_does_not_hide_a_worker_stopping_or_stopped() {
    let (mut s, it, [first, second]) = working();
    for id in [first, second] {
        update(&mut s, id, |row| row.lane.as_mut().unwrap().finding = Some("One fewer request".into()));
    }
    assert!(s.each(".team-member").iter().all(|line| line.contains("One fewer request")));
    update(&mut s, first, |row| {
        row.mark = Mark::Seen;
        row.line = nova_model::STOPPED.into();
    });
    let rows = s.each(".team-member");
    assert!(rows[0].contains("Stopped") && !rows[0].contains("One fewer request"), "{rows:?}");
    assert!(rows[0].contains("Last 300") && rows[1].contains("One fewer request"), "{rows:?}");
    show(&mut s, "team-worker-stopped");
    update(&mut s, it, |row| row.swarm.as_mut().unwrap().state = State::Stopping);
    assert!(s.each(".team-member")[1].contains("Stopping"));
    assert!(!s.says(".team-board").contains("One fewer request"));
}

#[test]
fn a_deleted_worker_keeps_its_place_without_a_link() {
    let (mut s, it, [first, _]) = working();
    update(&mut s, it, |row| {
        row.mark = Mark::Seen;
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Done;
        board.reason = Some(Reason::Finished);
    });
    let rows = vec![Row::Gone(Gone::Thing(first))];
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: (1 << 40) + 2, rows, anew: false }));
    s.run(300.0);
    assert!(s.window.nova.desk.thing(first).is_none());
    assert_eq!(s.each(".team-member").len(), 2);
    assert_eq!(s.all("button.team-member:not([disabled])").len(), 1);
    assert!(s.each(".team-member")[0].contains("Unavailable"));
    assert!(!s.says(".team-results").contains("Explore"));
    assert!(s.says(".team-results").contains("Attempt 1"));
}

#[test]
fn only_a_present_finished_copy_can_open_changes() {
    let (mut s, it, _) = working();
    update(&mut s, it, |row| {
        row.mark = Mark::Seen;
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Done;
        board.reason = Some(Reason::Finished);
    });
    assert!(s.says(".team-board").contains("Copy unavailable"));
    assert!(!s.says(".team-board").contains("Review changes"));
    for is in [Copying::ToCome, Copying::Thrown, Copying::Taken, Copying::Returns, Copying::Goes(nova_model::Who::Me)] {
        update(&mut s, it, |row| {
            row.copy = Some(Box::new(Copied { is, changed: 1, ..Copied::default() }));
        });
        assert!(!s.says(".team-board").contains("Review changes"));
    }
    update(&mut s, it, |row| {
        row.copy = Some(Box::new(Copied { is: Copying::There, changed: 1, ..Copied::default() }));
    });
    assert!(s.says(".team-board").contains("Review changes"));
    s.press(".team-board .helper-acts button:nth-child(2)");
    s.until("review only this copy", |s| {
        s.window.nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Changes(it)).is_some())
    });
}

#[test]
fn a_quiet_workers_claim_expires_without_another_message() {
    let (mut s, _, [first, _]) = working();
    let until = crate::nova::now() + 300_000;
    update(&mut s, first, |row| {
        let lane = row.lane.as_mut().unwrap();
        lane.claim = Some(Claim { idea: "Bundle the fonts".into(), until });
        lane.finding = Some("Two smaller files".into());
        row.line = "Reading".into();
    });
    assert!(s.says(".team-member").contains("Bundle the fonts"));
    crate::nova::WALL.set(Some(until));
    s.jump(300.0);
    crate::nova::WALL.set(None);
    let line = &s.each(".team-member")[0];
    assert!(!line.contains("Bundle the fonts") && line.contains("Two smaller files"), "{line}");
}

#[test]
fn a_team_away_shows_only_the_last_known_scores_and_keeps_the_draft() {
    let (mut s, it, _) = working();
    s.types("Check the bundle");
    s.window.nova.act(|d| d.hear(HERE, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(300.0);
    let board = s.says(".team-board");
    assert!(
        board.contains(nova_desk::words::ENGINE_AWAY) && board.contains("Best 221") && !board.contains("Working"),
        "{board}"
    );
    assert!(s.all(".box .send, .team-board .helper-acts").is_empty());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.window.nova.desk.paper(it).text, "Check the bundle");
    show(&mut s, "team-away");
}

#[test]
fn a_team_accepts_words_for_the_current_workers_only() {
    let (mut s, it, work) = shop("hold");
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-start");
    s.until("both pretend agents have their instructions", |s| s.log().matches("say Swarm seat ").count() == 2);
    s.run(300.0);
    assert!(s.all(".box .with-plus, .box .model, .box .model-name").is_empty());
    s.types("@");
    s.run(300.0);
    assert!(!super::names::open(&s.window.ui, s.one(".box .field")));
    s.instead("Check imports first");
    super::put(&mut s.window.nova, it, vec![work.join("speed.txt")]);
    s.run(100.0);
    assert!(s.window.nova.desk.paper(it).files.is_empty() && s.all(".box .given").is_empty());
    assert_eq!(s.window.nova.desk.paper(it).text, "Check imports first");
    assert_eq!(s.all(".send.stops").len(), 1);
    s.key(Key::Enter, Modifiers::default());
    s.until("both agents heard only the words", |s| s.log().matches("steer Check imports first").count() == 2);
    assert!(s.window.nova.desk.paper(it).text.is_empty());
    s.press(".send.stops");
    s.until("the team ends", |s| !s.window.nova.desk.thing(it).unwrap().busy());
    assert!(s.all(".box .send, .box .with-plus, .box .model").is_empty());
}

#[test]
fn inbox_keeps_a_refused_steer_until_the_team_can_hear_it() {
    let (mut s, it, _) = shop("hold");
    open(&mut s, it);
    fill(&mut s);
    s.press("#team-start");
    s.until("both workers are ready", |s| s.log().matches("say Swarm seat ").count() == 2);
    // Hold the window at the initial check, then deliver the working board.
    update(&mut s, it, |row| {
        row.swarm.as_mut().unwrap().state = State::Starting;
        row.line = "Measuring the start".into();
    });
    s.press("#control");
    let say = format!("#agent-{it} [data-does='say']");
    s.until("Say something in Right now", |s| !s.all(&say).is_empty());
    s.press(&say);
    let field = ".right-now .says-to input";
    let words = "Check imports first";
    s.press(field);
    s.types(words);
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert_eq!(s.typed(field), words);
    s.press(".right-now .says-to .send");
    s.run(200.0);
    assert_eq!(s.typed(field), words);
    assert!(!s.log().contains("steer Check imports first"));
    show(&mut s, "team-inbox-steer");
    update(&mut s, it, |row| {
        row.swarm.as_mut().unwrap().state = State::Working;
        row.line = "2 agents".into();
    });
    assert_eq!(s.typed(field), words);
    s.press(".right-now .says-to .send");
    s.until("one steer per worker", |s| s.log().matches("steer Check imports first").count() == 2);
    // The closed row retains its children until its exit transition finishes.
    assert!(s.all(".right-now .rolls.opens .says-to input").is_empty());
    s.run(250.0);
    assert!(s.all(field).is_empty());
    s.window.nova.act(|d| d.stop(it));
    s.until("both workers stop", |s| !s.window.nova.desk.thing(it).unwrap().busy());
    assert_eq!(s.log().matches("steer Check imports first").count(), 2);
}

#[test]
fn a_team_finishing_while_i_type_keeps_my_words_without_a_send_button() {
    let (mut s, it, _) = working();
    s.types("Try loading fewer files");
    assert_eq!(s.window.nova.desk.paper(it).text, "Try loading fewer files");
    update(&mut s, it, |row| {
        let board = row.swarm.as_mut().unwrap();
        board.tried = board.attempts;
        board.pending = Some(attempt(board.members[0], board.tried, None));
        row.line = "Measuring".into();
    });
    assert_eq!(s.all(".send.stops").len(), 1);
    assert!(s.all(".box [aria-label='Send']").is_empty());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.window.nova.desk.paper(it).text, "Try loading fewer files");
    update(&mut s, it, |row| {
        row.line = "Restoring the best copy".into();
        let board = row.swarm.as_mut().unwrap();
        board.pending = None;
        board.state = State::Finishing;
        board.reason = Some(Reason::Attempts);
    });
    assert_eq!(s.all(".send.stops").len(), 1);
    assert!(s.all(".box [aria-label='Send']").is_empty());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.window.nova.desk.paper(it).text, "Try loading fewer files");
    update(&mut s, it, |row| {
        row.mark = Mark::Seen;
        row.swarm.as_mut().unwrap().state = State::Done;
    });
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.typed(".box .field"), "Try loading fewer files");
    assert_eq!(s.window.nova.desk.paper(it).text, "Try loading fewer files");
    assert!(s.all(".box .send, .box .model, .box .with-plus").is_empty());
}

#[test]
fn the_local_deadline_can_pass_before_the_last_board_arrives() {
    let (mut s, it, _) = working();
    s.types("One last idea");
    let now = s.window.nova.desk.now();
    update(&mut s, it, |row| row.swarm.as_mut().unwrap().until = now);
    assert_eq!(s.all(".send.stops").len(), 1);
    assert!(s.all(".box [aria-label='Send']").is_empty());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.window.nova.desk.paper(it).text, "One last idea");
}

#[test]
fn the_window_clock_cannot_expire_a_team_running_on_another_computer() {
    use nova_desk::Out;
    use nova_model::{Get, Got, Host, HostId, PROTOCOL, StartId, Up, Workspace, WorkspaceId};
    let (mut s, it, [first, _]) = working();
    let mut parent = s.window.nova.desk.thing(it).unwrap().clone();
    let mut worker = s.window.nova.desk.thing(first).unwrap().clone();
    let (to, id, space) = (ThingId::new(), ThingId::new(), WorkspaceId::new());
    (parent.id, parent.workspace) = (to, space);
    (worker.id, worker.workspace, worker.from) = (id, space, Some(to));
    let board = parent.swarm.as_mut().unwrap();
    board.members = vec![id];
    board.until = s.window.nova.desk.now() - 60_000;
    let lane = worker.lane.as_mut().unwrap();
    lane.claim = Some(Claim { idea: "Compress images".into(), until: board.until - 1 });
    lane.finding = Some("Two smaller files".into());
    let host =
        Host { id: HostId::new(), name: "Studio".into(), system: "linux".into(), laptop: false, version: "1".into() };
    let rev = parent.rev;
    let project = Workspace::new(space, "Shop".into(), None, s.window.nova.desk.now());
    let rows = vec![Row::Workspace(project), Row::Thing(parent), Row::Thing(worker)];
    s.window.nova.act(|d| {
        d.link("other");
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev, rows, anew: true });
        // Until the list fence returns, the second computer is still loading.
        let fence = d.take().into_iter().find_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Older { count: 0, .. } } } if road == "other" => Some(id),
            _ => None,
        });
        d.hear("other", Down::Got { id: fence.unwrap(), got: Ok(Got::Older { items: vec![], older: false }) });
    });
    for thing in [to, id] {
        assert_eq!(s.window.nova.desk.road_of(thing), Some("other"));
        assert_eq!(s.window.nova.desk.computer_for(thing).unwrap().reach, nova_desk::Reach::Here);
        assert!(super::team::controls(&s.window.nova, thing) == Some(super::team::Controls::Steer));
    }
    s.window.nova.act(|d| d.go(View::Thing(to)));
    s.run(300.0);
    assert!(s.says(".team-member").contains("Compress images"));
    let mut worker = s.window.nova.desk.thing(id).unwrap().clone();
    worker.rev += 1;
    worker.lane.as_mut().unwrap().claim = None;
    let rows = vec![Row::Thing(worker)];
    s.window.nova.act(|d| d.hear("other", Down::Rows { rev: rev + 1, rows, anew: false }));
    s.run(200.0);
    let line = s.says(".team-member");
    assert!(!line.contains("Compress images") && line.contains("Two smaller files"), "{line}");
}

#[test]
fn a_worker_already_open_keeps_the_draft_when_the_parent_finishes() {
    let (mut s, it, [first, _]) = working();
    s.press(".team-source");
    s.until("the worker who scored the best", |s| s.window.nova.here() == Some(first));
    s.run(300.0);
    s.types("Keep the existing tests");
    assert_eq!(s.window.nova.desk.paper(first).text, "Keep the existing tests");
    assert_eq!(s.all(".box [aria-label='Send']").len(), 1);
    update(&mut s, it, |row| {
        let board = row.swarm.as_mut().unwrap();
        board.state = State::Finishing;
        board.reason = Some(Reason::Target);
    });
    assert!(s.all(".box [aria-label='Send']").is_empty());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.window.nova.desk.paper(first).text, "Keep the existing tests");
    update(&mut s, first, |row| row.mark = Mark::Seen);
    assert!(s.all(".box .send, .box .with-plus, .box .model").is_empty());
}

#[test]
fn a_partial_list_does_not_mean_a_missing_worker_was_deleted() {
    let (mut s, it, [_, second]) = working();
    let rows = vec![Row::Gone(Gone::Thing(second))];
    s.window.nova.act(|d| {
        d.hear(HERE, Down::Rows { rev: (1 << 40) + 1, rows, anew: false });
        d.link(HERE);
    });
    s.run(200.0);
    assert_eq!(s.window.nova.desk.computer_for(it).unwrap().reach, nova_desk::Reach::Coming);
    assert_eq!(s.all(".team-member").len(), 2);
    assert!(s.each(".team-member")[1].contains("Loading"));
    assert!(s.all(".team-members > :last-child button:not([disabled]), .box .send").is_empty());
    assert!(!s.says(".team-board").contains("Working"));
}

#[test]
fn a_hundred_workers_and_extreme_scores_fit_on_a_narrow_board() {
    let (mut s, it, [first, _]) = working();
    let mut parent = s.window.nova.desk.thing(it).unwrap().clone();
    parent.rev += 1;
    let board = parent.swarm.as_mut().unwrap();
    board.words = "Compare startup times across all project folders ".repeat(12);
    board.best = Some(attempt(first, 1, Some(-1e200)));
    board.target = Some(-1e240);
    let mut one = s.window.nova.desk.thing(first).unwrap().clone();
    one.rev = parent.rev;
    one.part = Some("Inspect the slowest imports in the first ten folders".into());
    one.lane.as_mut().unwrap().last = Some(attempt(first, 2, Some(1e-200)));
    let mut rows = vec![Row::Thing(one.clone())];
    for i in 3..=100 {
        let mut row = one.clone();
        row.id = ThingId::new();
        row.part = Some(format!("Review folder {i}"));
        row.lane.as_mut().unwrap().last = None;
        board.members.push(row.id);
        rows.push(Row::Thing(row));
    }
    let rev = parent.rev;
    rows.push(Row::Thing(parent));
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.window.ui.set_viewport(860.0, 820.0, 1.0);
    for size in ["100", "200"] {
        s.window.nova.act(|d| _ = d.set("size", size));
        s.run(400.0);
        let [board, list] = [".team-board", ".team-members"].map(|q| s.one(q));
        let area = s.rect(board);
        let pane = s.rect(s.one(".talk"));
        let title = s.rect(s.one(".team-board .team-bar"));
        assert!(title[1] >= pane[1] + 4.0, "{size}% goal {title:?} should fit inside {pane:?}");
        assert!(area[1] > 0.0 && area[0] >= 0.0 && area[0] + area[2] <= 861.0, "{area:?}");
        assert!(s.window.ui.max_scroll(list).y > 0.0 && s.window.ui.max_scroll(list).x < 1.0);
        assert_eq!(s.all(".team-member").len(), 100);
        for part in s.all(".team-member .digits, .team-results > *") {
            let rect = s.rect(part);
            assert!(rect[0] >= area[0] - 1.0 && rect[0] + rect[2] <= area[0] + area[2] + 1.0, "{rect:?} in {area:?}");
        }
        let results = s.says(".team-results");
        assert!(results.contains("Best -1e200") && results.contains("Target -1e240"), "{results}");
        assert!(s.each(".team-member")[0].contains("1e-200"));
        for frame in ["gray", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", frame));
            s.shots(&format!("team-many-{size}-{frame}"), &[(860.0, 820.0)], 300.0);
        }
    }
}
