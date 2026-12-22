//! Prints what the engine tells a window, and sends what you type. No window needed.
//!
//! ```text
//! cargo run -p nova-link --example watch -- [path to seq-bridge]
//! start <number> <words>          start a session in that project, counted from 1, and watch it
//! watch <session id>              hear one session
//! send <session id> <words>       say something to it
//! answer <number> <words>         answer that open question, counted from 1: one of its options, or your own words
//! allow <number> now              give the permission it asks for, this one time
//! refuse <number> <why>
//! stop <session id>
//! ```
//! `SEQUENCE_DATA` and `SEQUENCE_DEBUG_PROFILE` choose whose engine, as they do for the app.
use nova_link::model::{Act, Ask, Event, Project, Reply, Start, Want};
use nova_link::{open, Options};
use std::sync::{Arc, Mutex};

fn main() {
    let mut options = Options::from_env();
    match std::env::args_os().nth(1) {
        Some(engine) => options.engine = engine.into(),
        // An example is built one folder below the engine.
        None => {
            let beside = options.engine.clone();
            let above = beside.parent().and_then(|p| p.parent());
            if let (false, Some(above)) = (beside.exists(), above) {
                options.engine = above.join(beside.file_name().unwrap_or_default());
            }
        }
    }
    let (mut events, acts) = open(options);
    let seen = Arc::new(Mutex::new(Seen::default()));
    let known = seen.clone();
    let typed = acts.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            match act(&line, &known.lock().unwrap()) {
                Some(act) => {
                    let _ = typed.send(act);
                }
                None => eprintln!("start, watch, send, answer, allow, refuse or stop, then an id"),
            }
        }
    });
    while let Some(event) = events.blocking_recv() {
        println!("{event:?}");
        match event {
            Event::Started { session, .. } => {
                let _ = acts.send(Act::Watch { session, on: true });
            }
            Event::Asks(list) => seen.lock().unwrap().asks = list,
            Event::Projects(list) => seen.lock().unwrap().projects = list,
            _ => {}
        }
    }
}

/// What the typed lines name.
#[derive(Default)]
struct Seen {
    asks: Vec<Ask>,
    projects: Vec<Project>,
}

fn act(line: &str, seen: &Seen) -> Option<Act> {
    let (word, rest) = line.trim().split_once(' ')?;
    let (id, text) = rest.split_once(' ').unwrap_or((rest, ""));
    let (id, text) = (id.to_owned(), text.to_owned());
    fn at<T>(list: &[T], number: &str) -> Option<usize> {
        let at = number.parse::<usize>().ok()?.checked_sub(1)?;
        (at < list.len()).then_some(at)
    }
    Some(match word {
        "start" => Act::Start(Start {
            id: "typed".into(),
            project: seen.projects[at(&seen.projects, &id)?].id.clone(),
            text,
            ..Start::default()
        }),
        "watch" => Act::Watch {
            session: id,
            on: true,
        },
        "send" => Act::Send { session: id, text },
        "answer" | "allow" | "refuse" => {
            let ask = &seen.asks[at(&seen.asks, &id)?];
            let offers = |o: &[String]| o.contains(&text);
            let reply = match &ask.want {
                _ if word == "allow" => Reply::Allow,
                _ if word == "refuse" => Reply::Refuse(text),
                Want::Choice { options, .. } if offers(options) => Reply::Picks(vec![text]),
                _ => Reply::Words(text),
            };
            let ask = ask.id.clone();
            Act::Answer { ask, reply }
        }
        "stop" => Act::Stop { session: id },
        _ => return None,
    })
}
