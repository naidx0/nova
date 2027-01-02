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

/// A terminal with an exit code, so returning to a shell prompt is not mistaken for a successful sign-in.
async fn completes_sign_in(at: &Path, w: &mut Window, command: &str) {
    let thing = w.make(Kind::Terminal { shell: Some(command.into()) }).await;
    let mut pane = crate::terminal::pane::Pane::open(at, thing);
    pane.until("the sign-in command ended", |p| p.copy.now.as_ref().is_some_and(|it| it.ended.is_some())).await;
    assert!(pane.copy.now.as_ref().unwrap().ended.as_ref().unwrap().contains("The shell has ended."));
}

/// The engine has seen that OMP works with these. A window hears it as soon as the first agent can answer, and of the others
/// only later.
async fn sees(w: &mut Window, models: &[&str]) {
    let is = |it: &AgentInfo| it.name == "omp" && it.models.iter().map(|it| &*it.id).eq(models.iter().copied());
    for _ in 0..200 {
        looks(w).await;
        let last = w.got.iter().rev().find_map(|it| if let Got::Agents(all) = it { Some(all) } else { None });
        if last.unwrap().iter().any(is) {
            return;
        }
        w.wait(20).await;
    }
    panic!("never seen: {models:?}");
}

/// Works with the plans of others, and has no command that signs out of all of them.
fn omp(models: &[&str]) -> Value {
    with(with(with(one("omp"), "can", json!({"signs_out": false})), "no_model", true), "models", json!(models))
}

fn plan(id: &str) -> OutOf {
    OutOf::Plan("omp".into(), id.into())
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
    // It asks, asks whether another account is in, and with the window it asks again. By then it is written down.
    while asked() < 3 {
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
    let of = plan;
    let (gpt, opus, kimi) = ("openai-codex/gpt", "anthropic/opus", "moonshot/kimi");
    agents(at, &[omp(&[gpt, opus])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt, opus]).await;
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
    sees(&mut w, &[opus, kimi]).await;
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
    sees(&mut w, &[gpt]).await;
    says(&mut w, of("openai-codex"), nova_store::now()).await;
    w.until("it stays", |w| order(w, &of("openai-codex")).unwrap().stays).await;

    // And out of everything is out of each of them.
    agents(at, &[omp(&[gpt, kimi])]);
    sees(&mut w, &[gpt, kimi]).await;
    says(&mut w, OutOf::All, nova_store::now()).await;
    done(&mut w, &[of("openai-codex"), of("moonshot")]).await;
    assert_eq!(left(at).iter().filter(|it| *it == "omp of moonshot").count(), 1);
}

/// Somebody signed in to one more since the engine looked last. It hears of that in the middle of "everything", and the word
/// about that one waits for nobody.
#[tokio::test]
async fn a_plan_that_is_seen_only_while_one_signs_out_of_everything_does_not_wait() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (gpt, kimi) = ("openai-codex/gpt", "moonshot/kimi");
    agents(at, &[omp(&[gpt])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt]).await;
    agents(at, &[omp(&[gpt, kimi])]);
    says(&mut w, OutOf::All, nova_store::now()).await;
    done(&mut w, &[plan("openai-codex"), plan("moonshot")]).await;
}

/// A look that began before the command ends after it, and says that one is in.
#[tokio::test]
async fn a_look_from_before_a_sign_out_does_not_say_that_one_stays() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (gpt, opus) = ("openai-codex/gpt", "anthropic/opus");
    agents(at, &[omp(&[gpt, opus])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt, opus]).await;
    let said = |what: &'static str| move |_: &Window| told(at).iter().any(|it| it == what);
    fs::write(at.join("leaving"), "").unwrap();
    says(&mut w, plan("openai-codex"), nova_store::now()).await;
    w.until("its command", said("signs out omp of openai-codex")).await;
    fs::write(at.join("lags"), "").unwrap();
    w.send(Up::Get { id: 1, get: Get::Agents });
    w.until("the look", said("lags omp")).await;
    fs::remove_file(at.join("leaving")).unwrap();
    w.until("one is out", |_| !fs::read_to_string(at.join("agents.json")).unwrap().contains(gpt)).await;
    w.wait(100).await;
    fs::remove_file(at.join("lags")).unwrap();
    w.until("the engine says so", |w| !order(w, &plan("openai-codex")).unwrap().waits()).await;
    assert!(is_done(&w, &plan("openai-codex")), "it says that one stays");
}

const DAY: Ms = 24 * 3_600_000;

#[tokio::test]
async fn signed_everything_tracks_a_plan_first_seen_after_the_window_acknowledges() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (gpt, kimi) = ("openai-codex/gpt", "moonshot/kimi");
    agents(at, &[omp(&[gpt])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt]).await;
    let said = nova_store::now();
    says(&mut w, OutOf::All, said).await;
    done(&mut w, &[plan("openai-codex")]).await;
    w.ok(Act::SignOuts(vec![SignOut { of: OutOf::All, on: w.on.unwrap(), at: said, stays: false, done: true }])).await;
    agents(at, &[omp(&[kimi])]);
    sees(&mut w, &[kimi]).await;
    looked_again(&mut w).await;
    assert!(order(&w, &plan("moonshot")).is_some(), "the window's acknowledgement lost the second plan");
    done(&mut w, &[plan("moonshot")]).await;
    // The complete catalog had already said that this plan was absent. Its later sign-in stays, and is tracked as done.
    assert!(!left(at).contains(&"omp of moonshot".to_owned()));
    assert!(fs::read_to_string(at.join("agents.json")).unwrap().contains(kimi));
}

#[tokio::test]
async fn a_failed_sign_in_terminal_does_not_cancel_an_older_sign_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let command = if cfg!(windows) { "cmd.exe /c exit 1" } else { "/bin/sh -c 'exit 1'" };
    agents(at, &[with(one("only"), "sign_in", command)]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    looks(&mut w).await;
    let said = nova_store::now();
    w.wait(5).await;
    let thing = w.make(Kind::Terminal { shell: Some(command.into()) }).await;
    let mut pane = crate::terminal::pane::Pane::open(at, thing);
    pane.until("the failed sign-in ended", |p| p.copy.now.as_ref().is_some_and(|it| it.ended.is_some())).await;
    says(&mut w, account("only"), said).await;
    done(&mut w, &[account("only")]).await;
    assert_eq!(left(at), ["only"]);
}

#[tokio::test]
async fn a_failed_typed_sign_in_does_not_cancel_an_older_sign_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let command = if cfg!(windows) { "cmd.exe /c exit 1" } else { "/bin/sh -c 'exit 1'" };
    agents(at, &[with(one("only"), "sign_in", command)]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    looks(&mut w).await;
    let said = nova_store::now();
    w.wait(5).await;
    let (mut typed, id) = crate::accounts::begins(at, &mut w, command).await;
    typed.over(id).await;
    says(&mut w, account("only"), said).await;
    done(&mut w, &[account("only")]).await;
    assert_eq!(left(at), ["only"]);
}

#[tokio::test]
async fn signed_a_failed_model_catalog_does_not_acknowledge_a_pending_plan() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    agents(at, &[omp(&["openai-codex/gpt"])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &["openai-codex/gpt"]).await;
    let failed = with(with(omp(&[]), "signed_in", Value::Null), "catalog_failed", true);
    agents(at, &[failed]);
    says(&mut w, plan("openai-codex"), nova_store::now()).await;
    looked_again(&mut w).await;
    assert!(order(&w, &plan("openai-codex")).unwrap().waits());
    assert!(left(at).is_empty());
}

/// The engine wrote down that these signed in tomorrow, while the clock of its computer was wrong.
fn signed_in_tomorrow(at: &Path, accounts: &[&str], plan: &str) {
    let (ahead, mut store) = (nova_store::now() + DAY, nova_store::Store::open(&at.join("nova.db")).unwrap());
    let id = |kind: &str, name: &str| {
        uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, format!("nova {kind} {name}").as_bytes())
    };
    let (account, plans) = ("signed in since", "signed in to plans since");
    let writes = |w: &mut nova_store::Write| -> nova_store::Result<()> {
        for it in accounts {
            assert!(w.kept::<Value>(account, id(account, it))?.is_some(), "it is written down there");
            w.keep(account, id(account, it), Some(&json!({"is": true, "at": ahead})))?;
        }
        assert!(w.kept::<Value>(plans, id(plans, "omp"))?.is_some(), "it is written down there");
        w.keep(plans, id(plans, "omp"), Some(&json!({plan: ahead})))
    };
    store.write(nova_store::Keep::Disk, writes).unwrap();
}

/// Found by a reader, 2 January: the clock was ahead when somebody signed in, and was put right since. So they had come later than
/// whatever the person says, and the engine said that it was done.
#[tokio::test]
async fn a_sign_in_from_a_time_that_is_still_to_come_is_signed_out() {
    let folder = tempfile::tempdir().unwrap();
    let (at, gpt) = (folder.path(), "openai-codex/gpt");
    agents(at, &[one("only"), omp(&[gpt])]);
    github(at, "");
    fs::write(at.join("gh.asked"), "").unwrap();
    let mut engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt]).await;
    while fs::read_to_string(at.join("gh.asked")).unwrap().lines().count() < 2 {
        w.wait(20).await;
    }
    w.wait(200).await;
    engine.kill();
    signed_in_tomorrow(at, &["only", "github"], "openai-codex");
    engine.kill_and_start();
    let mut w = open(at).await;
    let all = [account("only"), OutOf::Github, plan("openai-codex")];
    for of in &all {
        says(&mut w, of.clone(), nova_store::now()).await;
    }
    done(&mut w, &all).await;
    assert_eq!((left(at), did(at).len()), (vec!["omp of openai-codex".to_owned(), "only".into()], 1));
}

/// Found by a reader, 2 January: this computer was off when the person signed out of it elsewhere. Before it heard of that they
/// signed in here once more, as the same one as before, and the old word took that away.
#[tokio::test]
async fn the_same_person_who_signed_in_once_more_since_stays_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    agents(at, &[with(one("only"), "whose", "ada")]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    w.send(Up::Get { id: 2, get: Get::Check(health::Part::Agent("only".into())) });
    w.until("the check", |w| w.got.iter().any(|it| matches!(it, Got::Checked(_)))).await;
    // Who that is is asked beside it.
    w.wait(300).await;
    let said = nova_store::now();
    w.wait(5).await;
    completes_sign_in(at, &mut w, "echo Welcome").await;
    says(&mut w, account("only"), said).await;
    done(&mut w, &[account("only")]).await;
    assert!(left(at).is_empty(), "{:?}", left(at));
    w.wait(300).await;
    says(&mut w, account("only"), nova_store::now()).await;
    done(&mut w, &[account("only")]).await;
    assert_eq!(left(at), ["only"], "a word from after that counts");
}

/// Found by a reader, 2 January: one of two accounts at GitHub ran out. Its program ends with an error then, and that was taken for
/// "nobody is in".
#[tokio::test]
async fn who_is_in_at_github_beside_an_account_that_ran_out_is_signed_out() {
    // Where the one in use ran out, the cards hear that nobody is in. Who is found there after that has not come later.
    for does in ["mixed", "old"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        github(at, does);
        fs::write(at.join("gh.asked"), "").unwrap();
        let _engine = Engine::start(at);
        let mut w = open(at).await;
        while fs::read_to_string(at.join("gh.asked")).unwrap().is_empty() {
            w.wait(20).await;
        }
        w.wait(300).await;
        says(&mut w, OutOf::Github, nova_store::now()).await;
        done(&mut w, &[OutOf::Github]).await;
        let out = |who: &str| format!("auth logout --hostname github.com --user {who}");
        assert_eq!(did(at), ["someone", "an-other"].map(out), "{does}");
    }
}

/// The same as for an agent: who signed in at GitHub once more, and was in before, has come later than a word from before that.
#[tokio::test]
async fn who_signed_in_at_github_once_more_since_stays_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    github(at, "");
    fs::write(at.join("gh.asked"), "").unwrap();
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    while fs::read_to_string(at.join("gh.asked")).unwrap().is_empty() {
        w.wait(20).await;
    }
    w.wait(300).await;
    let said = nova_store::now();
    w.wait(5).await;
    completes_sign_in(at, &mut w, "echo Welcome").await;
    says(&mut w, OutOf::Github, said).await;
    done(&mut w, &[OutOf::Github]).await;
    assert!(did(at).is_empty(), "{:?}", did(at));
    says(&mut w, OutOf::Github, nova_store::now()).await;
    done(&mut w, &[OutOf::Github]).await;
    assert_eq!(did(at).len(), 1, "a word from after that counts");
}

#[tokio::test]
async fn signed_typed_sign_in_that_succeeds_stays_in_for_agent_and_github() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    agents(at, &[with(one("only"), "whose", "ada")]);
    github(at, "");
    fs::write(at.join("gh.asked"), "").unwrap();
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    w.send(Up::Get { id: 2, get: Get::Check(health::Part::Agent("only".into())) });
    w.until("the check", |w| w.got.iter().any(|it| matches!(it, Got::Checked(_)))).await;
    while fs::read_to_string(at.join("gh.asked")).unwrap().is_empty() {
        w.wait(20).await;
    }
    w.wait(300).await;
    let said = nova_store::now();
    w.wait(5).await;
    let (mut typed, id) = crate::accounts::begins(at, &mut w, "echo Welcome").await;
    typed.over(id).await;
    says(&mut w, account("only"), said).await;
    says(&mut w, OutOf::Github, said).await;
    done(&mut w, &[account("only"), OutOf::Github]).await;
    assert!(left(at).is_empty(), "successful typed agent sign-in stays in: {:?}", left(at));
    assert!(did(at).is_empty(), "successful typed GitHub sign-in stays in: {:?}", did(at));
}

#[tokio::test]
async fn signed_absent_omp_installed_after_done_all_stays_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let opus = "anthropic/opus";
    let absent = with(with(omp(&[]), "version", Value::Null), "signed_in", Value::Null);
    agents(at, &[absent]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    looks(&mut w).await;
    let said = nova_store::now();
    says(&mut w, OutOf::All, said).await;
    w.ok(Act::SignOuts(vec![SignOut { of: OutOf::All, on: w.on.unwrap(), at: said, stays: false, done: true }])).await;
    w.wait(5).await;
    agents(at, &[omp(&[opus])]);
    sees(&mut w, &[opus]).await;
    looked_again(&mut w).await;
    assert!(left(at).is_empty(), "a plan installed after done All must not be signed out: {:?}", left(at));
}

/// Found by a reader, 2 January: its command failed, and then it did not say in time who is still in. That silence was taken for its
/// answer each time that it was tried again.
#[tokio::test]
async fn an_agent_that_was_silent_after_its_command_failed_is_asked_anew() {
    let folder = tempfile::tempdir().unwrap();
    let (at, gpt) = (folder.path(), "openai-codex/gpt");
    agents(at, &[omp(&[gpt])]);
    let _engine = Engine::start(at);
    let mut w = open(at).await;
    sees(&mut w, &[gpt]).await;
    fs::write(at.join("leaving"), "").unwrap();
    says(&mut w, plan("openai-codex"), nova_store::now()).await;
    let heard = |what: &'static str| move |_: &Window| told(at).iter().any(|it| it == what);
    w.until("its command", heard("signs out omp of openai-codex")).await;
    agents(at, &[with(with(omp(&[gpt]), "leaves", "fails"), "hangs", true)]);
    fs::remove_file(at.join("leaving")).unwrap();
    w.until("it is asked and says nothing", heard("hangs")).await;
    // So long the engine waits for an answer.
    w.wait(20_500).await;
    looked_again(&mut w).await;
    assert!(order(&w, &plan("openai-codex")).unwrap().waits());
    agents(at, &[omp(&[gpt])]);
    says(&mut w, plan("openai-codex"), nova_store::now()).await;
    done(&mut w, &[plan("openai-codex")]).await;
    assert_eq!(left(at).len(), 2);
}
