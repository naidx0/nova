//! Out of everything on a computer is out of its agents and of GitHub, too. The engine does that, with the command of each
//! maker, so it needs no window for it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use serde_json::{Value, json};
use std::{fs, path::Path};

/// These agents are on the computer now.
fn agents(at: &Path, all: &[Value]) {
    fs::write(at.join("agents.new"), json!(all).to_string()).unwrap();
    fs::rename(at.join("agents.new"), at.join("agents.json")).unwrap();
}

/// Somebody is signed in to it, and it can have one account.
fn one(name: &str) -> Value {
    json!({"name": name, "label": name, "version": "1", "signed_in": true, "accounts": false, "models": ["big"]})
}

fn with(mut it: Value, what: &str, is: impl Into<Value>) -> Value {
    it[what] = is.into();
    it
}

fn github(at: &Path, does: &str) {
    let none = json!({"nodes": []});
    let all = json!({"data": {"asked": none, "mine": none}, "does": does});
    fs::write(at.join("gh.new"), all.to_string()).unwrap();
    fs::rename(at.join("gh.new"), at.join("gh.json")).unwrap();
}

/// What was done at GitHub's program, a line each.
fn did(at: &Path) -> Vec<String> {
    fs::read_to_string(at.join("gh.log")).unwrap_or_default().lines().map(Into::into).collect()
}

/// Whose command ran to sign out, by name.
fn left(at: &Path) -> Vec<String> {
    let mut all: Vec<_> = told(at).iter().filter_map(|it| Some(it.strip_prefix("signs out ")?.to_owned())).collect();
    all.sort();
    all
}

fn account(key: &str) -> OutOf {
    OutOf::Account(key.into())
}

fn order<'a>(w: &'a Window, of: &OutOf) -> Option<&'a SignOut> {
    w.signed.outs.iter().find(|it| Some(it.on) == w.on && it.of == *of)
}

fn is_done(w: &Window, of: &OutOf) -> bool {
    order(w, of).is_some_and(|it| it.done)
}

async fn open(at: &Path) -> Window {
    let mut w = Window::open(at);
    w.until("its computer", |w| w.on.is_some()).await;
    w
}

/// The person said it at this time, here or at another computer.
async fn says(w: &mut Window, of: OutOf, at: Ms) {
    w.ok(Act::SignOuts(vec![SignOut { of, on: w.on.unwrap(), at, stays: false, done: false }])).await;
}

async fn done(w: &mut Window, all: &[OutOf]) {
    w.until("each of them is done", |w| all.iter().all(|it| is_done(w, it))).await;
}

/// The engine has looked at all that waits once more.
async fn looked_again(w: &mut Window) {
    let of = account(&uuid::Uuid::new_v4().to_string());
    says(w, of.clone(), nova_store::now()).await;
    done(w, &[of]).await;
}

async fn looks(w: &mut Window) {
    let before = w.got.len();
    w.send(Up::Get { id: 1, get: Get::Agents });
    w.until("the agents", |w| w.got[before..].iter().any(|it| matches!(it, Got::Agents(_)))).await;
}

fn pick(agent: &str) -> Pick {
    Pick { agent: agent.into(), model: Some("big".into()), effort: None }
}

#[tokio::test]
async fn out_of_everything_is_out_of_each_account_of_each_agent_and_of_github_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    fs::create_dir(at.join("accounts")).unwrap();
    let all = || {
        let stays = with(one("stays"), "can", json!({"signs_out": false}));
        [with(one("several"), "accounts", true), one("only"), stays]
    };
    agents(at, &all());
    github(at, "");
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    w.ok(Act::Account(DoAccount::New { agent: "several".into(), account: "2".into() })).await;
    fs::write(at.join("accounts/several-2/in"), "").unwrap();
    let said = nova_store::now();
    says(&mut w, OutOf::All, said).await;
    let each = [account("several"), account("several@2"), account("only"), OutOf::Github];
    done(&mut w, &each).await;
    assert_eq!(left(at), ["only", "several", "several-2"]);
    assert_eq!(did(at), ["auth logout --hostname github.com --user someone"]);
    assert!(order(&w, &account("stays")).is_none(), "its maker has no command for that");
    assert!(!is_done(&w, &OutOf::All), "the websites wait for a window");
    // Who was told to sign out is not asked to sign in again.
    w.wait(500).await;
    assert!(w.decisions.is_empty(), "{:?}", w.decisions);
    // Signed in once more, one stays that, though the others say it until they hear that it is done.
    agents(at, &all());
    says(&mut w, OutOf::All, said).await;
    looked_again(&mut w).await;
    assert_eq!(left(at).len(), 3);
}

/// Whoever works with an account would lose it in the middle of a turn. Another account of the same agent waits for nobody.
#[tokio::test]
async fn an_account_at_work_is_signed_out_as_soon_as_its_session_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    fs::create_dir(at.join("accounts")).unwrap();
    agents(at, &[with(one("several"), "accounts", true), one("only")]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    w.ok(Act::Account(DoAccount::New { agent: "several".into(), account: "2".into() })).await;
    fs::write(at.join("accounts/several-2/in"), "").unwrap();
    let mut all = vec![];
    for name in ["several", "only"] {
        let thing = w.thread_with(pick(name)).await;
        w.say(thing, "say Slow\nhold").await;
        w.until("at work", |w| w.busy(thing) && w.words(thing).contains(&"Slow")).await;
        all.push(thing);
    }
    says(&mut w, OutOf::All, nova_store::now()).await;
    done(&mut w, &[account("several@2")]).await;
    looked_again(&mut w).await;
    assert_eq!(left(at), ["several-2"]);
    assert!(order(&w, &account("only")).unwrap().waits() && order(&w, &account("several")).unwrap().waits());
    fs::write(at.join("go"), "").unwrap();
    done(&mut w, &[account("several"), account("only")]).await;
    assert_eq!(left(at), ["only", "several", "several-2"]);
    assert!(all.iter().all(|it| w.ends(*it) == [Why::Done]), "nobody was cut off");
}

/// A word can come days later, from a computer that was off. It is about whoever was in when it was said.
#[tokio::test]
async fn who_signed_in_after_it_was_said_stays_signed_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    agents(at, &[with(one("only"), "signed_in", false)]);
    github(at, "out");
    fs::write(at.join("gh.asked"), "").unwrap();
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    let asked = || fs::read_to_string(at.join("gh.asked")).unwrap().lines().count();
    looks(&mut w).await;
    while asked() < 2 {
        w.wait(20).await;
    }
    let said = nova_store::now();
    w.wait(5).await;
    agents(at, &[one("only")]);
    github(at, "");
    let before = asked();
    looks(&mut w).await;
    while asked() < before + 2 {
        w.wait(20).await;
    }
    says(&mut w, OutOf::All, said).await;
    done(&mut w, &[account("only"), OutOf::Github]).await;
    assert_eq!((left(at).len(), did(at).len()), (0, 0));
    says(&mut w, OutOf::All, nova_store::now()).await;
    done(&mut w, &[account("only"), OutOf::Github]).await;
    assert_eq!((left(at).len(), did(at).len()), (1, 1));
}

/// What nobody can do does not wait for ever, and what fails is not tried all the time.
#[tokio::test]
async fn an_account_that_cannot_be_signed_out_is_said_to_stay() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let none = with(one("none"), "can", json!({"signs_out": false}));
    let fails = |it: &str| with(one("fails"), "leaves", it);
    let absent = with(one("absent"), "version", Value::Null);
    agents(at, &[none.clone(), with(one("never"), "leaves", "never"), fails("fails"), absent]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    for name in ["none", "never", "fails", "absent", "nobody"] {
        says(&mut w, account(name), nova_store::now()).await;
    }
    w.until("two stay", |w| ["none", "never"].iter().all(|it| order(w, &account(it)).is_some_and(|it| it.stays))).await;
    // Nobody is signed in to one that is not here, or that Nova does not know.
    done(&mut w, &[account("absent"), account("nobody")]).await;
    while !left(at).contains(&"fails".into()) {
        w.wait(20).await;
    }
    looked_again(&mut w).await;
    looked_again(&mut w).await;
    assert_eq!(left(at), ["fails", "never"], "each once");
    assert!(order(&w, &account("fails")).unwrap().waits());
    // Later its command works again.
    agents(at, &[none, fails("")]);
    let thing = w.thread().await;
    w.say(thing, "later 1").await;
    w.ended(thing, 1).await;
    looked_again(&mut w).await;
    done(&mut w, &[account("fails")]).await;
}

#[tokio::test]
async fn what_still_waits_is_done_after_the_engine_began_anew_and_what_was_taken_back_is_not() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    agents(at, &[one("only"), one("kept")]);
    let mut engine = Engine::start(at);
    let mut w = open(at).await;
    for name in ["only", "kept"] {
        let thing = w.thread_with(pick(name)).await;
        w.say(thing, "say Slow\nhold").await;
        w.until("at work", |w| w.busy(thing) && w.words(thing).contains(&"Slow")).await;
    }
    // Of all of it, and then the one alone.
    let (first, then) = (nova_store::now() - 1, nova_store::now());
    says(&mut w, OutOf::All, first).await;
    w.until("both wait", |w| ["only", "kept"].iter().all(|it| order(w, &account(it)).is_some())).await;
    says(&mut w, account("only"), then).await;
    w.ok(Act::SignOuts(vec![SignOut { of: OutOf::All, on: w.on.unwrap(), at: first, stays: true, done: false }])).await;
    w.until("one stays", |w| order(w, &account("kept")).unwrap().stays).await;
    assert!(order(&w, &account("only")).unwrap().waits(), "that was said by itself");
    fs::write(at.join("go"), "").unwrap();
    engine.kill_and_start();
    done(&mut w, &[account("only")]).await;
    looked_again(&mut w).await;
    assert_eq!(left(at), ["only"]);
}

/// OMP works with the plans of others, and its program signs out of them one at a time. The others stay.
#[tokio::test]
async fn one_plan_of_an_agent_is_signed_out_of_and_the_others_stay() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let omp = |all: &[&str]| {
        let it = with(with(one("omp"), "can", json!({"signs_out": false})), "no_model", true);
        with(it, "models", json!(all))
    };
    let of = |plan: &str| OutOf::Plan("omp".into(), plan.into());
    let (gpt, opus, kimi) = ("openai-codex/gpt", "anthropic/opus", "moonshot/kimi");
    agents(at, &[omp(&[gpt, opus])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    looks(&mut w).await;
    // Nobody is signed in to the last one, nor to anything of an agent that is not here.
    let none = OutOf::Plan("nobody".into(), "anthropic".into());
    for it in [of("openai-codex"), of("moonshot"), none.clone()] {
        says(&mut w, it, nova_store::now()).await;
    }
    done(&mut w, &[of("openai-codex"), of("moonshot"), none]).await;
    assert_eq!(left(at), ["omp of openai-codex"]);

    // Who signed in after it was said stays.
    let said = nova_store::now();
    w.wait(5).await;
    agents(at, &[omp(&[opus, kimi])]);
    looks(&mut w).await;
    says(&mut w, of("moonshot"), said).await;
    done(&mut w, &[of("moonshot")]).await;
    assert_eq!(left(at).len(), 1);

    // Whoever works with it keeps it until that is over.
    let thing = w.thread_with(Pick { agent: "omp".into(), model: Some(opus.into()), effort: None }).await;
    w.say(thing, "say Slow\nhold").await;
    w.until("at work", |w| w.busy(thing) && w.words(thing).contains(&"Slow")).await;
    says(&mut w, of("anthropic"), nova_store::now()).await;
    looked_again(&mut w).await;
    assert!(order(&w, &of("anthropic")).unwrap().waits());
    fs::write(at.join("go"), "").unwrap();
    done(&mut w, &[of("anthropic")]).await;
    assert_eq!(left(at), ["omp of anthropic", "omp of openai-codex"]);

    // Its program says that it did, and is still in.
    agents(at, &[with(omp(&[gpt]), "leaves", "never")]);
    looks(&mut w).await;
    says(&mut w, of("openai-codex"), nova_store::now()).await;
    w.until("it stays", |w| order(w, &of("openai-codex")).unwrap().stays).await;

    // And out of everything is out of each of them.
    agents(at, &[omp(&[gpt, kimi])]);
    looks(&mut w).await;
    says(&mut w, OutOf::All, nova_store::now()).await;
    for _ in 0..8 {
        w.wait(1000).await;
        let outs: Vec<_> = w.signed.outs.iter().map(|it| (&it.of, it.at, it.done, it.stays)).collect();
        eprintln!("OUTS {outs:?}");
        eprintln!("FILE {}", fs::read_to_string(at.join("agents.json")).unwrap());
        eprintln!("LOG {:?}", told(at).iter().rev().take(12).collect::<Vec<_>>());
    }
    panic!("look");
    assert_eq!(left(at).iter().filter(|it| *it == "omp of moonshot").count(), 1);
}
