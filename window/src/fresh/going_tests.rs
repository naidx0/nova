use nova_desk::View;
use nova_model::{Down, Job, JobId, JobKind, JobState, Port, Running, ThingId};
use stencil_ui::{Key, Modifiers, PointerButton};

use super::going;
use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, alt: false, shift: false, alt_right: false };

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
    let asks = does.starts_with("ask");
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
    }
}

fn runs(name: &str, port: Option<(u16, &str)>, terminal: Option<u128>) -> Running {
    Running {
        name: name.into(),
        port: port.map(|(port, page)| Port { port, page: Some(page.into()) }),
        since: crate::nova::now() - 720_000,
        terminal: terminal.map(|it| ThingId(uuid::Uuid::from_u128(it))),
    }
}

fn hears(s: &mut Screen, jobs: Vec<Job>, others: Vec<Running>) {
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(jobs)));
    going::pretends(&mut s.window.nova, others);
    s.run(200.0);
}

/// Three, seven and fourteen that go on, one after the other, on a new tab.
fn each_time(mut sees: impl FnMut(&mut Screen, usize)) {
    let mut s = Screen::new();
    s.window.nova.act(|d| d.set("frame", "gray"));
    let tea = begins(&mut s, "Tea page", "wait");
    let site = runs("garden", Some((4321, "Garden")), None);
    fresh(&mut s);
    hears(&mut s, vec![job(1, tea, "npm run dev", Some((5173, "Shop")))], vec![site.clone()]);
    sees(&mut s, 3);
    let cups = begins(&mut s, "Cups in the list", "wait");
    begins(&mut s, "Clean the builds", "ask rm -r builds/2026");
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
    sees(&mut s, 14);
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".going .goes-first")
}

/// Who needs the person is first, then who works, what listens, and what runs in a terminal. Each says where it is from.
#[test]
fn a_new_tab_shows_what_goes_on_in_its_order_and_a_press_goes_there() {
    each_time(|s, many| {
        let all = names(s);
        if many == 3 {
            assert_eq!(all, ["Tea page", "Shop", "Garden"]);
            assert_eq!(s.each(".going .goes-second")[1..], ["Tea page", "Outside of Nova"]);
            assert_eq!(s.each(".going .goes-when")[1..], ["5173", "4321"]);
            assert_eq!((s.all(".going-column").len(), s.all(".going h3").len()), (1, 0));
            // Nova started the one and not the other.
            assert_eq!(s.all(".going .run-does").len(), 1);
        }
        if many == 7 {
            assert_eq!(all.len(), 7);
            assert_eq!(all[0], "Clean the builds", "it needs the person");
            assert_eq!(all[3..], ["Shop", "Garden", "cargo watch -x test", "tail server.log"]);
            assert_eq!(s.all(".going-column").len(), 2);
            assert!(s.all(".going-more").is_empty());
            // Nothing stands twice under one box.
            assert!(s.each(".lasts .goes-first").iter().all(|it| !all.contains(it)), "{}", s.text());
        }
        if many == 14 {
            assert_eq!((all.len(), s.says(".going-more")), (10, "4 more".to_owned()));
            s.press(".going-more");
            s.run(500.0);
            assert_eq!((names(s).len(), s.says(".going-more")), (14, "Fewer".to_owned()));
            s.press(".going-more");
            s.run(500.0);
            assert_eq!(names(s).len(), 10);
            // One column has no room for more than five.
            s.window.ui.set_viewport(480.0, 900.0, 1.0);
            s.run(400.0);
            assert_eq!((names(s).len(), s.says(".going-more")), (5, "9 more".to_owned()));
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.run(400.0);
            let shop = s.all(".going .goes")[names(s).iter().position(|it| it == "Shop").unwrap()];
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
    assert!(s.all(".going").is_empty() && names(&s).is_empty());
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
    let second = s.all(".going .goes")[1];
    let was = s.rect(second);
    s.over(second);
    s.run(100.0);
    hears(&mut s, vec![], vec![c.clone(), b.clone()]);
    assert_eq!((names(&s), s.rect(second)), (vec!["a".into(), "b".into(), "c".into()], was));
    assert_eq!(s.each(".going .goes-when")[0], "Ended");
    s.over_nothing();
    s.run(100.0);
    assert_eq!(names(&s), ["c", "b"]);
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
    s.window.nova.unseen = true;
    s.run(12_000.0);
    assert!(going::looks(&s.window.nova) <= before + 2, "nobody sees the window");
}

/// To be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_what_goes_on_under_a_new_tab() {
    each_time(|s, many| {
        for wide in [1440.0, 900.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.shot(&format!("going-{many}-{wide}"));
            if !s.all(".going-more").is_empty() {
                s.press(".going-more");
                s.run(500.0);
                s.shot(&format!("going-{many}-{wide}-open"));
                s.press(".going-more");
                s.run(500.0);
            }
        }
    });
}
