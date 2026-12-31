//! The list at the side, as a person sees it on a day with all that can stand in it. It asks only for what 0.0.10 has
//! too, so the same file draws the version before. `NOVA_PICTURES=<folder>` and `calm_tests:: --ignored`.

use nova_desk::Lines;
use nova_model::computer::Kind as Made;
use nova_model::{
    Down, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
};

use crate::tests::Screen;

const LOOKS: [&str; 2] = ["night", "ultra"];
const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];

/// Each look and size in a window of its own, at the same moment.
fn each(name: &str, walks: impl Fn(&mut Screen, &dyn Fn(&mut Screen, &str))) {
    for look in LOOKS {
        for (wide, high) in SIZES {
            let mut s = Screen::new();
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            let shot = |s: &mut Screen, moment: &str| {
                s.run(700.0);
                s.shot(&format!("{name}-{moment}-{look}-{wide}"));
            };
            walks(&mut s, &shot);
        }
    }
}

/// The sessions of the drawings in `docs/ideas/list`: on this computer, on one that is there and on one that went five minutes
/// ago. Which helps whom, who asks and who failed is all in here.
pub fn list_of_a_day(s: &mut Screen) {
    let run = |work| Mark::Working { work };
    let helped = |name, count, asks| (name, (count, asks));
    let helpers = [
        helped("Order form on the phone", 4, false),
        helped("Search finds nothing", 7, false),
        helped("Till for the market", 3, true),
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
            if let Some((_, (count, asks))) = helpers.iter().find(|of| of.0 == name) {
                for n in 0..*count {
                    let mark = if *asks && n == 1 { Mark::Asks } else { run(Work::Read) };
                    let mut helper = new(&format!("Part {n}"), space, mark, "Reading hours.md", 3);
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
        }
        s.window.nova.act(|d| d.make_left(None));
        s.over_nothing();
        s.press("#settled");
        shot(s, "settled");
        if !small {
            s.window.nova.act(|d| d.make_slim(true));
            shot(s, "tiles");
        }
    });
}

/// What a list of 2,000 costs: a step of the wheel, and one session of them that changes. The middle and the slowest twentieth
/// of 120 steps, in milliseconds. It says something only beside another version on the same machine.
#[test]
#[ignore = "a measure"]
fn two_thousand_sessions() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let (now, road, space) = (crate::nova::now(), "ssh:Many", WorkspaceId::new());
    let mut all: Vec<Thing> = (0..2_000_i64)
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
                group: Some("All of them".into()),
                line: format!("Step {n} of the receipt"),
                ..Thing::new(ThingId::new(), space, pick, format!("Receipt {n}"), now - n * 5_000)
            }
        })
        .collect();
    let mut rows = vec![Row::Workspace(Workspace::new(space, "Website".into(), None, now))];
    rows.extend(all.iter().cloned().map(Row::Thing));
    let (id, system) = (HostId::new(), "macos".into());
    let host = Host { id, name: "Studio".into(), system, laptop: false, made: Some(Made::Studio), version: "1".into() };
    s.window.nova.act(|d| {
        d.link(road);
        d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(road, Down::Rows { rev: 1, rows, anew: true });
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
        let change = timed(&mut s, &mut |s, n| {
            let it = &mut all[n * 5];
            (it.rev, it.touched) = (it.rev + 1, now + n as i64);
            it.line = format!("Another step {round} {n}");
            let rows = vec![Row::Thing(it.clone())];
            s.window.nova.act(|d| d.hear(road, Down::Rows { rev: it.rev, rows, anew: false }));
        });
        println!("MANY {round}: wheel {:.2} and {:.2}, change {:.2} and {:.2}", wheel.0, wheel.1, change.0, change.1);
    }
}
