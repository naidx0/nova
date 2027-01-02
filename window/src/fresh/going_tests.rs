use nova_desk::View;
use nova_model::{Down, Job, JobId, JobKind, JobState, Port, Running, ThingId, Weight};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use super::going;
use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, alt: false, shift: false, alt_right: false };

/// All that the person can choose, by what each is kept as.
const LOOKS: [&str; 4] = ["night", "ultra", "dusk", "black"];

fn fresh(s: &mut Screen) -> ThingId {
    s.key(Key::Char('t'), CTRL);
    s.run(200.0);
    s.window.nova.here().unwrap()
}

/// A session with this name, once it does what its words say.
fn begins(s: &mut Screen, name: &str, does: &str) -> ThingId {
    fresh(s);
    s.say(&format!("called {name}\n{does}"));
    let id = s.window.nova.here().unwrap();
    let asks = does.starts_with("choose");
    s.until(name, |s| {
        let d = &s.window.nova.desk;
        d.thing(id).is_some_and(|it| it.name == name)
            && if asks { d.waits_for(id).is_some() } else { d.running().contains(&id) }
    });
    id
}

fn job(n: u128, thing: ThingId, words: &str, port: Option<(u16, &str)>) -> Job {
    Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing,
        kind: if port.is_some() { JobKind::Server } else { JobKind::Command },
        words: words.into(),
        folder: "/home/shop".into(),
        call: None,
        terminal: None,
        ports: port.map(|(port, page)| Port { port, page: Some(page.into()) }).into_iter().collect(),
        since: crate::nova::now() - 180_000 * n as i64,
        state: JobState::Runs,
        settled: false,
        idle: None,
    }
}

fn runs(name: &str, port: Option<(u16, &str)>, terminal: Option<u128>) -> Running {
    Running {
        name: name.into(),
        port: port.map(|(port, page)| Port { port, page: Some(page.into()) }),
        since: crate::nova::now() - 720_000,
        terminal: terminal.map(|it| ThingId(uuid::Uuid::from_u128(it))),
        mega: 0,
    }
}

fn hears(s: &mut Screen, jobs: Vec<Job>, others: Vec<Running>) {
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(jobs)));
    going::pretends(&mut s.window.nova, others);
    s.run(200.0);
}

/// Three, seven and thirteen that go on, one after the other, on a new tab.
fn each_time(mut sees: impl FnMut(&mut Screen, usize)) {
    let mut s = Screen::new();
    s.window.nova.act(|d| d.set("frame", "gray"));
    let tea = begins(&mut s, "Tea page", "wait");
    let site = runs("garden", Some((4321, "Garden")), None);
    fresh(&mut s);
    hears(&mut s, vec![job(1, tea, "npm run dev", Some((5173, "Shop")))], vec![site.clone()]);
    sees(&mut s, 3);
    let cups = begins(&mut s, "Cups in the list", "wait");
    begins(&mut s, "Clean the builds", "choose Clean, Leave");
    fresh(&mut s);
    let more = [job(1, tea, "npm run dev", Some((5173, "Shop"))), job(2, cups, "cargo watch -x test", None)];
    hears(&mut s, more.to_vec(), vec![site.clone(), runs("tail server.log", None, Some(70))]);
    sees(&mut s, 7);
    begins(&mut s, "Which red is it", "choose Red, Green");
    begins(&mut s, "Prices of the winter", "wait");
    fresh(&mut s);
    let mut jobs = more.to_vec();
    jobs.push(job(3, cups, "npm run docs", Some((4000, "Docs of the shop with all that was written there"))));
    let others = vec![
        site,
        runs("letters", Some((8000, "")), None),
        runs("api", Some((3000, "")), Some(71)),
        runs("tail server.log", None, Some(70)),
        runs("htop", None, Some(72)),
    ];
    hears(&mut s, jobs, others);
    sees(&mut s, 13);
}

/// So high that there is room for all that these tests ask for. How many there are with less is in `middle_tests`.
fn has_room(s: &mut Screen, wide: f32) {
    s.window.ui.set_viewport(wide, 1400.0, 1.0);
    s.run(400.0);
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".now-on .goes-first")
}

/// Who needs the person is first, then who works, what listens, and what runs in a terminal. Each says where it is from.
#[test]
fn a_new_tab_shows_what_goes_on_in_its_order_and_a_press_goes_there() {
    each_time(|s, many| {
        has_room(s, 1440.0);
        let all = names(s);
        if many == 3 {
            assert_eq!(all, ["Tea page", "Shop", "Garden"]);
            assert_eq!(s.each(".now-on .goes-second")[1..], ["Tea page", "Outside Nova"]);
            assert_eq!(s.each(".now-on .goes-when")[1..], ["5173", "4321"]);
            assert_eq!((s.all(".now-on-column").len(), s.all(".now-on h3").len()), (1, 0));
            // Nova started the one and not the other.
            assert_eq!(s.all(".now-on .run-ways").len(), 1);
        }
        if many == 7 {
            assert_eq!(all.len(), 7);
            assert_eq!(all[0], "Clean the builds", "it needs the person");
            assert_eq!(all[3..], ["Shop", "Garden", "cargo watch -x test", "tail server.log"]);
            assert_eq!(s.all(".now-on-column").len(), 2);
            assert!(s.all(".now-on-more").is_empty());
            // Nothing stands twice under one box.
            assert!(s.each(".lasts .goes-first").iter().all(|it| !all.contains(it)), "{}", s.text());
        }
        if many == 13 {
            assert_eq!((all.len(), s.says(".now-on-more")), (10, "3 more".to_owned()));
            s.press(".now-on-more");
            s.run(500.0);
            assert_eq!((names(s).len(), s.says(".now-on-more")), (13, "Show less".to_owned()));
            s.press(".now-on-more");
            s.run(500.0);
            assert_eq!(names(s).len(), 10);
            // One column has no room for more than five.
            has_room(s, 480.0);
            assert_eq!((names(s).len(), s.says(".now-on-more")), (5, "8 more".to_owned()));
            has_room(s, 1440.0);
            let shop = s.all(".now-on .goes")[names(s).iter().position(|it| it == "Shop").unwrap()];
            s.press_with(shop, PointerButton::Primary);
            s.run(300.0);
            let d = &s.window.nova.desk;
            let View::Thing(page) = d.front() else { panic!("{:?}", d.front()) };
            let nova_model::Kind::Page { url, .. } = &d.thing(page).unwrap().kind else { panic!() };
            assert!(url.starts_with("http://localhost:5173"), "{url}");
        }
    });
}

#[test]
fn nothing_goes_on_and_nothing_stands_there() {
    let mut s = Screen::new();
    fresh(&mut s);
    hears(&mut s, vec![], vec![]);
    assert!(s.all(".now-on").is_empty() && names(&s).is_empty());
}

/// One that ends keeps its row while the pointer is over the list, and one that comes is the last.
#[test]
fn what_goes_on_does_not_jump_under_the_pointer() {
    let mut s = Screen::new();
    let [a, b, c] = ["a", "b", "c"].map(|it| {
        let port = 4000 + u16::from(it.as_bytes()[0]);
        runs(it, Some((port, "")), None)
    });
    fresh(&mut s);
    hears(&mut s, vec![], vec![a.clone(), b.clone()]);
    assert_eq!(names(&s), ["a", "b"]);
    let second = s.all(".now-on .goes")[1];
    let was = s.rect(second);
    s.over(second);
    s.run(100.0);
    hears(&mut s, vec![], vec![c.clone(), b.clone()]);
    assert_eq!((names(&s), s.rect(second)), (vec!["a".into(), "b".into(), "c".into()], was));
    assert_eq!(s.each(".now-on .goes-when")[0], "Ended");
    s.over_nothing();
    s.run(100.0);
    assert_eq!(names(&s), ["c", "b"]);
}

/// Presses there, and lets go only after the computer has said something else meanwhile.
fn presses_while(s: &mut Screen, node: NodeId, hears: impl FnOnce(&mut Screen)) {
    let ((x, y), pointer, button) = (s.middle(node), Pointer::default(), PointerButton::Primary);
    let mods = Modifiers::default();
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.frame();
    hears(s);
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(300.0);
}

/// The address of the page in front.
fn address(s: &Screen) -> Option<String> {
    let d = &s.window.nova.desk;
    match &d.thing(d.front().thing()?)?.kind {
        nova_model::Kind::Page { url, .. } => Some(url.clone()),
        _ => None,
    }
}

/// A command begins to listen, and a server turns out to be of a session: each keeps its row, so the press on it counts.
#[test]
fn a_press_counts_also_when_it_turns_out_what_runs_there_meanwhile() {
    let mut s = Screen::new();
    let tea = begins(&mut s, "Tea page", "wait");
    fresh(&mut s);
    hears(&mut s, vec![], vec![runs("api", None, Some(70)), runs("shop", Some((5173, "Shop")), None)]);
    assert_eq!(names(&s), ["Tea page", "Shop", "api"]);
    let command = s.all(".now-on .goes")[2];
    presses_while(&mut s, command, |s| {
        hears(s, vec![], vec![runs("api", Some((3000, "Api")), Some(70)), runs("shop", Some((5173, "Shop")), None)]);
        assert_eq!(names(s), ["Tea page", "Shop", "Api"], "under the hand it keeps its place");
    });
    let front = s.window.nova.desk.front();
    assert!(address(&s).is_some_and(|it| it.starts_with("http://localhost:3000")), "{front:?}: {}", s.text());
    // Where it lies now the rows of the next new tab come, and those would be held.
    s.over_nothing();
    fresh(&mut s);
    hears(&mut s, vec![], vec![runs("shop", Some((5173, "Shop")), None)]);
    assert_eq!(names(&s), ["Tea page", "Shop"]);
    let server = s.all(".now-on .goes")[1];
    presses_while(&mut s, server, |s| hears(s, vec![job(1, tea, "npm run dev", Some((5173, "Shop")))], vec![]));
    assert!(address(&s).is_some_and(|it| it.starts_with("http://localhost:5173")), "{:?}", address(&s));
}

/// One column stays one, and what stands under the rows stays where it is, as long as the pointer is there.
#[test]
fn what_comes_moves_nothing_beside_or_under_it_either() {
    let mut s = Screen::new();
    fresh(&mut s);
    s.say("called Old talk\nsay Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    has_room(&mut s, 1440.0);
    // What has a tab is not offered.
    let tab = s.window.nova.desk.tab().unwrap().id;
    let some = |n: u16| (1..=n).map(|it| runs(&format!("site {it}"), Some((4000 + it, "")), None)).collect::<Vec<_>>();
    fresh(&mut s);
    s.window.nova.act(|d| d.close_tab(tab));
    hears(&mut s, vec![], some(3));
    let third = s.all(".now-on .goes")[2];
    let was = s.rect(third);
    s.over(third);
    s.run(100.0);
    hears(&mut s, vec![], some(4));
    assert_eq!((names(&s).len(), s.all(".now-on-column").len(), s.rect(third)), (4, 1, was));
    s.over_nothing();
    s.run(100.0);
    assert_eq!(s.all(".now-on-column").len(), 2);
    let talk = s.one(".lasts .goes");
    let was = s.rect(talk);
    s.over(talk);
    s.run(100.0);
    hears(&mut s, vec![], some(12));
    assert_eq!(s.rect(talk), was, "it went away from under the pointer");
    s.over_nothing();
    s.run(100.0);
    assert_eq!((names(&s).len(), s.says(".now-on-more")), (10, "2 more".to_owned()));
}

/// Six servers. One has no title, and one has not even a folder with a name.
#[test]
fn each_server_is_called_something_and_nova_ends_only_its_own() {
    let mut s = Screen::new();
    has_room(&mut s, 1440.0);
    fresh(&mut s);
    let all = vec![
        runs("shop", Some((5173, "Shop")), None),
        runs("letters", Some((8000, "")), None),
        runs("", Some((8080, "")), None),
        runs("/", Some((8081, "")), None),
        runs("api", Some((3000, "Api")), Some(71)),
        runs("docs", Some((4000, "Docs")), Some(72)),
    ];
    hears(&mut s, vec![], all);
    assert_eq!(names(&s), ["Shop", "letters", "localhost:8080", "localhost:8081", "Api", "Docs"]);
    let stops: Vec<_> = s.all(".now-on .run-does");
    let says = |it: &NodeId| s.window.ui.attr(*it, "aria-label").and_then(|it| it.text()).map(|it| it.into_owned());
    assert_eq!(stops.iter().filter_map(says).collect::<Vec<_>>(), ["Stop Api", "Stop Docs"]);
}

/// Its row stays under the pointer, says so, and leads nowhere any more.
#[test]
fn a_server_that_ended_under_the_pointer_opens_nothing() {
    let mut s = Screen::new();
    let new = fresh(&mut s);
    hears(&mut s, vec![], vec![runs("shop", Some((5173, "Shop")), None)]);
    let row = s.one(".now-on .goes");
    s.over(row);
    s.run(100.0);
    hears(&mut s, vec![], vec![]);
    assert_eq!((names(&s), s.each(".now-on .goes-when")), (vec!["Shop".to_owned()], vec!["Ended".to_owned()]));
    let row = s.one(".now-on .goes");
    s.press_with(row, PointerButton::Primary);
    s.run(300.0);
    assert_eq!((s.window.nova.desk.front(), address(&s)), (View::New(new), None));
    s.over_nothing();
    s.run(100.0);
    assert!(s.all(".now-on").is_empty());
}

/// The engine went away in between: that answer never comes, and the next one does.
#[test]
fn an_answer_that_never_comes_does_not_end_the_looking() {
    let mut s = Screen::new();
    fresh(&mut s);
    s.until("the first look", |s| going::looks(&s.window.nova) == 1);
    going::loses(&mut s.window.nova);
    let before = going::looks(&s.window.nova);
    s.run(40_000.0);
    assert!(going::looks(&s.window.nova) > before, "it waits for ever");
}

/// Behind another tab, behind a pane that fills the room, and after ten were opened and closed: nobody sees one.
#[test]
fn no_new_tab_in_sight_costs_nothing() {
    let mut s = Screen::new();
    fresh(&mut s);
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.desk.front();
    let rests = |s: &mut Screen, how: &str| {
        s.run(100.0);
        let before = going::looks(&s.window.nova);
        s.run(12_000.0);
        assert_eq!(going::looks(&s.window.nova), before, "{how}");
    };
    fresh(&mut s);
    s.run(100.0);
    s.window.nova.act(|d| d.go(talk));
    rests(&mut s, "another tab is in front");
    let pane = s.window.nova.desk.tab().unwrap().panes()[0].id;
    s.window.nova.act(|d| _ = d.split(nova_desk::Side::Right));
    let before = going::looks(&s.window.nova);
    s.run(6_000.0);
    assert!(going::looks(&s.window.nova) > before, "beside a session it is in sight");
    s.window.nova.act(|d| d.fill(pane));
    rests(&mut s, "a session fills the room");
    fresh(&mut s);
    s.types("a cup of tea");
    rests(&mut s, "what one types stands there instead");
    fresh(&mut s);
    s.press("#new-page");
    rests(&mut s, "it is to be a page");
    for _ in 0..10 {
        fresh(&mut s);
        s.key(Key::Char('w'), CTRL);
        s.run(100.0);
    }
    s.window.nova.act(|d| d.go(talk));
    rests(&mut s, "all of them are closed");
}

/// Also beside the longest name: when it was, or its port, stands at the right, one under the other.
#[test]
fn a_long_name_moves_no_port_out_of_its_line() {
    each_time(|s, many| {
        for wide in [1440.0, 900.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            for row in s.all(".now-on .goes") {
                let when = s.window.ui.query_all_in(row, ".goes-when").unwrap()[0];
                let (row, when) = (s.rect(row), s.rect(when));
                assert_eq!(row[0] + row[2] - when[0] - when[2], 12.0, "{many} at {wide}: {row:?} {when:?}");
            }
        }
    });
}

/// "3 more" is a button as wide as its words, in the middle, and no bar across the list.
#[test]
fn the_button_for_more_is_as_wide_as_its_words() {
    each_time(|s, many| {
        if many < 13 {
            return;
        }
        for says in ["3 more", "Show less"] {
            let (more, all) = (s.one(".now-on-more"), s.one(".now-on"));
            assert_eq!(s.says(".now-on-more"), says);
            let (more, all) = (s.rect(more), s.rect(all));
            assert!(more[2] < 120.0, "{says}: {more:?}");
            assert!((more[0] + more[2] / 2.0 - all[0] - all[2] / 2.0).abs() < 1.0, "in the middle: {more:?} {all:?}");
            s.press(".now-on-more");
            s.run(500.0);
        }
    });
}

/// "Cu" says nothing. With less room than for six letters whose it is goes away whole, and the name has all of it.
#[test]
fn whose_it_is_can_be_read_or_is_not_there() {
    let (mut away, mut cut) = (0, 0);
    each_time(|s, many| {
        for (wide, size) in [(1440.0, 100), (900.0, 100), (480.0, 100), (1440.0, 150), (1440.0, 100)] {
            s.window.nova.act(|d| d.show_size(size));
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            for row in s.all(".now-on .goes") {
                let part = |s: &Screen, what| s.window.ui.query_all_in(row, what).unwrap()[0];
                let (first, second) = (part(s, ".goes-first"), part(s, ".goes-second"));
                let says = s.window.ui.text_content(second);
                if says.is_empty() {
                    continue;
                }
                let is_cut = |s: &Screen, it| s.window.ui.max_scroll(it).x > 1.0;
                let has = if s.window.ui.visible(second) { s.rect(second)[2] } else { 0.0 };
                if has == 0.0 {
                    away += 1;
                    assert!(is_cut(s, first) || many > 0, "{says:?} has gone at {wide}");
                } else if is_cut(s, second) {
                    cut += 1;
                    assert!(has >= 54.0 * f32::from(size) / 100.0, "{many} at {wide}, {size} %: {says:?} has {has}");
                }
            }
        }
    });
    assert!(away > 0 && cut > 0, "both were seen: {away} gone, {cut} cut");
}

/// Every five seconds while a new tab is in sight, and never else.
#[test]
fn a_computer_is_looked_at_only_while_a_new_tab_is_in_sight() {
    let mut s = Screen::new();
    fresh(&mut s);
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let before = going::looks(&s.window.nova);
    s.run(12_000.0);
    assert_eq!(going::looks(&s.window.nova), before, "a session is in front");
    fresh(&mut s);
    s.until("the first look", |s| going::looks(&s.window.nova) == before + 1);
    s.run(3_000.0);
    assert_eq!(going::looks(&s.window.nova), before + 1, "not sooner than after five seconds");
    s.until("the second look", |s| going::looks(&s.window.nova) == before + 2);
    s.window.rate.covered = Some(|_| true);
    s.run(300.0);
    let before = going::looks(&s.window.nova);
    s.run(12_000.0);
    assert_eq!(going::looks(&s.window.nova), before, "other windows lie over it");
    s.window.rate.covered = Some(|_| false);
    s.until("it looks again", |s| going::looks(&s.window.nova) > before);
}

/// Every five seconds as long as somebody is there, and once a minute when nobody touched the window for long.
#[test]
fn a_window_that_nobody_touches_asks_seldom_what_goes_on() {
    let mut s = Screen::new();
    fresh(&mut s);
    // One that began is let come to its end, in real time.
    let looks = |s: &mut Screen, seconds: u32, moves: bool| {
        let before = going::looks(&s.window.nova);
        for second in 0..seconds {
            if moves {
                let (x, y) = (300.0 + second as f32, 300.0);
                s.does(InputEvent::PointerMove { x, y, pointer: Pointer::MOUSE, mods: Modifiers::default() });
            }
            s.frame_at(s.now + 1_000.0);
            s.until("its answer", |s| !going::waits(&s.window.nova));
        }
        going::looks(&s.window.nova) - before
    };
    let touched = looks(&mut s, 60, true);
    assert!((10..=13).contains(&touched), "{touched} looks in a minute with a hand on it");
    looks(&mut s, 60, false);
    let rests = looks(&mut s, 300, false);
    assert!(rests <= 6, "{rests} looks in five minutes in which nobody touched it");
    looks(&mut s, 10, false);
    assert_eq!(looks(&mut s, 1, true), 1, "somebody is back");
    looks(&mut s, 60, false);
    assert_eq!(looks(&mut s, 5, false), 0);
    crate::pages::in_front(&mut s.window.nova, true);
    assert_eq!(looks(&mut s, 1, false), 1, "the window came to the front by a key");
}

/// What the computer says that each holds, and how many minutes ago somebody asked it for something.
fn weighs(s: &mut Screen, all: &[(&Job, u32, i64)]) {
    let now = crate::nova::now();
    let one = |(job, mega, ago): &(&Job, u32, i64)| Weight { job: job.id, mega: *mega, asked: now - ago * 60_000 };
    s.window.nova.act(|d| d.pretends_weights(all.iter().map(one).collect()));
    s.run(200.0);
}

/// What one can do in the row with this name, as who listens hears it.
fn does(s: &Screen, name: &str) -> Vec<(NodeId, String)> {
    let part = |row, what| s.window.ui.query_all_in(row, what).unwrap();
    let is = |row: &NodeId| s.window.ui.text_content(part(*row, ".goes-first")[0]) == name;
    let row = s.all(".now-on .run").into_iter().find(is).unwrap_or_else(|| panic!("{name}: {:?}", names(s)));
    let says = |it: NodeId| (it, s.window.ui.attr(it, "aria-label").and_then(|it| it.text()).unwrap().into_owned());
    part(row, "button.run-does").into_iter().map(says).collect()
}

/// The owner had a model server of 1.8 GB and two more for four hours, and nobody saw it.
#[test]
fn each_server_says_for_how_long_and_how_much_and_the_largest_that_nobody_uses_is_first() {
    let mut s = Screen::new();
    let tea = begins(&mut s, "Tea page", "wait");
    fresh(&mut s);
    let hours = |job: Job, hours: i64| Job { since: crate::nova::now() - hours * 3_600_000, ..job };
    let small = hours(job(1, tea, "npm run dev", Some((5173, "Shop"))), 4);
    let model = hours(job(2, tea, "vllm serve small", Some((8000, "Model server"))), 4);
    let used = hours(job(3, tea, "npm run docs", Some((4000, "Docs"))), 2);
    let command = hours(job(4, tea, "cargo watch -x test", None), 3);
    let jobs = vec![small.clone(), model.clone(), used.clone(), command.clone()];
    let garden = Running { mega: 700, ..runs("garden", Some((4321, "Garden")), None) };
    hears(&mut s, jobs, vec![garden]);
    weighs(&mut s, &[(&small, 90, 200), (&model, 1_843, 200), (&used, 2_500, 2), (&command, 400, 100)]);
    let all = ["Tea page", "Model server", "cargo watch -x test", "Shop", "Docs", "Garden"];
    assert_eq!(names(&s), all, "what is used and what is small keep their order");
    assert_eq!(s.each(".now-on .goes-holds"), ["1.8 GB", "400 MB", "2.4 GB", "700 MB"], "a small one has no number");
    // How long, also of a server, whose port stands at the end as before.
    let when: Vec<_> = s.all(".now-on .run-line").into_iter().map(|it| s.window.ui.text_content(it)).collect();
    for (at, says) in [(0, ["4 h", "8000"]), (2, ["4 h", "5173"]), (4, ["12 min", "4321"])] {
        assert!(says.iter().all(|it| when[at].contains(it)), "{:?}", when[at]);
    }
    assert!(when[1].contains("3 h"), "{:?}", when[1]);
}

/// The press on the row opens its page, so the way to its session is a sign of its own beside Stop. By the keys too.
#[test]
fn a_server_is_stopped_and_its_session_is_reached_from_its_row() {
    let mut s = Screen::new();
    let tea = begins(&mut s, "Tea page", "wait");
    fresh(&mut s);
    let model = job(1, tea, "vllm serve small", Some((8000, "Model server")));
    hears(&mut s, vec![model.clone()], vec![runs("garden", Some((4321, "Garden")), None)]);
    let says = |s: &Screen, name| does(s, name).into_iter().map(|it| it.1).collect::<Vec<_>>();
    assert_eq!(says(&s, "Model server"), ["Open session, Tea page", "Stop Model server"]);
    assert_eq!(says(&s, "Garden"), [""; 0], "it was started outside of Nova");
    let row = s.all(".now-on .goes")[1];
    s.window.ui.focus(row);
    for (node, says) in does(&s, "Model server") {
        s.key(Key::Tab, Modifiers::default());
        assert_eq!(s.window.ui.focused(), Some(node), "{says} is the next with the keys");
    }
    // It ends, and where it stood it can be had back for ten seconds, also with the pointer still there.
    let row = s.all(".now-on .goes")[1];
    s.over(row);
    let began = crate::nova::now();
    crate::nova::WALL.set(Some(began));
    let stop = does(&s, "Model server")[1].0;
    s.press_with(stop, PointerButton::Primary);
    let state = |state| vec![Job { state, ..model.clone() }];
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(state(JobState::Stopping))));
    s.run(100.0);
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(state(JobState::Stopped))));
    s.run(300.0);
    assert_eq!(says(&s, "Model server"), ["Restart Model server"]);
    let again = does(&s, "Model server")[0].0;
    assert_eq!(s.window.ui.text_content(again), "Restart");
    s.over_nothing();
    crate::nova::WALL.set(Some(began + 9_000));
    s.run(300.0);
    assert!(names(&s).contains(&"Model server".to_owned()), "it is there for ten seconds");
    crate::nova::WALL.set(Some(began + 10_100));
    s.run(1_500.0);
    assert!(!names(&s).contains(&"Model server".to_owned()), "and then it is gone");
}

/// To be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_what_goes_on_under_a_new_tab() {
    let looks = |s: &mut Screen, many: usize| {
        for look in LOOKS {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for wide in [1440.0, 900.0, 480.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(400.0);
                s.shot(&format!("going-{many}-{look}-{wide}"));
                if !s.all(".now-on-more").is_empty() {
                    s.press(".now-on-more");
                    s.run(500.0);
                    s.shot(&format!("going-{many}-{look}-{wide}-open"));
                    s.press(".now-on-more");
                    s.run(500.0);
                }
            }
        }
    };
    let mut s = Screen::new();
    s.window.nova.act(|d| d.set("frame", "gray"));
    fresh(&mut s);
    hears(&mut s, vec![], vec![]);
    looks(&mut s, 0);
    each_time(looks);
}
