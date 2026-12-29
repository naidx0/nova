//! By hand: a real agent works in a window that is lent to it, in the real host.
//!
//!     python tools/real.py -- <target>/debug/examples/window.exe <a program's window by its name> <what to do in it>
//!
//! An empty folder and one short turn. It prints what the agent wrote, what the window answered and how long that took,
//! nothing about the program or its sign-in.
#![allow(clippy::unwrap_used)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_model::*;
use nova_windows::{Ask, End, News, Want, Windows, meant};
use std::{path::Path, sync::mpsc::channel, time::Duration, time::Instant};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let (name, task) = (args.next().expect("which window?"), args.next().expect("what to do?"));
    let place = tempfile::Builder::new().prefix("nova-window-real-").tempdir().unwrap();
    let root = nova_model::files::real(place.path()).unwrap();
    turn(&root, &name, &task).await;
}

async fn turn(root: &Path, name: &str, task: &str) {
    let windows = Windows::new(|_, news| {
        if let News::Step(step) = news {
            println!("    {step}");
        }
    });
    let open = windows.open();
    let it = meant(&open, name).expect("one window with that name");
    let lent = windows.lend(it.id).unwrap();

    let _host = Engine::real(&root.join("data"));
    let mut w = Window::open(&root.join("data"));
    let (workspace, thing, work) = (WorkspaceId::new(), ThingId::new(), root.join("work"));
    quiet(&work);
    w.ok(Act::MakeWorkspace { id: workspace, name: "Work".into(), folder: Some(work.display().to_string()) }).await;
    let pick = Pick { agent: "claude".into(), model: std::env::var("NOVA_REAL").ok(), effort: None };
    w.ok(Act::Make { id: thing, workspace, kind: Kind::Thread { pick: Some(pick) }, name: None }).await;
    w.look_at(thing).await;
    let own = LentId::new();
    w.send(Up::Lent(vec![Lent {
        id: own,
        to: thing,
        name: it.name.clone(),
        program: it.program.clone(),
        tab: false,
        needs: None,
    }]));

    let began = Instant::now();
    w.say(thing, task).await;
    let mut seen = 0;
    while w.ends(thing).is_empty() {
        w.wait(20).await;
        let Some(ask) = w.windows.get(seen).cloned() else { continue };
        seen += 1;
        let from = Instant::now();
        let want = match ask.want {
            WindowWant::Look => Want::Look { all: false },
            WindowWant::Run { program } => Want::Run { program },
        };
        println!(
            "{:.1} s: {}",
            began.elapsed().as_secs_f64(),
            if let Want::Run { program } = &want { program } else { "read" }
        );
        let (tell, hear) = channel();
        let limit = Duration::from_millis(ask.limit.into());
        windows.ask(lent, Ask { by: thing.0, want, limit }, move |answer| drop(tell.send(answer)));
        let answer = tokio::task::spawn_blocking(move || hear.recv().unwrap()).await.unwrap();
        println!("  {:?} after {} ms: {}", answer.end, from.elapsed().as_millis(), answer.text);
        let answer = PageAnswer {
            ok: answer.end == End::Done,
            text: answer.text,
            pictures: answer.pictures,
            ..Default::default()
        };
        w.send(Up::Paged { id: ask.id, answer });
    }
    println!("{:.1} s, {seen} times in the window, ends with {:?}", began.elapsed().as_secs_f64(), w.ends(thing));
    println!("it said: {}", w.words(thing).join(" / "));
}
