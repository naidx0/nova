//! Signs in place of words, as a person sees them: under the box, in the foot and in the list. It asks only for what 0.0.10
//! has too, so the same file draws the version before. `NOVA_PICTURES=<folder>` and `calm_tests:: --ignored`.

use std::cell::Cell;

use nova_desk::{Lines, View};
use nova_model::computer::Kind as Made;
use nova_model::health::{Load, Span, Used};
use nova_model::{
    Body, Call, CallState, Down, Ended, Host, HostId, Item, ItemId, Kind, Mark, PROTOCOL, Row, Said, Sent, StartId,
    Thing, ThingId, Tool, Who, Why, Work, Workspace, WorkspaceId,
};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, ScrollBehavior, ScrollPhase};

use crate::tests::Screen;

thread_local! {
    /// How busy this computer is in the pictures. The window looks by itself every few seconds, and would say something else.
    static LOAD: Cell<Option<Load>> = const { Cell::new(None) };
}

const LOOKS: [&str; 3] = ["night", "ultra", "black"];
const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];

/// Two sessions on another computer of the person, which is there or went five minutes ago.
fn far(s: &mut Screen, name: &str, made: Made, does: [&str; 2], away: bool) -> ThingId {
    let (road, now, space) = (format!("ssh:{}", does[0]), crate::nova::now(), WorkspaceId::new());
    let (system, laptop, version) = ("macos".into(), made == Made::Macbook, "1".into());
    let host = Host { id: HostId::new(), name: name.into(), system, laptop, made: Some(made), version };
    let all = does.map(|it| Thing {
        mark: Mark::Seen,
        line: "Done".into(),
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, it.into(), now - 40 * 60_000)
    });
    let id = all[0].id;
    let mut rows = vec![Row::Workspace(Workspace::new(space, "Website".into(), None, now))];
    rows.extend(all.map(Row::Thing));
    s.window.nova.act(|d| {
        d.link(&road);
        d.hear(&road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(&road, Down::Rows { rev: 1, rows, anew: true });
        if away {
            d.time(now - 5 * 60_000);
            d.hear(&road, Down::Bye { words: nova_model::AWAY.into() });
            d.time(now);
        }
    });
    s.run(200.0);
    id
}

/// A session here, in a project with a branch, whose memory is so full.
fn here(s: &mut Screen, full: u32) -> ThingId {
    let place = s.folder().join("shop");
    std::fs::create_dir_all(place.join(".git")).unwrap();
    std::fs::write(place.join(".git/HEAD"), "ref: refs/heads/fix/pay\n").unwrap();
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "shop", Some(place.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.say(&format!("full {full}\nsay The receipt rounds once now, like the till."));
    s.until("an answer", |s| s.says(".answer").contains("once now") && !s.window.nova.desk.paper(thing).works);
    s.until("its context", |s| !s.all(".says-context").is_empty());
    plans(s, [[34, 61], [12, 71]]);
    thing
}

/// Each look and size in a window of its own, at the same moment.
fn each(name: &str, walks: impl Fn(&mut Screen, &dyn Fn(&mut Screen, &str))) {
    for look in LOOKS {
        for (wide, high) in SIZES {
            let mut s = Screen::new();
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            let shot = |s: &mut Screen, moment: &str| {
                s.run(700.0);
                if let Some(load) = LOAD.get() {
                    for _ in 0..10 {
                        s.window.nova.my::<crate::foot::Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
                        s.run(50.0);
                    }
                }
                s.shot(&format!("{name}-{moment}-{look}-{wide}"));
            };
            walks(&mut s, &shot);
        }
    }
}

#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn under_the_box() {
    each("box", |s, shot| {
        let thing = here(s, 16);
        s.over_nothing();
        shot(s, "1-one-computer");
        far(s, "Mac mini", Made::Mini, ["Opening hours for the spring", "Labels for the honey jars"], false);
        shot(s, "2-a-second-computer");
        let studio = far(s, "Mac Studio", Made::Studio, ["Photos for the catalogue", "Order form on the phone"], true);
        s.window.nova.act(|d| d.go(View::Thing(studio)));
        shot(s, "3-on-one-that-is-away");
        let other = far(s, "Mac mini", Made::Mini, ["Move the old letters", "Count the jars"], false);
        s.window.nova.act(|d| d.go(View::Thing(other)));
        shot(s, "4-two-of-a-kind");
        s.window.nova.act(|d| d.go(View::Thing(thing)));
        s.run(400.0);
        for full in [74, 91] {
            s.press(".pane.on textarea");
            s.say(&format!("full {full}\nsay That is all of it."));
            s.until("fuller", |s| {
                s.window.nova.desk.memory(thing).is_some_and(|it| (it.part() * 100.0).round() as u32 == full)
                    && !s.window.nova.desk.paper(thing).works
            });
            shot(s, &format!("5-context-{full}"));
        }
        s.over(s.one(".says-context"));
        s.run(1500.0);
        stencil_kit::TooltipLayer::default().sync(&mut s.window.ui);
        shot(s, "6-under-the-pointer");
    });
}

#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn under_the_box_by_keys() {
    each("keys", |s, shot| {
        here(s, 34);
        far(s, "Mac mini", Made::Mini, ["Opening hours for the spring", "Labels for the honey jars"], false);
        for (what, name) in [(".says-context", "context"), (".says-computers", "computer")] {
            let Some(it) = s.all(what).first().copied() else { continue };
            s.window.ui.focus(it);
            s.key(Key::Tab, Modifiers::default());
            s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
            shot(s, name);
        }
    });
}

/// How full the two plans of a person are, five hours and the week of each.
fn plans(s: &mut Screen, all: [[u8; 2]; 2]) {
    let now = s.window.nova.desk.now();
    let one = |(agent, [hours, week]): (&str, [u8; 2])| {
        let span = |minutes: i64, percent| Span {
            model: String::new(),
            minutes: Some(minutes as _),
            percent,
            until: Some(now + minutes * 20_000),
        };
        Used { agent: agent.into(), at: now, spans: vec![span(300, hours), span(10_080, week)], ..Used::default() }
    };
    let all = ["claude", "codex"].into_iter().zip(all).map(one).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Plans(all)));
}

#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn the_foot() {
    let load = |busy, used, free| {
        LOAD.set(Some(Load { busy, cores: 10, used, all: 24.0, net: [0.0; 2], disk: Some([free, 494.0]) }));
    };
    each("foot", |s, shot| {
        here(s, 16);
        load(0.12, 9.3, 212.0);
        s.over_nothing();
        shot(s, "1-a-calm-day");
        for (what, name) in [("#says-plan-claude", "2-pointer-on-a-plan"), ("#says-memory", "3-pointer-on-memory")] {
            if let Some(it) = s.all(what).first().copied() {
                s.over(it);
                shot(s, name);
            }
        }
        s.over_nothing();
        plans(s, [[93, 74], [12, 71]]);
        load(0.97, 23.2, 20.0);
        shot(s, "4-nearly-used-up");
        let now = s.window.nova.desk.now();
        let span = |model: &str, minutes: u32, percent| Span {
            model: model.into(),
            minutes: Some(minutes),
            percent,
            until: Some(now + i64::from(minutes) * 20_000),
        };
        let spans = vec![span("", 300, 34), span("", 10_080, 61), span("Opus", 10_080, 95)];
        let plan = Used { agent: "claude".into(), at: now, spans, ..Used::default() };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Plans(vec![plan])));
        s.run(200.0);
        let it = s.one("#says-plan-claude");
        s.over(it);
        shot(s, "5-one-model-nearly-used-up");
        LOAD.set(None);
    });
}

/// The sessions of the drawings in `docs/ideas/list`: on this computer, on one that is there and on one that went five minutes
/// ago. Which helps whom, who asks and who failed is all in here.
pub fn list_of_a_day(s: &mut Screen) {
    let run = |work| Mark::Working { work };
    let helpers: [(&str, &[&str], bool); 3] = [
        (
            "Order form on the phone",
            &["Fields on the phone", "Pay by card", "Words of the form", "Letters after the order"],
            false,
        ),
        (
            "Search finds nothing",
            &[
                "Words with a typing error",
                "Names of the teas",
                "Pages without a title",
                "Prices in the search",
                "Order of what is found",
                "Search on the phone",
                "Old addresses",
            ],
            false,
        ),
        ("Till for the market", &["Receipts without a printer", "Coins of the market", "List of the goods"], true),
    ];
    let here = [
        ("Plan for the spring market", 1, Mark::Seen, "", 60),
        ("Receipt one cent off", 0, Mark::Asks, "May I change the till too?", 2),
        ("Prices for the summer", 0, Mark::Fresh, "The prices are in.", 9),
        ("Order form on the phone", 1, run(Work::Help), "", 14),
        ("Search finds nothing", 1, run(Work::Help), "", 16),
        ("Till for the market", 0, run(Work::Help), "", 18),
        ("Labels for the honey jars", 0, Mark::Seen, "", 80),
        ("Count the jars", 0, Mark::Seen, "", 700),
    ];
    let mini = [
        ("Send the invoices", 2, Mark::Stopped, "No room left on the disk", 5),
        ("Letter to all customers", 0, run(Work::Write), "Writing letter.md", 4),
        ("Tax for the last quarter", 2, Mark::Seen, "", 200),
    ];
    let book = [
        ("Opening hours for the spring and the summer holidays", 1, Mark::Seen, "", 40),
        ("Photos for the catalogue", 0, Mark::Seen, "", 45),
        ("Move the old letters", 2, Mark::Seen, "", 900),
        ("Names for the new teas and their labels", 1, run(Work::Write), "Writing teas.md", 7),
    ];
    let now = crate::nova::now();
    let all: [(&str, &str, Made, &[_]); 3] = [
        (nova_desk::HERE, "", Made::Macbook, &here),
        ("ssh:mini", "Mac mini", Made::Mini, &mini),
        ("ssh:book", "MacBook Pro", Made::Macbook, &book),
    ];
    for (road, name, made, sessions) in all {
        let spaces = ["Shop", "Website", "Accounts"].map(|name| {
            let mut it = Workspace::new(WorkspaceId::new(), name.into(), None, now);
            it.rev = 1;
            it
        });
        let mut rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).collect();
        let new = |name: &str, space: usize, mark: Mark, line: &str, ago: i64| {
            let kind = Kind::Thread { pick: None };
            let mut it = Thing::new(ThingId::new(), spaces[space].id, kind, name.into(), now - ago * 60_000);
            it.times.note(&mark, now - ago * 60_000);
            (it.rev, it.mark, it.line) = (1, mark, line.into());
            it
        };
        for &(name, space, ref mark, line, ago) in sessions {
            let mut it = new(name, space, mark.clone(), line, ago);
            it.pinned = name.starts_with("Plan");
            it.settled = ago > 500;
            it.settled_at = it.settled.then_some(it.touched);
            if let Some((_, parts, asks)) = helpers.iter().find(|of| of.0 == name) {
                for (n, part) in (0..).zip(*parts) {
                    let mark = if *asks && n == 1 { Mark::Asks } else { run(Work::Read) };
                    let mut helper = new(part, space, mark, "Reading hours.md", 3);
                    (helper.from, helper.inside, helper.made) = (Some(it.id), true, helper.made + n);
                    rows.push(Row::Thing(helper));
                }
            }
            rows.push(Row::Thing(it));
        }
        s.window.nova.act(|d| {
            if road != nova_desk::HERE {
                let (system, laptop) = ("macos".into(), made == Made::Macbook);
                let host = Host {
                    id: HostId::new(),
                    name: name.into(),
                    system,
                    laptop,
                    made: Some(made),
                    version: "1".into(),
                };
                d.link(road);
                d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            }
            d.hear(road, Down::Rows { rev: 1, rows, anew: road != nova_desk::HERE });
            if road.ends_with("book") {
                d.time(now - 5 * 60_000);
                d.hear(road, Down::Bye { words: nova_model::AWAY.into() });
                d.time(now);
            }
        });
    }
    s.until("they stand there", |s| s.window.nova.desk.left().len() > 10);
    // Whoever rests in a project stands in the folder of that.
    s.window.nova.act(|d| {
        let closed = (0..).map_while(|at| d.group(at)).filter(|it| !it.open).map(|it| it.name.to_owned());
        closed.collect::<Vec<_>>().iter().for_each(|name| d.fold_group(name));
    });
    s.over_nothing();
    s.run(400.0);
}

/// The row of the session with this name, in the list or among what is settled.
pub fn row(s: &Screen, name: &str) -> stencil_ui::NodeId {
    let id = s.window.nova.desk.things().find(|it| it.name == name).expect("one of the day").id;
    let button = s.one(&format!("#side-{id}, #in-{id}"));
    s.window.ui.closest(button, ".session").expect("it stands in a row")
}

/// It asks something now and goes to the top of the list with that, or it goes on with its work.
pub fn asks(s: &mut Screen, name: &str, asks: bool) {
    let (now, desk) = (crate::nova::now(), &s.window.nova.desk);
    let mut it = desk.things().find(|it| it.name == name).expect("one of the day").clone();
    let road = desk.road_of(it.id).expect("its computer").to_owned();
    it.rev += 1;
    (it.mark, it.line) = if asks {
        (Mark::Asks, "May I change the till too?".into())
    } else {
        (Mark::Working { work: Work::Help }, String::new())
    };
    it.moment = if asks { Some(now) } else { it.moment };
    it.times.note(&it.mark, now);
    let changed = Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(&road, changed));
}

#[test]
#[ignore = "NOVA_PICTURES=<folder>"]
fn the_list() {
    each("list", |s, shot| {
        list_of_a_day(s);
        let small = s.all(".session").is_empty();
        if small {
            crate::left::come(&mut s.window.nova);
        }
        for (lines, name) in [(Lines::Two, "two"), (Lines::One, "one"), (Lines::Three, "three")] {
            s.window.nova.act(|d| d.show_lines(lines));
            s.over_nothing();
            shot(s, name);
            for (what, of) in
                [("Names for the new teas and their labels", "away"), ("Order form on the phone", "helpers")]
            {
                let row = row(s, what);
                s.over(row);
                shot(s, &format!("{name}-pointer-{of}"));
            }
        }
        // The card of each state.
        s.window.nova.act(|d| d.show_lines(Lines::Two));
        s.over_nothing();
        s.run(600.0);
        for (what, of) in [
            ("Receipt one cent off", "asks"),
            ("Send the invoices", "failed"),
            ("Prices for the summer", "done"),
            ("Search finds nothing", "seven"),
            ("Till for the market", "asks-for-another"),
            ("Tax for the last quarter", "rests"),
        ] {
            let row = row(s, what);
            s.over(row);
            shot(s, &format!("card-{of}"));
        }
        for (lines, name) in [(Lines::Two, "two"), (Lines::One, "one")] {
            s.window.nova.act(|d| {
                d.show_lines(lines);
                d.make_left(Some(200));
            });
            s.over_nothing();
            shot(s, &format!("{name}-narrow"));
            let row = row(s, "Names for the new teas and their labels");
            s.over(row);
            shot(s, &format!("{name}-narrow-pointer"));
            s.over(s.one("#default"));
            shot(s, &format!("{name}-narrow-head"));
        }
        s.window.nova.act(|d| {
            d.show_lines(Lines::Two);
            d.make_left(None);
        });
        s.over_nothing();
        // The light is in the middle of its way over the names at work.
        s.jump((24_000.0 - s.now % 23_000.0) / 1000.0);
        shot(s, "light");
        s.window.ui.set_reduced_motion(true);
        shot(s, "light-less-motion");
        s.window.ui.set_reduced_motion(false);
        s.press("#settled");
        shot(s, "settled");
        if !small {
            s.window.nova.act(|d| d.make_slim(true));
            shot(s, "tiles");
            s.press("#settled");
            s.run(600.0);
            s.over(s.all(".put-away .session")[0]);
            shot(s, "tiles-settled-card");
        }
    });
}

const ASKS: &str = "May I change the till too, and with it all of the receipts of the last year?";
/// The way to the computer that has the 2,000.
const ROAD: &str = "ssh:Many";

/// A window beside 2,000 sessions of another computer, two lines each. Of forty one asks, one has something new, one is at work.
fn two_thousand() -> (Screen, Vec<Thing>, NodeId) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let (now, space) = (crate::nova::now(), WorkspaceId::new());
    let all: Vec<Thing> = (0..2_000_i64)
        .map(|n| {
            let mark = match n % 40 {
                0 => Mark::Asks,
                1 => Mark::Fresh,
                2 => Mark::Working { work: Work::Run },
                _ => Mark::Seen,
            };
            let pick = Kind::Thread { pick: None };
            Thing {
                rev: 1,
                mark,
                group: Some("All helpers".into()),
                line: if n % 40 == 0 { ASKS.into() } else { format!("Step {n} of the receipt") },
                ..Thing::new(ThingId::new(), space, pick, format!("Receipt {n}"), now - n * 5_000)
            }
        })
        .collect();
    let mut rows = vec![Row::Workspace(Workspace::new(space, "Website".into(), None, now))];
    rows.extend(all.iter().cloned().map(Row::Thing));
    let (id, system) = (HostId::new(), "macos".into());
    let host = Host { id, name: "Studio".into(), system, laptop: false, made: Some(Made::Studio), version: "1".into() };
    s.window.nova.act(|d| {
        d.link(ROAD);
        d.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(ROAD, Down::Rows { rev: 1, rows, anew: true });
    });
    s.run(900.0);
    if s.all(".session").len() < 5 {
        s.press(".head.group");
        s.run(900.0);
    }
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    s.run(900.0);
    let list = s.one(".list");
    let whole = s.window.ui.max_scroll(list).y;
    assert!(whole > 50_000.0, "{whole}: all of them are in the list");
    (s, all, list)
}

/// The middle and the longest of 120 pictures in milliseconds, what the window works for one, what drawing it takes and the card of
/// that, how many of them came late, how many rows the kit measured for one in the list, and what all threads of this program
/// worked for one. That last one tells whether something ran beside them: beside the first ones programs for the card can still be
/// made. It says something only beside another version on the same machine: `window/tests/list_beside.py`.
fn timed(s: &mut Screen, what: &str, mut does: impl FnMut(&mut Screen, usize)) {
    const LATE: f64 = 1000.0 / 60.0;
    let mut measured = 0;
    let (mut works, mut draws, mut card, mut took, mut began) = (0.0, 0.0, 0.0, vec![], 0.0);
    for n in 0..140 {
        if n == 20 {
            began = crate::tests::worked();
        }
        let it = s.moment_of(|s| does(s, n));
        measured = measured.max(s.all(".list .as-high").len());
        // The window's own work for this picture and the drawing of it, once what comes first is over.
        if n >= 20 {
            (works, draws, card) = (works + it.works, draws + it.draws, card + it.card);
            took.push(it.works + it.draws);
        }
    }
    let threads = (crate::tests::worked() - began) * 1000.0 / took.len() as f64;
    took.sort_by(f64::total_cmp);
    let late = took.iter().filter(|it| **it > LATE).count();
    println!(
        "MANY {what}: middle {:.2}, longest {:.2}, works {:.2}, draws {:.2}, card {:.2}, late {late} of {}, measured {measured}, threads {threads:.1}",
        took[60],
        took[119],
        works / took.len() as f64,
        draws / took.len() as f64,
        card / took.len() as f64,
        took.len()
    );
}

/// What a list of 2,000 costs, two lines each: a step of the wheel, the same once more, one session that changes, fifty at once
/// that change how they stand, and the wheel with the pointer away, for over the row where that rests a card can come.
/// `window/tests/list_beside.py`.
#[test]
#[ignore = "a measure"]
fn two_thousand_sessions() {
    let (mut s, mut all, list) = two_thousand();
    for what in ["wheel", "again"] {
        timed(&mut s, what, |s, n| wheel(s, list, n));
        s.window.ui.scroll_to(list, 0.0, 0.0, ScrollBehavior::Instant);
        s.run(900.0);
    }
    let mut change = |s: &mut Screen, which: &mut dyn Iterator<Item = usize>, mark: &dyn Fn(usize) -> Mark| {
        let rows = which.map(|at| {
            let it = &mut all[at];
            (it.rev, it.mark) = (it.rev + 1, mark(at));
            it.line = if it.mark == Mark::Asks { ASKS.into() } else { format!("Step {} of the receipt", it.rev) };
            Row::Thing(it.clone())
        });
        let rows: Vec<_> = rows.collect();
        let rev = all.iter().map(|it| it.rev).max().unwrap();
        s.window.nova.act(|d| d.hear(ROAD, Down::Rows { rev, rows, anew: false }));
    };
    let stands = |n: usize| match n % 4 {
        0 => Mark::Asks,
        1 => Mark::Working { work: Work::Run },
        2 => Mark::Fresh,
        _ => Mark::Seen,
    };
    timed(&mut s, "one", |s, n| change(s, &mut std::iter::once(5), &|_| stands(n)));
    timed(&mut s, "fifty", |s, n| change(s, &mut (0..100).step_by(2), &|at| stands(n + at / 2)));
    s.over_nothing();
    timed(&mut s, "away", |s, n| wheel(s, list, 140 + n));
}

/// The list stands 90 further down for each picture, and begins again long after the kit forgot what stood there.
fn wheel(s: &mut Screen, list: NodeId, n: usize) {
    s.window.ui.scroll_to(list, 0.0, 400.0 + (n * 90 % 50_000) as f32, ScrollBehavior::Instant);
}

fn mine(text: String) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// What an agent did in one turn: what was asked, two steps and an answer.
fn turn(n: usize) -> [Body; 5] {
    let step = |tool, target: String| {
        let (state, took) = (CallState::Done, Some(1_200));
        Body::Call(Call { tool, target, state, took, ..Call::default() })
    };
    let answer = format!(
        "Part **{n}** rounds once, in `total.ts`.\n\n- The till rounds first\n- The receipt takes its number\n\nThat is all of it."
    );
    [
        mine(format!("What does part {n} of the receipt say?")),
        step(Tool::Read, format!("src/part-{n}.ts")),
        step(Tool::Run, format!("npm test -- part-{n}")),
        Body::Words { text: answer, done: true },
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ]
}

/// A talk in which so many turns are over, and one whose agent works and writes.
pub struct Talk {
    pub s: Screen,
    pub thing: ThingId,
    item: ItemId,
    at: u64,
}

impl Talk {
    pub fn of(turns: usize) -> Self {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        // It works on until somebody stops it: one that has ended has no light, and nothing to draw.
        s.say("say Hello.\nwait");
        s.until("an answer", |s| s.says(".answer").contains("Hello"));
        let thing = s.window.nova.here().unwrap();
        s.window.nova.by_itself();
        let head = "Here it is.\n\n";
        let mut bodies: Vec<Body> = (0..turns).flat_map(turn).collect();
        bodies.push(mine("And all of it once more?".into()));
        bodies.push(Body::Words { text: head.into(), done: false });
        let mut item = ItemId::new();
        let items = bodies.into_iter().zip(1..).map(|(body, n)| {
            let id = ItemId::new();
            item = id;
            Item { id, thing, n, rev: 50, at: n as i64 * 1_000, run: None, stands: None, body }
        });
        let down = Down::Items { thing, rev: 50, items: items.collect(), older: Some(false), anew: true };
        s.window.nova.hear(nova_desk::HERE, vec![down]);
        s.run(2_000.0);
        Self { s, thing, item, at: head.len() as u64 }
    }

    /// The agent writes on, as often as it does: in each twelfth picture.
    pub fn writes(&mut self, n: usize) -> Vec<Down> {
        if n % 12 != 0 {
            return vec![];
        }
        let text = format!("- **Line {n}** of `an answer`, long enough to break in its middle in a narrow window.\n");
        let (at, thing, item) = (self.at, self.thing, self.item);
        self.at += text.len() as u64;
        vec![Down::Grow { thing, item, at, text }]
    }
}

pub fn hears(s: &mut Screen, said: Vec<Down>) {
    if !said.is_empty() {
        s.window.nova.hear(nova_desk::HERE, said);
        s.pictures.invalidate();
    }
}

/// The wheel where the pointer lies, and no picture yet.
pub fn turns(s: &mut Screen, at: NodeId, dy: f32) {
    let (x, y) = s.middle(at);
    let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods });
}

/// What a long talk costs whose agent works: a turn of the wheel upwards from its end, the same once more, and words that stream
/// there. Its box has the glass of a window that a card draws. `window/tests/list_beside.py --talk`.
#[test]
#[ignore = "a measure"]
fn a_long_talk() {
    let mut it = Talk::of(100);
    let talk = it.s.one(".talk-scroll");
    let y = |s: &Screen| s.window.ui.node(talk).scroll.y;
    for what in ["wheel", "again"] {
        let from = y(&it.s);
        timed(&mut it.s, what, |s, _| turns(s, talk, -90.0));
        let went = from - y(&it.s);
        // A row that is seen for the first time gets its real height, so it is not 90 for each.
        assert!(went > 10_000.0, "it went up by {went}");
        // Further than it is long: to its end, for it gets higher where its rows are seen.
        turns(&mut it.s, talk, 100_000.0);
        it.s.run(900.0);
        let left = it.s.window.ui.max_scroll(talk).y - y(&it.s);
        assert!(left < 1.0, "{left} are left to its end");
    }
    let mut said: Vec<_> = (0..140).map(|n| it.writes(n)).collect();
    timed(&mut it.s, "words", |s, n| hears(s, std::mem::take(&mut said[n])));
}

/// What the drawing of that list goes into: the same wheel over it, each time with one thing less to draw. By turns and four times,
/// of which the first does not count, for programs for the card are made beside it. Of one picture, the middle of each: how long
/// its drawing takes, how long the card, how long all threads of this program, and the kit without the card, in milliseconds.
/// Then how many passes, draws and new textures it has. `window/tests/list_beside.py --pieces` has it beside another version.
#[test]
#[ignore = "a measure"]
fn what_the_list_is_drawn_for() {
    /// What is less, how, and whether rows come that nobody has seen.
    const LESS: [(&str, &str, bool); 9] = [
        ("all of it", "", true),
        ("no new rows", "", false),
        ("names do not fade", ".list * { mask-image: none !important; }", true),
        ("its ends do not fade", ".list { mask-image: none !important; animation: none !important; }", true),
        ("no signs", ".list .stands { visibility: hidden !important; }", true),
        ("no words", ".list .what { visibility: hidden !important; }", true),
        ("no list", ".list { visibility: hidden !important; }", true),
        ("nothing beside it", ".panes { visibility: hidden !important; }", true),
        ("nothing at all", ".window { visibility: hidden !important; }", true),
    ];
    const COUNTS: usize = 22;
    let middle = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    let (mut s, _, list) = two_thousand();
    s.over_nothing();
    let mut all = LESS.map(|_| vec![]);
    for n in 0..4 * LESS.len() {
        let (round, which) = (n / LESS.len(), n % LESS.len());
        let (_, sheet, new) = LESS[which];
        s.window.ui.add_sheet("less", sheet);
        let (mut began, mut its) = (0.0, vec![]);
        for at in 0..8 + COUNTS {
            // The first ones draw everything anew.
            if at == 8 {
                (began, its) = (crate::tests::worked(), vec![]);
            }
            let it = s.moment_of(|s| wheel(s, list, n * (8 + COUNTS) + if new { at } else { at % 2 }));
            let kit = s.card().frame_timings();
            let plans = kit.plan_ms + kit.fragments_ms + kit.encode_ms;
            its.push([it.draws, it.card, plans, kit.passes.into(), kit.draws.into(), kit.created.into()]);
        }
        let threads = (crate::tests::worked() - began) * 1000.0 / COUNTS as f64;
        s.window.ui.remove_sheet("less");
        if round > 0 {
            let time = |of: usize| middle(its.iter().map(|it| it[of]).collect());
            let many = |of: usize| its.iter().map(|it| it[of]).sum::<f64>() / COUNTS as f64;
            all[which].push([time(0), time(1), threads, time(2), many(3), many(4), many(5)]);
        }
    }
    let mut told = String::new();
    for ((what, ..), its) in LESS.iter().zip(all) {
        let [draws, card, threads, kit, passes, calls, new] =
            std::array::from_fn(|of| middle(its.iter().map(|it: &[f64; 7]| it[of]).collect()));
        told += &format!("LIST {what}: {draws:.2} {card:.2} {threads:.1} {kit:.2} {passes:.1} {calls:.1} {new:.2}\n");
    }
    println!("{told}");
    crate::tests::notes("what-the-list-is-drawn-for", &told);
}

/// What they cost on a computer that is away beside five more that are: a step of the wheel, and all of them looked at anew. The
/// middle and the slowest twentieth.
#[test]
#[ignore = "a measure"]
fn two_thousand_sessions_that_are_away() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let (now, road, space) = (crate::nova::now(), "ssh:Many", WorkspaceId::new());
    let all: Vec<Thing> = (0..2_000_i64)
        .map(|n| {
            let mark = match n % 40 {
                0 => Mark::Asks,
                1 => Mark::Fresh,
                2 => Mark::Working { work: Work::Run },
                _ => Mark::Seen,
            };
            let pick = Kind::Thread { pick: None };
            Thing {
                rev: 1,
                mark,
                group: Some("All helpers".into()),
                line: format!("Step {n} of the receipt"),
                ..Thing::new(ThingId::new(), space, pick, format!("Receipt {n}"), now - n * 5_000)
            }
        })
        .collect();
    let mut rows = vec![Row::Workspace(Workspace::new(space, "Website".into(), None, now))];
    rows.extend(all.into_iter().map(Row::Thing));
    let (id, system) = (HostId::new(), "macos".into());
    let host = Host { id, name: "Studio".into(), system, laptop: false, made: Some(Made::Studio), version: "1".into() };
    s.window.nova.act(|d| {
        d.link(road);
        d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(road, Down::Rows { rev: 1, rows, anew: true });
        for n in 0..5 {
            let (road, id, system) = (format!("ssh:{n}"), HostId::new(), "macos".into());
            let name = format!("Studio {n}");
            let host = Host { id, name, system, laptop: false, made: Some(Made::Studio), version: "1".into() };
            d.link(&road);
            d.hear(&road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            d.hear(&road, Down::Bye { words: nova_model::AWAY.into() });
        }
        d.hear(road, Down::Bye { words: nova_model::AWAY.into() });
        d.show_lines(Lines::Two);
    });
    s.run(900.0);
    if s.all(".session").len() < 5 {
        s.press(".head.group");
        s.run(900.0);
    }
    let list = s.one(".list");
    let whole = s.window.ui.max_scroll(list).y;
    assert!(whole > 50_000.0, "{whole}: all of them are in the list");
    let timed = |s: &mut Screen, does: &mut dyn FnMut(&mut Screen, usize)| {
        let mut took: Vec<f64> = (0..140)
            .map(|n| {
                // The window's own work for this picture, without the drawing of it.
                s.moment_of(|s| does(s, n)).works
            })
            .skip(20)
            .collect();
        took.sort_by(f64::total_cmp);
        (took[60], took[114])
    };
    for round in 1..=3 {
        let wheel = timed(&mut s, &mut |s, n| {
            let y = 400.0 + n as f32 * 90.0;
            s.window.ui.scroll_to(list, 0.0, y, stencil_ui::ScrollBehavior::Instant);
        });
        // With other lines each row is looked at anew.
        let anew = timed(&mut s, &mut |s, n| {
            s.window.nova.act(|d| d.show_lines(if n % 2 == 0 { Lines::One } else { Lines::Two }));
        });
        println!("AWAY {round}: wheel {:.2} and {:.2}, anew {:.2} and {:.2}", wheel.0, wheel.1, anew.0, anew.1);
    }
}
