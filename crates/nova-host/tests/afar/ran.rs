//! Where and as what a helper on another computer ran: its engine there writes it down, and it is the same on both.

use super::{people::guest, *};
use nova_desk::{Desk, HERE};
use nova_model::{RoutineId, routines::DoRoutine};

/// A window that got all that this one heard, at the computer itself.
fn window(seat: &Seat) -> Desk {
    let mut desk = Desk::open([], 0, [0; 16]);
    desk.link(HERE);
    seat.heard.iter().for_each(|down| desk.hear(HERE, down.clone()));
    desk
}

fn started_as(it: &Thing) -> Vec<Option<&str>> {
    it.ran.iter().map(|it| it.pick.model.as_deref()).collect()
}

/// It begins there, gets another model there, and both engines are started anew. Both windows say the same of it all the time.
#[tokio::test]
async fn both_computers_say_the_same_of_where_a_helper_ran_and_as_what() {
    let (mut it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    let first = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await.ran;
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(&*first[0].host.name, "Desk", "the engine that ran it wrote it down");
    // This model begins only when it finds that file.
    std::fs::write(it.folders[1].path().join("go"), "").unwrap();
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "words": "say Two", "model": "slow"}))).await;
    let done = |it: &Thing| !it.busy() && it.line == "Two";
    let here = until_row(&mut near, id, "it goes on", done).await;
    let there = until_row(&mut far, id, "it went on there", done).await;
    assert_eq!((started_as(&here).last(), &here.ran), (Some(&Some("slow")), &there.ran));
    assert_eq!(here.ran.len(), 2, "{:?}", here.ran);
    assert_eq!(here.ran[0], first[0], "what was stays");

    for again in [false, true] {
        if again {
            it.ends(0);
            it.ends(1);
            it.starts(1);
            it.starts(0);
            (near, far) = (it.seat(0).await, it.seat(1).await);
            until_row(&mut near, id, "its row again", done).await;
            until_row(&mut far, id, "its row there again", done).await;
        }
        let (near, far) = (window(&near), window(&far));
        let says = |desk: &Desk| (desk.where_it_ran(id), desk.ran_as(id));
        assert_eq!(says(&near), says(&far), "again: {again}");
        assert_eq!(says(&near).0.unwrap().says, "Desk");
        assert!(says(&near).1.unwrap().contains(", then "));
        assert_eq!(near.all_ran_on(it.boss), None, "its boss runs on the other one");
    }
}

/// It only watches work somewhere else, and whoever started it said where. Both computers say that, and an agent that looks
/// for it reads it. A guest does not.
#[tokio::test]
async fn both_computers_say_what_a_helper_follows_and_a_guest_hears_nothing_of_it() {
    let (it, mut near, mut far) = Two::new().await;
    let start = json!({"name": "Watch", "words": "say One", "computer": "desk", "follows": " The\nbuild "});
    asks(&mut near, it.boss, &tool("start", start)).await;
    let id = helper(&mut near, it.boss, "Watch").await.id;
    let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let there = until_row(&mut far, id, "there too", |it| !it.busy() && !it.ran.is_empty()).await;
    for row in [&row, &there] {
        assert_eq!((row.follows.as_deref(), &*row.ran[0].host.name), (Some("The build"), "Desk"));
    }
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("find", json!({"words": "Watch"}))).await;
    until(&mut near, "what it follows", |s| answers(s).contains("| follows The build")).await;
    let mut ada = guest(&it, &mut near, id).await;
    ada.until_said("One").await;
    until_row(&mut ada, id, "its row", |it| !it.busy()).await;
    assert!(!ada.all().contains("\"follows\""));
}

/// The person takes that computer away. The helper is found all the same, by the name that the computer had, and no word leads
/// there any more.
#[tokio::test]
async fn an_agent_finds_one_that_ran_where_nobody_gets_any_more() {
    let (it, mut near, _far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    it.wire.paired.store(false, SeqCst);
    until_row(&mut near, id, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("find", json!({"words": "Count"}))).await;
    until(&mut near, "both say it", |s| {
        let said = answers(s);
        let how = said.split("\n\n").find(|it| it.starts_with("How ")).unwrap_or_default();
        said.contains("| on Desk, which is not paired any more")
            && how.contains(" on Desk (")
            && how.contains("), not paired any more")
    })
    .await;
}

/// Who is in that session as a guest hears of no computer, no folder and no model of before, on neither of them.
#[tokio::test]
async fn a_guest_hears_nothing_of_where_a_helper_elsewhere_ran() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    let row = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    until_row(&mut far, id, "there too", |it| !it.busy()).await;
    assert_eq!(row.ran.len(), 1, "the owner has it");
    let mut ada = guest(&it, &mut near, id).await;
    ada.until_said("One").await;
    asks(&mut near, it.boss, &tool("say", json!({"to": "Count", "words": "say Two"}))).await;
    ada.until_said("Two").await;
    until_row(&mut ada, id, "the end", |it| !it.busy()).await;
    let wire = ada.all();
    for hidden in ["\"ran\"", "\"on\":{", &row.ran[0].host.id.to_string(), &row.ran[0].folder] {
        assert!(!wire.contains(hidden), "{hidden} in {wire}");
    }
}

/// What a run of a routine starts works on the computer where the run does. A step of a plan that it wrote says so too.
#[tokio::test]
async fn a_helper_of_a_run_works_where_the_run_does() {
    let (it, mut near, far) = Two::new().await;
    let id = RoutineId::new();
    let text = format!("Every day: {}\nsay Over", starts("There", "say One"));
    near.does(Act::Routine(DoRoutine::Put { id, text, project: Some(it.space), name: None })).await;
    near.does(Act::Routine(DoRoutine::Now { id })).await;
    let run = |s: &Seat| rows(s).into_values().find(|it| it.routine == Some(id) && !it.busy());
    until(&mut near, "the run is over", |s| run(s).is_some_and(|it| it.line == "Over")).await;
    let run = run(&near).unwrap().id;
    let says = "Helpers of a routine work only on the computer where it runs.";
    assert!(it.told(0).contains(says), "{}", it.told(0));
    let steps = json!([{"words": "say Counting", "helper": true, "computer": "Desk"}]);
    asks(&mut near, run, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "its plan", |s| plan(s).is_some()).await;
    until_row(&mut near, run, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    until(&mut near, "it stopped", |s| matches!(plan(s).unwrap().steps[0].state, plans::State::Stopped(_))).await;
    assert_eq!(plan(&near).unwrap().steps[0].state, plans::State::Stopped(says.into()));
    assert!(helpers(&near, run).is_empty() && !rows(&far).values().any(|it| it.name == "There"));
}

/// The window takes the row of the computer where it works, so that one says the batch too. A guest hears of none.
#[tokio::test]
async fn both_computers_say_the_batch_of_a_helper_and_a_guest_does_not() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    let here = until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let there = until_row(&mut far, id, "there too", |it| !it.busy() && !it.ran.is_empty()).await;
    assert!(here.batch.is_some());
    assert_eq!(here.batch, there.batch);
    let batches = |seat: &Seat| format!("{:?}", seat.heard).matches("Batch(Batch {").count();
    assert_eq!((batches(&near), batches(&far)), (1, 0), "its words stay where they were said");
    let mut ada = guest(&it, &mut near, id).await;
    ada.until_said("One").await;
    until_row(&mut ada, id, "its row", |it| !it.busy()).await;
    assert!(!ada.all().contains("batch"));
}

/// One press for one here and one there. That computer is away, so it is stopped there as soon as it is back.
#[tokio::test]
async fn one_press_stops_a_batch_over_two_computers_also_when_one_is_away() {
    let (it, mut near, mut far) = Two::new().await;
    let here = tool("start", json!({"name": "Here", "words": "wait"}));
    asks(&mut near, it.boss, &format!("{here}\n{}", starts("There", "wait"))).await;
    let here = helper(&mut near, it.boss, "Here").await;
    let there = helper(&mut near, it.boss, "There").await.id;
    let works = |it: &Thing| it.busy() && !it.waits;
    until_row(&mut far, there, "it works there", works).await;
    until_row(&mut near, here.id, "it works here", works).await;
    let batch = here.batch.unwrap();
    it.wire.cut();
    until_row(&mut near, there, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    let act = |does| Act::Batch { batch, things: vec![here.id, there], does, at: None, tasks: vec![], with: vec![] };
    near.does(act(DoBatch::Stop)).await;
    until_row(&mut near, here.id, "it stopped here", |it| !it.busy()).await;
    until_row(&mut near, there, "it will there", |it| it.line.starts_with("Stops as soon as")).await;
    it.wire.mend();
    until_row(&mut far, there, "it stopped there", |it| !it.busy()).await;
    until_row(&mut near, there, "and that is known here", |it| !it.busy()).await;
    near.does(act(DoBatch::PutAway)).await;
    until_row(&mut far, there, "it is away there too", |it| it.settled).await;
    near.does(act(DoBatch::BringBack)).await;
    until_row(&mut far, there, "and back", |it| !it.settled).await;
}

/// One press, and from then on it is so here. The other computer says that it did it a moment before its row comes anew, and in
/// that moment the helper was back in the list, or new again.
#[tokio::test]
async fn what_was_pressed_here_is_not_undone_for_a_moment_as_the_other_computer_does_it() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    // One that is done is new, so the first press that changes something is that it was read.
    let all: [(Act, fn(&Thing) -> bool); 4] = [
        (Act::Seen { id }, |it| it.mark == Mark::Seen),
        (Act::Unseen { id }, |it| it.mark == Mark::Fresh),
        (Act::Settle { id, settled: true, at: None }, |it| it.settled),
        (Act::Settle { id, settled: false, at: None }, |it| !it.settled),
    ];
    let mut undone = vec![];
    for (act, is) in all {
        let had = near.heard.len();
        near.does(act.clone()).await;
        until_row(&mut far, id, "it is so there", is).await;
        // That it is done comes here now, and its row after that. The answer to the last press comes behind both.
        tokio::time::sleep(Duration::from_millis(500)).await;
        near.does(Act::Seen { id: it.boss }).await;
        let rows =
            near.heard[had..].iter().filter_map(|it| if let Down::Rows { rows, .. } = it { Some(rows) } else { None });
        let said = rows.flatten().filter_map(|it| if let Row::Thing(it) = it { Some(it) } else { None });
        let said: Vec<_> = said.filter(|it| it.id == id).map(is).skip_while(|it| !it).collect();
        assert!(!said.is_empty(), "{act:?} is not so here");
        undone.extend(said.contains(&false).then(|| format!("{act:?}: {said:?}")));
    }
    assert_eq!(undone, Vec::<String>::new());
}

/// Found by a reader. That a press was done there is lost with the line, and before that is back somebody pressed there too. It
/// goes there once more and does nothing, so here it stands as it stands there.
#[tokio::test]
async fn a_press_that_goes_there_twice_undoes_nothing_that_came_after_it() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, &starts("Count", "say One")).await;
    let id = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, id, "it is done", |it| !it.busy() && it.line == "One").await;
    let settle = |settled| Act::Settle { id, settled, at: None };
    // Each says what it makes of the row and not what the row is no longer: a row of before is that too.
    type Is = fn(&Thing) -> bool;
    let both: [(Act, Is, Act, Is); 2] = [
        (Act::Seen { id }, |it| it.mark == Mark::Seen, Act::Unseen { id }, |it| it.mark == Mark::Fresh),
        (settle(true), |it| it.settled, settle(false), |it| !it.settled),
    ];
    for (here, is_here, there, is_there) in both {
        it.wire.no_done.store(true, SeqCst);
        near.does(here).await;
        until_row(&mut near, id, "it is so here", is_here).await;
        until_row(&mut far, id, "it is done there", is_here).await;
        it.wire.cut();
        it.wire.no_done.store(false, SeqCst);
        far.does(there.clone()).await;
        it.wire.mend();
        until_row(&mut near, id, &format!("it is here as it is there: {there:?}"), is_there).await;
    }
}
