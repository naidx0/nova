//! 55: those who help, each with the icon of its provider, in every place where one stands: the list, the talk, over the box,
//! on their page, in a tab, in a plan and under the words of Nova. Each in every way in which it can stand.

use std::collections::HashMap;

use nova_model::tools::{Did, What};
use nova_model::{Lacks, STOPPED, Why};

use super::*;
use crate::start::Icon;
use crate::talk::tests::job;

type Is = fn(&mut Thing);

fn works(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Working { work: Work::Run }, "Runs npm test".into());
}

fn reads(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Working { work: Work::Read }, "Reads order-form.tsx".into());
}

fn asks(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Asks, "Which of the two lists is the right one?".into());
}

fn stopped(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, STOPPED.into());
}

fn at_limit(it: &mut Thing) {
    (it.mark, it.line, it.limit) = (Mark::Stopped, "Plan limit reached".into(), Some(Default::default()));
}

fn failed(it: &mut Thing) {
    it.fails("No answer from the shop".into());
}

fn in_line(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Waiting for free memory, 2 ahead".into());
    (it.waits, it.lacks) = (true, Some(Lacks::Memory));
}

fn done(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "All nine fields fit now.".into());
}

/// What one is called, whose program it is, and how it stands.
type One = (&'static str, &'static str, Is);

const TWO: [One; 2] = [("Runs the tests", "claude", works), ("Reads the form", "codex", reads)];

/// Of one provider alone.
const SAME: [One; 3] =
    [("Runs the tests", "claude", works), ("Reads the form", "claude", reads), ("Checks the prices", "claude", works)];

/// Of three providers, and of each of them two at most.
const FIVE: [One; 5] = [
    ("Runs the tests", "claude", works),
    ("Compares the two lists", "codex", asks),
    ("Reads the form", "grok", reads),
    ("Asks the shop for its prices", "claude", failed),
    ("Tries it on a phone", "codex", works),
];

const STATES: [One; 8] = [
    ("Runs the tests", "claude", works),
    ("Compares the two lists", "codex", asks),
    ("Asks the shop for its prices", "grok", failed),
    ("Reads the old receipts", "antigravity", stopped),
    ("Measures the fields", "omp", done),
    ("Counts the stock", "devin", in_line),
    ("Writes the letter to the bank", "claude", at_limit),
    // Somebody added it themselves, so nobody knows an icon.
    ("Draws the page", "mine", reads),
];

const ASKED: &str = "The order form is hard to fill in on a phone. Can you mend it?";

fn said(text: &str) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn put_on(it: ThingId, name: &str) -> Body {
    Body::Did(Did {
        what: What::Helper,
        thing: Some(it),
        name: name.into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: Some(nova_model::Sending {
            id: ItemId::new(),
            line: format!("{name}, and say what came of it"),
            waits: true,
        }),
        sorted: None,
        leads: None,
        shown: false,
        url: None,
    })
}

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

/// All that is said in this talk, three minutes ago and in one run.
fn fills(s: &mut Screen, thing: ThingId, bodies: Vec<Body>) {
    let (at, run) = (crate::nova::now() - 180_000, Some(nova_model::RunId::new()));
    let items = (1..).zip(bodies).map(|(n, body)| Item {
        id: ItemId::new(),
        thing,
        n,
        rev: 9_000,
        at: at + n as i64,
        run,
        stands: None,
        body,
    });
    let down = Down::Items { thing, rev: 9_000, items: items.collect(), older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(HERE, down));
    s.run(400.0);
}

/// A session with these, each at it since another moment.
fn with(all: &[One]) -> (Screen, ThingId, Vec<ThingId>) {
    let mut s = starts(|_| ());
    talks(&mut s);
    // Another look over ours, to choose between two.
    if let Ok(look) = std::env::var("NOVA_LOOK") {
        s.window.ui.add_sheet("look", &look);
    }
    let (of, who) = job(&mut s, all.len(), 0);
    stand(&mut s, of, &who, all);
    let puts = who.iter().zip(all).map(|(id, one)| put_on(*id, one.0));
    let before = "Nine fields are too many for one screen. I put some on it, each with a part of its own.";
    fills(&mut s, of, [said(ASKED), words(before)].into_iter().chain(puts).collect());
    (s, of, who)
}

fn stand(s: &mut Screen, of: ThingId, who: &[ThingId], all: &[One]) {
    let all_of = who.iter().chain([&of]);
    let rev = all_of.map(|it| s.window.nova.desk.thing(*it).unwrap().rev).max().unwrap() + 1_000;
    let now = crate::nova::now();
    let mut rows = vec![];
    for (n, (id, (name, agent, is))) in who.iter().zip(all).enumerate() {
        let mut it = s.window.nova.desk.thing(*id).unwrap().clone();
        let pick = Pick { agent: (*agent).into(), model: None, effort: None };
        (it.rev, it.name, it.from) = (rev, (*name).into(), Some(of));
        (it.made, it.touched) = (now - (9 - n as i64) * 20_000, now - 3_000);
        (it.kind, it.answers, it.at_it) = (Kind::Thread { pick: Some(pick) }, None, None);
        it.ran.clear();
        is(&mut it);
        rows.push(Row::Thing(it));
    }
    if s.window.nova.desk.nova() != Some(of) {
        let mut own = s.window.nova.desk.thing(of).unwrap().clone();
        (own.rev, own.mark) = (rev, Mark::Working { work: Work::Help });
        if own.from.is_none() {
            own.name = "Order form on a phone".into();
        }
        rows.push(Row::Thing(own));
    }
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.run(300.0);
}

/// Their glass over the box.
fn watches(it: &mut Look, of: ThingId) {
    assert!(it.press(&[&format!("[id=\"{}\"]", crate::talk::crew::switch(of))]), "they have a sign over the box");
}

#[test]
#[ignore = "pictures to look at"]
fn who_helps_has_the_icon_of_its_provider() {
    for (name, all) in [("two", &TWO[..]), ("same", &SAME), ("five", &FIVE), ("states", &STATES)] {
        let of = std::cell::Cell::new(None);
        let who = std::cell::RefCell::new(vec![]);
        let makes = || {
            let (s, thing, all) = with(all);
            of.set(Some(thing));
            *who.borrow_mut() = all;
            s
        };
        each("55-icons", makes, |it| {
            let of = of.get().unwrap();
            it.shot(&format!("{name}-1-talk"));
            it.listed(&format!("{name}-2-list"));
            watches(it, of);
            it.shot(&format!("{name}-3-over"));
            it.escape();
            crate::helpers::sees(&mut it.s.window.nova, of);
            it.shot(&format!("{name}-4-page"));
            let one = who.borrow()[1];
            it.s.window.nova.act(|d| d.go(View::Thing(one)));
            it.shot(&format!("{name}-5-own"));
        });
    }
}

/// Every way to stand once for each maker, as large as in a row, and the piles of them.
#[test]
#[ignore = "pictures to look at"]
fn who_helps_in_every_state() {
    use crate::signs::{self, tests::EACH};
    each("55-icons", Screen::new, |it| {
        let doc = &mut it.s.window.ui;
        let all = doc.create(stencil_ui::Tag::Div);
        let place = "position: fixed; left: 20px; top: 60px; width: 420px; z-index: 999; padding: 16px; display: grid; \
                     grid-template-columns: repeat(11, 16px); gap: 14px 20px; background: var(--page)";
        doc.set_style(all, place);
        let body = doc.body();
        doc.append(body, all);
        for agent in ["claude", "codex", "antigravity", "grok", "omp", "devin", "opencode", "cursor", "copilot", "mine"]
        {
            for stands in EACH {
                let cell = doc.create(stencil_ui::Tag::Div);
                doc.append(all, cell);
                signs::helps(doc, cell, agent, stands);
            }
        }
        it.shot("every-state");
    });
}

/// The row of a session with one, two, three and five who help: at rest, under the pointer and chosen.
#[test]
#[ignore = "pictures to look at"]
fn who_helps_in_the_row_of_a_session() {
    let works_all = |all: &[One]| all.iter().map(|one| (one.0, one.1, works as Is)).collect::<Vec<_>>();
    for (name, all) in [("row-1", &TWO[1..]), ("row-2", &TWO[..]), ("row-3", &FIVE[1..4]), ("row-5", &FIVE[..])] {
        let all = works_all(all);
        let of = std::cell::Cell::new(None);
        let makes = || {
            let (s, thing, _) = with(&all);
            of.set(Some(thing));
            s
        };
        each("55-icons", makes, |it| {
            let shot =
                |it: &mut Look, moment: String| if it.wide < 700.0 { it.listed(&moment) } else { it.shot(&moment) };
            shot(it, format!("{name}-chosen"));
            let others = it.s.window.nova.desk.all_agents();
            let other = others.into_iter().find(|it| Some(*it) != of.get()).unwrap();
            it.s.window.nova.act(|d| d.go(View::Thing(other)));
            shot(it, format!("{name}-rests"));
            if it.wide < 700.0 {
                return;
            }
            let row = it.s.window.ui.closest(it.s.all(".crew .pile-one")[0], ".session").unwrap();
            it.s.over(row);
            it.shot(&format!("{name}-over"));
        });
    }
}

/// One that helps has two that help it.
#[test]
#[ignore = "pictures to look at"]
fn who_helps_a_helper_has_its_icon_too() {
    let first = std::cell::Cell::new(None);
    let makes = || {
        let (mut s, of, who) = with(&SAME);
        stand(&mut s, of, &who[..1], &TWO[..1]);
        stand(&mut s, who[0], &who[1..], &[("Reads the tests", "codex", reads), ("Tries a phone", "grok", works)]);
        let puts = [put_on(who[1], "Reads the tests"), put_on(who[2], "Tries a phone")];
        let before = [said("Run the tests and try them on a phone."), words("Two of them do a half each.")];
        fills(&mut s, who[0], before.into_iter().chain(puts).collect());
        first.set(Some((of, who[0])));
        s
    };
    each("55-icons", makes, |it| {
        let (of, first) = first.get().unwrap();
        it.s.window.nova.act(|d| d.go(View::Thing(of)));
        it.shot("deep-1-talk");
        it.s.window.nova.act(|d| d.go(View::Thing(first)));
        it.shot("deep-2-its-own");
    });
}

/// A plan whose steps are done by those who help.
#[test]
#[ignore = "pictures to look at"]
fn the_steps_of_a_plan_have_the_icon_of_who_does_them() {
    let makes = || {
        let all = [STATES[4], STATES[0], STATES[1], STATES[2]];
        let (mut s, of, who) = with(&all);
        let step = |n: usize, words: &str, state: Value| {
            let id = uuid::Uuid::from_u128(n as u128 + 1);
            json!({"id": id, "words": words, "by": {"helper": null}, "needs": [], "state": state, "thing": who.get(n)})
        };
        let steps = [
            step(0, "Measure the nine fields on a small screen", json!("done")),
            step(1, "Run the tests on a phone", json!("works")),
            step(2, "Compare the two lists of prices", json!("waits")),
            step(3, "Ask the shop for its prices", json!({"stopped": "No answer from the shop"})),
            step(9, "Put it on the site", json!("todo")),
        ];
        let plan = json!({"id": nova_model::PlanId::of(of), "rev": 9_000, "thing": of, "title": "An order form for a phone",
            "why": "Every second order comes from a phone.", "steps": steps, "at_once": 3, "starts": 1, "made": crate::nova::now()});
        let plan = serde_json::from_value(plan).expect("a plan");
        s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 9_000, rows: vec![Row::Plan(plan)], anew: false }));
        s.run(400.0);
        s
    };
    each("55-icons", makes, |it| {
        it.shot("plan-1-talk");
        let of = it.s.window.nova.here().unwrap();
        crate::plans::open(&mut it.s.window.nova, of);
        it.shot("plan-2-page");
    });
}

/// What Nova put three of them on, under its words.
#[test]
#[ignore = "pictures to look at"]
fn nova_says_who_does_its_three_tasks() {
    let makes = || {
        let (mut s, _, who) = with(&SAME);
        s.window.nova.act(|d| d.run(nova_desk::Command::Nova));
        s.run(600.0);
        let nova = s.window.nova.desk.nova().unwrap();
        let tasks: [One; 3] = [
            ("Taxes of last year", "claude", works),
            ("Labels for March", "codex", done),
            ("Photos of the shelf", "grok", asks),
        ];
        stand(&mut s, nova, &who, &tasks);
        let puts = who.iter().zip(&tasks).map(|(id, one)| put_on(*id, one.0));
        let end = Body::Ended(Ended { why: Why::Done, took: 13_000, ..Ended::default() });
        let asked = said("Look after the taxes, the labels and the photos, please");
        let all: Vec<_> = [asked].into_iter().chain(puts).chain([words("All three are on their way."), end]).collect();
        fills(&mut s, nova, all);
        s
    };
    each("55-icons", makes, |it| it.shot("nova-1-tasks"));
}

/// What its sign says: whose icon it is, and the mark at its foot.
fn sign(s: &Screen, line: NodeId) -> String {
    let all = |what: &str| s.window.ui.query_all_in(line, what).unwrap();
    let signs = all(".who");
    let [who] = signs[..] else { return format!("{} signs", signs.len()) };
    let agent = s.window.ui.attr(who, "data-agent").and_then(|it| Some(it.text()?.into_owned()));
    let marks = [
        (".needs", "asks"),
        (".sign-done", "done"),
        (".sign-seen", "seen"),
        (".sign-wrong", "failed"),
        (".sign-stopped", "stopped"),
        (".held", "waits"),
        (".sleeps", "asleep"),
        (".runs", "works"),
    ];
    let mark = marks.iter().find(|it| !all(it.0).is_empty()).map_or("", |it| it.1);
    format!("{} {mark}", agent.as_deref().unwrap_or("nobody")).trim().to_owned()
}

/// Each of these lines by the name that stands in it, with its sign.
fn signs(s: &Screen, lines: &str, name: &str) -> HashMap<String, String> {
    let named = |line: NodeId| {
        let name = s.window.ui.query_all_in(line, name).unwrap().into_iter().next()?;
        Some((s.window.ui.text_content(name), sign(s, line)))
    };
    s.all(lines).into_iter().filter_map(named).collect()
}

#[test]
fn each_that_helps_has_the_icon_of_its_provider_in_every_place() {
    let (mut s, of, who) = with(&STATES);
    let says = [
        "claude works",
        "codex asks",
        "grok failed",
        "antigravity stopped",
        "omp done",
        "devin waits",
        "claude waits",
        "mine works",
    ];
    let wants: HashMap<_, _> = STATES.iter().zip(says).map(|(one, says)| (one.0.to_owned(), says.to_owned())).collect();
    assert_eq!(signs(&s, ".row-job .helper", ".helper-name > .fades"), wants, "in the talk");
    crate::helpers::sees(&mut s.window.nova, of);
    s.run(600.0);
    assert_eq!(signs(&s, ".helpers-line", ".helpers-name"), wants, "on their page");
    for (id, (name, ..)) in who.iter().zip(STATES) {
        s.window.nova.act(|d| d.go(View::Thing(*id)));
        s.run(300.0);
        // To stop one was no failure, and who looks at it knows that it is done. So its tab has no mark for either.
        let plain = ["antigravity", "omp"].iter().find(|it| wants[name].starts_with(**it));
        let want = plain.map_or(&*wants[name], |it| it);
        assert_eq!(sign(&s, s.one(".tab.on")), want, "in its tab: {name}");
    }
}

#[test]
fn three_of_one_provider_lie_one_over_the_other_and_of_five_there_are_two_and_a_number() {
    for (all, many, more) in [(&SAME[..], 3, ""), (&FIVE, 2, "+3")] {
        // One that needs something says so in words in the list, in the place of these.
        let all: Vec<One> = all.iter().map(|one| (one.0, one.1, works as Is)).collect();
        let (mut s, ..) = with(&all);
        for (place, one, number) in [
            ("in the list", ".crew .pile-one", ".crew-more"),
            ("over the box", ".stack-signs > .pile-one", ".stack-more"),
        ] {
            let mut lies: Vec<_> = s.all(one).into_iter().map(|it| (s.rect(it), it)).collect();
            lies.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            assert_eq!(lies.len(), many, "{place}");
            assert!(lies.iter().all(|(it, _)| [it[2], it[3]] == [14.0, 14.0]), "{place}: {lies:?}");
            let what = |it: NodeId, what: &str| s.window.ui.query_all_in(it, what).unwrap().len();
            assert!(lies.iter().all(|it| what(it.1, ".who-is") == 1), "{place}");
            // An edge parts two of them. The last one lies over nothing.
            let edges: Vec<_> = lies.iter().map(|it| what(it.1, ".who > .who-edge")).collect();
            assert!(edges.iter().enumerate().all(|(n, it)| *it == usize::from(n + 1 < many)), "{place}: {edges:?}");
            for two in lies.windows(2) {
                let [(left, first), (right, _)] = two else { unreachable!() };
                assert_eq!(right[0] - left[0], 14.0, "{place} only the sign at its foot lies over the next: {lies:?}");
                // Whoever needs something stands first. So that one is whole, and the mark at its foot too.
                let over = s
                    .window
                    .ui
                    .hit_test(right[0] + 1.0, right[1] + 7.0)
                    .and_then(|it| s.window.ui.closest(it, ".pile-one"));
                assert!(over == Some(*first), "{place} the first lies on top");
            }
            if place == "in the list" {
                assert_eq!(s.says(number), more, "{place}");
            }
        }
    }
}

/// "See color while running, always in color", and nothing round it: no hexagon, no circle and no ground.
#[test]
fn who_helps_has_the_colour_of_its_maker_in_every_state_and_nothing_round_it() {
    let (mut s, of, _) = with(&STATES);
    crate::helpers::sees(&mut s.window.nova, of);
    s.run(600.0);
    for line in s.all(".helpers-line") {
        let all = |what: &str| s.window.ui.query_all_in(line, what).unwrap();
        let [who, is] = [all(".who")[0], all(".who-is")[0]];
        let agent = s.window.ui.attr(who, "data-agent").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        let look = |it: NodeId| s.window.ui.node(it).style().computed.clone();
        let ink = look(is).color(stencil_ui::css::Property::Color).to_rgba8();
        let want = match &*agent {
            "claude" => [0xd9, 0x77, 0x57],
            "codex" => [0xc4, 0xce, 0xde],
            "antigravity" => [0x5c, 0x8c, 0xff],
            "grok" => [0xd6, 0xd6, 0xd6],
            _ => continue,
        };
        assert_eq!(ink.rgb().0, want, "{agent}");
        for part in [who, s.window.ui.parent(who).unwrap()] {
            let ground = look(part).color(stencil_ui::css::Property::BackgroundColor);
            assert_eq!(ground.a(), 0.0, "{agent} stands on a ground");
        }
    }
}

/// The edge that parts two of them has the colour of the row, also of the chosen one.
#[test]
fn the_edge_of_who_helps_has_the_colour_of_its_row() {
    let (mut s, of, _) = with(&SAME);
    let row = s.window.ui.closest(s.all(".crew .pile-one")[0], ".session").unwrap();
    let colour = |s: &Screen, it: NodeId, what| s.window.ui.node(it).style().computed.color(what).to_rgba8().rgb().0;
    let (ink, ground) = (stencil_ui::css::Property::Color, stencil_ui::css::Property::BackgroundColor);
    let edge = s.window.ui.query_all_in(row, ".who-edge").unwrap()[0];
    assert_eq!(colour(&s, edge, ink), colour(&s, row, ground), "chosen");
    let other = s.window.nova.desk.all_agents().into_iter().find(|it| *it != of).unwrap();
    s.window.nova.act(|d| d.go(View::Thing(other)));
    s.over(row);
    s.run(600.0);
    let edge = s.window.ui.query_all_in(row, ".who-edge").unwrap()[0];
    assert_eq!(colour(&s, edge, ink), colour(&s, row, ground), "under the pointer");
}

/// In a narrow window the list lies over the talk, on glass. There the colour of the edge is what one sees of that glass, or each icon
/// would have a pale line round it.
#[test]
fn the_edge_of_who_helps_is_not_seen_on_the_list_over_a_talk() {
    for look in ["night", "black", "dusk"] {
        let (mut s, of, _) = with(&SAME);
        let other = s.window.nova.desk.all_agents().into_iter().find(|it| *it != of).unwrap();
        s.window.nova.act(|d| {
            _ = d.set("frame", look);
            d.go(View::Thing(other));
        });
        s.window.ui.set_viewport(480.0, 800.0, 2.0);
        s.over_nothing();
        s.run(600.0);
        s.press("#fold");
        s.over_nothing();
        s.run(700.0);
        let first = s.all(".left.over .crew .pile-one")[0];
        let edge = s.window.ui.query_all_in(first, ".who-edge").unwrap()[0];
        let colour = s.window.ui.node(edge).style().computed.color(stencil_ui::css::Property::Color).to_rgba8().rgb().0;
        let ([x, y, _, h], image) = (s.rect(first), s.image());
        let ground = image.pixels[(y + h / 2.0) as usize * 2 * image.width as usize + (x - 8.0) as usize * 2].0;
        let far = colour.iter().zip(ground).map(|(a, b)| a.abs_diff(b)).max().unwrap();
        assert!(far <= 3, "{look}: {colour:?} on {ground:?}");
    }
}

/// So a list of ten that are over is not ten green marks.
#[test]
fn what_is_done_is_green_until_one_has_seen_it() {
    let a_while_ago: Is = |it| {
        done(it);
        it.touched -= 60_000;
    };
    let (mut s, of, _) = with(&[("Measures the fields", "omp", a_while_ago), ("Counts the stock", "omp", a_while_ago)]);
    for (mark, says) in [(Mark::Working { work: Work::Help }, "omp done"), (Mark::Seen, "omp seen")] {
        let mut own = s.window.nova.desk.thing(of).unwrap().clone();
        (own.rev, own.mark, own.waits) = (own.rev + 1_000, mark, false);
        s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: own.rev, rows: vec![Row::Thing(own)], anew: false }));
        crate::helpers::sees(&mut s.window.nova, of);
        s.run(600.0);
        let page: Vec<_> = s.all(".helpers-line").into_iter().map(|it| sign(&s, it)).collect();
        assert_eq!(page, [says, says], "{mark:?}");
    }
}

/// Beside it stands no icon of its provider any more, and of its word there is nothing: what it waits for has that room.
#[test]
fn what_one_waits_for_is_whole_on_the_page() {
    let (mut s, of, _) = with(&STATES);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    crate::helpers::sees(&mut s.window.nova, of);
    s.run(600.0);
    let (says, time) = (s.one(".helpers-waits > .fades"), s.one(".helpers-line:has(.helpers-waits) .helper-time"));
    let (all, room) = (s.window.ui.scroll_size(says).w, s.window.ui.box_size(says).w);
    assert!(all <= room, "{all} in {room}");
    // The time stands at the end of a place that is as wide as the word and itself.
    let ui = &s.window.ui;
    let text = std::iter::successors(Some(time), |it| ui.children(*it).first().copied()).last().unwrap();
    let [from, to] = [0, ui.text_content(text).len()].map(|at| stencil_ui::TextPos::new(ui, text, at));
    let begins = ui.text_rects(from, to).iter().map(|it| it.x).fold(f32::MAX, f32::min);
    let [x, _, w, _] = s.rect(says);
    assert!(x + w <= begins, "over the time: {x} {w} {begins}");
}

/// One that helps nobody and runs in this agent.
fn becomes(s: &mut Screen, id: ThingId, agent: &str, is: Is) {
    let mut it = s.window.nova.desk.thing(id).unwrap().clone();
    let pick = Pick { agent: agent.into(), model: None, effort: None };
    (it.rev, it.kind, it.answers, it.at_it) = (it.rev + 1_000, Kind::Thread { pick: Some(pick) }, None, None);
    it.ran.clear();
    is(&mut it);
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }));
    s.run(600.0);
}

/// Where the sign of any talk stood, or a hexagon: the tab of a session at rest, what it asks in the Inbox and the way there.
#[test]
fn a_session_has_the_icon_of_its_provider_where_its_name_stands() {
    let shows = |s: &Screen, what: &str| {
        let is = |root| stencil_icons::IconHandle { root }.current(&s.window.ui);
        s.all(what).into_iter().filter_map(is).collect::<Vec<_>>()
    };
    let (mut s, of, _) = with(&[STATES[4]]);
    becomes(&mut s, of, "codex", |it| (it.mark, it.waits) = (Mark::Seen, false));
    assert_eq!(shows(&s, ".tab.on .mark svg"), [Icon::Codex.any()], "in its tab");
    becomes(&mut s, of, "grok", |it| (it.mark, it.line) = (Mark::Asks, "Which of the two?".into()));
    // Beside a session one would give it to that one.
    s.press("#new-tab");
    s.key(Key::Char('i'), CTRL);
    s.until("what it asks", |s| !s.all(".mail-row").is_empty());
    s.run(600.0);
    assert_eq!(sign(&s, s.all(".mail-row")[0]), "grok", "in the Inbox");
    assert_eq!(shows(&s, ".mail-row [data-does=\"agent\"] svg"), [Icon::Grok.any()], "the way to it");
}

#[test]
#[ignore = "pictures to look at"]
fn a_session_has_the_icon_of_its_provider_in_its_tab_and_in_the_inbox() {
    let makes = || {
        let (mut s, of, _) = with(&TWO);
        let others: Vec<_> = s.window.nova.desk.all_agents().into_iter().filter(|it| *it != of).collect();
        for (id, agent) in others.into_iter().zip(["codex", "grok", "antigravity", "omp"]) {
            becomes(&mut s, id, agent, |it| {
                (it.mark, it.from, it.line) = (Mark::Asks, None, "Which of the two?".into())
            });
        }
        s
    };
    each("55-icons", makes, |it| {
        it.shot("sessions-1-tabs");
        it.s.key(Key::Char('i'), CTRL);
        it.s.run(900.0);
        it.shot("sessions-2-inbox");
    });
}
