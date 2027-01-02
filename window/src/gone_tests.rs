//! A computer that is away is a sign and not a sentence: the same one at every place, with since when and what it means under
//! the pointer and for who has the screen read aloud. `NOVA_PICTURES=<folder>` draws them, run with `--ignored`.

use nova_desk::{Ground, HERE, Lines, Out, View};
use nova_model::{
    Down, Get, Got, Host, HostId, Kind, Mark, Ms, PROTOCOL, Row, StartId, Thing, ThingId, Up, Work, Workspace,
    WorkspaceId,
};
use stencil_ui::NodeId;

use crate::looks_tests::wears;
use crate::tests::Screen;

const ROAD: &str = "ssh:studio";
const SAYS: &str = "Studio is offline, last seen 5 min ago. Messages will be sent when it's back online";

fn mac(id: HostId) -> Host {
    let (name, system) = ("Mac Studio".into(), "macos".into());
    Host { id, name, system, laptop: false, made: None, version: "1".into() }
}

/// Two sessions on a Mac Studio, one at work with two that help it and one that rests. Then it goes, `ago` before now.
fn studio(ago: Ms) -> (Screen, ThingId, ThingId) {
    goes(ago, false)
}

/// `silent`: it says nothing, its line only breaks, and a minute later there is none yet.
fn goes(ago: Ms, silent: bool) -> (Screen, ThingId, ThingId) {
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
        d.hear(ROAD, Down::Bye { words: if silent { nova_model::COMING } else { nova_model::AWAY }.into() });
        if silent {
            d.time(now - ago + 60_000);
        }
        d.time(now);
    });
    s.run(400.0);
    (s, one, two)
}

/// No line to it comes about, and nobody knows why. It may be awake, so no place says that it is away or asleep, and no sign of
/// it has the small moon.
#[test]
fn of_a_computer_that_only_does_not_answer_nobody_says_that_it_is_away_or_asleep() {
    let (mut s, works, rests) = goes(5 * 60_000 + 20_000, true);
    let mut lacks = Lacks::default();
    let looks = |lacks: &mut Lacks, s: &Screen, place: &str| {
        let ui = &s.window.ui;
        let mut all = vec![s.text()];
        for name in ["title", "aria-label"] {
            let said = |it| Some(ui.attr(it, name)?.text()?.to_string());
            all.extend(s.all(&format!("[{name}]")).into_iter().filter_map(said));
        }
        lacks.so(
            place,
            all.iter().any(|it| it.contains("isn't responding") || it.contains("Not responding")),
            "nobody says it",
        );
        let no = ["is offline", "Offline", "asleep"];
        let wrong: Vec<_> = no.iter().filter(|no| all.iter().any(|it| it.contains(**no))).collect();
        lacks.so(place, wrong.is_empty(), (wrong, &all));
        lacks.so(place, s.all(".gone-mark").is_empty(), "a moon");
    };
    s.watch();
    s.until("those who help", |s| s.all(".helps").len() == 2);
    s.run(400.0);
    lacks.so("the line over the box", s.all(".talk-relay .gone-is").len() == 1, s.each(".talk-relay"));
    looks(&mut lacks, &s, "a session");
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.over_nothing();
        s.run(500.0);
        s.over(s.one(&format!("#side-{rests}")));
        s.run(900.0);
        lacks.so("the card", s.all("#about .about-gone .gone-is").len() == 1, s.each("#about"));
        looks(&mut lacks, &s, "the list and its card");
    }
    s.over_nothing();
    s.window.nova.act_then_type(|d| d.view_beside(works, View::Helpers(works)));
    s.run(500.0);
    looks(&mut lacks, &s, "the page of helpers");

    s.window.nova.act(|d| d.close_all());
    s.run(300.0);
    s.press("#new-tab");
    s.run(500.0);
    looks(&mut lacks, &s, "a new tab and the foot");
    let thing = s.window.nova.desk.front().thing().unwrap();
    let at = s.window.nova.desk.own_computers().iter().find(|it| it.1.road == Some(ROAD)).unwrap().0;
    s.window.nova.act(|d| d.choose_computer(thing, at));
    s.run(300.0);
    s.press(".word-computer");
    s.run(300.0);
    let rows = s.each(".pop:not(.closing) .mi");
    lacks.so("its menu", rows.iter().any(|it| it.contains("Studio") && it.contains("Not responding")), rows);
    looks(&mut lacks, &s, "the menu of computers");
    s.key(stencil_ui::Key::Escape, Default::default());

    s.press("#connections");
    s.run(500.0);
    let row = s.each(".shop-yours .shop-line:has(.gone-is)");
    lacks.so("its row in Connections", row.len() == 1 && row[0].contains("Not responding"), row);
    looks(&mut lacks, &s, "Connections");
    lacks.end();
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
            let name = s.part(it, ".gone-in > :last-child");
            let end = |it: NodeId| s.seen(it)[0] + s.seen(it)[2];
            let style = &ui.node(name).style().computed;
            let air = style.length(stencil_ui::css::Property::PaddingRight);
            let past = air.map_or(0.0, |it| it.resolve(&style.length_context(0.0)));
            self.so(
                &format!("the end of the name in {place}"),
                (end(name) - past - end(it)).abs() < 1.0,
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

/// In a session one line over the box says who is away and what that means, and nothing else in the window says it once more: not
/// those who help there, not the line under the box, not the foot. In the list its small sign stays (decided 67). It says so in
/// the words that a message that waits has under it: "Your words wait here" told nobody what happens to them (decided 119).
#[test]
fn a_computer_that_is_away_is_said_once_in_its_session() {
    let (mut s, _, rests) = studio(5 * 60_000 + 20_000);
    let mut lacks = Lacks::default();
    s.watch();
    s.until("those who help", |s| s.all(".helps").len() == 2);
    s.run(400.0);
    let once = |lacks: &mut Lacks, s: &Screen| {
        lacks.so(
            "one line",
            s.each(".talk-relay") == ["Studio is offlineMessages will be sent when it's back online"],
            s.each(".talk-relay"),
        );
        lacks.so("with its sign", s.all(".talk-relay .gone-mark").len() == 1, s.all(".talk-relay .gone-mark"));
        lacks.so(
            "under the pointer since when",
            title(s, s.one(".talk-relay b")) == SAYS,
            title(s, s.one(".talk-relay b")),
        );
        lacks.so("nothing to press", s.all(".talk-relay button").is_empty(), s.each(".talk-relay button"));
        let said = s.text().matches("is offline").count();
        lacks.so("no other sentence", said == 1 && s.all(".foot-away").is_empty(), (said, s.each(".foot-away")));
        let signs = s.all(".gone-mark").len() - s.all(".session .gone-mark").len();
        lacks.so("no other sign but in the list", signs == 1, signs);
        lacks.so("in the list", s.all(".session .gone-mark").len() == 2, s.all(".session .gone-mark"));
        let under = s.says(".says-computers");
        lacks.so("under the box its whole name", under == "Mac Studio", under);
        lacks.so("nothing goes on there", s.all(".edge-light, .send.stops, .talk-now .shines").is_empty(), "a light");
    };
    once(&mut lacks, &s);
    // Those who help have their names and since when, without a light. Who hears one is told all of it.
    lacks.so("each says since when", s.all(".helps .helper-time .clock").len() == 2, s.each(".helps"));
    lacks.so("and no word beside that", s.each(".helps .helper-now").concat().is_empty(), s.each(".helps .helper-now"));
    for it in s.all(".helps .helper-now") {
        lacks.so("a helper is heard whole", heard(&s, it).contains(SAYS), heard(&s, it));
    }
    // Nothing of this talk came before it went.
    lacks.so(
        "a talk that is not here says when",
        s.each(".talk-later") == ["The session loads when Studio is back online"],
        s.each(".talk-later"),
    );

    s.window.nova.act(|d| d.go(View::Thing(rests)));
    s.run(400.0);
    once(&mut lacks, &s);

    // With something else in front nobody says it but the foot, in words as in 0.0.10 (decided 50).
    s.press("#new-tab");
    s.run(400.0);
    let foot = s.each(".foot-away");
    lacks.so("the foot", foot == ["Mac Studio is offline. Messages will be sent when it's back online"], foot);
    s.window.nova.act(|d| d.go(View::Thing(rests)));
    s.run(400.0);

    let id = s.window.nova.desk.host_on(ROAD).unwrap();
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host: mac(id), start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 10, rows: vec![], anew: false });
    });
    s.run(400.0);
    lacks.so("it is back, and nothing of it stays", s.all(".gone, .foot-away, .talk-relay").is_empty(), s.text());
    lacks.end();
}

/// A session here has sent a helper to a computer that is away now. Its talk stands in the page of helpers beside the session, or
/// by itself: over its box stands one line, and nothing at the foot.
#[test]
fn a_helper_that_is_looked_at_says_it_once_as_well() {
    let (mut s, there, _) = studio(5 * 60_000);
    let now = crate::nova::now();
    let new = |space, name: &str| Thing {
        mark: Mark::Seen,
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now)
    };
    let here = Workspace::new(WorkspaceId::new(), "Till".into(), None, now);
    let boss = new(here.id, "Prices");
    let helper = Thing { from: Some(boss.id), ..new(s.window.nova.desk.thing(there).unwrap().workspace, "Honey") };
    let (of, id) = (boss.id, helper.id);
    let host = mac(s.window.nova.desk.host_on(ROAD).unwrap());
    s.window.nova.act(|d| {
        d.hear(HERE, Down::Rows { rev: 9_000, rows: vec![Row::Workspace(here), Row::Thing(boss)], anew: false });
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 10, rows: vec![Row::Thing(helper)], anew: false });
        d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() });
        d.go(View::Thing(of));
        d.view_beside(of, View::Helpers(of));
    });
    s.run(400.0);
    let says = |s: &Screen| (s.each(".talk-relay"), s.each(".foot-away"));
    let (line, foot) = (
        "Studio is offlineMessages will be sent when it's back online",
        "Mac Studio is offline. Messages will be sent when it's back online",
    );
    // No talk of that computer is in sight in the list.
    assert_eq!(says(&s), (vec![], vec![foot.to_owned()]), "in the list: {}", s.text());
    s.window.nova.act(|d| d.looks_at_helper(of, Some(id)));
    s.run(400.0);
    assert_eq!(says(&s), (vec![line.to_owned()], vec![]), "in the page of helpers: {}", s.text());
    s.window.nova.act(|d| d.go(View::Thing(id)));
    s.run(400.0);
    assert_eq!(says(&s), (vec![line.to_owned()], vec![]), "by itself: {}", s.text());
}

/// While it asks something the question has the place of that line, so the foot says who is away.
#[test]
fn a_question_that_is_open_leaves_it_to_the_foot() {
    let (mut s, _, rests) = studio(5 * 60_000);
    s.window.nova.act(|d| d.go(View::Thing(rests)));
    s.run(100.0);
    let options = ["Small", "Large"].map(|it| nova_model::Choice { label: it.into(), note: String::new() }).to_vec();
    let ask = nova_model::Ask {
        id: nova_model::AskId::new(),
        kind: nova_model::AskKind::Choice { options, many: false, free: true },
        text: "Which jars?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: nova_model::AskState::Open,
    };
    let item = nova_model::Item {
        id: nova_model::ItemId(ask.id.0),
        thing: rests,
        n: 1,
        rev: 11,
        at: crate::nova::now(),
        run: None,
        stands: None,
        body: nova_model::Body::Ask(ask),
    };
    let mut it = s.window.nova.desk.thing(rests).unwrap().clone();
    (it.mark, it.rev) = (Mark::Asks, 11);
    let id = s.window.nova.desk.host_on(ROAD).unwrap();
    // Its talk is asked for once the computer is there.
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host: mac(id), start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 11, rows: vec![Row::Thing(it)], anew: false });
    });
    s.run(100.0);
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Items { thing: rests, rev: 11, items: vec![item], older: Some(false), anew: true });
    });
    s.run(100.0);
    s.window.nova.act(|d| d.hear(ROAD, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(400.0);
    assert!(s.text().contains("Which jars?") && s.all(".talk-relay").is_empty(), "{}", s.text());
    assert_eq!(s.each(".foot-away"), ["Mac Studio is offline. Messages will be sent when it's back online"]);
}

/// In the list it is that sign, with one line at the end of the row and with two and three where the computer stands else. With
/// two its name stays beside it. What was at work says since when its computer is away. The card of the session has its name.
#[test]
fn in_the_list_the_computer_of_a_session_is_that_sign() {
    let (mut s, works, rests) = studio(5 * 60_000 + 20_000);
    let mut lacks = Lacks::default();
    let part = |id: ThingId, part: &str| format!(".session:has(#side-{id}) {part}");
    for (lines, place) in [(Lines::One, ".moon"), (Lines::Two, ".far"), (Lines::Three, ".far")] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for id in [works, rests] {
            let row = part(id, "");
            let icons = s.all(&part(id, &format!("{place} .gone-is .ico"))).len();
            let all = s.all(&part(id, ".gone-is")).len();
            lacks.so(&format!("{lines:?}: one sign with its mark"), icons == 2 && all == 1, (icons, all));
            let names = s.each(&row).concat().contains("Studio");
            lacks.so(&format!("{lines:?}: its name only with two"), names == (lines == Lines::Two), s.each(&row));
        }
        let ends = [works, rests].map(|id| s.says(&part(id, ".end")));
        lacks.so(&format!("{lines:?}: its end says since when"), ends == ["5 min", "40 min"], ends);
        let line = heard(&s, s.one(&format!("#side-{works}")));
        lacks.so("it is heard once", line.contains(SAYS) && !line.contains("Offline"), line);
    }
    s.window.nova.act(|d| d.show_lines(Lines::One));
    s.run(400.0);
    s.over(s.one(&format!("#side-{works}")));
    s.run(700.0);
    let card = s.says("#about");
    lacks.so("the card of the session", card.contains(SAYS) && card.contains("Offline"), card);
    lacks.end();
}

/// Of two that are away and look the same the sign says of neither which it is, so their names stand there.
#[test]
fn two_that_are_away_and_look_the_same_have_their_names_in_the_list() {
    let (mut s, works, _) = studio(5 * 60_000);
    let row = format!(".session:has(#side-{works})");
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.run(400.0);
    assert!(!s.says(&row).contains("Studio"), "{}", s.says(&row));
    let now = crate::nova::now();
    s.window.nova.act(|d| {
        d.link("ssh:other");
        let host = Host { name: "Attic".into(), made: Some(nova_model::computer::Kind::Studio), ..mac(HostId::new()) };
        d.hear("ssh:other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("ssh:other", Down::Rows { rev: 1, rows: vec![], anew: true });
        d.hear("ssh:other", Down::Bye { words: nova_model::AWAY.into() });
        d.time(now);
    });
    s.run(400.0);
    assert!(s.says(&row).contains("Studio"), "{}", s.says(&row));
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
    let ends = s.each(".goes-when");
    lacks.so("a new tab", !s.all(".goes-when .gone").is_empty() && !ends.contains(&"Offline".into()), ends);
    let thing = s.window.nova.desk.front().thing().unwrap();
    let at = s.window.nova.desk.own_computers().iter().find(|it| it.1.road == Some(ROAD)).unwrap().0;
    s.window.nova.act(|d| d.choose_computer(thing, at));
    s.run(300.0);
    lacks.signs(&s, ".word-computer", 1, true);
    s.press(".word-computer");
    s.run(300.0);
    let rows = s.each(".pop:not(.closing) .mi");
    lacks.so("its menu", rows.iter().any(|it| it.contains("Studio") && it.contains("Offline")), rows);
    s.key(stencil_ui::Key::Escape, Default::default());

    s.press("#connections");
    s.run(500.0);
    let marks: Vec<_> = s.all(".shop-line .gone-mark").into_iter().map(|it| s.seen(it)[2]).collect();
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
    let says = "Mini is offline, last seen 5 min ago";
    assert_eq!(s.all(&format!(".session:has(#side-{works}) .far .gone-is")).len(), 1, "{}", s.text());
    assert_eq!(
        (s.each(".talk-relay"), title(&s, s.one(".talk-relay b"))),
        (vec!["Mini is offline".into()], says.into())
    );
    let line = heard(&s, s.one(&format!("#side-{works}")));
    assert!(line.contains(says) && !line.contains("Your message is queued here. It sends automatically"), "{line}");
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
        s.over(s.one(".talk-relay b"));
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

/// Desktop does not answer since `ago`, and what it began here goes on: six helpers of a session of which this one never heard.
fn sent_from_desktop(ago: Ms) -> (Screen, Vec<ThingId>, ThingId) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = crate::nova::now();
    let (there, here) =
        ["Shop", "Till"].map(|name| Workspace::new(WorkspaceId::new(), name.into(), None, now - ago)).into();
    let new = |space, name: &str, mark, line: &str| Thing {
        mark,
        line: line.into(),
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - 5 * 60_000)
    };
    let (run, boss) = (Mark::Working { work: Work::Run }, ThingId::new());
    let names = [
        ("Check the addresses", run, "Running npm test"),
        ("Write the letter", run, "Editing letter.md"),
        ("Test the till", Mark::Asks, "Which printer should I use?"),
        ("Draw the labels", run, "Reading labels.svg"),
        ("Count the jars", Mark::Fresh, "212 jars in three sizes"),
        ("Sort the photos", run, "Reading photos"),
    ];
    let helpers = names.map(|(name, mark, line)| Thing { from: Some(boss), ..new(here.id, name, mark, line) });
    let own = new(here.id, "Prices for the spring", Mark::Seen, "All prices are in.");
    let known = new(there.id, "Opening hours", Mark::Seen, "They stand on the page now.");
    let (ids, mine) = (helpers.iter().map(|it| it.id).collect(), own.id);
    let host = |id| Host { name: "Desktop".into(), system: "windows".into(), version: "0.0.13".into(), ..mac(id) };
    let (host, start) = (host(HostId::new()), StartId::new());
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.time(now - ago - 1_000);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 9, rows: vec![Row::Workspace(there), Row::Thing(known)], anew: true });
        // That was all of its list, and what it began since is not in it.
        for out in d.take() {
            if let Out::Say { road, up: Up::Get { id, get: Get::Older { .. } } } = out
                && road == ROAD
            {
                d.hear(ROAD, Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
            }
        }
        d.time(now - ago);
        d.hear(ROAD, Down::Bye { words: nova_model::COMING.into() });
        d.time(now - ago + 60_000);
        d.time(now);
        let rows = [Row::Workspace(here)].into_iter().chain(helpers.into_iter().chain([own]).map(Row::Thing));
        d.hear(HERE, Down::Rows { rev: 9_000, rows: rows.collect(), anew: false });
        d.go(View::Thing(mine));
    });
    s.run(600.0);
    (s, ids, boss)
}

/// They stood there as six sessions of the person, and nobody knew where they came from.
#[test]
fn helpers_of_a_computer_that_does_not_answer_stand_under_one_line() {
    let (mut s, all, boss) = sent_from_desktop(11 * 60_000);
    let lines = |s: &Screen| all.iter().filter(|it| !s.all(&format!("#side-{it}, #in-{it}")).is_empty()).count();
    let head = "[id=\"group-Helpers for Desktop\"]";
    assert!(s.says(head).starts_with("Helpers for Desktop"), "{}", s.text());
    let whole = s.window.ui.attr(s.one(head), "title").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(whole.as_deref(), Some(nova_desk::words::HELP_UNSEEN));
    let name = s.one(&format!("{head} .fades"));
    assert!(s.window.ui.scroll_size(name).w <= s.rect(name)[2] + 1.0, "the name of the computer is cut off");
    assert_eq!(lines(&s), 1, "only who asks is seen: {}", s.text());
    assert!(!s.all(&format!("#in-{}", all[2])).is_empty());
    // It is no group: nothing can be done with it but to open it.
    s.press_with(s.one(head), stencil_ui::PointerButton::Secondary);
    s.run(300.0);
    assert!(!s.text().contains("Remove group"), "{}", s.text());
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(300.0);
    // No file, page or letter is let go there, and it lights up for none.
    for on in [s.one(head), s.one(".group-head .stuck")] {
        let at = s.middle(on);
        let below = crate::gives::under(&mut s.window.ui, at);
        assert!(below.is_none(), "{below:?}");
    }
    s.press(head);
    s.run(600.0);
    assert_eq!(lines(&s), 6, "{}", s.text());
    s.press(head);
    s.run(600.0);
    assert_eq!(lines(&s), 1, "{}", s.text());
    // It answers, and they are with their session.
    let space = s.window.nova.desk.projects().iter().find(|it| it.name == "Shop").unwrap().id;
    let host = Host { name: "Desktop".into(), ..mac(s.window.nova.desk.host_on(ROAD).unwrap()) };
    let rests = Mark::Working { work: Work::Think };
    let now = crate::nova::now();
    let boss = Thing { mark: rests, ..Thing::new(boss, space, Kind::Thread { pick: None }, "Spring".into(), now) };
    s.window.nova.act(|d| {
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 10, rows: vec![Row::Thing(boss.clone())], anew: false });
    });
    s.run(900.0);
    assert!(s.all(head).is_empty() && lines(&s) == 0, "{}", s.text());
    assert!(!s.all(&format!("#side-{}", boss.id)).is_empty(), "{}", s.text());
}

/// The list, and the two places where that computer has a line of its own.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_computer_that_does_not_answer_and_of_its_helpers() {
    let (mut s, all, _) = sent_from_desktop(11 * 60_000);
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.run(700.0);
    s.still("755-8-1-list");
    if let Some(head) = s.all("[id^=\"group-Helpers\"]").first().copied() {
        s.press_with(head, stencil_ui::PointerButton::Primary);
        s.run(700.0);
        s.still("755-8-2-list-open");
        assert!(!s.all(&format!("#in-{}", all[5])).is_empty());
    }
    s.sheet("computers");
    s.run(700.0);
    s.still("755-8-3-computers");
    s.key(stencil_ui::Key::Escape, Default::default());
    s.sheet("connected");
    if let Some(to) = s.all(".shop [aria-label=\"Computers\"]").first().copied() {
        s.window.ui.scroll_into_view(to, stencil_ui::ScrollBlock::Start);
    }
    s.run(700.0);
    s.still("755-8-4-connections");
}

/// Since when it does not answer stands in Connections, and is over with its first word.
#[test]
fn nothing_of_when_it_was_seen_stays_in_connections_once_it_is_back() {
    let (mut s, ..) = sent_from_desktop(11 * 60_000);
    s.sheet("connected");
    s.run(600.0);
    let hints = |s: &Screen| {
        let all =
            s.all("[title]").into_iter().filter_map(|it| Some(s.window.ui.attr(it, "title")?.text()?.into_owned()));
        all.filter(|it| it.starts_with("Last seen")).collect::<Vec<_>>()
    };
    assert_eq!(hints(&s), ["Last seen 11 min ago, with Nova 0.0.13"]);
    assert!(s.text().contains("Not responding, last seen 11 min ago"), "{}", s.text());
    let host = Host { name: "Desktop".into(), ..mac(s.window.nova.desk.host_on(ROAD).unwrap()) };
    let (start, nova) = (StartId::new(), ThingId::new());
    s.window.nova.act(|d| d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start, nova }));
    s.run(600.0);
    assert!(hints(&s).is_empty() && !s.text().contains("last seen"), "{:?} {}", hints(&s), s.text());
}
