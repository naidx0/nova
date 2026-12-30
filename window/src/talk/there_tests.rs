//! From a step of the work to the very place, on the computer that has it. Nobody stands at the end of that road but the
//! test. What the engine and the lending window there do is tested in `nova-host/tests/lends.rs`.

use nova_desk::View;
use nova_model::tools::{Did, LENT, What};
use nova_model::{
    Body, Call, CallState, Down, Ended, Get, Got, Host, HostId, InFront, Item, ItemId, Kind, LentId, No, NoCode,
    PROTOCOL, Profile, Row, RunId, StartId, Thing, ThingId, Tool, Up, Why, Workspace, WorkspaceId,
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
