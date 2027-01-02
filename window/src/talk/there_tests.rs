//! From a step of the work to the very place, on the computer that has it. Nobody stands at the end of that road but the
//! test. What the engine and the lending window there do is tested in `nova-host/tests/lends.rs`.

use nova_desk::{Lines, View};
use nova_model::tools::{Did, LENT, What};
use nova_model::{
    Act, Body, Call, CallState, Down, Elsewhere, Ended, Get, Got, Host, HostId, InFront, Item, ItemId, Kind, Lacks,
    Leaving, LentId, Mark, No, NoCode, PROTOCOL, Pick, Place, Profile, Relay, Row, RunId, Said, Sent, StartId, Thing,
    ThingId, Tool, Up, Who, Why, Work, Workspace, WorkspaceId,
};

use crate::nova::WALL;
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
        url: None,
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
        // A file and two pages are no three of a kind, so each has its line there (#755, number 182).
        super::read_tests::opens_all(&mut s);
        Self { s, host, talk, page, lent }
    }

    /// One press on the step that says this.
    fn press(&mut self, says: &str) {
        self.s.window.nova.asked.clear();
        let lines = self.s.all(":is(.work-line, .told-does)");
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
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Opened on Studio");
    // It is lent from a window of Nova at a third one.
    a.press("Order form");
    let id = a.asks().unwrap().0;
    assert_eq!(a.hears(id, Ok(Got::Shown(Some("Till".into())))), "Opened on Till");

    // A sign-in is needed there: the page comes in front there, and nothing is asked for here.
    a.press("Bank");
    let (id, get) = a.asks().expect("Studio is asked");
    assert_eq!(get, Get::Show { thing: talk, what: InFront::Page(page) });
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Opened on Studio. Sign in there");
    assert_eq!(a.s.window.nova.desk.front(), front, "the page of a bank does not open here");
    a.press("Bank");
    let id = a.asks().unwrap().0;
    let shut = "Nova isn't open on Studio. Open it there first";
    assert_eq!(a.hears(id, no(NoCode::Late, &format!("{shut}."))), shut);

    // Taken back meanwhile, and a Nova there from before this.
    a.press("Order form");
    let id = a.asks().unwrap().0;
    assert_eq!(a.hears(id, no(NoCode::Missing, "This window is no longer shared.")), "This window is no longer shared");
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
        assert_eq!((a.asks(), a.note()), (None, "Studio is offline".into()), "{step}");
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
    assert_eq!(a.note(), "Studio is offline");
    assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Studio is offline", "nobody waits for it any more");
}

/// The lid was closed right after the press, or this computer had no net, so nobody knew whether Studio is away. Hours later the
/// window came in front there, and nobody here had heard a word.
#[test]
fn a_press_counts_for_half_a_minute_and_then_it_is_over_and_says_so() {
    for breaks_first in [false, true] {
        for (greets_after, counts) in [(29_999, true), (30_000, false), (2 * 60 * 60_000, false)] {
            let case = format!("the line broke first: {breaks_first}, a new one after {greets_after} ms");
            let mut a = There::new();
            let pressed = crate::nova::now();
            WALL.set(Some(pressed));
            let breaks = |a: &mut There| {
                a.s.window.nova.hear(ROAD, vec![Down::Bye { words: nova_model::COMING.into() }]);
                a.s.run(48.0);
            };
            if breaks_first {
                breaks(&mut a);
            }
            a.press("Order form");
            let first = a.asks().expect("Studio is asked").0;
            if !breaks_first {
                breaks(&mut a);
            }
            assert_eq!(a.note(), "", "{case}: nobody knows anything yet");
            a.s.window.nova.asked.clear();
            WALL.set(Some(pressed + greets_after));
            let (host, start) = (a.host.clone(), StartId::new());
            a.s.window.nova.hear(ROAD, vec![Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId::new() }]);
            a.s.run(48.0);
            if counts {
                let (id, get) = a.asks().expect("the link says it no second time, so the window does");
                assert_ne!(id, first, "{case}");
                assert_eq!(get, Get::Show { thing: a.talk, what: InFront::Lent(a.lent) }, "{case}");
                assert_eq!(a.hears(id, Ok(Got::Shown(None))), "Opened on Studio", "{case}");
            } else {
                assert_eq!((a.asks(), a.note()), (None, "Studio isn't responding".into()), "{case}");
            }
        }
    }
    WALL.set(None);
}

/// Nothing comes over that line any more, and the window that waits is not asleep over it.
#[test]
fn a_press_without_an_answer_says_so_also_when_no_new_line_comes() {
    let mut a = There::new();
    let pressed = crate::nova::now();
    WALL.set(Some(pressed));
    a.press("Order form");
    let at = a.s.window.nova.turn().expect("it wakes for that");
    assert!(at <= a.s.window.nova.clock + 30.0, "{at}");
    WALL.set(Some(pressed + 29_999));
    a.s.run(48.0);
    assert_eq!(a.note(), "");
    WALL.set(Some(pressed + 30_000));
    a.s.run(48.0);
    assert_eq!(a.note(), "Studio isn't responding");
    WALL.set(None);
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
        [("notes.md", "Its files are on Barn. Open it there"), ("Order form", "It's on Barn. Open it there")]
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
    let place = |it: &(HostId, &str, Option<&str>)| Place::new(it.0, it.1, it.2.map(Into::into));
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
    assert_eq!(a.s.each(".talk-relay button"), ["Continue on another computer"]);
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
    assert_eq!(a.s.each(".talk-relay button"), ["Continue on Studio"]);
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
    assert_eq!((a.s.says(".talk-relay b"), a.s.all(".talk-relay .gone-mark").len()), ("Barn is offline".into(), 1));
    assert!(a.s.all(".talk-gone").is_empty(), "the same sign again: {}", a.s.text());
}

/// These helpers of the session stand in line, and the first of them can begin on these computers.
fn wait(a: &mut There, who: &[ThingId], rev: u64, lacks: Lacks, places: &[(HostId, &str, Option<&str>)]) {
    let talk = a.s.window.nova.desk.thing(a.talk).unwrap().clone();
    let what = if lacks == Lacks::Memory { "free memory" } else { "the processor" };
    let row = |(n, id): (usize, &ThingId)| {
        let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        let before = if n == 0 { String::new() } else { format!(", {n} ahead") };
        Row::Thing(Thing {
            rev,
            from: Some(a.talk),
            mark: Mark::Working { work: Work::Think },
            line: format!("Waiting for {what}{before}"),
            waits: true,
            lacks: Some(lacks),
            ..Thing::new(*id, talk.workspace, kind, format!("Prices of shop {}", n + 1), 1 + n as i64)
        })
    };
    let rows = who.iter().enumerate().map(row).collect();
    a.s.window.nova.asked.clear();
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev, rows, anew: false }));
    a.s.run(400.0);
    // Nobody asks twice within a moment, so what is asked now is the last answer that counts.
    let asked: Vec<_> =
        a.s.window
            .nova
            .asked
            .iter()
            .filter_map(|up| match up {
                Up::Get { id, get: Get::Places(_) } => Some(*id),
                _ => None,
            })
            .collect();
    assert!(asked.len() <= 1, "one question for all of them");
    let place = |it: &(HostId, &str, Option<&str>)| Place::new(it.0, it.1, it.2.map(Into::into));
    for id in asked {
        a.hears(id, Ok(Got::Places(places.iter().map(place).collect())));
    }
    a.s.run(400.0);
}

/// Its own page, with the order that it waits to begin with.
fn opens(a: &mut There, id: ThingId) {
    let said = Said {
        by: Who::Me,
        text: "What does a jar of honey cost there?".into(),
        files: vec![],
        pick: None,
        sent: Sent::Waiting,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    let (at, body) = (crate::nova::now(), Body::Said(said));
    let item = Item { id: ItemId::new(), thing: id, n: 1, rev: 2, at, run: None, stands: None, body };
    a.s.window.nova.act(|d| d.go(View::Thing(id)));
    a.s.run(100.0);
    let items = vec![item];
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Items { thing: id, rev: 2, items, older: Some(false), anew: true }));
    a.s.run(400.0);
}

/// What was done since the last look.
fn started(a: &mut There) -> Vec<(ThingId, Option<HostId>)> {
    let all = std::mem::take(&mut a.s.window.nova.asked);
    let start = |up: Up| match up {
        Up::Do(it) => match it.act {
            Act::StartNow { thing, at } => Some((thing, at.map(|it| it.on))),
            _ => None,
        },
        _ => None,
    };
    all.into_iter().filter_map(start).collect()
}

/// Over the box of one that stands in line stands what is missing and how many are before it, what a press on "Start now"
/// means, and that press, in every width. Once it was pressed it is gone.
#[test]
fn one_that_waits_says_what_is_missing_and_starts_with_a_press() {
    let mut a = There::new();
    let who: Vec<_> = (0..3).map(|_| ThingId::new()).collect();
    a.s.window.nova.act(|d| d.go(View::Thing(a.talk)));
    wait(&mut a, &who, 9, Lacks::Memory, &[]);
    opens(&mut a, who[2]);
    let line = ".talk-now";
    assert!(a.s.all(".talk-relay").is_empty(), "one line says all");
    for wide in [400.0, 480.0, 860.0, 1440.0] {
        a.s.window.ui.set_viewport(wide, 900.0, 1.0);
        a.s.run(400.0);
        a.s.still(&format!("waits-{wide}"));
        assert_eq!(a.s.says(&format!("{line} .talk-says")), "Waiting for free memory, 2 ahead");
        // The sign that it has in every list, and it stands still: nobody works.
        let sign = [".held", ".talk-does .glyph"].map(|it| a.s.all(&format!("{line} {it}")).len());
        assert_eq!((sign, a.s.all(&format!("{line} .talk-says.rests")).len()), ([1, 0], 1));
        assert_eq!(a.s.says(&format!("{line} .starts-cost")), "Other apps may slow down");
        assert_eq!(a.s.each(&format!("{line} .helper-starts button")), ["Start now"]);
        let all = [".talk-says", ".starts-cost", ".helper-starts button"]
            .map(|it| a.s.rect(a.s.one(&format!("{line} {it}"))));
        let [_, _, press] = all;
        assert!(all.iter().all(|it| it[2] > 40.0 && it[0] >= 0.0 && it[0] + it[2] <= wide), "{wide}: {all:?}");
        assert!(all[0][2] >= 170.0, "{wide}: what is missing is not cut: {all:?}");
        assert!(
            press[0] > all[1][0] && press[1] < all[1][1] + all[1][3],
            "{wide}: it is said before the press: {all:?}"
        );
    }
    a.s.window.nova.asked.clear();
    a.s.press(&format!("{line} .helper-starts button"));
    a.s.run(100.0);
    assert_eq!(started(&mut a), [(who[2], None)]);
    assert_eq!(a.s.each(&format!("{line} .helper-starts button")), [""; 0]);

    // The processor costs nothing that one has to know.
    wait(&mut a, &who, 10, Lacks::Processor, &[]);
    opens(&mut a, who[1]);
    assert_eq!(a.s.says(&format!("{line} .talk-says")), "Waiting for the processor, 1 ahead");
    assert!(a.s.all(".starts-cost").is_empty());
}

/// Where one other computer has room the press says so and does it, and of several it opens them, each with what stands in
/// its way.
#[test]
fn one_that_waits_starts_on_a_computer_with_room() {
    let line = ".talk-now";
    let (attic, barn) = (HostId::new(), HostId::new());
    let mut a = There::new();
    let who = [ThingId::new()];
    a.s.window.nova.act(|d| d.go(View::Thing(a.talk)));
    wait(&mut a, &who, 9, Lacks::Processor, &[(attic, "Attic", None), (barn, "Barn", Some("busy too"))]);
    opens(&mut a, who[0]);
    assert_eq!(a.s.each(&format!("{line} .helper-starts button")), ["Start now", "Start on Attic"]);
    started(&mut a);
    a.s.press(&format!("{line} [data-does=\"elsewhere\"]"));
    a.s.run(100.0);
    assert_eq!(started(&mut a), [(who[0], Some(attic))]);

    let mut a = There::new();
    a.s.window.nova.act(|d| d.go(View::Thing(a.talk)));
    let loft = HostId::new();
    let places = [(attic, "Attic", None), (barn, "Barn", Some("busy too")), (loft, "Loft", None)];
    wait(&mut a, &who, 9, Lacks::Memory, &places);
    opens(&mut a, who[0]);
    for wide in [400.0, 480.0, 1440.0] {
        a.s.window.ui.set_viewport(wide, 900.0, 1.0);
        a.s.run(400.0);
        assert_eq!(a.s.each(&format!("{line} .helper-starts button")), ["Start now", "Start on\u{2026}"]);
        let [x, _, w, _] = a.s.rect(a.s.one(".box"));
        for it in a.s.all(&format!("{line} .helper-starts *")) {
            let it = a.s.rect(it);
            assert!(it[2] == 0.0 || it[0] >= x && it[0] + it[2] <= x + w, "{wide}: no wider than the box: {it:?}");
        }
        a.s.press(&format!("{line} [data-does=\"elsewhere\"]"));
        a.s.run(400.0);
        a.s.still(&format!("waits-where-{wide}"));
        assert_eq!(a.s.each(".pop:not(.closing) .mi").len(), 3);
        let [list, stands] = [".pop:not(.closing)", line].map(|it| a.s.one(it)).map(|it| a.s.rect(it));
        assert!(list[1] + list[3] <= stands[1], "{wide}: over the line: {list:?} {stands:?}");
        a.s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        a.s.run(400.0);
    }
}

/// Over the box of its session and on the page Helpers the same words stand, for one and for thirty. The presses come with
/// the pointer, within the line, beside the name and without moving a word.
#[test]
fn whoever_waits_says_the_same_in_every_list() {
    let lists = [
        ("over", ".crew-list .helps", ".helper-name", ".helper-now"),
        ("page", ".helpers-row", ".helpers-name", ".helpers-waits"),
    ];
    for (many, wide) in [(1, 1440.0), (1, 480.0), (30, 1440.0), (30, 480.0)] {
        for (list, row, name, says) in lists {
            let mut a = There::new();
            a.s.window.ui.set_viewport(wide, 900.0, 1.0);
            let who: Vec<_> = (0..many).map(|_| ThingId::new()).collect();
            a.s.window.nova.act(|d| d.go(View::Thing(a.talk)));
            wait(&mut a, &who, 9, Lacks::Memory, &[(HostId::new(), "Desk", None)]);
            let of = a.talk;
            if list == "over" {
                let switch = format!("[id=\"{}\"]", crate::talk::crew::switch(of));
                a.s.press(&switch);
            } else {
                crate::helpers::sees(&mut a.s.window.nova, of);
            }
            a.s.run(600.0);
            let last = *a.s.all(row).last().unwrap_or_else(|| panic!("{wide} {list}: no list"));
            a.s.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::Nearest);
            a.s.run(300.0);
            let within = |a: &There, what: &str| a.s.window.ui.query_all_in(last, what).unwrap();
            let text = |a: &There, what: &str| a.s.window.ui.text_content(within(a, what)[0]).trim().to_owned();
            let at = |a: &mut There, what: &str| {
                let it = within(a, what)[0];
                a.s.rect(it)
            };
            let before = if many == 1 { String::new() } else { format!(", {} ahead", many - 1) };
            assert_eq!(text(&a, says), format!("Waiting for free memory{before}"), "{wide} {list}");
            let stood = [at(&mut a, says)[0], at(&mut a, name)[0]];
            a.s.over(last);
            a.s.run(300.0);
            a.s.still(&format!("waits-{many}-{list}-{wide}"));
            assert_eq!(text(&a, ".starts-cost"), "Other apps may slow down");
            assert_eq!([at(&mut a, says)[0], at(&mut a, name)[0]], stood, "{wide} {list}: nothing moves");
            let [x, y, w, h] = a.s.rect(last);
            let all = within(&a, ".helper-starts button, .starts-cost");
            assert_eq!(all.len(), 3, "{wide} {list}");
            for it in all {
                let it = a.s.rect(it);
                let inside = it[0] >= x && it[0] + it[2] <= x + w && it[1] >= y && it[1] + it[3] <= y + h;
                assert!(inside && it[2] > 0.0, "{wide} {list}: within its line: {it:?} {:?}", [x, y, w, h]);
                assert!(it[0] >= stood[1] + 60.0, "{wide} {list}: one still sees who it is: {it:?}");
            }
            started(&mut a);
            let start = within(&a, "[data-does=\"start-now\"]")[0];
            a.s.press_with(start, stencil_ui::PointerButton::Primary);
            a.s.run(200.0);
            assert_eq!(started(&mut a), [(who[many - 1], None)], "{wide} {list}");
        }
    }
}

/// The list in the talk of its session, too, also when the answer about the other computer comes after the line. A press is
/// offered no more once it was made.
#[test]
fn the_list_in_the_talk_has_the_presses_as_soon_as_they_are_known() {
    let mut a = There::new();
    let (of, who, attic) = (a.talk, [ThingId::new(), ThingId::new()], HostId::new());
    let run = Some(RunId::new());
    let item = |n: u64, body| {
        let at = crate::nova::now() - 60_000 + n as i64;
        Item { id: ItemId::new(), thing: of, n: 10 + n, rev: 6, at, run, stands: None, body }
    };
    let names = ["Prices of shop 1", "Prices of shop 2"];
    let sent = |n: usize| {
        let said = Some(nova_model::Sending { id: ItemId::new(), line: "Look there".into(), waits: true });
        item(n as u64, Body::Did(Did { said, ..did(What::Helper, names[n], Some(who[n])) }))
    };
    let items = vec![sent(0), sent(1)];
    a.s.window.nova.act(|d| d.go(View::Thing(of)));
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Items { thing: of, rev: 6, items, older: None, anew: false }));
    wait(&mut a, &who, 9, Lacks::Memory, &[(attic, "Attic", None)]);
    let last = |a: &There| *a.s.all(".who-helps .helps").last().expect("a list in the talk");
    let presses = |a: &There| a.s.window.ui.query_all_in(last(a), ".helper-starts button").unwrap();
    assert_eq!(presses(&a).len(), 2, "{}", a.s.text());
    a.s.over(last(&a));
    a.s.run(100.0);
    a.s.press_with(presses(&a)[0], stencil_ui::PointerButton::Primary);
    a.s.run(200.0);
    let id = a.s.window.nova.asked.iter().find_map(|up| match up {
        Up::Do(it) if matches!(it.act, Act::StartNow { .. }) => Some(it.id),
        _ => None,
    });
    assert_eq!(started(&mut a), [(who[1], None)]);
    assert!(presses(&a).is_empty(), "it was pressed");
    let words = "It's no longer queued.";
    let outcome = nova_model::Outcome::No(No { code: NoCode::Late, words: words.into() });
    a.s.window.nova.hear(ROAD, vec![Down::Done { id: id.unwrap(), outcome }]);
    a.s.run(200.0);
    assert_eq!((presses(&a).len(), a.note().as_str()), (2, words), "it was refused, and stands there as before");
}

/// A session of the person on Studio, and what its engine says of where it goes.
fn mine(a: &mut There, rev: u64, elsewhere: Option<(Leaving, HostId, &str)>) {
    let talk = a.s.window.nova.desk.thing(a.talk).unwrap().clone();
    let goes = elsewhere.map(|(way, id, name)| {
        let host = Host { id, name: name.into(), ..a.host.clone() };
        Box::new(Elsewhere { host, nick: None, thing: a.page, way })
    });
    let pick = Pick { agent: "claude".into(), model: None, effort: None };
    let row = Thing { rev, mark: Mark::Seen, kind: Kind::Thread { pick: Some(pick) }, elsewhere: goes, ..talk };
    a.s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev, rows: vec![Row::Thing(row)], anew: false }));
    a.s.run(400.0);
}

/// The act that went out since the last look, if any.
fn sent(a: &There) -> Option<(ThingId, Option<HostId>)> {
    let sent = a.s.window.nova.asked.iter().filter_map(|up| match up {
        Up::Do(it) => match it.act {
            Act::GoElsewhere { thing, on, .. } => Some((thing, on)),
            _ => None,
        },
        _ => None,
    });
    sent.last()
}

/// From the menu of the session to the other computer: what stays and what stands in the way is read before the press.
#[test]
fn all_of_a_session_goes_on_elsewhere_from_its_menu() {
    let mut a = There::new();
    let talk = a.talk;
    mine(&mut a, 9, None);
    a.s.in_all_looks("elsewhere-0-talk");
    a.s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    a.s.run(400.0);
    a.s.window.nova.asked.clear();
    crate::left::change::session(&mut a.s.window.nova, talk, crate::float::Under::Point(300.0, 200.0));
    a.s.run(400.0);
    let lines = a.s.all(".pop:not(.closing) .mi");
    let line = lines.into_iter().find(|it| a.s.window.ui.text_content(*it).contains("Continue on another computer"));
    a.s.shot("elsewhere-1-menu");
    a.s.press_with(line.expect("it stands in the menu"), stencil_ui::PointerButton::Primary);
    a.s.run(400.0);
    let asked = a.s.window.nova.asked.iter().find_map(|up| match up {
        Up::Get { id, get: Get::Elsewhere(of) } if *of == talk => Some(*id),
        _ => None,
    });
    assert!(a.s.all(".leaving-to:not(:disabled)").is_empty(), "nobody knows yet how it is there");
    let [sheet, row] = [".leaving", ".left .on"].map(|it| a.s.one(it)).map(|it| a.s.rect(it));
    assert!(sheet[1] >= row[1] + row[3], "it covers nothing above its session: {sheet:?} {row:?}");
    let (desk, attic, barn) = (HostId::new(), HostId::new(), HostId::new());
    let stays = [".env", "id_rsa", "prod.key", "deploy.pem"].map(String::from).to_vec();
    let places = vec![
        Place { stays, along: vec!["server.key".into()], plan: true, ..Place::new(desk, "Desk", None) },
        Place::new(attic, "Attic", Some("Codex isn't signed in there".into())),
        Place::new(barn, "Barn", Some("away".into())),
    ];
    a.hears(asked.expect("Studio is asked"), Ok(Got::Places(places)));
    a.s.run(400.0);
    // Another size would close it, as it does with every sheet.
    for look in nova_desk::Ground::ALL.into_iter().filter(|_| std::env::var_os("NOVA_PICTURES").is_some()) {
        a.s.window.nova.act(|d| d.set("frame", look.key()));
        a.s.run(400.0);
        a.s.shot(&format!("elsewhere-2-where-{}-1440", look.key()));
    }
    assert_eq!(a.s.each(".leaving-to .room-called"), ["Desk", "Attic", "Barn"]);
    assert_eq!(
        a.s.each(".leaving-to .room-more"),
        [
            ".env and 3 more won't be moved",
            "Includes server.key from its commits",
            "Codex isn't signed in there",
            "Away"
        ]
    );
    assert_eq!(a.s.says(".leaving .room-words"), "The plan stays on this computer.");
    assert_eq!(a.s.all(".leaving-to:disabled").len(), 2);
    let seen = |it: &str| {
        let style = &a.s.window.ui.node(a.s.all(it)[0]).style().computed;
        style.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
    };
    assert!(
        seen(".leaving-to:disabled .room-called") < seen(".leaving-to:not(:disabled) .room-called"),
        "one sees which can be pressed"
    );
    a.s.press(".leaving-to:not(:disabled)");
    a.s.run(400.0);
    assert_eq!(sent(&a), Some((talk, Some(desk))));
    assert!(a.s.all(".leaving-to").is_empty(), "the sheet is gone");
}

/// Over the box stands where it goes, with the way to stay. When it is there nobody writes here, and the line leads to it.
#[test]
fn the_one_that_was_left_says_where_it_went_and_has_no_box() {
    let mut a = There::new();
    let (talk, desk) = (a.talk, HostId::new());
    let field = format!("#{}", crate::nova::box_id(talk));
    let height = |a: &mut There, it: &str| a.s.rect(a.s.one(it))[3];
    mine(&mut a, 9, Some((Leaving::Waits, desk, "Desk")));
    a.s.in_all_looks("elsewhere-3-waits");
    a.s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    a.s.run(400.0);
    assert_eq!(a.s.says(".talk-relay b"), "Moving to Desk when it's done");
    assert!(height(&mut a, &field) > 10.0, "one can still write");
    a.s.window.nova.asked.clear();
    a.s.press(".talk-relay [data-does=\"stays\"]");
    a.s.run(100.0);
    assert_eq!(sent(&a), Some((talk, None)));

    // That computer was taken off the list in the middle. The person knows that it may have begun there.
    mine(&mut a, 10, Some((Leaving::Lost, desk, "Desk")));
    a.s.in_all_looks("elsewhere-5-lost");
    a.s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    a.s.run(400.0);
    assert!(a.s.says(".talk-relay").contains("Desk was removed from Nova. It may still run there"));
    assert!(height(&mut a, &field) < 1.0, "nobody writes until the person lets it go on here");
    a.s.window.nova.asked.clear();
    a.s.press(".talk-relay [data-does=\"here\"]");
    a.s.run(100.0);
    assert_eq!(sent(&a), Some((talk, None)));

    // What one typed in the second in which it went is kept nowhere else, so it stays to be marked and copied.
    a.s.window.nova.act(|d| d.typed(talk, "half a word"));
    a.s.run(400.0);
    assert!(height(&mut a, &field) > 10.0 && a.s.all(&format!("{field}:disabled")).is_empty());
    a.s.shot("elsewhere-7-words-left");
    a.s.window.nova.act(|d| d.typed(talk, ""));
    a.s.run(400.0);
    assert!(height(&mut a, &field) < 1.0);

    mine(&mut a, 11, Some((Leaving::Went, desk, "Desk")));
    a.s.in_all_looks("elsewhere-4-went");
    a.s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    a.s.run(400.0);
    assert_eq!(a.s.says(".talk-relay b"), "Continued on Desk");
    assert_eq!(a.s.says(".left .on .works-in"), "Continued on Desk", "the list hears of it at once");
    for (lines, place) in [(Lines::One, ".end"), (Lines::Two, ".works-in"), (Lines::Three, ".works-in .comes-for")] {
        a.s.window.nova.act(|d| d.show_lines(lines));
        a.s.run(400.0);
        let (row, says) =
            (format!(".left .on {place}"), if lines == Lines::One { "Continued" } else { "Continued on Desk" });
        assert_eq!(a.s.says(&row), says, "{lines:?}");
        a.s.shot(&format!("elsewhere-6-list-{lines:?}"));
    }
    a.s.window.nova.act(|d| d.show_lines(Lines::One));
    a.s.run(400.0);
    assert!(height(&mut a, &field) < 1.0, "nobody writes here any more");
    a.s.press(".talk-relay [data-does=\"there\"]");
    a.s.run(100.0);
    assert_eq!(a.s.window.nova.desk.front(), View::Thing(a.page));
}
