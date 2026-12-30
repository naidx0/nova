#![cfg(target_os = "linux")]
//! Whether a new version lasts. It counts as soon as it answers, and it can die a minute later, again and again, where nobody
//! sits. So each beginning is written down, and a version that did not last often enough makes room for the one before. One
//! that lasted once is no new one any more: whatever ends it later, it stays.

use crate::{Nova, Said};
use nova_setup::{Id, Version};
use std::{fs, path::PathBuf, time::Duration};

/// How often a new one may end early.
const TIMES: u32 = 3;
/// After so long it has shown that it lasts.
const LASTS: Duration = Duration::from_secs(300);

/// How often in a row a version began and ended early, and whether it lasted once.
#[derive(Clone, Copy, Default)]
struct Begun {
    times: u32,
    lasted: bool,
}

/// `<version> <times>`, and "lasted" behind it.
fn file(nova: &Nova) -> PathBuf {
    nova.data().join("begins")
}

/// The version that counts, and how that one went until now.
fn now(nova: &Nova) -> Option<(Id, Begun)> {
    let id = nova.home.now().ok()?.now?;
    let said = fs::read_to_string(file(nova)).unwrap_or_default();
    let mut words = said.split_whitespace();
    let its = words.next().is_some_and(|it| it == id.to_string());
    let times = words.next().and_then(|it| it.parse().ok()).unwrap_or(0);
    Some((id, if its { Begun { times, lasted: words.next().is_some() } } else { Begun::default() }))
}

fn write(nova: &Nova, id: Id, it: Begun) {
    let words = format!("{id} {}{}\n", it.times, if it.lasted { " lasted" } else { "" });
    if let Err(why) = nova_first::whole(&file(nova), words.as_bytes()) {
        crate::log::says(&format!("Nova cannot write down how long it lasts: {why}"));
    }
}

/// Before anything else that could fail. When there is none before it, only a newer one can mend it. That is looked for now:
/// beside the engine there may be no time for it.
pub fn looks_back(nova: &Nova) -> Said<()> {
    let Some((id, it)) = now(nova).filter(|it| it.1.times >= TIMES) else { return Ok(()) };
    let words = |bad: Version, now: Version| format!("Nova {bad} did not last here, so this is {now} again.");
    if !it.lasted && nova.home.gives_up(id, words).map_err(|e| e.to_string())? {
        // Whoever brings that version once more wants it tried once more.
        let _ = fs::remove_file(file(nova));
    } else if nova.home.looks()
        && let Err(why) = crate::update::once(nova)
    {
        crate::log::says(&why);
    }
    Ok(())
}

/// This program begins as the version that counts.
pub fn begins(nova: &Nova) {
    let Some((id, it)) = now(nova) else { return };
    write(nova, id, Begun { times: it.times + 1, ..it });
    let nova = nova.clone();
    std::thread::spawn(move || {
        std::thread::sleep(long());
        if now(&nova).is_some_and(|it| it.0 == id) {
            write(&nova, id, Begun { times: 0, lasted: true });
        }
    });
}

/// It was told to end, so that says nothing about it.
pub fn ends_well(nova: &Nova) {
    if let Some((id, it)) = now(nova).filter(|it| it.1.times > 0) {
        write(nova, id, Begun { times: it.times - 1, ..it });
    }
}

#[cfg(not(feature = "pretend"))]
fn long() -> Duration {
    LASTS
}

#[cfg(feature = "pretend")]
fn long() -> Duration {
    std::env::var("NOVA_LASTS").ok().and_then(|it| it.parse().ok()).map_or(LASTS, Duration::from_millis)
}
