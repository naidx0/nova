use crate::world::{App, Engine, Rng};
use nova_desk::{Desk, Left, View};
use nova_model::{Kind, Mark, Pick, ThingId, Work};

/// Checking the visible rows must not scan unrelated sessions for a possible question each time.
#[test]
#[ignore = "scaling measurement"]
fn looking_for_helper_questions_costs_only_the_rows_in_view() {
    let time = |count| {
        let mut host = Engine::new("PC", 7);
        host.calm = true;
        let space = host.space("Shop");
        let nova = host.make_nova();
        let helper = host.thread(space, "Check the order");
        host.change(helper, |t| (t.from, t.mark) = (Some(nova), Mark::Asks));
        let items: Vec<_> = (0..count).map(|_| host.thread(space, "At rest")).collect();
        let mut app = App::new(1, 1);
        app.settle(&mut [host], &mut Rng(1));
        let desk = &app.desk;
        assert!(desk.waits_for(nova).is_some() && desk.waits_for(helper).is_some());
        assert!(items.iter().all(|&id| desk.thing(id).is_some()));
        let mut samples = [0u128; 11];
        for sample in &mut samples {
            let start = std::time::Instant::now();
            for &id in &items[..64] {
                assert!(std::hint::black_box(desk.waits_for(id)).is_none());
            }
            *sample = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        println!("{count} other sessions, 64 lookups, median {} ns", samples[5]);
        samples[5]
    };
    let small = time(128);
    let large = time(2048);
    assert!(large < small * 4, "128 sessions {small} ns, 2048 sessions {large} ns");
}

fn listed(desk: &Desk, id: ThingId) -> bool {
    desk.left().iter().any(|line| matches!(line, Left::One(it) | Left::In(it) if *it == id))
}

#[test]
fn a_thread_started_as_novas_helper_stays_with_nova_even_when_opened_beside_it() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let nova = host.make_nova();
    let helper = host.thread(space, "Check the order");
    host.change(helper, |t| (t.from, t.mark) = (Some(nova), Mark::Asks));
    let mut app = App::new(1, 1);
    let mut hosts = [host];
    let mut rng = Rng(1);
    app.settle(&mut hosts, &mut rng);
    assert!(!listed(&app.desk, helper));
    assert!(app.desk.waits(nova));
    assert_eq!(app.desk.helpers_of(nova)[0].thing, Some(helper));

    app.desk.go(View::Thing(nova));
    app.desk.look_beside(nova, helper);
    app.settle(&mut hosts, &mut rng);
    assert_eq!(app.desk.front(), View::Thing(helper));
    assert!(app.desk.tab().is_some_and(|tab| tab.views().contains(&View::Thing(nova))));
    assert!(!listed(&app.desk, helper));
}

#[test]
fn independent_threads_and_pinned_nova_workers_keep_their_lines() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let nova = host.make_nova();
    let alone = host.thread(space, "Check the order");
    let pinned = host.thread(space, "Track the delivery");
    host.change(pinned, |t| (t.from, t.pinned) = (Some(nova), true));
    let mut app = App::new(1, 1);
    app.settle(&mut [host], &mut Rng(1));
    assert!(listed(&app.desk, alone));
    assert!(listed(&app.desk, pinned));
}

fn of(agent: &str, model: &str, effort: Option<&str>) -> Pick {
    Pick { agent: agent.into(), model: Some(model.into()), effort: effort.map(Into::into) }
}

/// Its session gave it another model. Who is at work stands there until its turn ends, and the choice of the person for new
/// chats is theirs alone.
#[test]
fn the_line_of_a_helper_names_the_model_it_works_with_and_a_switch_leaves_the_choice_for_new_chats() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let nova = host.make_nova();
    let (mine, helper) = (host.thread(space, "Mine"), host.thread(space, "Check the order"));
    host.change(helper, |t| {
        (t.from, t.mark) = (Some(nova), Mark::Working { work: Work::Think });
        t.kind = Kind::Thread { pick: Some(of("claude", "opus", Some("low"))) };
        t.at_it = Some(of("claude", "opus", Some("low")));
        t.answers = Some(of("claude", "opus", None));
    });
    let mut app = App::new(1, 1);
    let mut hosts = [host];
    let mut rng = Rng(1);
    app.settle(&mut hosts, &mut rng);
    app.desk.pick(mine, of("claude", "fable", Some("high")));
    let fresh = |desk: &Desk| desk.pick_of(ThingId::new());
    let chosen = fresh(&app.desk);
    assert_eq!(chosen, Some(of("claude", "fable", Some("high"))));
    let by = |app: &App| app.desk.helpers_of(nova)[0].by.clone();
    assert_eq!(by(&app), "Opus Low");
    hosts[0].change(helper, |t| t.kind = Kind::Thread { pick: Some(of("codex", "sol", Some("high"))) });
    app.settle(&mut hosts, &mut rng);
    assert_eq!(by(&app), "Opus Low", "it is still at it");
    hosts[0].change(helper, |t| (t.at_it, t.mark) = (None, Mark::Fresh));
    app.settle(&mut hosts, &mut rng);
    assert_eq!(by(&app), "Sol High", "from now on this one answers");
    assert_eq!(fresh(&app.desk), chosen);
}
