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

fn mac(id: HostId) -> Host {
    let (name, system) = ("Mac Studio".into(), "macos".into());
    Host { id, name, system, laptop: false, made: None, version: "1".into() }
}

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
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(
            ROAD,
            Down::Welcome { protocol: PROTOCOL, host: mac(HostId::new()), start: StartId::new(), nova: ThingId::new() },
        );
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

/// What a place lacks. All of them are looked at before one is red, so it names each.
#[derive(Default)]
struct Lacks(Vec<String>);

impl Lacks {
    fn so(&mut self, what: &str, is: bool, found: impl std::fmt::Debug) {
        if !is {
            self.0.push(format!("{what}: {found:?}"));
        }
    }

    /// So many signs stand in `place`: each says "Studio" and nothing else, is heard whole, and has its drawing and its mark.
    /// `card`: since when stands under the pointer on it. In the list the card of the session says it.
    fn signs(&mut self, s: &Screen, place: &str, many: usize, card: bool) {
        let all = s.all(&format!("{place} .gone"));
        self.so(place, all.len() == many, s.each(place));
        for it in all {
            let (words, icons) = (s.window.ui.text_content(it), s.window.ui.query_all_in(it, ".ico").unwrap().len());
            self.so(place, words.trim() == "Studio" && icons == 2, (words, icons));
            self.so(&format!("{place} is heard"), heard(s, it).contains(SAYS), heard(s, it));
            // Its mark is half of its drawing wherever it stands, and its name ends where the sign does.
            let ui = &s.window.ui;
            let [icon, mark] = [".gone-is > .ico:first-child", ".gone-mark"].map(|what| s.seen(s.part(it, what)));
            self.so(
                &format!("the mark in {place}"),
                mark[2] <= 8.0 && icon[2] >= 13.0 && icon[2] <= 17.0,
                (icon, mark),
            );
            // One line of the list has only the sign, as there the name of the session needs the room.
            let (name, one) = (s.part(it, ".gone-in > :last-child"), place.ends_with(".end"));
            self.so(&format!("the name in {place}"), (s.seen(name)[2] > 0.0) != one, s.seen(name));
            let name = if one { s.part(it, ".gone-is") } else { name };
            let end = |it: NodeId| s.seen(it)[0] + s.seen(it)[2];
            let style = &ui.node(name).style().computed;
            let air = style.length(stencil_ui::css::Property::PaddingRight);
            let past = air.map_or(0.0, |it| it.resolve(&style.length_context(0.0)));
            self.so(
                &format!("the end of the name in {place}"),
                (end(name) - past - end(it)).abs() < if one { 2.0 } else { 1.0 },
                (end(name), end(it)),
            );
            let title = title(s, it);
            self.so(&format!("the pointer on {place}"), if card { title == SAYS } else { title.is_empty() }, title);
        }
    }

    fn end(self) {
        assert!(self.0.is_empty(), "{:#?}", self.0);
    }
}

/// The line at the bottom, the box and the two that help: each has the sign, and none a sentence.
#[test]
fn a_computer_that_is_away_is_one_sign_at_every_place() {
    let (mut s, _, rests) = studio(5 * 60_000 + 20_000);
    let mut lacks = Lacks::default();
    s.watch();
    s.until("those who help", |s| s.all(".helps").len() == 2);
    s.run(400.0);
    lacks.signs(&s, ".foot", 1, true);
    lacks.signs(&s, ".talk-gone", 1, true);
    lacks.signs(&s, ".helps", 2, true);
    lacks.signs(&s, ".says-computers", 1, true);
    // Nothing of this talk came before it went.
    let later = s.each(".talk-later").iter().any(|it| it.contains("The conversation shows when it is back"));
    lacks.signs(&s, ".talk-later", 1, true);
    lacks.so("a talk that is not here says when", later, s.each(".talk-later"));
    lacks.so("only the sign at the bottom", s.says(".foot-away").trim() == "Studio", s.says(".foot-away"));
    let waits = |s: &Screen| s.each(".talk-gone").iter().any(|it| it.contains("Your words wait here"));
    lacks.so("at the box it is about what one sends now", waits(&s), s.each(".talk-gone"));
    lacks.so("no sentence is left", !s.text().contains("is away"), s.text());
    lacks.so("nothing goes on there", s.all(".edge-light, .send.stops, .talk-gone .shines").is_empty(), "a light");

    s.window.nova.act(|d| d.go(View::Thing(rests)));
    s.run(400.0);
    lacks.signs(&s, ".talk-gone", 1, true);
    lacks.so("one that rests waits for it as well", waits(&s), s.each(".talk-gone"));

    let id = s.window.nova.desk.host_on(ROAD).unwrap();
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host: mac(id), start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 10, rows: vec![], anew: false });
    });
    s.run(400.0);
    lacks.so("it is back, and nothing of it stays", s.all(".gone, .foot-away, .talk-gone").is_empty(), s.text());
    lacks.end();
}

/// In the list the computer below a session is that sign, so its end says when something came last. With one line there is no
/// computer below, and the sign stands at the end, also of one that rests: since 31 December nothing pushes it out.
#[test]
fn in_the_list_the_computer_of_a_session_is_that_sign() {
    let (mut s, works, rests) = studio(5 * 60_000 + 20_000);
    let mut lacks = Lacks::default();
    let part = |id: ThingId, part: &str| format!(".session:has(#side-{id}) {part}");
    for lines in [Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for id in [works, rests] {
            lacks.signs(&s, &part(id, ".far"), 1, false);
        }
        let ends = s.each(".session .end");
        lacks.so("its end says a time", ends.iter().all(|it| it != "Away"), ends);
        let line = heard(&s, s.one(&format!("#side-{works}")));
        lacks.so("it is heard once", !line.contains("Away"), line);
    }
    s.window.nova.act(|d| d.show_lines(Lines::One));
    s.run(400.0);
    lacks.signs(&s, &part(works, ".end"), 1, false);
    lacks.signs(&s, &part(rests, ".end"), 1, false);
    s.over(s.one(&format!("#side-{works}")));
    s.run(700.0);
    let card = s.says("#about");
    lacks.so("the card of the session", card.contains(SAYS) && !card.contains("Away"), card);
    lacks.end();
}

/// The list of all who help, a new tab, a new session that is to go there, and what is connected.
#[test]
fn the_pages_have_that_sign_too() {
    let (mut s, works, _) = studio(5 * 60_000 + 20_000);
    let mut lacks = Lacks::default();
    s.window.nova.act_then_type(|d| d.view_beside(works, View::Helpers(works)));
    s.run(500.0);
    lacks.signs(&s, ".helpers-word", 2, true);

    // What is open in a tab is not offered there.
    s.window.nova.act(|d| d.close_all());
    s.run(300.0);
    s.press("#new-tab");
    s.run(500.0);
    let (away, next) =
        (s.seen(s.one(".foot-away .gone")), s.seen(s.all(".foot-says .foot-number .ico, #foot .foot-number .ico")[0]));
    lacks.so("air before the numbers", next[0] - away[0] - away[2] > 14.0, (away, next));
    let ends = s.each(".goes-when");
    lacks.so("a new tab", !s.all(".goes-when .gone").is_empty() && !ends.contains(&"Away".into()), ends);
    let thing = s.window.nova.desk.front().thing().unwrap();
    let at = s.window.nova.desk.own_computers().iter().find(|it| it.1.road == Some(ROAD)).unwrap().0;
    s.window.nova.act(|d| d.choose_computer(thing, at));
    s.run(300.0);
    lacks.signs(&s, ".word-computer", 1, true);
    s.press(".word-computer");
    s.run(300.0);
    let rows = s.each(".pop:not(.closing) .mi");
    lacks.so("its menu", rows.iter().any(|it| it.contains("Studio") && it.contains("Away")), rows);
    s.key(stencil_ui::Key::Escape, Default::default());

    s.press("#connections");
    s.run(500.0);
    let marks: Vec<_> = s.all(".plug-computer .gone-mark").into_iter().map(|it| s.seen(it)[2]).collect();
    lacks.so("the picture of that computer in Connections has the mark", marks.len() == 1 && marks[0] <= 9.0, marks);
    lacks.end();
}

/// What stands here is a copy, and it works on another computer. When that one is away it is the same sign, and as nothing
/// goes there until it is back nobody hears that their words wait.
#[test]
fn a_session_that_works_elsewhere_has_the_sign_of_that_computer() {
    let (mut s, works, _) = studio(5 * 60_000);
    let id = s.window.nova.desk.host_on(ROAD).unwrap();
    let mut it = s.window.nova.desk.thing(works).unwrap().clone();
    let host = Host { name: "Mac mini".into(), ..mac(HostId::new()) };
    let away = Some(crate::nova::now() - 5 * 60_000 - 20_000);
    it.on = Some(Box::new(nova_model::afar::On { host, nick: None, away, lost: false }));
    it.rev = 20;
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host: mac(id), start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 20, rows: vec![Row::Thing(it)], anew: false });
        d.show_lines(Lines::Two);
    });
    s.run(500.0);
    let says = "Mini is away, last seen 5 min ago";
    assert_eq!(s.each(&format!(".session:has(#side-{works}) .far .gone")), ["Mini"], "{}", s.text());
    assert_eq!((s.each(".talk-gone"), s.each(".talk-gone .gone")), (vec!["Mini".into()], vec!["Mini".into()]));
    assert_eq!(title(&s, s.one(".talk-gone .gone")), says);
    let line = heard(&s, s.one(&format!("#side-{works}")));
    assert!(line.contains(says) && !line.contains("waits here"), "{line}");
    assert!(s.all(".foot-away").is_empty(), "the one that it came from is there");
}

/// One sits at this computer, so of it only the engine is gone, and that stays a sentence.
#[test]
fn the_computer_one_sits_at_has_no_such_sign() {
    let mut s = Screen::new();
    s.window.nova.act(|d| d.hear(HERE, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(300.0);
    assert!(s.all(".gone").is_empty() && s.says(".foot-away") == nova_model::AWAY, "{}", s.says(".foot-away"));
    // Also where somebody asks for the sign without looking whether it is that one.
    let it = s.window.nova.desk.absent_at(HERE).unwrap();
    let root = s.window.ui.root();
    let node = crate::signs::gone(&mut s.window.ui, root, &it, true);
    assert_eq!((s.window.ui.text_content(node), s.all(".gone").len()), (nova_desk::words::ENGINE_AWAY.into(), 0));
}

/// Nova itself is on that computer, and it is away: beside its name in the list, and in what its page shows of now.
#[test]
fn where_nova_itself_is_away_it_is_that_sign_too() {
    let mut s = Screen::new();
    let now = crate::nova::now();
    let (id, space, host) = (ThingId::new(), WorkspaceId::new(), mac(HostId::new()));
    let its = Thing { mark: Mark::Seen, ..Thing::new(id, space, Kind::Thread { pick: None }, "Nova".into(), now) };
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: id });
        d.hear(ROAD, Down::Rows { rev: 9, rows: vec![Row::Thing(its)], anew: true });
        d.time(now - 5 * 60_000 - 20_000);
        [ROAD, HERE].map(|road| d.hear(road, Down::Bye { words: nova_model::AWAY.into() }));
        d.time(now);
    });
    assert_eq!(s.window.nova.desk.nova(), Some(id));
    s.run(300.0);
    let root = s.window.ui.root();
    let page = crate::control::now::draw(&mut s.window.ui, root, &s.window.nova);
    s.run(100.0);
    let mut lacks = Lacks::default();
    lacks.signs(&s, ".nova-says", 1, true);
    lacks.signs(&s, ".now-rests", 1, true);
    lacks.end();
    s.window.ui.remove(page);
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
            s.over_nothing();
            s.run(500.0);
            s.over(s.one(&format!("#side-{rests}")));
            s.run(900.0);
            assert_eq!(s.all("#about").len(), 1);
            s.shot(&format!("away-{look}-1440-list-{name}"));
        }
        let sign = s.one(".talk-gone .gone");
        s.over(sign);
        s.run(1500.0);
        // The kit draws it beside the window.
        assert!(stencil_kit::TooltipLayer::default().sync(&mut s.window.ui), "it has a card");
        s.run(400.0);
        s.shot(&format!("away-{look}-1440-card"));
        let card = s.one(".tooltip");
        s.window.ui.remove(card);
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
