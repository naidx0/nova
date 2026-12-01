//! Factory on a throwaway store: the board shows the store's tickets in core's columns, Later's Start and a ticket's
//! needs-you action move tickets there, Open thread finds the ticket's conversation, and `factory://changed` keeps
//! the board live.

use gpui::TestAppContext;
use nova_data::serde_json::{self, json};
use nova_data::sequence_core::teammates::{marker, Teammate};
use nova_data::sequence_core::tickets::{Status as CoreStatus, Step};

use super::data::{columns, later, Column, Line, Status};
use super::real;
use super::{state, View};
use crate::pages::home::backend::{back, Back};

fn boot(tag: &str, cx: &mut TestAppContext) -> Back {
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| nova_data::install(booted, cx));
    cx.update(|cx| back(cx).expect("the app runs on its store"))
}

fn ada(b: &Back) {
    let s = b.api.store.lock().unwrap();
    let ada: Teammate = serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude", "model": "composer-2" })).unwrap();
    s.put_teammate(&ada).unwrap();
}

fn file(b: &Back, title: &str, later: bool) -> i64 {
    b.call("ticket_create", json!({ "title": title, "pilot": "ada", "later": later, "spec": "Do it.", "prompt": "Please." })).unwrap()["id"].as_i64().unwrap()
}

fn mv(b: &Back, id: i64, to: CoreStatus) {
    let step = Step { actor: "pilot".into(), note: "Stuck on the copy".into(), ..Step::default() };
    // No factory.json here: the factory's tickets are in the app store.
    b.api.store.lock().unwrap().move_ticket(id, to, &step).unwrap();
}

#[gpui::test]
fn the_board_is_the_stores_and_moves_go_through_it(cx: &mut TestAppContext) {
    let b = boot("factory-real", cx);
    ada(&b);
    let queued = file(&b, "Cookie banner", false);
    let building = file(&b, "Signup form", false);
    mv(&b, building, CoreStatus::Building);
    let needs = file(&b, "Footer links", false);
    mv(&b, needs, CoreStatus::NeedsPerson);
    let parked = file(&b, "Offline mode", true);

    let s = cx.update(state);
    assert!(s.real, "the running app reads the factory store, not the sample");
    // The overview's team and what waits on the person come from Home's overview on the store.
    assert_eq!(s.pilots.iter().map(|(w, _)| w.name().to_string()).collect::<Vec<_>>(), ["Ada"]);
    assert_eq!(s.waiting, Some(cx.update(|cx| crate::pages::home::backend::back(cx).unwrap().api.home_overview().unwrap().waiting.len())));
    let busy: Vec<_> = super::data::crew(&s.tickets, &s.pilots).into_iter().filter(|(_, b)| *b).map(|(w, _)| w.words()).collect();
    assert_eq!(busy, ["Pilot Ada"], "Ada has a ticket on the line");
    let col = |id: i64| s.ticket(id).unwrap().column();
    assert_eq!(col(queued), Some(Column::Queued));
    assert_eq!(col(building), Some(Column::Running));
    assert_eq!(col(needs), Some(Column::Needs));
    assert_eq!(col(parked), None);
    assert_eq!(later(&s.tickets).iter().map(|t| t.id).collect::<Vec<_>>(), [parked]);
    assert_eq!(columns(&s.tickets).iter().map(|(_, v)| v.len()).sum::<usize>(), 3);
    let t = s.ticket(building).unwrap();
    assert_eq!((t.title.as_ref(), t.prompt.as_ref(), t.spec.as_ref()), ("Signup form", "Please.", "Do it."));
    // One worker (owner, Nov 5): Pilot Ada, whose model (Composer 2) is in her profile, not on the ticket.
    assert_eq!(t.worker.words(), "Pilot Ada");
    assert_eq!(t.worker.model(), None);
    let plain = b.call("ticket_create", json!({ "title": "Plain", "worker": { "kind": "model", "agent": "cursor", "model": "composer-2" } })).unwrap()["id"].as_i64().unwrap();
    cx.update(real::reload);
    let p = cx.update(state).ticket(plain).unwrap().worker.clone();
    assert_eq!((p.words(), p.model().as_deref().map(str::to_string)), ("Model Composer 2".to_string(), Some("Composer 2".to_string())));
    assert_eq!(t.added_by.name(), crate::pages::home::ui::Who::me().name(), "filed by the person");
    let n = s.ticket(needs).unwrap().need.clone().expect("it needs the person");
    assert!(n.reason.contains("Stuck on the copy"), "{}", n.reason);
    assert_eq!(n.action.as_ref().map(|a| a.0.as_ref()), Some("resume"));
    assert_eq!(s.ticket(needs).unwrap().line(), Line::NeedsYou, "the card says it needs the person, not approve merge");
    assert_eq!(s.ticket(needs).unwrap().status_word(), "Needs you");

    // Start takes a Later ticket into the queue; Resume takes the needs-you ticket back to the line.
    real::act(&b, parked, "start").unwrap();
    real::act(&b, needs, "resume").unwrap();
    assert!(real::act(&b, queued, "start").is_err(), "only a Later ticket starts");
    cx.update(real::reload);
    let s = cx.update(state);
    assert_eq!(s.ticket(parked).unwrap().status, Status::Queued);
    assert_eq!(s.ticket(needs).unwrap().column(), Some(Column::Queued));
    assert!(s.ticket(needs).unwrap().need.is_none());

    // Open thread: a new chat linked to the ticket, the same one the next time.
    let t1 = real::thread(&b, building).unwrap();
    assert_eq!(real::thread(&b, building).unwrap(), t1);
    assert!(b.api.list_threads().unwrap().iter().any(|t| t.id == t1 && t.title == "Signup form"));

    // Opening a ticket keeps the board's view to go back to.
    cx.update(|cx| real::open(&b, building, cx));
    let s = cx.update(state);
    assert_eq!(s.view, View::Ticket(building));
}

#[gpui::test]
fn the_board_follows_factory_changes(cx: &mut TestAppContext) {
    let b = boot("factory-live", cx);
    assert!(cx.update(state).tickets.is_empty(), "an empty factory is empty, not the sample");
    ada(&b);
    let id = file(&b, "Status page", false);
    // ticket_create announces the change itself.
    cx.run_until_parked();
    let s = cx.update(state);
    assert_eq!(s.tickets.iter().map(|t| t.id).collect::<Vec<_>>(), [id]);
    mv(&b, id, CoreStatus::Building);
    b.api.events.emit("factory://changed", json!({}));
    cx.run_until_parked();
    assert_eq!(cx.update(state).ticket(id).unwrap().column(), Some(Column::Running));
}

/// 587: the run line tells the ticket's rounds and cost beside the time. Two failed rounds and a spend read
/// "N rounds" and "X.XX USD"; a clean ticket and an unknown spend read the time alone, as today.
#[gpui::test]
fn a_tickets_run_line_shows_its_rounds_and_cost(cx: &mut TestAppContext) {
    let b = boot("factory-rounds", cx);
    ada(&b);
    let id = file(&b, "Signup form", false);
    let step = |note: &str| Step { actor: "pilot".into(), note: note.into(), ..Step::default() };
    b.api.store.lock().unwrap().move_ticket(id, CoreStatus::Building, &step("Built the form")).unwrap();
    b.api.store.lock().unwrap().move_ticket(id, CoreStatus::Checking, &step("Ran checks")).unwrap();
    let fail = |note: &str, cost: Option<f64>| Step { actor: "pilot".into(), note: note.into(), cost_usd: cost, ..Step::default() };
    b.api.store.lock().unwrap().fail_ticket(id, &fail("Lint failed", Some(1.4))).unwrap();
    b.api.store.lock().unwrap().move_ticket(id, CoreStatus::Checking, &step("Ran checks again")).unwrap();
    b.api.store.lock().unwrap().fail_ticket(id, &fail("Lint failed again", None)).unwrap();
    cx.update(real::reload);
    let run = cx.update(state).ticket(id).unwrap().run.clone().expect("the ticket's run");
    assert_eq!(run.rounds, 2);
    assert_eq!(run.cost, Some(1.4));
    let line = run.line();
    assert!(line.contains("2 rounds") && line.contains("1.40 USD"), "{line}");
    let clean = file(&b, "Footer links", false);
    b.api.store.lock().unwrap().move_ticket(clean, CoreStatus::Building, &step("Built")).unwrap();
    cx.update(real::reload);
    let run = cx.update(state).ticket(clean).unwrap().run.clone().expect("the clean ticket's run");
    assert_eq!((run.rounds, run.cost), (0, None));
    assert_eq!(run.line(), run.took, "no rounds and no spend: the time alone, as today");
}

/// `git` in `dir`, which must succeed; what it printed.
fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[gpui::test]
fn an_open_ticket_shows_its_run_and_conversation_and_merges(cx: &mut TestAppContext) {
    // The merge finishes on the back end's runtime: let the test scheduler wait for it.
    cx.executor().allow_parking();
    let b = boot("factory-ticket", cx);
    ada(&b);
    let id = file(&b, "Signup form", false);
    let tid = real::thread(&b, id).unwrap();
    {
        let s = b.api.store.lock().unwrap();
        let ada = s.teammate("ada").unwrap().unwrap();
        s.add_message(tid, "user", "text", "Keep Join disabled until the email is valid.").unwrap();
        s.add_message(tid, "agent", "teammate", &marker(&ada)).unwrap();
        s.add_message(tid, "agent", "text", &json!({ "type": "text", "delta": "Done. Re-running checks." }).to_string()).unwrap();
        s.add_message(tid, "agent", "exit", &json!({ "type": "exit", "code": 0 }).to_string()).unwrap();
        s.add_message(tid, "user", "text", "Run lint again.").unwrap();
        let step = |v: nova_data::serde_json::Value| s.add_message(tid, "agent", "step", &v.to_string()).unwrap();
        step(json!({ "type": "step", "kind": "edit", "label": "Edited", "target": "SignupForm.tsx", "status": "done", "added": 84, "removed": 12 }));
        step(json!({ "type": "step", "kind": "term", "label": "Running", "target": "lint", "status": "running", "id": "t2" }));
    }
    // A git repository with the ticket's branch ready, main checked out.
    let repo = std::env::temp_dir().join(format!("nova-factory-merge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    git(&repo, &["checkout", "-q", "-b", "feat/signup"]);
    std::fs::write(repo.join("form.txt"), "form\n").unwrap();
    git(&repo, &["add", "form.txt"]);
    git(&repo, &["commit", "-q", "-m", "form"]);
    git(&repo, &["checkout", "-q", "main"]);
    {
        use nova_data::sequence_core::tickets::Link;
        let s = b.api.store.lock().unwrap();
        s.link_ticket(id, &Link::new("repo", &repo.to_string_lossy())).unwrap();
        s.link_ticket(id, &Link::new("branch", "feat/signup")).unwrap();
    }
    mv(&b, id, CoreStatus::NeedsPerson);

    cx.update(state);
    cx.update(|cx| real::open(&b, id, cx));
    let s = cx.update(state);
    let t = s.ticket(id).unwrap();
    let run = t.run.as_ref().expect("505: the run since the person last spoke");
    let steps: Vec<(&str, Option<&str>, bool)> = run.steps.iter().map(|x| (x.text.as_ref(), x.meta.as_deref(), x.done)).collect();
    assert_eq!(steps, [("Edited SignupForm.tsx", Some("+84 -12"), true), ("Running lint", None, false)]);
    assert!(s.run_open, "a run still going shows when the ticket opens");
    let said: Vec<(String, &str)> = t.conversation.iter().map(|m| (m.who.name().to_string(), m.text.as_ref())).collect();
    assert_eq!(said[1], ("Ada".to_string(), "Done. Re-running checks."), "504: the pilot's reply as one message");
    assert_eq!(said.len(), 3);
    assert_eq!((t.thread, t.mergeable, t.files), (Some(tid), true, 1), "507: the change it would merge");

    // Merge runs in the background, then the board reads the store again.
    cx.update(|cx| real::merge(&b, id, cx));
    for _ in 0..200 {
        cx.run_until_parked();
        if cx.update(state).ticket(id).unwrap().status == Status::Done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(cx.update(state).ticket(id).unwrap().status, Status::Done);
    assert!(repo.join("form.txt").exists(), "main has the work");
    let _ = std::fs::remove_dir_all(&repo);
}

/// A lead's board like the owner's (B3 walkthrough: 122 done, 35 queued, 14 waiting): a column draws at most
/// `board::CAP` cards and "N more" opens the rest in place; the waiting alert lists every waiting ticket in a dropdown
/// whose click opens that ticket.
#[gpui::test]
fn long_columns_fold_and_every_waiting_ticket_is_one_click_away(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    let b = boot("factory-long", cx);
    ada(&b);
    let done: Vec<i64> = (0..12).map(|i| file(&b, &format!("Done {i}"), false)).collect();
    for id in &done {
        // The person merges what waited on them: the one way to Done without a run.
        mv(&b, *id, CoreStatus::NeedsPerson);
        mv(&b, *id, CoreStatus::Done);
    }
    let waiting: Vec<i64> = (0..3).map(|i| file(&b, &format!("Needs {i}"), false)).collect();
    for id in &waiting {
        mv(&b, *id, CoreStatus::NeedsPerson);
    }
    cx.update(state);
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Factory, nova_shell::Chrome::Mac));
    cx.run_until_parked();
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let drawn = |cx: &mut gpui::VisualTestContext| done.iter().filter(|id| cx.debug_bounds(sel(format!("ticket-card-{id}"))).is_some()).count();
    assert_eq!(drawn(cx), super::board::CAP, "a long column shows its first cards");
    let more = cx.debug_bounds("factory-more-done").expect("N more under the column");
    cx.simulate_click(more.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(drawn(cx), done.len(), "N more opens the column in place");
    assert!(cx.debug_bounds("factory-more-queued").is_none(), "a short column has no N more");

    let all = cx.debug_bounds("factory-waiting-all").expect("and 2 more, with a dropdown");
    cx.simulate_click(all.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| state(cx).view), View::Board, "the dropdown opens, not the first ticket");
    // The popover measures itself on its first frame and is placed on the next.
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let rows: Vec<_> = (0..3).filter_map(|i| cx.debug_bounds(sel(format!("factory-review-row-{i}")))).collect();
    assert_eq!(rows.len(), 3, "every waiting ticket is listed");
    // The popover places itself on the frame after it opens: hover, then read the row again (tests_interaction's click).
    cx.simulate_mouse_move(rows[2].center(), None, Modifiers::none());
    cx.run_until_parked();
    let pick = cx.debug_bounds(sel("factory-review-row-2".to_string())).unwrap();
    cx.simulate_click(pick.center(), Modifiers::none());
    cx.run_until_parked();
    let (view, open) = cx.update(|_, cx| (state(cx).view, nova_kit::overlays::open_id(cx)));
    assert!(matches!(view, View::Ticket(id) if waiting.contains(&id)), "a pick opens that ticket: {view:?} {open:?} {pick:?} board {:?} all {:?}", cx.debug_bounds("factory-board"), cx.debug_bounds("factory-waiting-all"));
}

/// The owner's tickets carry no Pilot, agent, model or run of the app's own: the ticket still shows a worker (its role,
/// else Unassigned) and its work from its history, and its branch and commits as its changes.
#[gpui::test]
fn a_leads_ticket_shows_its_worker_and_its_work(cx: &mut TestAppContext) {
    let b = boot("factory-lead", cx);
    let id = b.call("ticket_create", json!({ "title": "Sidebar: wider chat rows" })).unwrap()["id"].as_i64().unwrap();
    {
        use nova_data::sequence_core::tickets::Link;
        let s = b.api.store.lock().unwrap();
        s.link_ticket(id, &Link::new("branch", "ticket/133-sidebar")).unwrap();
        s.link_ticket(id, &Link::new("commit", "e0e034588abcdef")).unwrap();
    }
    let step = |note: &str| Step { actor: "orchestrator".into(), note: note.into(), ..Step::default() };
    b.api.store.lock().unwrap().move_ticket(id, CoreStatus::Planning, &step("Plan committed at the ticket worktree")).unwrap();
    b.api.store.lock().unwrap().move_ticket(id, CoreStatus::Building, &step("Implementation started\nwith a second line")).unwrap();
    cx.update(state);
    cx.update(|cx| real::open(&b, id, cx));
    let s = cx.update(state);
    let t = s.ticket(id).unwrap();
    assert_eq!(t.worker.words(), "Model Rust builder", "no Pilot, agent or model: the role the store filed it under, not a blank");
    assert_eq!(t.worker.model(), None, "a role names no model for the composer");
    let run = t.run.as_ref().expect("the history is its work");
    let steps: Vec<(&str, bool)> = run.steps.iter().map(|x| (x.text.as_ref(), x.done)).collect();
    assert_eq!(steps, [("Plan committed at the ticket worktree", true), ("Implementation started", false)]);
    assert_eq!(t.links.iter().map(|l| l.as_ref()).collect::<Vec<_>>(), ["Branch ticket/133-sidebar", "Commit e0e034588"]);

    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Factory, nova_shell::Chrome::Mac));
    cx.run_until_parked();
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    assert!(cx.debug_bounds(sel(format!("ticket-worker-{id}"))).is_some(), "the header shows its worker");
    assert!(cx.debug_bounds("run-step-1").is_some(), "its work, one line a step");
    assert!(cx.debug_bounds("ticket-link-1").is_some(), "its commits as its changes");
}

#[test]
fn a_workers_name_falls_back_to_its_role_then_unassigned() {
    assert_eq!(real::worker_name("claude", "sonnet-5.5-high", "ui-builder").as_ref(), "sonnet-5.5-high");
    assert_eq!(real::worker_name("codex", "", "").as_ref(), "codex");
    assert_eq!(real::worker_name("builder", "", "ui-builder").as_ref(), "UI builder");
    assert_eq!(real::worker_name("", "", "security-reviewer").as_ref(), "Security reviewer");
    assert_eq!(real::worker_name("", "", "").as_ref(), "Unassigned");
}

/// A lead files roles in any language: one starting with a letter outside ASCII names the worker, it never panics the
/// board's render (a byte slice cut through the letter did).
#[test]
fn a_role_starting_outside_ascii_names_its_worker() {
    assert_eq!(real::worker_name("", "", "éditeur-web").as_ref(), "Éditeur web");
    assert_eq!(real::worker_name("", "", "研究-lead").as_ref(), "研究 lead");
    assert_eq!(real::worker_name("", "", "🚀-launcher").as_ref(), "🚀 launcher");
}

/// Set a goal on a ticket (owner: it did nothing) opens the goal editor on the ticket's conversation.
#[gpui::test]
fn set_a_goal_on_a_ticket_opens_the_goal_editor(cx: &mut TestAppContext) {
    let b = boot("factory-goal", cx);
    ada(&b);
    let id = file(&b, "Signup form", false);
    cx.update(state);
    cx.update(|cx| real::open(&b, id, cx));
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Factory, nova_shell::Chrome::Mac));
    cx.run_until_parked();
    cx.update(|w, cx| super::ticket::set_goal(id, "Ship the form".into(), w, cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::foundations::goal::ID, cx)), "the goal editor opens");
}

/// T28 (owner: "builder finished ... shouldn't say loading"): a run that has ended shows every step done, even a step
/// the store still has as "running"; only a live run's open step stays in progress.
#[test]
fn a_finished_builders_steps_are_all_done() {
    use super::data::{FactorySource, Fixtures};
    use nova_data::sequence_core::homeapi::{RunStep, TicketActivity, TicketRun};
    let step = |status: &str| RunStep { kind: "tool".into(), text: "Run the tests".into(), status: status.into(), added: None, removed: None, exit_code: None, at: 1 };
    let act = |running: bool| TicketActivity {
        thread_id: None,
        run: Some(TicketRun { started_at: 0, ended_at: (!running).then_some(5000), running, steps: vec![step("done"), step("running")] }),
        conversation: vec![],
        diff: None,
        mergeable: false,
    };
    let base = Fixtures.tickets().remove(0);
    let (mut finished, mut live) = (base.clone(), base);
    real::activity(&mut finished, &act(false), &[], 10_000);
    real::activity(&mut live, &act(true), &[], 10_000);
    assert!(finished.run.unwrap().steps.iter().all(|s| s.done), "a finished run never shows a step still going");
    assert_eq!(live.run.unwrap().steps.iter().map(|s| s.done).collect::<Vec<_>>(), vec![true, false], "a live run keeps its open step going");
}

/// 775: on the person's board a card's age comes from the store's time it entered its column (the last history
/// event), and the board draws it; a Done card draws none.
#[gpui::test]
fn a_cards_age_is_the_stores_entered_at_time(cx: &mut TestAppContext) {
    let b = boot("factory-age", cx);
    ada(&b);
    let building = file(&b, "Signup form", false);
    mv(&b, building, CoreStatus::Building);
    let done = file(&b, "Footer links", false);
    mv(&b, done, CoreStatus::NeedsPerson);
    mv(&b, done, CoreStatus::Done);
    let board = b.api.factory_board().unwrap();
    let card = board.columns.iter().flat_map(|c| c.cards.iter()).find(|c| c.ticket.id == building).unwrap();
    let at = card.ticket.history.last().unwrap().at;
    assert!(at > 0 && card.since == at, "the store's entered-at time: {} {at}", card.since);
    let s = cx.update(state);
    assert_eq!(s.ticket(building).unwrap().since, Some(at));
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Factory, nova_shell::Chrome::Mac));
    cx.run_until_parked();
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    assert!(cx.debug_bounds(sel(format!("ticket-age-{building}-now"))).is_some(), "moved a moment ago");
    assert!(cx.debug_bounds(sel(format!("ticket-card-{done}"))).is_some() && cx.debug_bounds(sel(format!("ticket-age-{done}"))).is_none(), "Done has no age");
}

/// 1049: the board scene asks for the current project's board: the current workspace's default project shows its own
/// tickets and the ones filed before projects, never another project's.
#[gpui::test]
fn the_board_shows_the_current_projects_tickets(cx: &mut TestAppContext) {
    let b = boot("factory-project", cx);
    ada(&b);
    {
        let s = b.api.store.lock().unwrap();
        s.factory_add("site", "w", "site", "Site").unwrap();
        s.factory_add("app", "w", "app", "App").unwrap();
    }
    crate::pages::foundations::workspace::keep_current(&b.api, "w").unwrap();
    let old = file(&b, "Old", false);
    let site = b.call("ticket_create", json!({ "title": "Site header", "spec": "Do it.", "project": "site" })).unwrap()["id"].as_i64().unwrap();
    b.call("ticket_create", json!({ "title": "App login", "spec": "Do it.", "project": "app" })).unwrap();
    assert_eq!(real::project(&b).0.as_deref(), Some("site"));
    let mut ids: Vec<i64> = real::load(&b).unwrap().tickets.iter().map(|t| t.id).collect();
    ids.sort();
    assert_eq!(ids, [old, site], "only the current project's board");
}

/// 1049 slice 2: a workspace with two projects opens on its default one; picking the other re-reads the board with
/// that project and shows only its tickets, and the choice survives a reopen.
#[gpui::test]
fn the_project_pill_switches_the_board_and_is_remembered(cx: &mut TestAppContext) {
    let b = boot("factory-projects", cx);
    {
        let s = b.api.store.lock().unwrap();
        s.factory_add("site", "w", "site", "Site").unwrap();
        s.factory_add("app", "w", "app", "App").unwrap();
    }
    crate::pages::foundations::workspace::keep_current(&b.api, "w").unwrap();
    let site = b.call("ticket_create", json!({ "title": "Hero", "project": "site" })).unwrap()["id"].as_i64().unwrap();
    let app = b.call("ticket_create", json!({ "title": "Login", "project": "app" })).unwrap()["id"].as_i64().unwrap();
    let ids = |s: &super::FactoryState| s.tickets.iter().map(|t| t.id).collect::<Vec<_>>();

    let s = cx.update(state);
    assert_eq!(s.project.as_deref(), Some("site"), "opens on the default project");
    assert_eq!(s.projects, [("site".to_string(), "Site".to_string()), ("app".to_string(), "App".to_string())]);
    assert_eq!(ids(&s), [site]);

    cx.update(|cx| real::pick_project("app", cx));
    let s = cx.update(state);
    assert_eq!((s.project.as_deref(), ids(&s)), (Some("app"), vec![app]), "only the picked project's tickets");
    assert_eq!(super::data::columns(&s.tickets).iter().map(|(_, v)| v.len()).sum::<usize>(), 1, "the counts follow it");

    // A reopen (a fresh state on the same store) keeps the pick.
    cx.update(|cx| cx.remove_global::<super::FactoryState>());
    let s = cx.update(state);
    assert_eq!((s.project.as_deref(), ids(&s)), (Some("app"), vec![app]));

    // The view is kept per project: Board by default, List picked here stays with "app" only.
    assert_eq!((s.layout, s.compact), (super::Layout::Board, false), "Board is the default view");
    cx.update(|cx| super::set_view(super::Layout::List, true, cx));
    cx.update(|cx| cx.remove_global::<super::FactoryState>());
    let s = cx.update(state);
    assert_eq!((s.layout, s.compact), (super::Layout::List, true), "the view survives a reopen");
    cx.update(|cx| real::pick_project("site", cx));
    let s = cx.update(state);
    assert_eq!((s.project.as_deref(), s.layout), (Some("site"), super::Layout::Board), "another project keeps its own view");
}

/// 1049: a kept project that is no longer the workspace's (deleted, or moved to another workspace) is not opened:
/// the board opens on the workspace's default project, with no error.
#[gpui::test]
fn a_kept_project_outside_the_workspace_falls_back_to_the_default(cx: &mut TestAppContext) {
    let b = boot("factory-kept-gone", cx);
    {
        let s = b.api.store.lock().unwrap();
        s.factory_add("site", "w", "site", "Site").unwrap();
        s.factory_add("other", "v", "other", "Other").unwrap();
    }
    crate::pages::foundations::workspace::keep_current(&b.api, "v").unwrap();
    b.call("ticket_create", json!({ "title": "Elsewhere", "project": "other" })).unwrap();
    crate::pages::foundations::workspace::keep_current(&b.api, "w").unwrap();
    let site = b.call("ticket_create", json!({ "title": "Hero", "project": "site" })).unwrap()["id"].as_i64().unwrap();
    // Workspace "w" remembers "other", a project that now lives in workspace "v".
    b.api.store.lock().unwrap().set_kv("factory.project.w", "other").unwrap();

    let s = real::load(&b).expect("the board opens with no error");
    assert_eq!(s.project.as_deref(), Some("site"), "the default project, not the stale pick");
    assert_eq!(s.projects, [("site".to_string(), "Site".to_string())]);
    assert_eq!(s.tickets.iter().map(|t| t.id).collect::<Vec<_>>(), [site], "only the default project's tickets");
}

/// 1049: switching workspace reads the board again at once: the pill lists only the new workspace's projects and the
/// board shows its tickets, with no `factory://changed` needed.
#[gpui::test]
fn switching_workspace_reloads_the_board(cx: &mut TestAppContext) {
    let b = boot("factory-ws-switch", cx);
    {
        let s = b.api.store.lock().unwrap();
        s.factory_add("pa", "a", "pa", "Alpha").unwrap();
        s.factory_add("pb", "b", "pb", "Beta").unwrap();
    }
    let ta = b.call("ticket_create", json!({ "title": "In A", "project": "pa" })).unwrap()["id"].as_i64().unwrap();
    let tb = b.call("ticket_create", json!({ "title": "In B", "project": "pb" })).unwrap()["id"].as_i64().unwrap();
    let ids = |s: &super::FactoryState| s.tickets.iter().map(|t| t.id).collect::<Vec<_>>();

    cx.update(|cx| crate::pages::foundations::workspace::keep_as_current("a", cx));
    let s = cx.update(state);
    assert_eq!((s.project.as_deref(), ids(&s)), (Some("pa"), vec![ta]));

    cx.update(|cx| crate::pages::foundations::workspace::keep_as_current("b", cx));
    let s = cx.update(|cx| cx.global::<super::FactoryState>().clone());
    assert_eq!(s.projects, [("pb".to_string(), "Beta".to_string())], "the pill lists only B's projects");
    assert_eq!((s.project.as_deref(), ids(&s)), (Some("pb"), vec![tb]), "the board shows B's tickets");
}

/// 1049: workspaces with no projects keep their own view, not one shared setting.
#[gpui::test]
fn workspaces_without_projects_keep_their_own_view(cx: &mut TestAppContext) {
    let _b = boot("factory-ws-view", cx);
    cx.update(|cx| crate::pages::foundations::workspace::keep_as_current("a", cx));
    let s = cx.update(state);
    assert_eq!((s.project.as_deref(), s.layout), (None, super::Layout::Board));
    cx.update(|cx| super::set_view(super::Layout::List, false, cx));
    cx.update(|cx| crate::pages::foundations::workspace::keep_as_current("b", cx));
    assert_eq!(cx.update(|cx| cx.global::<super::FactoryState>().layout), super::Layout::Board, "B has its own view");
    cx.update(|cx| crate::pages::foundations::workspace::keep_as_current("a", cx));
    assert_eq!(cx.update(|cx| cx.global::<super::FactoryState>().layout), super::Layout::List, "A keeps List");
}

/// Plan section 13, M4, on the person's store: a card dragged onto the first in its column takes its place, the store
/// keeps the order (`ticket_order`), and a board read again from the store after the app forgot it shows the same order.
#[gpui::test]
fn a_reordered_column_is_kept_in_the_store_and_reads_back_after_a_reload(cx: &mut TestAppContext) {
    use gpui::{point, px, Modifiers, MouseButton};
    let b = boot("factory-order", cx);
    ada(&b);
    let (x, y, z) = (file(&b, "First", false), file(&b, "Second", false), file(&b, "Third", false));
    cx.update(nova_kit::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Factory, nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    let queued = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| columns(&state(cx).tickets).into_iter().find(|(c, _)| *c == Column::Queued).map(|(_, v)| v.iter().map(|t| t.id).collect::<Vec<_>>()).unwrap_or_default());
    assert_eq!(queued(vcx), [x, y, z], "filed in order");
    let at = |vcx: &mut gpui::VisualTestContext, id: i64| vcx.debug_bounds(Box::leak(format!("ticket-card-{id}").into_boxed_str())).unwrap_or_else(|| panic!("card {id} is drawn")).center();
    let (from, to) = (at(vcx, z), at(vcx, x));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(point(from.x + px(4.), from.y - px(8.)), MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(queued(vcx), [z, x, y], "Third took First's place");
    // The app forgets its board and reads it again from the store.
    vcx.update(|_, cx| {
        cx.global_mut::<super::FactoryState>().tickets.clear();
        real::reload(cx);
    });
    vcx.run_until_parked();
    assert_eq!(queued(vcx), [z, x, y], "the store kept the order");
}
