//! Two processes with separate identities meet over public relays.
//! Each uses made-up text, a pretend agent and process-local keys.
//!
//!   cargo run -p nova-road --example room
//!   ... -- keep        (control: the guest is not taken out, so the removal check must fail)
#![forbid(unsafe_code)]
#[path = "../tests/simulated/window.rs"]
#[allow(dead_code)]
mod window;

use nova_desk::{Is, Strip};
use nova_link::Local;
use nova_model::{
    ThingId, Who,
    rooms::{May, See},
};
use nova_road::Control;
use std::{
    path::Path,
    process::{Child, Command, ExitCode},
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};
use window::{Saved, Window};

type Trial<T> = Result<T, String>;

struct Engine(Child);

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The same lines as in the app's `nova host`.
fn engine(folder: &Path) -> Trial<Engine> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(me).arg("engine").arg(folder).arg("--pretend").spawn().map(Engine).map_err(|e| e.to_string())
}

async fn control(folder: &Path) -> Trial<Control> {
    let control = Control::of(folder).map_err(|e| e.to_string())?;
    for _ in 0..200 {
        if control.devices().await.is_ok() {
            return Ok(control);
        }
        sleep(Duration::from_millis(25)).await;
    }
    Err("the engine did not start".into())
}

/// Who said what, by name, as this window shows it.
fn talk(w: &Window, thing: ThingId, me: &str) -> Vec<(String, String)> {
    (0..w.desk.rows(thing))
        .filter_map(|at| match w.desk.row(thing, at)?.is {
            Is::Said(it) => {
                let by = match it.by {
                    Who::Me => me.into(),
                    Who::Person(by) => by.name.clone(),
                    Who::Agent(_) => "another agent".into(),
                    Who::Caller(by) => by.name.clone(),
                };
                Some((by, it.text.into()))
            }
            Is::Words { text, .. } => Some(("agent".into(), text.into())),
            _ => None,
        })
        .collect()
}

fn holds(w: &Window, thing: ThingId, words: &str) -> bool {
    talk(w, thing, "").iter().any(|(_, text)| text == words)
}

/// Both windows go on until each has it.
async fn both(a: &mut Window, b: &mut Window, what: &str, ready: impl Fn(&Window) -> bool) -> Trial<()> {
    let (one, two) = tokio::join!(a.until(&ready), b.until(&ready));
    one.and(two).map_err(|e| format!("{what}: {e:?}"))
}

async fn walk(keep: bool) -> Trial<()> {
    let folder = || tempfile::tempdir().map_err(|e| e.to_string());
    let (left, right) = (folder()?, folder()?);
    let _engines = (engine(left.path())?, engine(right.path())?);
    let (host, other) = (control(left.path()).await?, control(right.path()).await?);
    let bad = |what: &'static str| move |e| format!("{what}: {e:?}");

    let mut rosa = Window::new(Local::of(left.path()).map_err(|e| e.to_string())?, Saved::new(), 1);
    rosa.until(|w| w.listed && w.here() && w.agents).await.map_err(bad("the owner's window"))?;
    let thing = rosa.desk.new_tab(Strip::Agent);
    rosa.say(thing, "say the table is set").map_err(bad("first words"))?;
    rosa.until(|w| w.has(thing, "the table is set")).await.map_err(bad("first answer"))?;

    let guest = rosa.desk.invite(thing, May::Ask, See::All);
    rosa.until(|w| w.desk.room(thing).is_some()).await.map_err(bad("the invitation"))?;
    rosa.desk.call_me(thing, "Rosa");
    rosa.flush().map_err(bad("a name"))?;
    let began = Instant::now();
    let offer = host.invite_thread(ThingId(guest.0)).await.map_err(|e| format!("no offer: {e}"))?;
    let offered = began.elapsed();
    let began = Instant::now();
    let id = other.pair(offer.link(), offer.digits()).await.map_err(|e| format!("no pairing: {e}"))?;
    let paired = began.elapsed();
    let mut ada = Window::new(other.road(id), Saved::new(), 2);
    ada.until(|w| w.listed && w.desk.thing(thing).is_some()).await.map_err(bad("the guest's list"))?;
    ada.open(thing).await.map_err(bad("the guest opens"))?;
    ada.until(|w| w.has(thing, "the table is set")).await.map_err(bad("the guest reads"))?;
    let joined = began.elapsed();
    ada.desk.call_me(thing, "Ada");
    let named = |w: &Window| {
        w.desk.room(thing).is_some_and(|r| r.guests.iter().any(|g| g.who.name == "Ada") && r.owner.name == "Rosa")
    };
    both(&mut rosa, &mut ada, "names", named).await?;

    for n in 0..10 {
        rosa.say(thing, &format!("rosa {n}")).map_err(bad("say"))?;
        ada.say(thing, &format!("ada {n}")).map_err(bad("say"))?;
    }
    rosa.say(thing, "@agent\nsay for rosa").map_err(bad("ask"))?;
    ada.say(thing, "@agent\nsay for ada").map_err(bad("ask"))?;
    let all = |w: &Window| {
        ["for rosa", "for ada", "rosa 9", "ada 9"].iter().all(|t| holds(w, thing, t))
            && w.desk.thing(thing).is_some_and(|t| !matches!(t.mark, nova_model::Mark::Working { .. }))
    };
    both(&mut rosa, &mut ada, "all words", all).await?;
    let (one, two) = (talk(&rosa, thing, "Rosa"), talk(&ada, thing, "Ada"));
    if one != two {
        return Err(format!("two orders:\n{one:?}\n{two:?}"));
    }
    if one.len() != 26 {
        return Err(format!("{} lines, not 26: {one:?}", one.len()));
    }
    if joined > Duration::from_secs(10) {
        return Err(format!("joining took {joined:?}"));
    }

    rosa.say(thing, "@agent\ntype 400").map_err(bad("a long answer"))?;
    let (seen, first) = (ada.pieces.len(), rosa.pieces.len());
    let far = |n: usize| move |w: &Window| w.pieces.len() >= n;
    tokio::try_join!(ada.until(far(seen + 5)), rosa.until(far(first + 20))).map_err(bad("the stream"))?;
    let keys = host.guests().await.map_err(|e| e.to_string())?;
    let key = keys.iter().find(|(_, g)| g.0 == guest.0).ok_or("the road does not know the guest")?.0;
    let end = Instant::now();
    if !keep {
        rosa.desk.end_guest(thing, guest);
        rosa.flush().map_err(bad("take out"))?;
        host.remove(key).await.map_err(|e| format!("remove: {e}"))?;
    }
    let end = end.elapsed();
    let whole = format!("Typing:{}", (1..=400).map(|n| format!(" {n}")).collect::<String>());
    let reads = async { while timeout(Duration::from_secs(4), ada.step()).await.is_ok_and(|step| step.is_ok()) {} };
    let (done, ()) = tokio::join!(rosa.until(|w| w.has(thing, &whole)), reads);
    done.map_err(bad("the owner goes on"))?;
    if holds(&ada, thing, &whole) {
        return Err("the guest read on to the end after being taken out".into());
    }
    let last = talk(&ada, thing, "Ada").last().map_or(0, |(_, t)| t.len());
    ada.say(thing, "after the end").map_err(bad("say"))?;
    let _ = timeout(Duration::from_secs(3), ada.until(|_| false)).await;
    let _ = timeout(Duration::from_secs(1), rosa.until(|_| false)).await;
    if holds(&rosa, thing, "after the end") {
        return Err("words came from somebody who was taken out".into());
    }
    println!(
        "link and digits after {} ms, paired after {} ms, joined and reading after {} ms",
        offered.as_millis(),
        paired.as_millis(),
        joined.as_millis()
    );
    println!("26 lines, the same order and the same names in both windows, each asked the agent once");
    println!(
        "taken out in {} ms with {last} of {} bytes read, nothing after that in either direction",
        end.as_millis(),
        whole.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "engine") {
        return nova_host::program_with_door(args.into_iter().skip(1), nova_road::host);
    }
    let keep = args.iter().any(|a| a == "keep");
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let done = runtime.block_on(async { timeout(Duration::from_secs(90), walk(keep)).await });
    match done.unwrap_or_else(|_| Err("it took too long".into())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("FAIL {why}");
            ExitCode::FAILURE
        }
    }
}
