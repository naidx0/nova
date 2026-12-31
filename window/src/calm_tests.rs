//! Signs in place of words, as a person sees them: under the box, in the foot and in the list. It asks only for what 0.0.10
//! has too, so the same file draws the version before. `NOVA_PICTURES=<folder>` and `calm_tests:: --ignored`.

use std::cell::Cell;

use nova_desk::View;
use nova_model::computer::Kind as Made;
use nova_model::health::{Load, Span, Used};
use nova_model::{Down, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
use stencil_ui::{Key, Modifiers};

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
                2 => Mark::Working { work: nova_model::Work::Run },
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
