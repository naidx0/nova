//! From a talk no everyday thing is further away than two presses, neither by key nor by pointer. What one types is no
//! press, and neither is a pointer that rests.

use nova_desk::{Over, View};
use nova_model::{Kind, ThingId};
use serde_json::json;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };

struct Day {
    s: Screen,
    talk: ThingId,
    /// It was put by.
    old: ThingId,
    presses: usize,
}

/// A thing, the way to it, and whether one is there.
type Way = (&'static str, fn(&mut Day), fn(&Day) -> bool);

impl Day {
    fn new() -> Self {
        let mut s = Screen::new();
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        let work = crate::changes::tests::shop(s.folder());
        let folder = work.to_string_lossy().into_owned();
        s.window.nova.act(|d| d.add_routine("Every day at 8 say Two orders came"));
        s.say("called Count the flour\nsay Counted.");
        let old = s.window.nova.here().unwrap();
        s.until("it is counted", |s| s.says(".answer").contains("Counted") && s.window.nova.desk.running().is_empty());
        s.window.nova.act(|d| d.settle(old, true));
        s.key(Key::Char('t'), CTRL);
        s.say("choose Which till? Left, Right");
        s.until("one asks", |s| s.window.nova.desk.needs().len() == 1);
        s.key(Key::Char('t'), CTRL);
        let talk = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            let project = d.make_project(0, "Shop", Some(folder));
            d.choose_project(talk, project);
        });
        s.run(48.0);
        let plan = json!({ "title": "Open on Sundays", "steps": [{ "words": "say Open", "needs": [] }] });
        s.say(&format!(
            "called The till\ntool plan {plan}\nedit src/pay.ts charge(cart.total) => charge(cart.total, 1)\nsay Look at [the till](https://example.test/till)."
        ));
        s.until("its end", |s| {
            let desk = &s.window.nova.desk;
            desk.plan(talk).is_some() && !desk.running().contains(&talk) && s.says(".answer").contains("Look at")
        });
        s.run(600.0);
        Self { s, talk, old, presses: 0 }
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.presses += 1;
        self.s.key(key, mods);
        self.s.run(300.0);
    }

    fn press_it(&mut self, node: NodeId) {
        assert!(self.s.window.ui.visible(node), "nobody sees what is pressed");
        self.presses += 1;
        self.s.press_with(node, PointerButton::Primary);
        self.s.run(300.0);
    }

    fn press(&mut self, what: &str) {
        let node = self.s.one(what);
        self.press_it(node);
    }

    fn finds(&mut self, words: &str) {
        self.key(Key::Char('k'), CTRL);
        self.s.types(words);
        self.s.until("all was looked through", |s| !s.window.nova.desk.searching());
        self.s.run(200.0);
        self.key(Key::Enter, NONE);
    }

    fn front(&self) -> View {
        self.s.window.nova.desk.front()
    }

    fn is_kind(&self, is: fn(&Kind) -> bool) -> bool {
        let desk = &self.s.window.nova.desk;
        self.front().thing().and_then(|it| desk.thing(it)).is_some_and(|it| is(&it.kind))
    }

    fn has(&self, what: &str) -> bool {
        !self.s.all(what).is_empty()
    }

    /// In the talk again, with nothing over it and nothing beside it.
    fn back(&mut self) {
        let talk = self.talk;
        self.s.window.nova.shut();
        self.s.window.nova.act_then_type(|d| {
            d.close_all();
            d.go(View::Thing(talk));
        });
        self.s.run(400.0);
        if self.has(".tool") {
            let at = self.s.window.nova.desk.tab().unwrap().at;
            self.s.window.nova.act_then_type(|d| d.turn_side(at));
            self.s.run(400.0);
        }
        assert_eq!(self.front(), View::Thing(talk));
        self.presses = 0;
    }
}

fn new_talk(d: &Day) -> bool {
    d.has(".pane.on .kinds") && d.front() != View::Thing(d.talk)
}

fn page(d: &Day) -> bool {
    d.is_kind(|it| matches!(it, Kind::Page { .. }))
}

fn terminal(d: &Day) -> bool {
    d.is_kind(|it| matches!(it, Kind::Terminal { .. }))
}

fn asks(d: &Day) -> bool {
    d.front() == View::Control && d.has(".mail-waits")
}

fn setting(d: &Day) -> bool {
    d.s.window.nova.desk.over() == Over::Settings && d.has("[id^=frame-]")
}

fn put_by(d: &Day) -> bool {
    d.s.window.nova.desk.thing(d.talk).is_some_and(|it| it.settled)
}

/// Settled for this one count only.
fn again(d: &mut Day) {
    let talk = d.talk;
    d.s.window.nova.act(|it| it.settle(talk, false));
}

fn goes(ways: &[Way]) {
    let mut d = Day::new();
    let mut far = vec![];
    for (name, way, there) in ways {
        d.back();
        way(&mut d);
        let presses = d.presses;
        for _ in 0..100 {
            if there(&d) {
                break;
            }
            d.s.run(48.0);
        }
        println!("{name}: {presses}");
        if !there(&d) {
            far.push(format!("{name}: not there after {presses}, but {:?}: {}", d.front(), d.s.says(".hits")));
        } else if presses > 2 {
            far.push(format!("{name}: {presses} presses"));
        }
        again(&mut d);
    }
    assert!(far.is_empty(), "{}", far.join("\n"));
}

#[test]
fn every_day_things_are_two_keys_away() {
    goes(&[
        ("a new talk", |d| d.key(Key::Char('t'), CTRL), new_talk),
        (
            "a page",
            |d| {
                d.key(Key::Char('t'), CTRL);
                d.s.types("example.test/start");
                d.key(Key::Enter, NONE);
            },
            page,
        ),
        ("a terminal", |d| d.finds("terminal"), terminal),
        (
            "a file",
            |d| {
                d.key(Key::Char('t'), CTRL);
                d.s.types("src/pay.ts");
                d.key(Key::Enter, NONE);
            },
            |d| page(d) && crate::files::tests::named(&d.s) == "pay.ts",
        ),
        ("the changes", |d| d.finds("changes"), |d| d.front() == View::Changes(d.talk)),
        ("the plan", |d| d.finds("plan"), |d| d.front() == View::Plan(d.talk)),
        ("a setting", |d| d.finds("dark"), setting),
        ("this session is put by", |d| d.key(Key::Char('e'), CTRL), put_by),
        ("one that was put by", |d| d.finds("flour"), |d| d.front() == View::Thing(d.old)),
        ("the routines", |d| d.finds("routines"), |d| d.has(".made-routine, [id^=itself-]")),
        ("what needs me", |d| d.key(Key::Char('0'), CTRL), asks),
    ]);
}

#[test]
fn every_day_things_are_two_presses_away() {
    goes(&[
        ("a new talk", |d| d.press("#new-tab"), new_talk),
        (
            "a page",
            |d| {
                d.press("#new-tab");
                d.press("#new-page");
            },
            |d| d.has(".pane.on .kinds") || crate::pages::begins(&d.s.window.nova, d.front().thing().unwrap()),
        ),
        ("a page of the talk", |d| d.press(".answer a"), page),
        (
            "a terminal",
            |d| {
                d.press("#new-tab");
                d.press("#new-terminal");
            },
            terminal,
        ),
        (
            "a file and the changes",
            |d| {
                d.press(".proof-lines");
                d.s.run(300.0);
                d.press(".proof-file");
            },
            |d| d.front() == View::Changes(d.talk),
        ),
        (
            "the plan",
            |d| {
                d.press(&format!("#plus-{}", d.talk));
                d.presses += 1;
                d.s.choose("Open the plan");
                d.s.run(300.0);
            },
            |d| d.front() == View::Plan(d.talk),
        ),
        ("a setting", |d| d.press("#settings"), setting),
        (
            "this session is put by",
            |d| {
                let row = d.s.one(".session.on");
                d.s.over(row);
                d.s.run(200.0);
                let tick = d.s.part(row, ".tick");
                d.press_it(tick);
            },
            put_by,
        ),
        (
            "one that was put by",
            |d| {
                d.press("#settled");
                let row = d.s.one(&format!("#side-{}", d.old));
                d.press_it(row);
            },
            |d| d.front() == View::Thing(d.old),
        ),
        ("the routines", |d| d.press("#nova-tile"), |d| d.has("[id^=itself-]")),
        ("what needs me", |d| d.press("#control"), asks),
    ]);
}
