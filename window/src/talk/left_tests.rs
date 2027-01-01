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

pub(super) fn model(n: u128, thing: ThingId, name: &str, idle: Option<u32>) -> Job {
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

pub(super) fn hears(s: &mut Screen, jobs: &[Job]) {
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
        ("Model server stopped".into(), vec!["Restart".into()])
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
    assert_eq!(s.window.ui.text_content(s.all(".going-end")[1]), "Restart");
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

/// With 40 of them the list of a session scrolls, and each row keeps its number, its time and its Stop in their columns.
#[test]
fn forty_servers_stand_in_one_list_wide_and_narrow() {
    let (mut s, id) = talk();
    let name = |n: u128| {
        if n == 7 { "A server with a name that is far too long for any list".into() } else { format!("Server {n}") }
    };
    let all: Vec<_> = (1..=40).map(|n| model(n, id, &name(n), (n == 40).then_some(1_843))).collect();
    let weighs = all.iter().zip(1u32..).map(|(it, n)| Weight { job: it.id, mega: n * 46, asked: it.since }).collect();
    hears(&mut s, &all);
    s.window.nova.act(|d| d.pretends_weights(weighs));
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        assert_eq!(s.says(".behind-says"), "Server 40 holds 1.8 GB for 4 h", "one line for the largest");
        s.press("[id^=runs-on-]");
        s.run(400.0);
        let (names, list) = (s.each(".going-name"), s.rect(s.one(".going-lines")));
        assert_eq!((names.len(), &*names[0], &*names[39]), (40, "Server 40", "Server 4"));
        assert!(list[0] >= 0.0 && list[0] + list[2] <= wide && list[1] >= 0.0 && list[3] < 900.0, "{wide}: {list:?}");
        assert!(s.window.ui.max_scroll(s.one(".going-lines")).y > 0.0);
        for what in [".going-holds", ".going-end", ".going-lines .helper-time"] {
            let ends: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
            assert!(ends.len() >= 36, "{what}: {}", ends.len());
            assert!(
                ends.iter().all(|it| (it - ends[0]).abs() < 1.0 && *it <= list[0] + list[2]),
                "{wide} {what}: {ends:?}"
            );
        }
        s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        s.run(400.0);
    }
    // And none of them.
    hears(&mut s, &[]);
    assert!(s.all(".left-behind").is_empty() && s.all("[id^=runs-on-]").is_empty(), "{}", s.text());
}

/// Decided 64: what belongs to the agent begins at one left edge, and so does the line over the box.
#[test]
fn what_was_left_behind_begins_where_the_answer_begins() {
    let (mut s, id) = talk();
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        let (says, answer) = (s.rect(s.one(".behind-says")), s.rect(s.one(".answer")));
        assert!((says[0] - answer[0]).abs() < 1.0, "{wide}: {says:?} {answer:?}");
    }
}

/// Its helper works on another computer. That one says what was left behind there, and the line says where it is.
#[test]
fn what_a_helper_left_behind_on_another_computer_says_where_it_is() {
    use nova_model::{Host, HostId, Kind, PROTOCOL, Row, StartId, Thing, Workspace, WorkspaceId};
    let (mut s, id) = talk();
    let (helper, space) = (ThingId::new(), WorkspaceId::new());
    let host = Host {
        id: HostId::new(),
        name: "Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let mut project = Workspace::new(space, "Shop".into(), None, 1);
    project.rev = 1;
    let mut thread = Thing::new(helper, space, Kind::Thread { pick: None }, "Review".into(), 1);
    (thread.rev, thread.from) = (1, Some(id));
    s.window.nova.act(|d| {
        d.link("other");
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        let rows = vec![Row::Workspace(project), Row::Thing(thread)];
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
        d.hear("other", Down::Jobs(vec![model(1, helper, "Model server", Some(1_843))]));
    });
    s.run(500.0);
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        assert_eq!(s.says(".behind-says"), "Model server on Studio holds 1.8 GB for 4 h");
        let (line, says) = (s.rect(s.one(".left-behind")), s.rect(s.one(".behind-says")));
        assert!(says[3] < 30.0 && line[0] >= 0.0 && line[0] + line[2] <= wide, "{wide}: {line:?} {says:?}");
    }
    press(&mut s, "Keep");
    assert!(s.all(".left-behind").is_empty());
    s.window.nova.act(|d| d.hear("other", Down::Bye { words: String::new() }));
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

/// Decided 63 and 67: a line that says why nothing goes on stands there alone, be it no room, a used-up plan or a computer that
/// is away.
#[test]
fn what_was_left_behind_gives_way_to_a_line_that_says_why_nothing_goes_on() {
    use nova_model::{AtLimit, Host, HostId, Lacks, Mark, Row, Thing, Work, afar::On};
    let (mut s, id) = talk();
    let was = s.window.nova.desk.thing(id).unwrap().clone();
    let host = Host {
        id: HostId::new(),
        name: "Barn".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    let on = On { host, nick: None, away: Some(crate::nova::now()), lost: false };
    let works = Thing { mark: Mark::Working { work: Work::Think }, ..was.clone() };
    let until = Some(crate::nova::now() + HOUR);
    let stands = [
        (
            "room",
            Thing { waits: true, lacks: Some(Lacks::Memory), line: "Waiting for free memory".into(), ..works.clone() },
        ),
        ("plan", Thing { waits: true, limit: Some(AtLimit { until }), ..works }),
        ("away", Thing { on: Some(Box::new(on)), ..was.clone() }),
    ];
    let mut rev = was.rev + 1_000;
    let mut row = |s: &mut Screen, it: &Thing| {
        rev += 1;
        let rows = vec![Row::Thing(Thing { rev, ..it.clone() })];
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
        hears(s, &[model(1, id, "Model server", Some(1_843))]);
    };
    for (what, it) in stands {
        row(&mut s, &was);
        assert_eq!(s.all(".left-behind").len(), 1, "before {what}: {}", s.text());
        row(&mut s, &it);
        assert!(s.all(".left-behind").is_empty(), "beside {what}: {}", s.text());
    }
}

/// A card that its agent does not wait for stands over the box while the work goes on. That is a question too.
#[test]
fn what_was_left_behind_gives_way_to_a_card_over_the_box() {
    let steps = format!("say Two things.\n\n{}", crate::shown::card_tests::EASTER).replace('\n', "\\n");
    let plays =
        serde_json::json!({ "Easter": format!("{steps}\nhold\nran ls shop => 4 files\nhold later\nsay Done.") });
    let (mut s, id) =
        rests(Screen::with(|folder| std::fs::write(folder.join("plays.json"), plays.to_string()).unwrap()));
    s.say("Easter");
    s.until("it works", |s| s.window.nova.desk.running().contains(&id));
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    s.goes_on("go");
    s.until("the card is over the box", |s| !s.all(".over-card .ask-card").is_empty());
    hears(&mut s, &[model(1, id, "Model server", Some(1_843))]);
    assert!(s.window.nova.desk.running().contains(&id), "its agent works on");
    assert!(s.all(".left-behind").is_empty(), "beside a card: {}", s.text());
}
