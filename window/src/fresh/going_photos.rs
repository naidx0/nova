//! The same walk in the version before and in this one, to lay side by side: a new tab with nothing running, with seven and
//! with thirteen that go on. What runs outside of a session is told by `beside`, which the version before has no place for.

use nova_desk::HERE;
use nova_model::{Down, Job, JobId, JobKind, JobState, Port, ThingId};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use crate::tests::Screen;

const LOOKS: [&str; 2] = ["night", "black"];
const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (900.0, 900.0), (480.0, 800.0)];

/// What it is called, where it listens and the title there, and the number of the terminal that it runs in.
type Beside = (&'static str, Option<(u16, &'static str)>, Option<u128>);

fn beside(s: &mut Screen, all: &[Beside]) {
    let one = |(name, port, terminal): &Beside| nova_model::Running {
        name: (*name).into(),
        port: port.map(|(port, page)| Port { port, page: Some(page.into()) }),
        since: crate::nova::now() - 720_000,
        terminal: terminal.map(|it| ThingId(uuid::Uuid::from_u128(it))),
    };
    super::going::pretends(&mut s.window.nova, all.iter().map(one).collect());
}

fn fresh(s: &mut Screen) {
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
}

fn begins(s: &mut Screen, name: &str, does: &str) -> ThingId {
    fresh(s);
    s.say(&format!("called {name}\n{does}"));
    let id = s.window.nova.here().unwrap();
    s.until(name, |s| {
        let d = &s.window.nova.desk;
        d.thing(id).is_some_and(|it| it.name == name)
            && if does == "wait" { d.running().contains(&id) } else { d.waits_for(id).is_some() }
    });
    id
}

fn job(n: u128, thing: ThingId, words: &str, port: Option<(u16, &str)>) -> Job {
    Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing,
        kind: if port.is_some() { JobKind::Server } else { JobKind::Command },
        words: words.into(),
        folder: "/home/shop".into(),
        call: None,
        terminal: None,
        ports: port.map(|(port, page)| Port { port, page: Some(page.into()) }).into_iter().collect(),
        since: crate::nova::now() - 180_000 * n as i64,
        state: JobState::Runs,
        settled: false,
    }
}

fn hears(s: &mut Screen, jobs: Vec<Job>, others: &[Beside]) {
    fresh(s);
    s.window.nova.act(|d| d.hear(HERE, Down::Jobs(jobs)));
    beside(s, others);
}

fn photos(s: &mut Screen, moment: &str) {
    for look in LOOKS {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(700.0);
            s.shot(&format!("what-runs-{moment}-{look}-{wide}"));
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
}

/// To be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn photos_of_a_new_tab_while_much_runs() {
    let mut s = Screen::new();
    hears(&mut s, vec![], &[]);
    photos(&mut s, "0-nothing");
    let tea = begins(&mut s, "Tea page", "wait");
    let cups = begins(&mut s, "Cups in the list", "wait");
    begins(&mut s, "Clean the builds", "choose Clean, Leave");
    let mut jobs = vec![job(1, tea, "npm run dev", Some((5173, "Shop"))), job(2, cups, "cargo watch -x test", None)];
    let (garden, log) = (("garden", Some((4321, "Garden")), None), ("tail server.log", None, Some(70)));
    hears(&mut s, jobs.clone(), &[garden, log]);
    photos(&mut s, "1-seven");
    begins(&mut s, "Which red is it", "choose Red, Green");
    begins(&mut s, "Prices of the winter", "wait");
    jobs.push(job(3, cups, "npm run docs", Some((4000, "Docs of the shop with all that was written there"))));
    let more = [("letters", Some((8000, "")), None), ("api", Some((3000, "")), Some(71)), ("htop", None, Some(72))];
    hears(&mut s, jobs, &[&[garden, log][..], &more].concat());
    photos(&mut s, "2-thirteen");
    // The rest of them comes down, step by step.
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.run(700.0);
    if let Some(more) = s.all(".now-on-more").first().copied() {
        let ((x, y), pointer, mods) = (s.middle(more), Pointer::default(), Modifiers::default());
        let button = PointerButton::Primary;
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(300.0);
        s.shot("what-runs-3-more-0");
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        for step in 1..8 {
            s.run(32.0);
            s.shot(&format!("what-runs-3-more-{step}"));
        }
    }
}
