use crate::world::{App, Engine, Rng};
use nova_desk::{Desk, Left, View};
use nova_model::{AgentInfo, Kind, Listed, Mark, ModelInfo, Pick, ThingId, Work, afar::On, computer};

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
    let model = |id: &str, label: &str| ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: vec!["low".into(), "high".into()],
        usual: None,
        is: None,
    };
    host.agents = vec![AgentInfo {
        name: "claude".into(),
        label: "Claude Code".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models: vec![model("fable", "Fable"), model("opus", "Opus")],
        listed: Listed::Program,
        ..AgentInfo::default()
    }];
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
    app.desk.look_again();
    app.settle(&mut hosts, &mut rng);
    app.desk.choose_model(mine);
    app.desk.take_model(0);
    app.desk.take_effort(1);
    app.desk.use_for_new();
    app.desk.close_models();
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

fn elsewhere(name: &str) -> On {
    let host = nova_model::Host {
        id: nova_model::HostId::new(),
        name: name.into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    On { host, nick: None, away: None, lost: false }
}

/// What stands here of one that works elsewhere says where that is, in the list and among the helpers. When nobody hears
/// from there it does not look as if it works.
#[test]
fn a_helper_elsewhere_has_the_sign_of_that_computer() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let (boss, near, far) = (host.thread(space, "Boss"), host.thread(space, "Near"), host.thread(space, "Far"));
    let works = Mark::Working { work: Work::Think };
    host.change(near, |t| (t.from, t.mark) = (Some(boss), works));
    host.change(far, |t| (t.from, t.mark, t.on) = (Some(boss), works, Some(Box::new(elsewhere("Mac mini")))));
    let (mut app, mut hosts, mut rng) = (App::new(1, 1), [host], Rng(1));
    app.settle(&mut hosts, &mut rng);
    let it = app.desk.entry(far).unwrap();
    assert_eq!((it.computer, it.on, it.made, it.away), (Some("Mac mini"), "Mac mini", computer::Kind::Mini, false));
    assert_eq!(it.nick, "Mini");
    // The phone and the line under the box ask for these.
    let it = app.desk.computer_for(far).unwrap();
    assert_eq!((it.name, it.made, it.reach), ("Mac mini", computer::Kind::Mini, nova_desk::Reach::Here));
    let runs = |desk: &Desk, id| desk.numbers_of(id).into_iter().find(|it| it.key == "computers").unwrap().heard;
    assert_eq!((runs(&app.desk, far), runs(&app.desk, near)), ("Runs on Mac mini".into(), "Runs on PC".into()));
    let on = |desk: &Desk, id| desk.helpers_of(boss).into_iter().find(|it| it.thing == Some(id)).unwrap().on;
    assert_eq!(on(&app.desk, far), Some((computer::Kind::Mini, "Mac mini".into())));
    assert_eq!(on(&app.desk, near), None, "nobody has to be told of the one beside it");
    let away = |t: &mut nova_model::Thing| t.on.as_mut().unwrap().away = Some(5);
    hosts[0].change(far, away);
    app.settle(&mut hosts, &mut rng);
    let it = app.desk.entry(far).unwrap();
    assert!(it.away && it.seen == Some(5) && !matches!(it.sign, nova_desk::Sign::Works(_)), "{it:?}");
    assert_eq!(app.desk.computer_for(far).unwrap().reach, nova_desk::Reach::Away);
    let it = app.desk.helper(far).unwrap();
    let gone = it.away.unwrap();
    assert_eq!((gone.says(), gone.made, gone.seen), ("Mini is away".into(), computer::Kind::Mini, 5));
    // What one says there is refused until it is back, so nobody hears that it waits.
    assert_eq!((gone.waits, gone.tells(5 * 60_000)), (false, "Mini is away, last seen 5 min ago".into()));
    assert_eq!(Some(gone), app.desk.absent_from(far));
}

/// What it writes about lies on that computer, also when the one that has the copy is the one a person sits at.
#[test]
fn a_helper_elsewhere_is_not_here() {
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let (near, far) = (host.thread(space, "Near"), host.thread(space, "Far"));
    host.change(far, |t| t.on = Some(Box::new(elsewhere("Mac mini"))));
    let (mut app, mut hosts, mut rng) = (App::here(1, 1), [host], Rng(1));
    app.settle(&mut hosts, &mut rng);
    let desk = &app.desk;
    assert_eq!((desk.is_here(near), desk.is_far(near)), (true, false));
    assert_eq!((desk.is_here(far), desk.is_far(far)), (false, true));
}

/// The window reaches both computers. Then the session itself counts and not its copy, whichever came first and however
/// often each of them changed, and what is done with it goes to where it is.
#[test]
fn the_session_itself_counts_before_its_copy() {
    for copy_first in [true, false] {
        let mut hosts = [Engine::new("PC", 7), Engine::new("Mac mini", 8)];
        hosts.iter_mut().for_each(|it| it.calm = true);
        let (here, there) = (hosts[0].space("Shop"), hosts[1].space("Till"));
        let boss = hosts[0].thread(here, "Boss");
        let id = hosts[1].thread(there, "Itself");
        hosts[1].change(id, |t| t.from = Some(boss));
        let mut copy = hosts[1].things().into_iter().find(|it| it.id == id).unwrap();
        (copy.name, copy.workspace, copy.on) = ("Copy".into(), here, Some(Box::new(elsewhere("Mac mini"))));
        for _ in 0..30 {
            hosts[0].put(copy.clone());
        }
        let (mut app, mut rng) = (App::new(2, 1), Rng(1));
        let (first, second) = if copy_first { (0, 1) } else { (1, 0) };
        while app.step(&mut hosts, first, &mut rng) {}
        while app.step(&mut hosts, second, &mut rng) {}
        app.settle(&mut hosts, &mut rng);
        let named = |app: &App| app.desk.thing(id).map(|it| it.name.clone());
        assert_eq!(named(&app).as_deref(), Some("Itself"), "copy first: {copy_first}");
        assert_eq!(app.desk.helpers_of(boss).len(), 1);
        hosts[0].put(copy.clone());
        app.settle(&mut hosts, &mut rng);
        assert_eq!(named(&app).as_deref(), Some("Itself"));
        // The copy goes, and the session stays.
        hosts[0].delete(id);
        app.settle(&mut hosts, &mut rng);
        assert_eq!(named(&app).as_deref(), Some("Itself"));
        hosts[1].delete(id);
        app.settle(&mut hosts, &mut rng);
        assert_eq!(named(&app), None);
    }
}
