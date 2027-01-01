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
    let runs = |desk: &Desk, id| desk.numbers_of(id).into_iter().find(|it| it.key == "computers").unwrap().words;
    assert_eq!((runs(&app.desk, far), runs(&app.desk, near)), ("Mac mini".into(), "PC".into()));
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
    assert_eq!((gone.says(), gone.made, gone.seen), ("Mini is offline".into(), computer::Kind::Mini, 5));
    // What one says there is refused until it is back, so nobody hears that it waits.
    assert_eq!((gone.waits, gone.tells(5 * 60_000)), (false, "Mini is offline, last seen 5 min ago".into()));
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

/// Whose rows an engine holds says nothing about where they work: a helper that was started here can work over there, and
/// what it made lies there.
#[test]
fn where_one_works_says_whether_two_are_on_one_computer() {
    let mut hosts = [Engine::new("PC", 7), Engine::new("Mac mini", 8)];
    for (it, id) in hosts.iter_mut().zip(1..) {
        (it.calm, it.me.id) = (true, nova_model::HostId(uuid::Uuid::from_u128(id)));
    }
    let (here, there) = (hosts[0].space("Shop"), hosts[1].space("Till"));
    let (near, beside) = (hosts[0].thread(here, "Near"), hosts[0].thread(here, "Beside"));
    let (far, too) = (hosts[0].thread(here, "Far"), hosts[0].thread(here, "Far too"));
    let itself = hosts[1].thread(there, "Itself");
    let mut on = elsewhere("Mac mini");
    on.host.id = hosts[1].me.id;
    for it in [far, too] {
        hosts[0].change(it, |t| t.on = Some(Box::new(on.clone())));
    }
    let (mut app, mut rng) = (App::here(2, 1), Rng(1));
    app.settle(&mut hosts, &mut rng);
    let one = |a, b| app.desk.on_one_computer(a, b);
    for it in [far, itself] {
        assert!(!one(it, near) && !one(near, it), "there and here");
    }
    assert!(one(near, beside) && one(far, too), "each of two that work in the same place");
    assert!(one(far, itself) && one(itself, far), "also when another engine holds the row");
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

/// While it works its own line and the computer under the box say all. One line more comes only when there is something to do or
/// to know: what stands in the way, or who goes on with it.
#[test]
fn one_line_says_why_a_helper_does_not_go_on_and_who_does() {
    use nova_desk::relay::Next;
    use nova_model::{Relay, STOPPED, Thing};
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let (boss, near, far) = (host.thread(space, "Boss"), host.thread(space, "Near"), host.thread(space, "Far"));
    let works = Mark::Working { work: Work::Think };
    host.change(near, |t| (t.from, t.mark) = (Some(boss), works));
    host.change(far, |t| (t.from, t.mark, t.on) = (Some(boss), works, Some(Box::new(elsewhere("Mac mini")))));
    let (mut app, mut hosts, mut rng) = (App::new(1, 1), [host], Rng(1));
    app.settle(&mut hosts, &mut rng);
    let mut line = |hosts: &mut [Engine; 1], id: ThingId, does: &dyn Fn(&mut Thing)| {
        hosts[0].change(id, |it| does(it));
        app.settle(hosts, &mut rng);
        app.desk.stands_at(id).map(|it| (format!("{} | {}", it.head, it.says), it.next))
    };
    let far_as = |done, of, next: &str| Relay { done, of, next: next.into(), ..Relay::default() };
    assert_eq!(line(&mut hosts, boss, &|_| ()), None);
    assert_eq!(line(&mut hosts, far, &|_| ()), None, "without a list there is nothing to say");
    let four = far_as(4, 6, "Five");
    assert_eq!(line(&mut hosts, far, &|it| it.relay = four.clone()), None, "it works, and that is said already");
    assert_eq!(line(&mut hosts, near, &|it| it.relay = four.clone()), None);
    assert_eq!(
        line(&mut hosts, near, &|it| it.relay.from = Some(far)),
        None,
        "also when it goes on with that one's work"
    );

    // This one computer has no other, so the one that works here cannot go on elsewhere. That one can come here.
    let stops = |it: &mut Thing| (it.mark, it.line) = (Mark::Seen, STOPPED.into());
    assert_eq!(line(&mut hosts, near, &stops), None);
    let it = line(&mut hosts, far, &|it| it.on.as_mut().unwrap().away = Some(5));
    assert_eq!(it, Some(("Mini is offline | 4 of 6 done, next: Five".into(), Next::Elsewhere)));
    let it = line(&mut hosts, far, &|it| {
        it.on.as_mut().unwrap().away = None;
        stops(it);
    });
    assert_eq!(it, Some(("Stopped | 4 of 6 done, next: Five".into(), Next::Elsewhere)));
    let it = line(&mut hosts, far, &|it| it.relay = Relay::default());
    assert_eq!(it, Some(("Stopped | It left no task list, so the next helper checks first".into(), Next::Elsewhere)));
    assert_eq!(line(&mut hosts, far, &|it| it.settled = true).unwrap().1, Next::Elsewhere);
    assert_eq!(line(&mut hosts, far, &|it| (it.settled_at, it.without) = (Some(5), true)), None, "it was set aside");

    let it = line(&mut hosts, far, &|it| it.relay.to = Some(near));
    assert_eq!(it, Some(("Continuing on PC | Near, 4 of 6 done, next: Five".into(), Next::Leads(Some(near)))));
    let it = line(&mut hosts, far, &|it| it.relay.to = Some(ThingId::new()));
    assert_eq!(it, Some(("Continuing on another computer | ".into(), Next::Leads(None))));
    let it = line(&mut hosts, far, &|it| {
        it.relay = Relay::default();
        (it.settled, it.mark, it.line) = (false, Mark::Fresh, "All is there".into());
    });
    assert_eq!(it, None, "it is done");
}

/// The computer of a session is away: one line over its box says who, and what that means. Once it is back nothing is said. The
/// computer that the person sits at is never away, and only its engine can be gone (decided 67).
#[test]
fn one_line_says_that_the_computer_of_a_session_is_away() {
    use nova_desk::relay::Gone;
    use nova_model::Down;
    let mut hosts = [Engine::new("PC", 7), Engine::new("Mac mini", 8)];
    hosts.iter_mut().for_each(|it| it.calm = true);
    let spaces = [hosts[0].space("Shop"), hosts[1].space("Till")];
    let [here, there] = [0, 1].map(|at| hosts[at].thread(spaces[at], "Letter"));
    let (mut app, mut rng) = (App::here(2, 1), Rng(1));
    app.settle(&mut hosts, &mut rng);
    let line = |app: &App, id| app.desk.stands_at(id).map(|it| (it.head, it.says, it.made, it.gone));
    assert_eq!([here, there].map(|id| line(&app, id)), [None, None]);
    let goes = |app: &mut App, at: usize, words: &str| {
        let road = app.road(at);
        app.desk.hear(&road, Down::Bye { words: words.into() });
    };
    [0, 1].map(|at| goes(&mut app, at, nova_model::AWAY));
    let mini = Some(computer::Kind::Mini);
    // By the short name that it has in the list.
    let gone = Some(Gone::Away);
    let away = Some(("Mini is offline".into(), "Messages send when it's back online".into(), mini, gone));
    assert_eq!((line(&app, here), line(&app, there)), (None, away));
    // One that answers and lets nobody in said why, and that counts more.
    goes(&mut app, 1, "It is not open to you.");
    assert_eq!(line(&app, there).unwrap().1, "It is not open to you");
}

/// The window reaches both computers, so it shows the session where it works. How far it is, that its computer is away and
/// who goes on with it knows the computer of whoever sent it, and the press goes there.
#[test]
fn what_its_sender_knows_of_it_counts_beside_the_session_itself() {
    use nova_desk::relay::Next;
    use nova_model::Relay;
    let mut hosts = [Engine::new("PC", 7), Engine::new("Mac mini", 8)];
    hosts.iter_mut().for_each(|it| it.calm = true);
    let (here, there) = (hosts[0].space("Shop"), hosts[1].space("Till"));
    let (boss, next) = (hosts[0].thread(here, "Boss"), hosts[0].thread(here, "Second"));
    hosts[0].change(next, |t| t.from = Some(boss));
    let id = hosts[1].thread(there, "First");
    let works = Mark::Working { work: Work::Think };
    hosts[1].change(id, |t| (t.from, t.mark) = (Some(boss), works));
    let mut copy = hosts[1].things().into_iter().find(|it| it.id == id).unwrap();
    (copy.name, copy.workspace, copy.on) = ("Copy".into(), here, Some(Box::new(elsewhere("Mac mini"))));
    copy.relay = Relay { done: 4, of: 6, next: "Five".into(), ..Relay::default() };
    hosts[0].put(copy.clone());
    let (mut app, mut rng) = (App::new(2, 1), Rng(1));
    app.settle(&mut hosts, &mut rng);
    let line = |app: &App| app.desk.stands_at(id).map(|it| (it.head, it.says, it.next));
    let far = "4 of 6 done, next: Five".to_owned();
    assert_eq!(line(&app), None, "it works");
    assert_eq!(app.desk.thing(id).unwrap().name, "First");

    copy.on.as_mut().unwrap().away = Some(5);
    hosts[0].put(copy.clone());
    app.settle(&mut hosts, &mut rng);
    assert_eq!(line(&app), Some(("Mac mini is offline".into(), far, Next::Elsewhere)));
    let can = |app: &App| app.desk.helpers_of(boss).iter().any(|it| it.thing == Some(id) && it.elsewhere.is_some());
    assert!(can(&app));
    // The line to the computer of its session is made anew: the press stays where it is, and nobody calls that one away.
    let home = app.road(0);
    app.desk.hear(&home, nova_model::Down::Bye { words: nova_model::COMING.into() });
    assert!(can(&app));
    assert_eq!(line(&app).unwrap().2, Next::Elsewhere);
    assert!(app.desk.places_for(id).iter().all(|it| it.why.is_none()), "{:?}", app.desk.places_for(id));
    // The new line is there. Nothing comes over the old one any more.
    app.link_anew(&mut hosts, 0);
    app.settle(&mut hosts, &mut rng);

    copy.relay.to = Some(next);
    copy.settled = true;
    hosts[0].put(copy.clone());
    app.settle(&mut hosts, &mut rng);
    assert_eq!(line(&app).unwrap().2, Next::Leads(Some(next)));
    // What still comes from there changes nothing any more.
    hosts[1].change(id, |t| t.name = "Late".into());
    app.settle(&mut hosts, &mut rng);
    assert_eq!(app.desk.thing(id).unwrap().name, "Copy");
    assert_eq!(app.desk.helpers_of(boss).len(), 2);
}

/// It wants a window of the computer on which it works. A yes to that is given there: here stand one line and the way there,
/// and nothing here gives one, neither the box nor the Inbox. At its own computer it is asked as ever.
#[test]
fn a_yes_that_is_given_at_another_computer_has_no_button_here() {
    use nova_desk::{Need, relay::Next};
    use nova_model::{Answer, Ask, AskId, AskKind, AskState, Body, Choice, ItemId, Wants};
    let mut hosts = [Engine::new("PC", 7), Engine::new("Mac mini", 8)];
    hosts.iter_mut().for_each(|it| it.calm = true);
    let (here, there) = (hosts[0].space("Shop"), hosts[1].space("Till"));
    let boss = hosts[0].thread(here, "Boss");
    let id = hosts[1].thread(there, "Clerk");
    hosts[1].change(id, |t| (t.from, t.mark) = (Some(boss), Mark::Asks));
    let mut copy = hosts[1].things().into_iter().find(|it| it.id == id).unwrap();
    (copy.workspace, copy.on) = (here, Some(Box::new(elsewhere("Mac mini"))));
    hosts[0].put(copy.clone());
    let options = ["Lend it", "Do not lend it"].map(|it| Choice { label: it.into(), note: String::new() }).to_vec();
    let ask = AskId(hosts[1].id());
    let asked = Ask {
        id: ask,
        kind: AskKind::Choice { options, many: false, free: false },
        text: "Let this agent use the window \"Invoices\"?".into(),
        why: "The numbers are only there.".into(),
        window: Some("Invoices".into()),
        needs: None,
        would: None,
        helper: None,
        wants: Wants::Leave,
        state: AskState::Open,
    };
    let mut item = hosts[1].item(id, None, Body::Ask(asked.clone()));
    item.id = ItemId(ask.0);
    hosts[1].write(vec![], vec![item]);
    let (mut app, mut rng) = (App::new(2, 1), Rng(1));
    app.settle(&mut hosts, &mut rng);
    app.desk.go(View::Thing(id));
    app.settle(&mut hosts, &mut rng);
    let line = |app: &App| app.desk.stands_at(id).map(|it| (it.head, it.says, it.next));
    let waits = (
        "Waiting for your approval on Mac mini".to_owned(),
        "Let this agent use the window \"Invoices\"?".to_owned(),
        Next::Waits,
    );
    assert_eq!(line(&app), Some(waits.clone()));
    assert!(app.desk.questions(id).is_empty());
    // Another one of the same session asks what is answered here. It does not stand behind the first one.
    let near = hosts[0].thread(here, "Near");
    hosts[0].change(near, |t| (t.from, t.mark) = (Some(boss), Mark::Asks));
    let mut item = hosts[0].item(near, None, Body::Ask(Ask { window: None, ..asked }));
    item.at += 1_000;
    hosts[0].write(vec![], vec![item]);
    app.desk.go(View::Thing(boss));
    app.settle(&mut hosts, &mut rng);
    assert_eq!(app.desk.who_asks(boss), near);
    app.desk.go(View::Thing(id));
    app.settle(&mut hosts, &mut rng);
    app.desk.answer(id, ask, Answer::Picked(vec![0]));
    app.settle(&mut hosts, &mut rng);
    assert_eq!(line(&app), Some(waits.clone()), "nothing was answered");
    assert!(app.desk.needs().contains(&Need::Asks(id)), "but the person hears of it");
    let card = app.desk.card(Need::Asks(id), None).unwrap();
    assert_eq!((&*card.title, &*card.reason), (&*waits.1, "Waiting for your approval on Mac mini."));
    assert!(card.answers.is_empty() && card.own.is_none() && card.opens.is_some(), "{card:?}");

    copy.on.as_mut().unwrap().away = Some(5);
    hosts[0].put(copy.clone());
    app.settle(&mut hosts, &mut rng);
    assert_eq!(line(&app).unwrap().0, "Mac mini is offline");
    copy.on.as_mut().unwrap().away = None;
    hosts[0].put(copy);
    app.settle(&mut hosts, &mut rng);
    assert_eq!(line(&app), Some(waits));
}

/// The line to its computer was being made anew. Two hours later an agent began that nobody waited for any more, and until
/// then the press was gone.
#[test]
fn a_start_that_no_line_came_for_in_half_a_minute_goes_nowhere_and_says_so() {
    use nova_desk::{Reach, words};
    use nova_model::{Act, Down, HostId, Lacks, Place, Up};
    // "Start now", "Start on Desk" and "Go on at Desk", and whether it had left as the line broke.
    for (how, left) in (0..3).flat_map(|how| [(how, false), (how, true)]) {
        let mut host = Engine::new("PC", 7);
        host.calm = true;
        let space = host.space("Shop");
        let (boss, id) = (host.thread(space, "Boss"), host.thread(space, "Part"));
        let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        host.change(id, |t| {
            (t.from, t.kind) = (Some(boss), kind.clone());
            if how < 2 {
                (t.waits, t.lacks, t.line) = (true, Some(Lacks::Memory), "Waiting for free memory".into());
                t.mark = Mark::Working { work: Work::Think };
            } else {
                (t.mark, t.line) = (Mark::Seen, nova_model::STOPPED.into());
            }
        });
        let desk = HostId::new();
        host.places = vec![Place::new(desk, "Desk", None)];
        let (mut app, mut hosts, mut rng) = (App::new(2, 1), [host, Engine::new("Desk", 8)], Rng(1));
        app.settle(&mut hosts, &mut rng);
        app.desk.go(View::Thing(boss));
        app.settle(&mut hosts, &mut rng);
        let can = |app: &App| match how {
            0 => app.desk.helper(id).unwrap().starts.is_some(),
            1 => app.desk.helper(id).unwrap().elsewhere.is_some(),
            _ => app.desk.can_go_on(id),
        };
        assert!(can(&app), "{how}: the press is there");
        let presses = |app: &mut App| if how == 0 { app.desk.start_now(id) } else { app.desk.go_on_at(id, desk) };
        let road = app.road(0);
        let starts = |up: &Up| matches!(up, Up::Do(it) if matches!(it.act, Act::StartNow { .. } | Act::GoOn { .. }));
        let sent = |app: &App| app.ups.iter().filter(|up| starts(up)).count();
        if !left {
            app.link_anew(&mut hosts, 0);
            app.act(&mut hosts);
            assert_eq!(app.desk.computers()[0].reach, Reach::Coming);
        }
        app.notes.clear();
        let pressed = app.now;
        presses(&mut app);
        app.act(&mut hosts);
        assert_eq!((sent(&app), app.notes.len()), (usize::from(left), 0), "{how}, it left: {left}");
        if left {
            app.desk.hear(&road, Down::Bye { words: nova_model::COMING.into() });
            app.act(&mut hosts);
        }
        assert!(app.desk.due().is_some_and(|at| at <= pressed + 30_000), "{how}: the window sleeps through it");
        app.now = pressed + 29_999;
        app.act(&mut hosts);
        assert_eq!(app.notes, Vec::<String>::new(), "{how}: too early");
        app.now = pressed + 30_000;
        app.act(&mut hosts);
        // One that left can have arrived.
        let says = match (left, how) {
            (false, _) => words::no_start(words::COMPUTER_SILENT),
            (true, 2) => "No response: resumed Part".into(),
            (true, _) => "No response: started Part now".into(),
        };
        assert_eq!(app.notes, [says], "{how}, it left: {left}");
        // Only its computer knows where else there is room, so that press is there again as soon as this one is back.
        assert_eq!(can(&app), how != 1, "{how}: the press is there again");
        if !left {
            app.now += 2 * 60 * 60_000;
            app.settle(&mut hosts, &mut rng);
            assert_eq!(sent(&app), 0, "{how}: an agent begins that nobody waits for any more");
            assert!(can(&app), "{how}: it can still be pressed");
            presses(&mut app);
            app.settle(&mut hosts, &mut rng);
            assert_eq!(sent(&app), 1, "{how}: pressed again it goes out");
        }
    }
}

/// A person starts one that waits for room at once, and is told before what that means when memory is short. Where another
/// computer has room it can begin there. Nothing is offered that would be refused.
#[test]
fn one_that_waits_for_room_starts_now_or_where_there_is_room() {
    use nova_model::{AtLimit, HostId, Lacks, Place};
    let mut host = Engine::new("PC", 7);
    host.calm = true;
    let space = host.space("Shop");
    let boss = host.thread(space, "Boss");
    let all: Vec<_> = (0..30).map(|n| host.thread(space, &format!("Part {n}"))).collect();
    let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
    for id in &all {
        host.change(*id, |t| {
            (t.from, t.mark, t.kind) = (Some(boss), Mark::Working { work: Work::Think }, kind.clone());
            (t.waits, t.lacks, t.line) = (true, Some(Lacks::Memory), "Waiting for free memory".into());
        });
    }
    let (id, desk, studio) = (all[0], HostId::new(), HostId::new());
    let place = |host, name: &str, why: Option<&str>| Place::new(host, name, why.map(Into::into));
    let (mut app, mut hosts, mut rng) = (App::new(2, 1), [host, Engine::new("Desk", 8)], Rng(1));
    app.settle(&mut hosts, &mut rng);
    app.desk.go(View::Thing(boss));
    app.settle(&mut hosts, &mut rng);
    let one = |app: &App| app.desk.helper(id).map(|it| (it.starts, it.elsewhere)).unwrap();
    assert_eq!(one(&app), (Some("Other apps may slow down"), None), "nobody said yet where there is room");
    assert_eq!(app.desk.stands_at(id), None, "its own line says all");
    assert_eq!(hosts[0].asked_places, 1, "it is the same answer for all thirty");

    // The other one has room a while later, and nothing here tells of that.
    let later = |app: &mut App, hosts: &mut [Engine; 2], places: Vec<Place>| {
        hosts[0].places = places;
        app.now += 16_000;
        app.settle(hosts, &mut Rng(2));
    };
    later(&mut app, &mut hosts, vec![place(desk, "Desk", None)]);
    assert_eq!(hosts[0].asked_places, 2);
    assert_eq!(one(&app).1, Some(("Start on Desk".into(), Some(desk))));
    let all_have =
        |all: Vec<nova_desk::Helper>| all.iter().filter(|it| it.starts.is_some() && it.elsewhere.is_some()).count();
    assert_eq!(all_have(app.desk.helpers_of(boss)), 30, "every one of them");
    later(&mut app, &mut hosts, vec![place(desk, "Desk", None), place(studio, "Studio", Some("busy too"))]);
    assert_eq!(one(&app).1, Some(("Start on Desk".into(), Some(desk))), "there is only one with room");
    later(&mut app, &mut hosts, vec![place(desk, "Desk", None), place(studio, "Studio", None)]);
    assert_eq!(one(&app).1, Some(("Start on another computer".into(), None)));
    later(&mut app, &mut hosts, vec![place(desk, "Desk", Some("busy too"))]);
    assert_eq!(one(&app).1, None);
    later(&mut app, &mut hosts, vec![place(desk, "Desk", None)]);

    app.desk.start_now(id);
    app.desk.start_now(id);
    app.desk.go_on_at(all[1], desk);
    app.desk.go_on_at(all[1], desk);
    assert_eq!(one(&app), (None, None), "it was pressed");
    app.settle(&mut hosts, &mut rng);
    assert_eq!(hosts[0].starts, [(id, None), (all[1], Some(desk))]);

    for (how, starts) in [
        ("the processor", Some("")),
        ("nobody knows what", Some("")),
        ("an older Nova", None),
        ("its plan", None),
        ("it began", None),
    ] {
        hosts[0].change(id, |it| match how {
            "the processor" => it.lacks = Some(Lacks::Processor),
            "nobody knows what" => it.lacks = Some(Lacks::Room),
            "an older Nova" => it.lacks = None,
            "its plan" => (it.lacks, it.limit) = (None, Some(AtLimit { until: Some(9_000_000) })),
            _ => (it.waits, it.limit) = (false, None),
        });
        app.settle(&mut hosts, &mut rng);
        assert_eq!(one(&app).0, starts, "{how}");
        assert_eq!(one(&app).1.is_some(), starts.is_some(), "{how}");
    }
    // Nobody waits in sight, so nobody asks.
    for id in &all {
        hosts[0].change(*id, |it| (it.waits, it.lacks) = (false, None));
    }
    app.settle(&mut hosts, &mut rng);
    let asked = hosts[0].asked_places;
    later(&mut app, &mut hosts, vec![]);
    assert_eq!(hosts[0].asked_places, asked);
}
