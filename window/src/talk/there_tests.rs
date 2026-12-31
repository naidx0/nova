//! From a step of the work to the very place, on the computer that has it. Nobody stands at the end of that road but the
//! test. What the engine and the lending window there do is tested in `nova-host/tests/lends.rs`.

use nova_desk::View;
use nova_model::tools::{Did, LENT, What};
use nova_model::{
    Act, Body, Call, CallState, Down, Ended, Get, Got, Host, HostId, InFront, Item, ItemId, Kind, LentId, Mark, No,
    NoCode, PROTOCOL, Place, Profile, Relay, Row, RunId, StartId, Thing, ThingId, Tool, Up, Why, Workspace,
    WorkspaceId,
};

use crate::tests::Screen;

const ROAD: &str = "other";

struct There {
    s: Screen,
    host: Host,
    talk: ThingId,
    /// A page of that computer.
    page: ThingId,
    lent: LentId,
}

fn did(what: What, name: &str, thing: Option<ThingId>) -> Did {
    Did {
        what,
        thing,
        name: name.into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    }
}

impl There {
    /// A session on Studio that read a file, a page on which one has to sign in, and a window that was lent to it.
    fn new() -> Self {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        let (space, talk, page, lent) = (WorkspaceId::new(), ThingId::new(), ThingId::new(), LentId::new());
        let host = Host {
            id: HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let project = Row::Workspace(Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) });
        let thing = |id, kind, name: &str| Thing { rev: 1, ..Thing::new(id, space, kind, name.into(), 1) };
        let thread = thing(talk, Kind::Thread { pick: None }, "Review");
        let kind = Kind::Page { url: "https://bank.example/".into(), profile: Profile::Mine };
        let bank = Thing { from: Some(talk), with: Some(talk), ..thing(page, kind, "Bank") };
        let (read, run) = (Tool::Read, RunId::new());
        let bodies = [
            Body::Call(Call { tool: read, target: "notes.md".into(), state: CallState::Done, ..Call::default() }),
            Body::Did(Did { sign_in: Some(true), ..did(What::Read, "Bank", Some(page)) }),
            Body::Did(Did { leads: Some(format!("{LENT}{}", lent.0)), ..did(What::Read, "Order form", None) }),
            Body::Words { text: "There it is.".into(), done: true },
            Body::Ended(Ended { why: Why::Done, took: 34_000, ..Ended::default() }),
        ];
        let at = crate::nova::now() - 600_000;
        let items = bodies.into_iter().zip(1..).map(|(body, n)| {
            let (id, run) = (ItemId::new(), Some(run));
            Item { id, thing: talk, n, rev: 5, at: at + n as i64, run, stands: None, body }
        });
        let items: Vec<_> = items.collect();
        let welcome =
            Down::Welcome { protocol: PROTOCOL, host: host.clone(), start: StartId::new(), nova: ThingId::new() };
        s.window.nova.act(|d| {
            d.link(ROAD);
            d.hear(ROAD, welcome);
            d.hear(ROAD, Down::Rows { rev: 1, rows: vec![project, Row::Thing(thread), Row::Thing(bank)], anew: true });
            let no = || No { code: NoCode::Missing, words: String::new() };
            (1..99).for_each(|id| d.hear(ROAD, Down::Got { id, got: Err(no()) }));
            d.go(View::Thing(talk));
        });
        s.run(48.0);
        s.window.nova.act(|d| {
            d.hear(ROAD, Down::Items { thing: talk, rev: 5, items, older: Some(false), anew: true });
            d.stand(talk, u64::MAX);
        });
        s.run(400.0);
        super::read_tests::opens_all(&mut s);
        s.press(".told-quiet");
        s.run(400.0);
        Self { s, host, talk, page, lent }
    }

    /// One press on the step that says this.
    fn press(&mut self, says: &str) {
        self.s.window.nova.asked.clear();
        let lines = self.s.all(":is(.work-line, .told-line)");
        let line = lines.into_iter().find(|it| self.s.window.ui.text_content(*it).contains(says));
        let line = line.unwrap_or_else(|| panic!("no {says} in {}", self.s.text()));
        self.s.press_with(line, stencil_ui::PointerButton::Primary);
        self.s.run(100.0);
    }

    /// What was asked for since the last press, that has to do with it.
    fn asks(&self) -> Option<(u64, Get)> {
        let asked = self.s.window.nova.asked.iter().filter_map(|up| match up {
            Up::Get { id, get: get @ (Get::File { .. } | Get::Show { .. }) } => Some((*id, get.clone())),
            _ => None,
        });
        asked.last()
    }

    fn hears(&mut self, id: u64, got: Result<Got, No>) -> String {
        self.s.window.nova.hear(ROAD, vec![Down::Got { id, got }]);
        self.s.run(48.0);
        self.note()
    }

    fn note(&self) -> String {
        self.s.window.nova.note().unwrap_or_default().to_owned()
    }
}

fn no(code: NoCode, words: &str) -> Result<Got, No> {
    Err(No { code, words: words.into() })
}

/// The table of the issue: the right computer, one that is off, the wrong one, a yes that was taken back meanwhile, and a
/// sign-in that is needed there. Each says in one short line what to do.
#[test]
fn a_press_on_a_step_goes_to_the_very_place_or_says_what_to_do() {
    let mut a = There::new();
    let (talk, page, lent) = (a.talk, a.page, a.lent);
    a.s.in_all_looks("steps");
    a.s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    a.s.run(400.0);
    let front = a.s.window.nova.desk.front();
    let things = a.s.window.nova.desk.things().count();

    // The right one: its file, its lent window.
    a.press("notes.md");
    assert!(matches!(a.asks(), Some((_, Get::File { thing, ref name, .. })) if thing == talk && name == "notes.md"));
    a.press("Order form");
    let (id, get) = a.asks().expect("Studio is asked");
    assert_eq!(get, Get::Show { thing: talk, what: InFront::Lent(lent) });
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "In front on Studio now");
    // It is lent from a window of Nova at a third one.
    a.press("Order form");
    let id = a.asks().unwrap().0;
    assert_eq!(a.hears(id, Ok(Got::Shown(Some("Till".into())))), "In front on Till now");

    // A sign-in is needed there: the page comes in front there, and nothing is asked for here.
    a.press("Bank");
    let (id, get) = a.asks().expect("Studio is asked");
    assert_eq!(get, Get::Show { thing: talk, what: InFront::Page(page) });
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Open on Studio now. Sign in there");
    assert_eq!(a.s.window.nova.desk.front(), front, "the page of a bank does not open here");
    a.press("Bank");
    let id = a.asks().unwrap().0;
    let shut = "Nova is not open on Studio. Open it there first";
    assert_eq!(a.hears(id, no(NoCode::Late, &format!("{shut}."))), shut);

    // Taken back meanwhile, and a Nova there from before this.
    a.press("Order form");
    let id = a.asks().unwrap().0;
    assert_eq!(a.hears(id, no(NoCode::Missing, "It is not lent any more.")), "It is not lent any more");
    a.press("Order form");
    let id = a.asks().unwrap().0;
    assert_eq!(a.hears(id, no(NoCode::Invalid, "This host is too old for that.")), "Update Nova on Studio first");
    // Only the computer that was asked can say so, and only of the last press.
    a.press("Order form");
    let old = a.asks().unwrap().0;
    let before = a.note();
    a.s.window.nova.hear("here", vec![Down::Got { id: old, got: Ok(Got::Shown(None)) }]);
    a.press("Order form");
    assert_eq!(a.hears(old, Ok(Got::Shown(None))), before);

    // It is off.
    a.s.window.nova.hear(ROAD, vec![Down::Bye { words: "Asleep".into() }]);
    a.s.run(48.0);
    for step in ["notes.md", "Order form", "Bank"] {
        a.press(step);
        assert_eq!((a.asks(), a.note()), (None, "Studio is away".into()), "{step}");
    }
    assert_eq!(a.s.window.nova.desk.things().count(), things, "nothing was made here");
}

/// While only the line is made anew nobody knows that Studio is away, so a press waits for that line. Once it is away the press
/// is over.
#[test]
fn a_press_waits_for_a_new_line_and_not_for_a_computer_that_is_away() {
    let mut a = There::new();
    a.s.window.nova.hear(ROAD, vec![Down::Bye { words: nova_model::COMING.into() }]);
    a.s.run(48.0);
    a.press("Order form");
    assert_eq!(a.note(), "", "nobody knows that it is away");
    let (id, get) = a.asks().expect("it waits for the line");
    assert_eq!(get, Get::Show { thing: a.talk, what: InFront::Lent(a.lent) });
    a.s.window.nova.hear(ROAD, vec![Down::Bye { words: nova_model::AWAY.into() }]);
    a.s.run(48.0);
    assert_eq!(a.note(), "Studio is away");
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Studio is away", "nobody waits for it any more");
}

/// The wrong one: only a copy of the session is here, and this window has no way to the computer on which it worked.
#[test]
fn where_there_is_no_way_to_its_computer_the_name_of_that_is_said() {
    let mut a = There::new();
    let row = |rev, on| {
        let it = Thing::new(a.talk, WorkspaceId::new(), Kind::Thread { pick: None }, "Review".into(), 1);
        Row::Thing(Thing { rev, on, ..it })
    };
    let far = Host { id: HostId::new(), name: "Barn".into(), ..a.host.clone() };
    let on = nova_model::afar::On { host: far, nick: None, away: None, lost: false };
    let row = row(9, Some(on.into()));
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev: 9, rows: vec![row], anew: false }));
    a.s.run(48.0);
    for (step, says) in
        [("notes.md", "Its files lie on Barn. Open it there"), ("Order form", "It is on Barn. Open it there")]
    {
        a.press(step);
        assert_eq!((a.asks(), a.note()), (None, says.to_owned()), "{step}");
    }
}

/// The computers at which the work of a stopped helper can go on, as the computer of its session knows them.
fn stopped(a: &mut There, id: ThingId, rev: u64, places: &[(HostId, &str, Option<&str>)]) {
    let talk = a.s.window.nova.desk.thing(a.talk).unwrap().clone();
    let host = Host { id: HostId(uuid::Uuid::from_u128(5)), name: "Barn".into(), ..a.host.clone() };
    let on = nova_model::afar::On { host, nick: None, away: None, lost: false };
    let it = Thing {
        rev,
        from: Some(a.talk),
        on: Some(on.into()),
        mark: Mark::Seen,
        line: nova_model::STOPPED.into(),
        relay: Relay { done: 4, of: 6, next: "Five".into(), ..Relay::default() },
        ..Thing::new(id, talk.workspace, Kind::Thread { pick: None }, "Prices".into(), 1)
    };
    a.s.window.nova.asked.clear();
    a.s.window.nova.act(|d| {
        d.hear(ROAD, Down::Rows { rev, rows: vec![Row::Thing(it)], anew: false });
        d.go(View::Thing(id));
    });
    a.s.run(400.0);
    let asked = a.s.window.nova.asked.iter().filter_map(|up| match up {
        Up::Get { id: n, get: Get::Places(of) } if *of == id => Some(*n),
        _ => None,
    });
    let n = asked.last().expect("Studio is asked where it can go on");
    let place = |it: &(HostId, &str, Option<&str>)| Place { host: it.0, name: it.1.into(), why: it.2.map(Into::into) };
    a.hears(n, Ok(Got::Places(places.iter().map(place).collect())));
    a.s.run(400.0);
}

/// With one other computer there is nothing to choose, so the press says where and does it. With two it opens them, over the
/// line and never over the box. What stands in the way of the only one is said, and there is no press that does nothing.
#[test]
fn with_one_other_computer_a_press_goes_on_and_with_two_one_chooses() {
    let mut a = There::new();
    let (id, attic) = (ThingId::new(), HostId::new());
    let studio = (a.host.id, "Studio", None);
    let button = ".talk-relay [data-does=\"elsewhere\"]";

    stopped(&mut a, id, 9, &[(studio.0, "Studio", Some("does not have this project"))]);
    assert_eq!(a.s.each(".talk-relay button"), [""; 0]);
    let says = "4 of 6 done, next: Five. Studio: does not have this project";
    assert_eq!(a.s.says(".talk-relay .lacks-says"), says);

    stopped(&mut a, id, 10, &[studio, (attic, "Attic", None)]);
    assert_eq!(a.s.each(".talk-relay button"), ["Go on elsewhere"]);
    for wide in [480.0, 860.0, 1440.0] {
        a.s.window.ui.set_viewport(wide, 900.0, 1.0);
        a.s.run(400.0);
        a.s.press(button);
        a.s.run(400.0);
        assert_eq!(a.s.each(".pop:not(.closing) .mi"), ["Studio", "Attic"]);
        let [list, line] = [".pop:not(.closing)", ".talk-relay"].map(|it| a.s.one(it)).map(|it| a.s.rect(it));
        assert!(list[1] + list[3] <= line[1], "{wide}: over the line: {list:?} {line:?}");
        assert!((list[0] + list[2] - line[0] - line[2]).abs() <= 1.0, "{wide}: they end together: {list:?} {line:?}");
        a.s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        a.s.run(400.0);
    }

    stopped(&mut a, id, 11, &[studio]);
    assert_eq!(a.s.each(".talk-relay button"), ["Go on at Studio"]);
    a.s.press(button);
    a.s.run(100.0);
    assert!(a.s.all(".pop:not(.closing) .mi").is_empty());
    let goes = |up: &Up| matches!(up, Up::Do(it) if matches!(it.act, Act::GoOn { thing, on, .. } if thing == id && on == Some(studio.0)));
    assert_eq!(a.s.window.nova.asked.iter().filter(|it| goes(it)).count(), 1);
}

/// The line of a helper says who is away, with its sign. Between that and the box the same sign does not stand once more.
#[test]
fn that_the_computer_of_a_helper_is_away_stands_over_the_box_once() {
    let mut a = There::new();
    let (id, studio) = (ThingId::new(), a.host.id);
    stopped(&mut a, id, 9, &[(studio, "Studio", None)]);
    let mut it = a.s.window.nova.desk.thing(id).unwrap().clone();
    let on = it.on.take().unwrap();
    it.on = Some(Box::new(nova_model::afar::On { away: Some(1), ..*on }));
    it.rev = 10;
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev: 10, rows: vec![Row::Thing(it)], anew: false }));
    a.s.run(400.0);
    assert_eq!((a.s.says(".talk-relay b"), a.s.all(".talk-relay .gone-mark").len()), ("Barn is away".into(), 1));
    assert!(a.s.all(".talk-gone").is_empty(), "the same sign again: {}", a.s.text());
}
