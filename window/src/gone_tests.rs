//! A computer that is away is a sign and not a sentence: the same one at every place, with since when and what it means under
//! the pointer and for who has the screen read aloud. `NOVA_PICTURES=<folder>` draws them, run with `--ignored`.

use nova_desk::{Ground, HERE, Lines, View};
use nova_model::{
    Down, Host, HostId, Kind, Mark, Ms, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
};
use stencil_ui::NodeId;

use crate::looks_tests::wears;
use crate::tests::Screen;

const ROAD: &str = "ssh:studio";
const SAYS: &str = "Studio is away, last seen 5 min ago. What you send waits here until it is back";
/// All that a window has open, and what belongs to a row that is hidden is not read.
const SIGNS: &str = ".gone";

/// Two sessions on a Mac Studio, one at work with two that help it and one that rests. Then it goes, `ago` before now.
fn studio(ago: Ms) -> (Screen, ThingId, ThingId) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let (now, space) = (crate::nova::now(), WorkspaceId::new());
    let new = |name: &str, mark, line: &str| Thing {
        mark,
        line: line.into(),
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - 40 * 60_000)
    };
    let run = Mark::Working { work: Work::Run };
    let works = new("Opening hours for the spring", run, "Running npm test");
    let rests = new("Labels for the honey jars", Mark::Seen, "The labels are printed.");
    let helps = ["Check the addresses", "Write the letter"].map(|name| Thing {
        from: Some(works.id),
        inside: true,
        ..new(name, run, "Reading hours.md")
    });
    let (one, two) = (works.id, rests.id);
    let mut rows = vec![Row::Workspace(Workspace::new(space, "Shop".into(), None, now))];
    rows.extend(helps.into_iter().chain([works, rests]).map(Row::Thing));
    let host = Host {
        id: HostId::new(),
        name: "Mac Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 9, rows, anew: true });
        d.go(View::Thing(one));
        d.hear(ROAD, Down::Items { thing: one, rev: 9, items: vec![], older: Some(false), anew: true });
        d.time(now - ago);
        d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() });
        d.time(now);
    });
    s.run(400.0);
    (s, one, two)
}

/// What stands under the pointer on it: its own title, or that of the nearest thing around it.
fn title(s: &Screen, node: NodeId) -> String {
    let ui = &s.window.ui;
    ui.inclusive_ancestors(node)
        .find_map(|it| ui.attr(it, "title")?.text().map(|it| it.to_string()))
        .unwrap_or_default()
}

/// What is heard of it: the label of the line that it stands in, else its own.
fn heard(s: &Screen, node: NodeId) -> String {
    let ui = &s.window.ui;
    let label = |it: NodeId| ui.attr(it, "aria-label")?.text().map(|it| it.to_string());
    let line = ui.closest(node, "button").and_then(label);
    let own = ui.query_all_in(node, "[aria-label]").unwrap_or_default().first().copied().and_then(label);
    line.or(own).unwrap_or_default()
}

/// The signs within `place`: each says "Studio" and nothing else, is heard whole, and has its drawing and its mark.
fn signs(s: &Screen, place: &str) -> usize {
    let all = s.all(&format!("{place} {SIGNS}"));
    for &it in &all {
        assert_eq!(s.window.ui.text_content(it).trim(), "Studio", "{place}");
        assert_eq!(s.window.ui.query_all_in(it, ".ico").unwrap().len(), 2, "{place}: its own sign and one small mark");
        assert!(heard(s, it).contains(SAYS), "{place} is heard as {:?}", heard(s, it));
    }
    all.len()
}

/// Under the pointer.
fn told(s: &Screen, place: &str) {
    for it in s.all(&format!("{place} {SIGNS}")) {
        assert_eq!(title(s, it), SAYS, "{place}");
    }
}

/// The line at the bottom, the box, the two that help and the session in the list: each has the sign, and none a sentence.
#[test]
fn a_computer_that_is_away_is_one_sign_at_every_place() {
    let (mut s, _, rests) = studio(5 * 60_000 + 20_000);
    s.watch();
    s.until("those who help", |s| s.all(".helps").len() == 2);
    s.run(400.0);
    assert_eq!((signs(&s, ".foot"), signs(&s, ".talk-gone"), signs(&s, ".helps")), (1, 1, 2), "{}", s.text());
    [".foot", ".talk-gone", ".helps"].iter().for_each(|it| told(&s, it));
    assert_eq!(s.says(".foot-away").trim(), "Studio");
    let line = s.says(".talk-gone");
    assert!(line.contains("Your words wait here"), "at the box it is about what one sends now: {line}");
    assert!(!s.text().contains("is away"), "a sentence is left: {}", s.text());
    assert!(s.all(".edge-light, .send.stops, .talk-gone .shines").is_empty(), "nothing goes on there");

    // One that rests waits for that computer as well.
    s.window.nova.act(|d| d.go(View::Thing(rests)));
    s.run(400.0);
    assert_eq!(signs(&s, ".talk-gone"), 1);
    assert!(s.says(".talk-gone").contains("Your words wait here"));

    // It is back, and nothing of it stays.
    let host = Host {
        id: s.window.nova.desk.host_on(ROAD).unwrap(),
        name: "Mac Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 10, rows: vec![], anew: false });
    });
    s.run(400.0);
    assert!(s.all(&format!("{SIGNS}, .foot-away, .talk-gone")).is_empty(), "{}", s.text());
}

/// In the list the computer below a session is that sign, so its end says when something came last. With one line there is no
/// computer below, and the sign of one that was at work stands at the end.
#[test]
fn in_the_list_the_computer_of_a_session_is_that_sign() {
    let (mut s, works, rests) = studio(5 * 60_000 + 20_000);
    for lines in [Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for id in [works, rests] {
            assert_eq!(signs(&s, &format!(".session:has(#side-{id}) .far")), 1, "{lines:?}");
        }
        assert!(s.each(".session .end").iter().all(|it| it != "Away"), "{:?}", s.each(".session .end"));
        // The card beside it says the rest, and not another one over that.
        assert!(s.all(".session .gone [title], .session .gone[title]").is_empty());
    }
    s.window.nova.act(|d| d.show_lines(Lines::One));
    s.run(400.0);
    let end = |id| format!(".session:has(#side-{id}) .end");
    assert_eq!((signs(&s, &end(works)), signs(&s, &end(rests))), (1, 0));
    s.over(s.one(&format!("#side-{works}")));
    s.run(700.0);
    assert!(s.says("#about").contains(SAYS), "{}", s.says("#about"));
    assert!(!s.says("#about").contains("Away"), "{}", s.says("#about"));
}

/// The list of all who help, a new tab, a new session that is to go there, and what is connected.
#[test]
fn the_pages_have_that_sign_too() {
    let (mut s, works, _) = studio(5 * 60_000 + 20_000);
    s.window.nova.act_then_type(|d| d.view_beside(works, View::Helpers(works)));
    s.run(500.0);
    assert_eq!(signs(&s, ".helpers-word"), 2, "{:?}", s.each(".helpers-word"));
    told(&s, ".helpers-word");

    s.press("#new-tab");
    s.run(500.0);
    let ends = signs(&s, ".goes-when");
    assert!(ends > 0 && !s.each(".goes-when").contains(&"Away".into()), "{:?}", s.each(".goes-when"));
    let thing = s.window.nova.desk.front().thing().unwrap();
    let at = s.window.nova.desk.own_computers().iter().find(|it| it.1.road == Some(ROAD)).unwrap().0;
    s.window.nova.act(|d| d.choose_computer(thing, at));
    s.run(300.0);
    assert_eq!(signs(&s, ".word-computer"), 1);
    s.press(".word-computer");
    s.run(300.0);
    assert!(s.each(".pop:not(.closing) .mi").iter().any(|it| it.contains("Studio") && it.contains("Away")));
    s.key(stencil_ui::Key::Escape, Default::default());

    s.press("#connections");
    s.run(500.0);
    let mark = ".plug-computer .gone-mark";
    assert_eq!(s.all(mark).len(), 1, "the row of that computer has the mark on its picture");
}

/// One sits at this computer, so of it only the engine is gone, and that stays a sentence.
#[test]
fn the_computer_one_sits_at_has_no_such_sign() {
    let mut s = Screen::new();
    s.window.nova.act(|d| d.hear(HERE, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(300.0);
    assert!(s.all(SIGNS).is_empty() && s.says(".foot-away") == nova_model::AWAY, "{}", s.says(".foot-away"));
}

#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn pictures() {
    let (mut s, works, rests) = studio(5 * 60_000 + 20_000);
    s.watch();
    s.until("those who help", |s| s.all(".helps").len() == 2);
    for ground in Ground::ALL {
        s.window.nova.act(|d| d.go(View::Thing(works)));
        wears(&mut s, ground);
        let look = ground.key();
        for wide in [900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.shot(&format!("away-{look}-{wide}-talk"));
        }
        for (lines, name) in [(Lines::One, "one"), (Lines::Three, "three"), (Lines::Two, "two")] {
            s.window.nova.act(|d| d.show_lines(lines));
            s.over(s.one(&format!("#side-{rests}")));
            s.run(900.0);
            s.shot(&format!("away-{look}-1440-list-{name}"));
        }
        let sign = s.one(".talk-gone .gone");
        s.over(sign);
        s.run(1200.0);
        s.shot(&format!("away-{look}-1440-card"));
        s.over_nothing();
        s.press("#new-tab");
        for wide in [900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(500.0);
            s.shot(&format!("away-{look}-{wide}-new"));
        }
        s.press("#connections");
        s.run(600.0);
        s.shot(&format!("away-{look}-1440-connected"));
        s.press("#connections");
        s.run(400.0);
    }
}
