//! What nobody used for as long as the person chose is put away by its engine, and nothing else is.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_host::Limits;
use nova_model::*;
use std::{path::Path, sync::atomic::Ordering::Relaxed, time::Duration};
use uuid::Uuid;

const MINUTE: Ms = 60_000;
const HOUR: Ms = 60 * MINUTE;

fn host(folder: &Path) -> Here {
    Here::with(folder, &[], Limits { tick: Duration::from_millis(5), ..Limits::default() })
}

fn later(ms: Ms) {
    nova_store::AHEAD.fetch_add(ms, Relaxed);
}

fn uses(w: &Window, things: Vec<(ThingId, Ms)>) {
    w.send(Up::Uses(Uses { window: Uuid::nil(), things, only_here: vec![] }));
}

/// Somebody sits there for so long and has this one in hand.
async fn there(w: &mut Window, thing: ThingId, minutes: usize) {
    for _ in 0..minutes {
        later(MINUTE);
        uses(w, vec![(thing, 0)]);
        w.wait(60).await;
    }
}

/// Until this one is put away. A busy computer may see several of these minutes as one leap of its clock.
async fn goes(w: &mut Window, used: ThingId, old: ThingId) {
    for _ in 0..200 {
        there(w, used, 1).await;
        if w.thing(old).settled {
            return;
        }
    }
    panic!("it never went");
}

/// The person chose that, as with the one choice for both that there was.
async fn after(w: &mut Window, hours: u32) {
    w.until("its name", |w| w.nova.is_some()).await;
    let id = w.nova.unwrap();
    w.ok(Act::Tidy { id, tidy: Tidy { hours, tabs: None, at: 1 + Ms::from(hours) } }).await;
}

async fn session(w: &mut Window) -> ThingId {
    w.make(Kind::Thread { pick: None }).await
}

#[tokio::test]
async fn in_the_morning_what_was_used_stands_there_and_the_rest_goes_once_somebody_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old, seen) = (session(&mut w).await, session(&mut w).await, session(&mut w).await);
    after(&mut w, 12).await;
    w.look_at(seen).await;
    there(&mut w, used, 12).await;
    // The computer sleeps. In its first moments nothing moves.
    later(13 * HOUR);
    there(&mut w, used, 8).await;
    assert!([used, old, seen].iter().all(|it| !w.thing(*it).settled));
    goes(&mut w, used, old).await;
    assert!(!w.thing(used).settled && !w.thing(seen).settled);
    // One press brings it back, and then it is new again.
    w.ok(Act::Settle { id: old, settled: false, at: None }).await;
    there(&mut w, used, 5).await;
    assert!(!w.thing(old).settled);
}

/// It falls asleep in the middle of a look: before that one asks what is old enough, and before it puts away what it found.
/// That look is one of the first moments after the sleep, too.
#[tokio::test]
async fn a_computer_that_sleeps_in_the_middle_of_a_look_has_slept() {
    for held in ["looks", "puts"] {
        let folder = tempfile::tempdir().unwrap();
        let _host = host(folder.path());
        let mut w = Window::open(folder.path());
        uses(&w, vec![]);
        let (used, old) = (session(&mut w).await, session(&mut w).await);
        after(&mut w, 12).await;
        there(&mut w, used, 12).await;
        // The second only comes when something is old enough.
        later(if held == "puts" { 13 * HOUR } else { 0 });
        let [holds, is_held] = ["holds", "held"].map(|it| folder.path().join(format!("{it}-{held}")));
        std::fs::write(&holds, "").unwrap();
        for _ in 0..200 {
            if is_held.exists() {
                break;
            }
            there(&mut w, used, 1).await;
        }
        assert!(is_held.exists(), "{held}: no look came there");
        later(13 * HOUR);
        std::fs::remove_file(&holds).unwrap();
        there(&mut w, used, 3).await;
        assert!(!w.thing(old).settled, "{held}: it went in the first moment after a sleep");
        goes(&mut w, used, old).await;
    }
}

#[tokio::test]
async fn as_it_came_nothing_goes_and_what_is_chosen_counts_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    there(&mut w, used, 12).await;
    later(400 * HOUR);
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled);
    after(&mut w, 168).await;
    goes(&mut w, used, old).await;
}

/// A page that sleeps with nothing in it loads again as it was. One of which a window says no such thing holds its session.
#[tokio::test]
async fn a_page_holds_its_session_until_every_window_says_that_nothing_is_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    let mut other = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    after(&mut w, 12).await;
    let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Mine };
    let page = w.make(site).await;
    w.ok(Act::With { id: page, to: Some(old) }).await;
    other.until("the list", |w| w.things.contains_key(&page)).await;
    uses(&other, vec![]);
    for it in [&w, &other] {
        it.send(Up::Pages(vec![page]));
        it.send(Up::Keeps(vec![]));
    }
    w.send(Up::Rests(vec![page]));
    there(&mut w, used, 12).await;
    later(13 * HOUR);
    there(&mut w, used, 20).await;
    assert!(!w.thing(old).settled, "it is awake in the other window");
    other.send(Up::Rests(vec![page]));
    goes(&mut w, used, old).await;
}

/// An agent names another session in an answer that is still under way: the person goes there from it.
#[tokio::test]
async fn a_link_in_an_answer_that_is_under_way_holds_where_it_leads() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("one", Duration::ZERO);
    let _host = Here::with(folder.path(), &[&agent], Limits { tick: Duration::from_millis(5), ..Limits::default() });
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let used = w.thread_with(pick_of("one")).await;
    let (held, old) = (session(&mut w).await, session(&mut w).await);
    after(&mut w, 12).await;
    w.look_at(used).await;
    w.say(used, "Where is it?").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.words("w", "It is in ").await;
    w.until("the answer begins", |w| !w.words(used).is_empty()).await;
    p.words("w", &format!("nova:{}, and ", held.0.simple())).await;
    w.until("the link", |w| w.words(used).concat().contains("nova:")).await;
    there(&mut w, used, 12).await;
    later(13 * HOUR);
    goes(&mut w, used, old).await;
    there(&mut w, used, 5).await;
    assert!(w.busy(used) && !w.thing(held).settled, "{:?}", w.words(used));
}

/// Nobody knows what is used in it.
#[tokio::test]
async fn nothing_goes_while_a_window_is_there_that_does_not_tell_what_is_used() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    after(&mut w, 12).await;
    there(&mut w, used, 12).await;
    let mut phone = Window::open(folder.path());
    phone.until("the list", |w| w.things.contains_key(&old)).await;
    for _ in 0..13 {
        later(HOUR);
        there(&mut w, used, 1).await;
    }
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled);
    // It is gone, and was there until now.
    phone.close().await;
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled, "it could have been read there");
    later(12 * HOUR);
    goes(&mut w, used, old).await;
}

#[tokio::test]
async fn words_that_were_typed_on_a_phone_without_a_line_bring_it_back_for_both() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    after(&mut w, 12).await;
    there(&mut w, used, 2).await;
    later(13 * HOUR);
    goes(&mut w, used, old).await;
    later(HOUR);
    let mut phone = Window::open(folder.path());
    phone.until("the list", |w| w.things.contains_key(&old)).await;
    assert!(phone.thing(old).settled);
    uses(&phone, vec![(old, 3 * HOUR)]);
    w.until("it is back", |w| !w.thing(old).settled).await;
    phone.until("it is back there too", |w| !w.thing(old).settled).await;
}

/// What is old and held by something is asked about for hours, and that costs next to nothing: no byte is written, and the
/// system is not asked for all of its programs each time. The numbers for 2,000 sessions, an hour in twelve seconds, beside
/// those of an engine that never puts anything away:
/// `NOVA_TABLE=1 cargo nextest run --release -p nova-host -E 'test(costs_next_to_nothing)' --no-capture`.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_held_costs_next_to_nothing() {
    use nova_agents::runs;
    use nova_store::{Keep, Store};
    use std::{fs, path::PathBuf, process::Command, time::SystemTime};

    let table = std::env::var_os("NOVA_TABLE").is_some();
    let (many, tick, hour) = if table { (2_000, 100, 12_000) } else { (100, 5, 1_000) };
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("nova.db");
    let mut runs = vec![];
    {
        let mut store = Store::open(&file).unwrap();
        let space = WorkspaceId::new();
        store
            .write(Keep::Disk, |w| {
                for n in 0..many {
                    let mut it =
                        Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, format!("Orders {n}"), w.now);
                    (it.settled, it.pinned, it.mark) = (n >= 50, n < 40, Mark::Seen);
                    if (40..50).contains(&n) {
                        runs.push(it.id);
                    }
                    w.put_thing(it)?;
                }
                Ok(())
            })
            .unwrap();
    }
    struct Ends(Vec<std::process::Child>);
    impl Drop for Ends {
        fn drop(&mut self) {
            for it in &mut self.0 {
                let _ = it.kill();
                let _ = it.wait();
            }
        }
    }
    let sleeps = |id: &ThingId| Command::new("sleep").arg("600").env(runs::SESSION, id.to_string()).spawn().unwrap();
    let _programs = Ends(runs.iter().map(sleeps).collect());

    let limits = Limits { tick: Duration::from_millis(tick), ..Limits::default() };
    let _host = Here::with(folder.path(), &[], limits);
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let used = session(&mut w).await;
    w.until("its name", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    // The processor of this program in ms, and what it wrote.
    let spent = || {
        let stat = fs::read_to_string("/proc/self/stat").unwrap();
        let part: Vec<u64> =
            stat.rsplit(')').next().unwrap().split_whitespace().filter_map(|it| it.parse().ok()).collect();
        let io = fs::read_to_string("/proc/self/io").unwrap();
        let wrote = io.lines().find_map(|it| it.strip_prefix("write_bytes: ")).unwrap().parse::<u64>().unwrap();
        // The letter of its state is no number, so these are the 14th and the 15th.
        ((part[10] + part[11]) * 10, wrote)
    };
    let on_disk = || -> Vec<(PathBuf, u64, SystemTime)> {
        let (mut all, mut folders) = (vec![], vec![folder.path().to_owned()]);
        while let Some(at) = folders.pop() {
            for it in fs::read_dir(at).unwrap().map(|it| it.unwrap()) {
                let is = it.metadata().unwrap();
                if is.is_dir() {
                    folders.push(it.path())
                } else {
                    all.push((it.path(), is.len(), is.modified().unwrap()))
                }
            }
        }
        all.sort();
        all
    };
    let mut asked = vec![];
    for hours in [0, 12] {
        w.ok(Act::Tidy { id: nova, tidy: Tidy { hours, tabs: None, at: 1 + Ms::from(hours) } }).await;
        there(&mut w, used, 12).await;
        later(13 * HOUR);
        there(&mut w, used, 20).await;
        // What the window said last is written.
        w.wait(1_500).await;
        let (before, kept, looks) = (spent(), on_disk(), runs::LOOKS.load(Relaxed));
        w.wait(hour).await;
        let (after, looks) = (spent(), runs::LOOKS.load(Relaxed) - looks);
        if table {
            println!(
                "after {hours} hours: {} ms of processor, {} bytes, {looks} times all programs",
                after.0 - before.0,
                after.1 - before.1
            );
        }
        assert_eq!(on_disk(), kept, "with {hours}");
        asked.push(looks);
    }
    assert!(runs.iter().all(|it| !w.thing(*it).settled));
    let looks = asked[1] - asked[0];
    assert!((1..=6).contains(&looks), "{asked:?} times in an hour and more");
}
