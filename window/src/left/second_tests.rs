//! "Turned double lines on here, and for some reason I'm seeing single lines": with two lines every open session has both.

use nova_desk::{HERE, Lines};
use nova_model::computer::Kind as Made;
use nova_model::{
    Down, Elsewhere, Host, HostId, Kind, Leaving, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace,
    WorkspaceId,
};

use stencil_ui::css::Property;

use crate::calm_tests::row;
use crate::tests::Screen;

const WORKS: Mark = Mark::Working { work: Work::Write };
const LONG: &str = "May I change the till too, and with it all of the receipts of the last year?";

/// In which space each is, what it is called, how it stands, what it says, and how many minutes ago.
type Session = (&'static str, &'static str, Mark, &'static str, i64);

const MINE: [Session; 8] = [
    ("Website", "Fix the login on Safari", WORKS, "Writing login.ts", 3),
    ("Shop", "Prices for the summer", Mark::Fresh, "The prices are in.", 9),
    ("Shop", "Receipt one cent off", Mark::Asks, LONG, 2),
    ("Home", "Token usage of last week", Mark::Seen, "", 50),
    ("Shop", "Plan for the spring market", Mark::Seen, "", 60),
    ("Website", "Dark mode for the settings", Mark::Seen, "", 300),
    ("Shop", "Labels for the honey jars", Mark::Seen, "", 400),
    ("Shop", "Count the jars", Mark::Seen, "", 3000),
];
const DESKTOP: [Session; 5] = [
    ("Home", "Family tree", WORKS, "Writing tree.md", 1),
    ("Home", "Gift for the new year", Mark::Seen, "", 1320),
    ("Shop", "Letter to all customers", Mark::Seen, "", 120),
    ("Website", "Tax for the last quarter", Mark::Seen, "", 200),
    ("Website", "Search finds typos", Mark::Seen, "", 260),
];
const ROAD: &str = "ssh:desktop";
/// Pinned, and the one in a group of the person: their folder has no head over them.
const PINNED: &str = "Plan for the spring market";
const GROUPED: &str = "Letter to all customers";
const SETTLED: &str = "Count the jars";

/// A list like a real one, with two lines: two folders, three in no project, and two computers. `away`: one of them is.
fn a_list(away: bool) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = crate::nova::now();
    for (road, all) in [(HERE, &MINE[..]), (ROAD, &DESKTOP[..])] {
        let spaces = ["Home", "Shop", "Website"].map(|name| {
            let mut it = Workspace::new(WorkspaceId::new(), name.into(), None, now);
            it.rev = 1;
            it
        });
        let mut rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).collect();
        for &(space, name, ref mark, line, ago) in all {
            let (space, at) = (spaces.iter().find(|it| it.name == space).unwrap().id, now - ago * 60_000);
            let mut it = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), at);
            it.times.note(mark, at);
            (it.rev, it.mark, it.line) = (1, mark.clone(), line.into());
            (it.pinned, it.group) = (name == PINNED, (name == GROUPED).then(|| "Launch".into()));
            (it.settled, it.settled_at) = (name == SETTLED, (name == SETTLED).then_some(at));
            rows.push(Row::Thing(it));
        }
        s.window.nova.act(|d| {
            if road != HERE {
                let (id, system, version) = (HostId::new(), "windows".into(), "1".into());
                let host =
                    Host { id, name: "Desktop".into(), system, laptop: false, made: Some(Made::Desktop), version };
                d.link(road);
                d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            }
            d.hear(road, Down::Rows { rev: 1, rows, anew: road != HERE });
            d.show_lines(Lines::Two);
        });
    }
    s.until("they stand there", |s| s.window.nova.desk.left().len() > 6);
    s.window.nova.act(|d| {
        let closed = (0..).map_while(|at| d.group(at)).filter(|it| !it.open).map(|it| it.name.to_owned());
        closed.collect::<Vec<_>>().iter().for_each(|name| d.fold_group(name));
    });
    s.over_nothing();
    s.run(500.0);
    if away {
        goes(&mut s, false);
    }
    s
}

/// The other computer says that it goes to sleep, or its line breaks and a minute later there is none yet.
fn goes(s: &mut Screen, silent: bool) {
    let now = crate::nova::now();
    s.window.nova.act(|d| {
        d.time(now - 5 * 60_000);
        d.hear(ROAD, Down::Bye { words: if silent { nova_model::COMING } else { nova_model::AWAY }.into() });
        d.time(now - 4 * 60_000);
        d.time(now);
    });
    s.run(500.0);
}

fn road(name: &str) -> &'static str {
    if DESKTOP.iter().any(|it| it.1 == name) { ROAD } else { HERE }
}

/// It stands like that from now on.
fn turns(s: &mut Screen, name: &str, mark: Mark, line: &str) {
    let mut it = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    (it.rev, it.mark, it.line) = (it.rev + 1, mark, line.into());
    let changed = Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(road(name), changed));
    s.run(500.0);
}

fn words(s: &Screen, name: &str, what: &str) -> Vec<String> {
    let all = s.window.ui.query_all_in(row(s, name), what).unwrap();
    all.into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

/// At work or at rest, here or elsewhere, also where that computer is away: the folder at the left where the name begins, the
/// computer at the right where the row ends, and each row as high as the other.
#[test]
fn every_open_session_has_its_second_line() {
    for away in [false, true] {
        let mut s = a_list(away);
        let here = s.window.nova.desk.nick(0);
        let open = MINE.iter().map(|it| (it, &*here)).chain(DESKTOP.iter().map(|it| (it, "Desktop")));
        // What one says that asks, or that has something new, has that line.
        let open = open.filter(|(it, _)| it.1 != SETTLED && !matches!(it.2, Mark::Asks | Mark::Fresh));
        let mut count = 0;
        for (&(space, name, ..), computer) in open {
            let about = format!("{name}, away: {away}");
            let it = row(&s, name);
            assert_eq!((s.rect(it)[3], words(&s, name, ".works-in").len()), (58.0, 1), "{about}");
            assert_eq!(words(&s, name, ".far-name"), [computer], "{about}");
            let [left, top, wide, _] = s.rect(it);
            let [first, second, title, far] = [".first", ".works-in", ".name", ".far"].map(|of| s.rect(s.part(it, of)));
            assert_eq!((first[1] - top, second[1] - top), (9.0, 32.0), "{about}");
            // Those in a folder stand under its head, which says that name for all of them.
            let headed = !s.window.ui.query_all_in(it, "[id^='in-']").unwrap().is_empty() && name != GROUPED;
            if !headed {
                assert_eq!(words(&s, name, ".where-it-works"), [space], "{about}");
                let folder = s.rect(s.part(it, ".where-it-works"));
                assert!((folder[0] - title[0]).abs() < 0.6, "{about}: {folder:?} under {title:?}");
                assert!((far[0] + far[2] - (left + wide - 12.0)).abs() < 0.6, "{about}: {far:?}");
            } else {
                assert!((far[0] - title[0]).abs() < 0.6, "{about}: {far:?} under {title:?}");
            }
            count += 1;
        }
        assert_eq!(count, 10);
    }
}

/// "Almost like disconnected": a row lost its second line, its height and the name of its computer when that one fell asleep. Only
/// the sign of it is another one now, in the same place, as bright as the words beside it.
#[test]
fn a_computer_that_goes_changes_its_sign_and_nothing_else_of_the_row() {
    for silent in [false, true] {
        let mut s = a_list(false);
        let all = |s: &mut Screen| s.all(".list .session").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let parts = |s: &mut Screen, name: &str| {
            let it = row(s, name);
            let [name, second, sign, far] = [".name", ".works-in", ".far .ico", ".far-name"].map(|of| s.part(it, of));
            let [name, second, sign, far] = [name, second, sign, far].map(|it| s.rect(it));
            ([name[0], name[1]], second, sign, far)
        };
        let (rows, before) = (all(&mut s), DESKTOP.map(|it| parts(&mut s, it.1)));
        goes(&mut s, silent);
        assert_eq!(all(&mut s), rows, "silent: {silent}");
        for (it, before) in DESKTOP.iter().zip(before) {
            let about = format!("{}, silent: {silent}", it.1);
            assert_eq!(parts(&mut s, it.1), before, "{about}");
            assert_eq!(
                (words(&s, it.1, ".far-name"), words(&s, it.1, ".moon").len()),
                (vec!["Desktop".into()], 0),
                "{about}"
            );
            // The moon, or the mark that nobody knows.
            let marks = [".far .gone-mark", ".far .gone-asks"].map(|of| words(&s, it.1, of).len());
            assert_eq!(marks, if silent { [0, 1] } else { [1, 0] }, "{about}");
            let style = |of: &str| &s.window.ui.node(s.part(row(&s, it.1), of)).style().computed;
            assert_eq!(style(".far .ico").number(Property::Opacity).unwrap_or(1.0), 1.0, "{about}");
            assert_eq!(style(".far .ico").color(Property::Color), style(".far-name").color(Property::Color), "{about}");
        }
    }
}

/// What came or what is asked has the second line for itself, so the sign stands beside the time there.
#[test]
fn a_row_whose_second_line_is_for_its_words_has_that_sign_beside_the_time() {
    let mut s = a_list(false);
    let name = "Gift for the new year";
    turns(&mut s, name, Mark::Asks, LONG);
    goes(&mut s, false);
    assert_eq!((words(&s, name, ".moon .gone-is").len(), words(&s, name, ".far").len()), (1, 0));
}

/// What is settled is its name and the day, as before.
#[test]
fn what_is_settled_stays_at_one_line() {
    let mut s = a_list(false);
    s.press("#settled");
    s.run(600.0);
    assert_eq!((s.rect(row(&s, SETTLED))[3], words(&s, SETTLED, ".works-in").len()), (36.0, 0));
}

/// Where one begins to work or ends it, each row stands where it stood, with the pointer in the list and without it.
#[test]
fn nothing_in_the_list_moves_when_a_session_begins_or_ends_its_work() {
    for under in [false, true] {
        let mut s = a_list(false);
        if under {
            s.over(row(&s, "Token usage of last week"));
            s.run(500.0);
        }
        let all = |s: &mut Screen| s.all(".list .session").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let before = all(&mut s);
        for mark in [WORKS, Mark::Seen] {
            turns(&mut s, PINNED, mark.clone(), "");
            assert_eq!(all(&mut s), before, "{mark:?}, under the pointer: {under}");
        }
    }
}

/// The pointer goes over the slim list, and the keys make it whole under it. A tile is 36 high, and no row stays as high as that.
#[test]
fn a_list_that_becomes_whole_under_the_pointer_has_both_lines() {
    let mut s = a_list(false);
    s.window.nova.act(|d| d.make_slim(true));
    s.run(600.0);
    let tile = s.all(".list .session")[3];
    s.over(tile);
    s.run(300.0);
    s.window.nova.act(|d| d.make_slim(false));
    s.run(600.0);
    s.over(row(&s, "Token usage of last week"));
    s.run(300.0);
    for it in MINE.iter().chain(&DESKTOP).filter(|it| !matches!(it.2, Mark::Asks) && it.1 != SETTLED) {
        let high = s.rect(row(&s, it.1))[3];
        assert_eq!((high, words(&s, it.1, ".works-in").len()), (58.0, 1), "{}", it.1);
    }
}

/// "No project should have a default folder name still." Who helps stands before the computer there, as beside any folder.
#[test]
fn a_session_in_no_project_says_home_in_the_list_and_on_its_card() {
    let mut s = a_list(false);
    helped(&mut s, "Family tree");
    let it = row(&s, "Family tree");
    let whole = s.rect(it);
    let [title, folder, crew, far] = [".name", ".where-it-works", ".crew", ".far"].map(|of| s.rect(s.part(it, of)));
    assert!((folder[0] - title[0]).abs() < 0.6, "{folder:?} under {title:?}");
    assert!(
        crew[0] + crew[2] < far[0] && (far[0] + far[2] - (whole[0] + whole[2] - 12.0)).abs() < 0.6,
        "{crew:?} {far:?}"
    );
    s.over(it);
    s.run(900.0);
    assert_eq!(s.each(".about-says")[0], "Home");
    s.over_nothing();
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.run(500.0);
    assert!(words(&s, "Gift for the new year", ".works-in")[0].starts_with("Home"));
    assert!(!s.text().contains("No project"), "{}", s.text());
}

/// Where the project of another one stands under its box.
#[test]
fn a_session_in_no_project_says_home_at_its_foot() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let foot = format!("#says-folder-{}", s.window.nova.here().unwrap());
    assert_eq!(s.each(&foot), ["Home"]);
}

/// In the box of a new one and in the list that opens there it is the same word. A folder of the person that is called Home is
/// another one, and says where it lies.
#[test]
fn where_one_chooses_no_project_is_home_too() {
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    assert_eq!(s.says(".box .word"), "Home", "where it goes when nobody chooses");
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let own = s.folder().join("mine").join("Home");
    std::fs::create_dir_all(&own).unwrap();
    s.window.nova.act(|d| d.make_project(0, "Home", Some(own.to_string_lossy().into_owned())));
    s.press("#new-tab");
    s.run(300.0);
    assert_eq!(s.says(".box .word"), "Home");
    s.press(".box .word");
    s.run(400.0);
    let all: Vec<_> =
        s.each(".folder-name").into_iter().zip(s.each(".folder-where")).filter(|it| it.0 == "Home").collect();
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().any(|it| it.1 == "Nova's own folder") && all.iter().any(|it| it.1.contains("mine")), "{all:?}");
    assert_eq!(s.all(".folder-now").len(), 1, "one of them is where it goes");
    s.types("home");
    s.run(200.0);
    assert!(s.each(".folder-where").iter().any(|it| it == "Nova's own folder"), "{:?}", s.each(".folder-where"));
    assert!(!s.text().contains("No project"), "{}", s.text());
}

/// A second computer that looks the same goes too. The question has the line, and the name of its computer is on the card.
#[test]
fn a_question_keeps_its_line_when_two_computers_that_look_the_same_are_away() {
    let mut s = a_list(false);
    let name = "Letter to all customers";
    turns(&mut s, name, Mark::Asks, LONG);
    goes(&mut s, false);
    let stood = s.rect(row(&s, name))[3];
    assert!(stood > 58.0, "{stood}");
    let now = crate::nova::now();
    s.window.nova.act(|d| {
        let (id, system, version) = (HostId::new(), "windows".into(), "1".into());
        let host = Host { id, name: "Attic".into(), system, laptop: false, made: Some(Made::Desktop), version };
        d.link("ssh:attic");
        d.hear("ssh:attic", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("ssh:attic", Down::Rows { rev: 1, rows: vec![], anew: true });
        d.hear("ssh:attic", Down::Bye { words: nova_model::AWAY.into() });
        d.time(now);
    });
    s.run(500.0);
    assert!(words(&s, "Family tree", ".far-name")[0].contains("Desktop"), "both are away and look the same");
    assert_eq!((words(&s, name, ".asks-whole"), s.rect(row(&s, name))[3]), (vec![LONG.to_owned()], stood));
    assert_eq!(s.window.ui.query_all_in(row(&s, name), ".gone-is").unwrap().len(), 1, "its sign is still there");
}

/// Nobody read its answer yet, and then it went on at the other computer.
#[test]
fn one_that_went_on_elsewhere_says_where_also_while_nobody_read_it() {
    let mut s = a_list(false);
    let name = "Prices for the summer";
    let mut it = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let (id, system, version) = (s.window.nova.desk.host_on(ROAD).unwrap(), "windows".into(), "1".into());
    let host = Host { id, name: "Desktop".into(), system, laptop: false, made: Some(Made::Desktop), version };
    it.elsewhere = Some(Box::new(Elsewhere { host, nick: None, thing: ThingId::new(), way: Leaving::Went }));
    it.rev += 1;
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }));
    s.run(500.0);
    assert_eq!(words(&s, name, ".works-in"), ["Continued on Desktop"]);
}

/// One more, who helps this one.
fn helped(s: &mut Screen, name: &str) {
    let of = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let mut it = Thing::new(ThingId::new(), of.workspace, of.kind, "Names of the cousins".into(), of.touched);
    it.times.note(&WORKS, of.touched);
    (it.rev, it.mark, it.from, it.inside) = (of.rev + 1, WORKS, Some(of.id), true);
    let changed = Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(road(name), changed));
    s.run(500.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_two_lines() {
    for ground in ["black", "night"] {
        for (silent, name) in [(None, "1-there"), (Some(false), "2-asleep"), (Some(true), "3-no-answer")] {
            let mut s = a_list(false);
            helped(&mut s, "Family tree");
            silent.into_iter().for_each(|it| goes(&mut s, it));
            s.window.nova.act(|d| {
                d.set("frame", ground);
                d.make_left(Some(285));
            });
            s.shots(&format!("two-lines-{ground}-{name}"), &[(1440.0, 900.0)], 700.0);
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_talk_in_no_project() {
    for ground in ["black", "night"] {
        let mut s = Screen::new();
        s.until("agents", |s| s.all(".agents-come").is_empty());
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("no-project-{ground}-1-new"), &[(1440.0, 900.0)], 500.0);
        s.say("say The tree has four branches now.");
        s.until("an answer", |s| s.says(".answer").contains("four") && s.window.nova.desk.running().is_empty());
        s.shots(&format!("no-project-{ground}-2-foot"), &[(1440.0, 900.0)], 500.0);
        s.press("#new-tab");
        s.press("#new-project");
        s.shots(&format!("no-project-{ground}-3-choose"), &[(1440.0, 900.0)], 700.0);
    }
}
