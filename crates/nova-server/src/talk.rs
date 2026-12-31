#![cfg(target_os = "linux")]
//! What the commands say to the engine on this computer, over the line that only this user has.

use nova_link::{Ear, Line, Local, Out, Road};
use nova_model::{
    COMMANDS, Decided, Down, Get, Got, Kind, MakeRoom, Mark, PROTOCOL, Row, Stays, ThingId, Up, health::Device,
};
use std::{collections::HashMap, io, path::Path, time::Duration};
use tokio::time::{sleep, timeout};

/// It answers at once, also when it is busy.
const ANSWERS: Duration = Duration::from_secs(5);
/// How long it may take to write everything down that streams just now.
pub const LEAVES: Duration = Duration::from_secs(20);
/// How often it is asked again whether the shells in it have nothing to do.
const AGAIN: Duration = Duration::from_secs(1);

pub fn run<T>(it: impl Future<Output = T>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let done = runtime.block_on(it);
    runtime.shutdown_background();
    Ok(done)
}

async fn open(folder: &Path) -> io::Result<(Ear, Line)> {
    let (ear, line, send) = nova_link::open(Local::of(folder)?.dial().await?);
    tokio::spawn(send);
    Ok((ear, line))
}

fn say(line: &Line, words: &impl serde::Serialize) -> io::Result<()> {
    line.send(Out::words(words)?);
    Ok(())
}

fn room(program: &Path, now: bool, stops: bool) -> MakeRoom {
    MakeRoom { program: program.display().to_string(), now, idle: !now, stops }
}

/// Whether an engine is there and does its work. One that is named no other program stays.
pub async fn answers(folder: &Path) -> bool {
    let asks = async {
        let (mut ear, line) = open(folder).await?;
        say(&line, &room(Path::new(""), false, false))?;
        ear.next::<Stays>().await
    };
    matches!(timeout(ANSWERS, asks).await, Ok(Ok(Stays::Same)))
}

/// Whether somebody has the work open. That is known sooner than whether it answers.
pub async fn is_there(folder: &Path) -> bool {
    match Local::of(folder) {
        Ok(road) => road.host().await.is_some(),
        Err(_) => false,
    }
}

/// It goes now, whatever works. True when it is gone, or was not there.
pub async fn stop(folder: &Path) -> bool {
    let asks = async {
        let (mut ear, line) = open(folder).await?;
        say(&line, &room(Path::new(""), true, true))?;
        ear.next::<Stays>().await
    };
    let _ = timeout(ANSWERS, asks).await;
    gone(folder).await
}

pub async fn gone(folder: &Path) -> bool {
    let left = async {
        while is_there(folder).await {
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(LEAVES, left).await.is_ok()
}

/// It goes for this program, `now` or when nothing works in it any more. `waits` hears for how many sessions and
/// terminals, each time that is different.
pub async fn makes_room(folder: &Path, program: &Path, now: bool, mut waits: impl FnMut(u32, u32)) {
    let Ok((mut ear, line)) = open(folder).await else { return };
    let mut was = None;
    loop {
        if say(&line, &room(program, now, false)).is_err() {
            return;
        }
        let until = tokio::time::Instant::now() + AGAIN;
        loop {
            match tokio::time::timeout_at(until, ear.next()).await {
                Ok(Ok(Stays::Until { threads, terminals })) => {
                    if was.replace((threads, terminals)) != Some((threads, terminals)) {
                        waits(threads, terminals);
                    }
                }
                // It leaves, or it did already.
                Ok(_) => return,
                Err(_) => break,
            }
        }
    }
}

/// What a person wants to know of it at a glance.
#[derive(Default)]
pub struct Look {
    pub sessions: usize,
    pub works: usize,
    pub asks: usize,
    pub devices: Vec<Device>,
}

pub async fn look(folder: &Path) -> io::Result<Look> {
    timeout(ANSWERS, async {
        let (mut ear, line) = open(folder).await?;
        say(&line, &Up::Hello { protocol: PROTOCOL, window: COMMANDS[0].into() })?;
        say(&line, &Up::Watch { since: None })?;
        // It is answered after all rows.
        say(&line, &Up::Get { id: 1, get: Get::Older { thing: ThingId::new(), before: 0, count: 0, light: false } })?;
        let (mut look, mut marks, mut open) = (Look::default(), HashMap::new(), 0);
        // The main agent is always there and is no session of the person.
        let mut main = None;
        loop {
            match ear.next::<Down>().await? {
                Down::Welcome { nova, .. } => main = Some(nova),
                Down::Rows { rows, .. } => {
                    for row in rows {
                        match row {
                            Row::Thing(it) if matches!(it.kind, Kind::Thread { .. }) && !it.inside => {
                                marks.insert(it.id, it.mark);
                            }
                            Row::Decision(it) if it.state == Decided::Open => open += 1,
                            _ => {}
                        }
                    }
                }
                Down::Devices(all) => look.devices = all,
                Down::Bye { words } => return Err(io::Error::other(words)),
                Down::Got { got, .. } => {
                    drop::<Result<Got, _>>(got);
                    break;
                }
                _ => {}
            }
        }
        main.and_then(|it| marks.remove(&it));
        look.sessions = marks.len();
        look.works = marks.values().filter(|it| matches!(it, Mark::Working { .. })).count();
        look.asks = open.max(marks.values().filter(|it| **it == Mark::Asks).count());
        Ok(look)
    })
    .await?
}
