//! "Turned double lines on here, and for some reason I'm seeing single lines": with two lines every open session has both.

use nova_desk::{HERE, Lines};
use nova_model::computer::Kind as Made;
use nova_model::{
    Down, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
};

use crate::calm_tests::row;
use crate::tests::Screen;

const WORKS: Mark = Mark::Working { work: Work::Write };
const LONG: &str = "May I change the till too, and with it all of the receipts of the last year?";

/// In which space each is, what it is called, how it stands, what it says, and how many minutes ago.
type Session = (&'static str, &'static str, Mark, &'static str, i64);

const MINE: [Session; 9] = [
    ("Website", "Fix the login on Safari", WORKS, "Writing login.ts", 3),
    ("Home", "Family tree", WORKS, "Writing tree.md", 1),
    ("Shop", "Prices for the summer", Mark::Fresh, "The prices are in.", 9),
    ("Shop", "Receipt one cent off", Mark::Asks, LONG, 2),
    ("Home", "Token usage of last week", Mark::Seen, "", 50),
    ("Shop", "Plan for the spring market", Mark::Seen, "", 60),
    ("Website", "Dark mode for the settings", Mark::Seen, "", 300),
    ("Shop", "Labels for the honey jars", Mark::Seen, "", 400),
    ("Shop", "Count the jars", Mark::Seen, "", 3000),
];
const DESKTOP: [Session; 4] = [
    ("Home", "Gift for the new year", Mark::Seen, "", 1320),
    ("Shop", "Letter to all customers", Mark::Seen, "", 120),
    ("Website", "Tax for the last quarter", Mark::Seen, "", 200),
    ("Website", "Search finds typos", Mark::Seen, "", 260),
];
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
    for (road, all) in [(HERE, &MINE[..]), ("ssh:desktop", &DESKTOP[..])] {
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
            if road != HERE && away {
                d.time(now - 5 * 60_000);
                d.hear(road, Down::Bye { words: nova_model::AWAY.into() });
                d.time(now);
            }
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
    s
}

/// It stands like that from now on.
fn turns(s: &mut Screen, name: &str, mark: Mark) {
    let mut it = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    (it.rev, it.mark) = (it.rev + 1, mark);
    let changed = Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(HERE, changed));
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
        for (&(space, name, ref mark, ..), computer) in open {
            let about = format!("{name}, away: {away}");
            let it = row(&s, name);
            assert_eq!((s.rect(it)[3], words(&s, name, ".works-in").len()), (58.0, 1), "{about}");
            assert_eq!(words(&s, name, ".far-name"), [computer], "{about}");
            let [left, top, wide, _] = s.rect(it);
            let [first, second, title, far] = [".first", ".works-in", ".name", ".far"].map(|of| s.rect(s.part(it, of)));
            assert_eq!((first[1] - top, second[1] - top), (9.0, 32.0), "{about}");
            // Those at rest in a folder stand under its head, which says that name for all of them.
            let headed = *mark == Mark::Seen && ![PINNED, GROUPED].contains(&name);
            if space != "Home" && !headed {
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
            turns(&mut s, PINNED, mark.clone());
            assert_eq!(all(&mut s), before, "{mark:?}, under the pointer: {under}");
        }
    }
}

/// Who helps stood alone at the right, with nothing before them.
#[test]
fn where_no_folder_is_named_the_computer_begins_the_line_also_beside_those_who_help() {
    let mut s = a_list(false);
    helped(&mut s, "Family tree");
    let it = row(&s, "Family tree");
    let whole = s.rect(it);
    let [title, far, crew] = [".name", ".far", ".crew"].map(|of| s.rect(s.part(it, of)));
    assert!((far[0] - title[0]).abs() < 0.6, "{far:?} under {title:?}");
    assert!((crew[0] + crew[2] - (whole[0] + whole[2] - 12.0)).abs() < 0.6, "{crew:?} ends {whole:?}");
}

/// One more, who helps this one.
fn helped(s: &mut Screen, name: &str) {
    let of = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let mut it = Thing::new(ThingId::new(), of.workspace, of.kind, "Names of the cousins".into(), of.touched);
    it.times.note(&WORKS, of.touched);
    (it.rev, it.mark, it.from, it.inside) = (of.rev + 1, WORKS, Some(of.id), true);
    let changed = Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(HERE, changed));
    s.run(500.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_two_lines() {
    for ground in ["black", "night"] {
        for away in [false, true] {
            let mut s = a_list(away);
            helped(&mut s, "Family tree");
            s.window.nova.act(|d| {
                d.set("frame", ground);
                d.make_left(Some(285));
            });
            s.shots(&format!("two-lines-{ground}{}", if away { "-away" } else { "" }), &[(1440.0, 900.0)], 700.0);
        }
    }
}
