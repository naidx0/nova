use nova_model::{Down, Job, JobId, JobKind, JobState, Port, ThingId, Weight};
use stencil_ui::{NodeId, PointerButton};

use crate::tests::Screen;

const HOUR: i64 = 3_600_000;

/// A session at rest, and the pretend list of what it left running.
fn talk() -> (Screen, ThingId) {
    rests(Screen::new())
}

fn rests(mut s: Screen) -> (Screen, ThingId) {
    s.say("say The model runs.");
    s.until("it rests", |s| s.says(".answer").contains("The model runs") && s.window.nova.desk.running().is_empty());
    let id = s.window.nova.here().unwrap();
    (s, id)
}

fn model(n: u128, thing: ThingId, name: &str, idle: Option<u32>) -> Job {
    Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing,
        kind: JobKind::Server,
        words: "vllm serve small".into(),
        folder: "/shop".into(),
        call: None,
        terminal: None,
        ports: vec![Port { port: 8000 + n as u16, page: Some(name.into()) }],
        since: crate::nova::now() - 4 * HOUR,
        state: JobState::Runs,
        settled: false,
        idle,
    }
}

fn hears(s: &mut Screen, jobs: &[Job]) {
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(jobs.to_vec())));
    s.run(500.0);
}

fn press(s: &mut Screen, what: &str) {
    let node = s.all(".left-behind button").into_iter().find(|it| s.window.ui.text_content(*it) == what);
    s.press_with(node.unwrap_or_else(|| panic!("no {what}: {}", s.text())), PointerButton::Primary);
    s.run(500.0);
}

/// Two words over the box of its session, and nothing that calls anybody.
#[test]
fn a_large_server_that_nobody_uses_is_said_once_over_the_box_of_its_session() {
    let (mut s, id) = talk();
    let is = |s: &Screen| s.each(".left-behind");
    hears(&mut s, &[model(1, id, "Model server", None)]);
    assert!(is(&s).is_empty(), "the engine named nothing");
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    assert_eq!(s.says(".behind-says"), "Model server holds 1.8 GB for 4 h");
    let buttons = |s: &Screen| s.each(".left-behind button");
    assert_eq!(buttons(&s), ["Stop", "Keep"]);
    assert!(s.window.nova.desk.needs().is_empty() && s.all(".calls-you").is_empty(), "it calls nobody");
    // Directly over the box, whole at each width.
    for wide in [1440.0, 900.0, 480.0, 380.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        let (line, paper) = (s.rect(s.one(".left-behind")), s.rect(s.one(".box")));
        assert!(line[1] + line[3] <= paper[1] && paper[1] - line[1] - line[3] < 48.0, "{wide}: {line:?} {paper:?}");
        let all: Vec<[f32; 4]> = s.all(".left-behind button").into_iter().map(|it: NodeId| s.rect(it)).collect();
        assert!(all.iter().all(|it| it[0] >= paper[0] && it[0] + it[2] <= paper[0] + paper[2]), "{wide}: {all:?}");
        let says = s.one(".behind-says");
        assert!(s.window.ui.max_scroll(says).x < 1.0 || wide < 480.0, "{wide}: the words are cut");
    }
    press(&mut s, "Keep");
    assert!(is(&s).is_empty(), "{}", s.text());
}

/// Its Stop ends it, and where that stood it can be had back for ten seconds.
#[test]
fn a_server_that_was_left_behind_is_stopped_from_its_line_and_started_again() {
    let (mut s, id) = talk();
    let one = model(1, id, "Model server", Some(1_843));
    hears(&mut s, std::slice::from_ref(&one));
    let began = crate::nova::now();
    crate::nova::WALL.set(Some(began));
    press(&mut s, "Stop");
    hears(&mut s, &[Job { state: JobState::Stopping, ..one.clone() }]);
    assert!(s.says(".left-behind").contains("Stopping"), "{}", s.says(".left-behind"));
    hears(&mut s, &[Job { state: JobState::Stopped, ..one.clone() }]);
    assert_eq!(
        (s.says(".behind-says"), s.each(".left-behind button")),
        ("Model server stopped".into(), vec!["Start again".into()])
    );
    crate::nova::WALL.set(Some(began + 10_100));
    s.run(1_500.0);
    assert!(s.all(".left-behind").is_empty(), "{}", s.text());
}

/// In the small menu over the box each says how much it holds, and one that no agent told of stands there as well.
#[test]
fn the_list_of_a_session_says_how_much_each_holds_whichever_agent_left_it() {
    let mut s = Screen::new();
    s.say("behind npm run dev => Ready on port 3000\nsay The shop runs.");
    s.until("it rests", |s| s.says(".answer").contains("The shop runs") && s.window.nova.desk.running().is_empty());
    let id = s.window.nova.here().unwrap();
    s.press("[id^=runs-on-]");
    s.run(300.0);
    assert_eq!(s.each(".going-name"), ["npm run dev"]);
    let call = s.window.nova.desk.helping(id).into_iter().find_map(|it| it.runs).unwrap().0;
    let shop = Job { call: Some(call), words: "npm run dev".into(), ..model(1, id, "Shop", None) };
    let other = model(2, id, "Model server", None);
    hears(&mut s, &[shop.clone(), other.clone()]);
    let now = crate::nova::now();
    let weighs = |job: &Job, mega| Weight { job: job.id, mega, asked: now };
    let all = vec![weighs(&shop, 340), weighs(&other, 1_843)];
    s.window.nova.act(|d| d.pretends_weights(all));
    s.run(300.0);
    assert_eq!(s.each(".going-name"), ["npm run dev", "Model server"], "the same one stands there once");
    assert_eq!(s.each(".going-holds"), ["340 MB", "1.8 GB"]);
    // Stopped here it can be started again here.
    let stop = s.all(".going-end")[1];
    s.press_with(stop, PointerButton::Primary);
    hears(&mut s, &[shop, Job { state: JobState::Stopped, ..other }]);
    assert_eq!(s.window.ui.text_content(s.all(".going-end")[1]), "Start again");
}

/// What holds much and nobody uses stands first there as well, the largest above, and nothing moves under a hand.
#[test]
fn the_largest_that_nobody_uses_is_first_in_the_list_of_a_session() {
    let (mut s, id) = talk();
    let all = [model(1, id, "Shop", None), model(2, id, "Docs", None), model(3, id, "Model server", None)];
    hears(&mut s, &all);
    s.press("[id^=runs-on-]");
    s.run(300.0);
    let weighs = |s: &mut Screen, mega: [u32; 3]| {
        let long = crate::nova::now() - 3_600_000;
        let all = all.iter().zip(mega).map(|(it, mega)| Weight { job: it.id, mega, asked: long }).collect();
        s.window.nova.act(|d| d.pretends_weights(all));
        s.run(300.0);
    };
    s.over(s.all(".going-go")[0]);
    s.run(100.0);
    weighs(&mut s, [90, 240, 1_843]);
    assert_eq!(s.each(".going-name"), ["Shop", "Docs", "Model server"], "under the pointer nothing moves");
    s.over(s.one(".box .field"));
    s.run(300.0);
    assert_eq!(s.each(".going-name"), ["Model server", "Docs", "Shop"]);
}

/// The words over the box are one sentence, without a hole in it.
#[test]
fn what_was_left_behind_is_one_sentence() {
    let (mut s, id) = talk();
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    let (name, rest) = (s.rect(s.one(".behind-name")), s.rect(s.all(".behind-rest")[0]));
    // The name keeps 14 pixels at its end in which a long one fades.
    assert!((name[0] + name[2] - 14.0 - rest[0]).abs() < 1.0, "{name:?} {rest:?}");
}

/// In the side of a session "Runs here" says it too.
#[test]
fn what_runs_here_says_how_much_it_holds() {
    let (mut s, id) = talk();
    let one = model(1, id, "Model server", None);
    hears(&mut s, std::slice::from_ref(&one));
    s.press(".side-turns");
    s.run(300.0);
    let now = crate::nova::now();
    s.window.nova.act(|d| d.pretends_weights(vec![Weight { job: one.id, mega: 1_843, asked: now }]));
    s.run(300.0);
    assert_eq!(s.each(".runs .goes-holds"), ["1.8 GB"]);
    assert!(s.says(".runs .goes-when").contains("4 h"), "{}", s.says(".runs"));
}

/// Only one thing at a time stands there that wants something of the person: a question and a message that waits go first.
#[test]
fn what_was_left_behind_gives_way_to_a_question_and_to_a_message_that_waits() {
    // Its agent hears nothing before it is done, so what one says meanwhile waits.
    let (mut s, id) = rests(Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap()));
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    assert_eq!(s.all(".left-behind").len(), 1);
    s.say("choose Red, Green\nhold");
    s.until("it asks", |s| s.window.nova.desk.waits_for(id).is_some());
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    assert!(s.all(".left-behind").is_empty(), "beside a question: {}", s.text());
    s.window.nova.act(|d| d.stop(id));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.window.nova.desk.waits_for(id).is_none());
    s.say("hold");
    s.until("it works", |s| s.window.nova.desk.running().contains(&id));
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    assert_eq!(s.all(".left-behind").len(), 1, "work alone wants nothing of the person");
    s.say("say And this");
    s.until("it waits", |s| !s.window.nova.desk.said_waiting(id).is_empty());
    s.run(500.0);
    assert!(s.all(".left-behind").is_empty(), "beside a message that waits: {}", s.text());
}

/// One that says no title is called as its command is. However long that is, it stays one line.
#[test]
fn what_was_left_behind_is_one_line_however_long_its_name() {
    let (mut s, id) = talk();
    let mut one = model(1, id, "", Some(1_843));
    hears(&mut s, std::slice::from_ref(&one));
    assert_eq!(s.says(".behind-says"), "vllm serve holds 1.8 GB for 4 h");
    one.ports[0].page = Some("The model server of the shop in the street where the tea and the cups are".into());
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    hears(&mut s, std::slice::from_ref(&one));
    let (line, rest) = (s.rect(s.one(".left-behind")), s.rect(s.all(".behind-rest")[0]));
    assert_eq!(line[3], 28.0);
    let stop = s.rect(s.all(".left-behind button")[0]);
    assert!(rest[2] > 60.0 && rest[0] + rest[2] <= stop[0], "how much is always there: {rest:?} {stop:?}");
}
