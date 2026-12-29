//! What forty helpers cost the engine, with the pretend agent inside it, so these numbers hold that agent's work too.
//!
//!     cargo build --release -p nova-host --features pretend --bin nova-host --example swarm
//!     target/release/examples/swarm [helpers=40] [seconds=15]
//!
//! At work each of them runs a command and says twenty words twice a second, which is far more than a real one does. At
//! rest each has begun and waits. The processor is what `ps` counts for the program of the engine.
#![allow(clippy::unwrap_used)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_model::*;
use serde_json::json;
use std::{process::Command, time::Duration};
use tokio::time::Instant;

/// Seconds of the processor, and megabytes.
fn cost(pid: u32) -> (f64, f64) {
    let out = Command::new("ps").args(["-o", "time=,rss=", "-p", &pid.to_string()]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let mut parts = text.split_whitespace();
    let time = parts.next().unwrap().split([':']).fold(0.0, |all, it| all * 60.0 + it.parse::<f64>().unwrap());
    (time, parts.next().unwrap().parse::<f64>().unwrap() / 1024.0)
}

async fn phase(name: &str, count: usize, seconds: u64, script: &str) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::launch(
        Command::new(std::env::current_exe().unwrap().ancestors().nth(2).unwrap().join("nova-host")),
        folder.path(),
        &["--pretend"],
    );
    let mut w = Window::open(folder.path());
    let boss = w.thread().await;
    let before = cost(host.pid()).1;
    let all: Vec<_> =
        (0..count).map(|n| format!("tool start {}", json!({"name": format!("H{n}"), "words": script}))).collect();
    let began = Instant::now();
    w.say(boss, &all.join("\n")).await;
    w.until("all at work", |w| {
        w.things.values().filter(|it| it.from == Some(boss) && it.did.is_some()).count() == count
    })
    .await;
    let took = began.elapsed();
    w.wait(2_000).await;
    let mut raw = Raw::open(folder.path()).await;
    raw.say(&Up::Watch { since: None });
    // The answer to its own question comes in several frames that are not news.
    let answered = tokio::time::sleep(Duration::from_millis(1_000));
    tokio::pin!(answered);
    while tokio::select! { _ = raw.hear() => true, () = &mut answered => false } {}
    let (from, since) = (cost(host.pid()), Instant::now());
    let (mut frames, mut bytes, mut gaps, mut last) = (0, 0, vec![], None::<Instant>);
    while let Some(left) = Duration::from_secs(seconds).checked_sub(since.elapsed()) {
        let Ok(down) = tokio::time::timeout(left, raw.hear()).await else { break };
        if matches!(down, Down::Rows { .. }) {
            frames += 1;
            gaps.extend(last.replace(Instant::now()).map(|it| it.elapsed().as_millis()));
            bytes += serde_json::to_vec(&down).unwrap().len();
        }
    }
    let (to, passed) = (cost(host.pid()), since.elapsed().as_secs_f64());
    gaps.sort_unstable();
    let soon = gaps.iter().filter(|it| **it < 200).count();
    eprintln!("{name}: {soon} frames came too soon after the one before");
    eprintln!("{name}: {frames} frames, between them {gaps:?} ms");
    println!(
        "| {name} | {:.1} % | {:.1} | {:.0} KB | {:.0} MB | {:.0} MB | {:.1} s |",
        100.0 * (to.0 - from.0) / passed,
        f64::from(frames) / passed,
        bytes as f64 / passed / 1000.0,
        before,
        to.1,
        took.as_secs_f64()
    );
}

/// What the session reads when all of them are done. Four letters are about one token.
async fn results(name: &str, count: usize, words: usize) {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::launch(
        Command::new(std::env::current_exe().unwrap().ancestors().nth(2).unwrap().join("nova-host")),
        folder.path(),
        &["--pretend"],
    );
    let mut w = Window::open(folder.path());
    let (project, workspace, boss) = (tempfile::tempdir().unwrap(), WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Till".into(), folder: Some(project.path().display().to_string()) })
        .await;
    w.ok(Act::Make { id: boss, workspace, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None }).await;
    w.look_at(boss).await;
    let text = ["The", "receipt", "is", "kept", "before", "the", "till", "asks", "for", "money."]
        .into_iter()
        .cycle()
        .take(words)
        .collect::<Vec<_>>()
        .join(" ");
    let script = |n: usize| {
        format!(
            "sleep {}\nedit src/till/part{n}.rs one\nedit src/till/part{n}_test.rs two\nsay {text}\\n\\nOpen: whether two tills may share one drawer.",
            200 + 60 * n
        )
    };
    let all: Vec<_> =
        (0..count).map(|n| format!("tool start {}", json!({"name": format!("H{n}"), "words": script(n)}))).collect();
    w.say(boss, &all.join("\n")).await;
    let brought = |w: &Window| -> Vec<String> {
        let of = |it: &Item| match &it.body {
            Body::Said(said) if said.by == Who::Agent(boss) => Some(said.text.clone()),
            _ => None,
        };
        w.all(boss).filter_map(of).collect()
    };
    w.until("all came back", |w| brought(w).iter().map(|it| it.matches(" is done").count()).sum::<usize>() == count)
        .await;
    let all = brought(&w);
    let letters: usize = all.iter().map(|it| it.chars().count()).sum();
    println!("| {name} | {} | {letters} | {} | {} |", all.len(), letters / 4, letters / 4 / count);
    eprintln!("{}\n", all[0]);
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1).map(|it| it.parse::<u64>().unwrap());
    let (count, seconds) = (args.next().unwrap_or(40) as usize, args.next().unwrap_or(15));
    println!(
        "| {count} helpers | Engine, of a core | Frames with rows a second | Rows a second | Memory before | with them | All had begun after |\n|---|---:|---:|---:|---:|---:|---:|"
    );
    phase("at rest", count, seconds, "run waits\nwait").await;
    let step = |n: u64| format!("run step {n}\ntype 20\nsleep 300\nran step {n} => ok");
    phase("all at work", count, seconds, &(0..2 * (seconds + 60)).map(step).collect::<Vec<_>>().join("\n")).await;
    println!(
        "\n| {count} results of | Messages to the session | Letters | Tokens, about | For each |\n|---|---:|---:|---:|---:|"
    );
    results("60 words", count, 60).await;
    results("400 words", count, 400).await;
}
