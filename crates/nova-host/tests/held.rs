//! What the engine holds of work that is over, counted in bytes. More of it: `examples/held.rs`.
#![allow(clippy::unwrap_used)]

use crate::{HELD, desk};
use desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::*;
use std::{path::Path, time::Duration};

/// So many new sessions of one project work at once, each with ten commands and a long answer. Then nobody looks at them any
/// more, and their programs end.
async fn work(folder: &Path, workspace: WorkspaceId, programs: &mut Programs, sessions: usize) {
    let mut w = Window::open(folder);
    let mut all = vec![];
    for n in 0..sessions {
        let (thing, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick_of("a")) });
        w.ok(Act::Make { id: thing, workspace, kind, name: None }).await;
        w.look_at(thing).await;
        w.say(thing, &format!("Look at part {n}")).await;
        let mut program = programs.next().await;
        let key = program.begin().await;
        for n in 0..10 {
            let target = format!("cat part{n}");
            for state in [CallState::Running, CallState::Done] {
                let out = if state == CallState::Done { "one more line\n".repeat(200) } else { String::new() };
                let call = Call { tool: Tool::Run, target: target.clone(), state, out, ..Call::default() };
                program.tell(Event::Call { part: format!("call{n}"), call }).await;
            }
        }
        program.words("words", &"It holds together. ".repeat(200)).await;
        program.end(key, Why::Done).await;
        all.push((thing, program));
    }
    for (thing, mut program) in all {
        w.ended(thing, 1).await;
        program.gone().await;
    }
    w.close().await;
}

/// What is held after a while in which nothing changes.
async fn rests() -> usize {
    let mut least = usize::MAX;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        least = least.min(HELD.current_usage());
    }
    least
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_work_that_is_over_nothing_is_left_in_memory() {
    let (folder, room) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let short = Duration::from_millis(100);
    let limits = nova_host::Limits { idle: short, unseen: short, ..Default::default() };
    let _here = Here::with(folder.path(), &[&agent], limits);
    let (mut w, workspace) = (Window::open(folder.path()), WorkspaceId::new());
    let shop = Some(room.path().display().to_string());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Shop".into(), folder: shop }).await;
    w.close().await;
    // With what is made once, at the first of each kind, and the last hundred turns of a folder, which Nova remembers.
    work(folder.path(), workspace, &mut programs, 110).await;
    let before = rests().await;
    work(folder.path(), workspace, &mut programs, 40).await;
    let middle = rests().await;
    work(folder.path(), workspace, &mut programs, 40).await;
    let after = rests().await;
    // A session has 40 KB of words here, and its name in a list somewhere would be a hundred bytes. The second of the two may
    // bring a list to its next size, and never both.
    let more = [middle.saturating_sub(before), after.saturating_sub(middle)];
    assert!(more.iter().any(|it| *it < 40 * 100), "{before}, then {middle}, then {after} bytes");
}
