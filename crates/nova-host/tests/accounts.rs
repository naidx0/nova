//! Two sign-ins of one person at one agent: each run has the one that is in use, and only the person changes which that is.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::{fs, path::Path};

fn new(id: &str) -> Act {
    Act::Account(DoAccount::New { agent: "pretend".into(), account: id.into() })
}

fn uses(id: &str) -> Act {
    Act::Account(DoAccount::Use { agent: "pretend".into(), account: id.into() })
}

fn remove(id: &str) -> Act {
    Act::Account(DoAccount::Remove { agent: "pretend".into(), account: id.into() })
}

fn pick() -> Pick {
    Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None }
}

fn home(at: &Path, id: &str) -> std::path::PathBuf {
    at.join("accounts").join(format!("pretend-{id}"))
}

/// One further account, with somebody signed in to it as the program itself does that: in its own folder.
async fn second(w: &mut Window, at: &Path, id: &str) {
    w.ok(new(id)).await;
    fs::write(home(at, id).join("in"), "").unwrap();
    assert_eq!(look(w).await.get(id).unwrap().signed_in, Some(true));
}

/// What each start of a program was with: nothing for the first account, else its folder, and the talk it went on with.
fn starts(at: &Path) -> Vec<(String, bool)> {
    let (mut all, mut home) = (vec![], String::new());
    for line in told(at) {
        if let Some(folder) = line.strip_prefix("home ") {
            home = folder.into();
        } else if line.starts_with("start ") {
            all.push((std::mem::take(&mut home), line.contains("resume=Some")));
        }
    }
    all
}

async fn look(w: &mut Window) -> Accounts {
    let before = w.got.len();
    w.send(Up::Get { id: 1, get: Get::Agents });
    let said = |w: &Window| {
        w.got[before..].iter().find_map(|it| if let Got::Agents(all) = it { Some(all.clone()) } else { None })
    };
    w.until("the agents", |w| said(w).is_some()).await;
    said(w).unwrap().into_iter().find(|it| it.name == "pretend").unwrap().accounts.unwrap()
}

/// Said, and done.
async fn says(w: &mut Window, thing: ThingId, text: &str) {
    let before = w.ends(thing).len();
    w.say(thing, text).await;
    w.ended(thing, before + 1).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Done), "{text}");
}

/// Who the talk says took over, each time.
fn speaks(w: &Window, thing: ThingId) -> Vec<&str> {
    w.all(thing).filter_map(|i| if let Body::Speaks(who) = &i.body { Some(&*who.agent) } else { None }).collect()
}

fn spoke(w: &Window, thing: ThingId, text: &str) -> bool {
    w.words(thing).iter().any(|it| it.contains(text))
}

fn several() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("accounts")).unwrap();
    folder
}

#[tokio::test]
async fn remote_model_the_first_status_after_sign_in_offers_a_different_home() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    w.ok(new("2")).await;
    assert_eq!(look(&mut w).await.next.id, "2");
    fs::write(home(at, "2").join("in"), "").unwrap();
    let all = look(&mut w).await;
    assert_eq!(all.get("2").unwrap().signed_in, Some(true));
    assert_eq!(all.next.id, "3", "never sign in again over an account that just came");
}

#[tokio::test]
async fn each_run_has_the_account_in_use_and_never_the_folder_of_another() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let old = w.thread_with(pick()).await;
    says(&mut w, old, "say One").await;
    let all = look(&mut w).await;
    assert_eq!(
        (all.all.len(), &*all.all[0].name, &*all.next.id, w.things[&old].account.clone()),
        (1, "Account 1", "2", None)
    );
    second(&mut w, at, "2").await;
    second(&mut w, at, "3").await;
    assert_eq!(starts(at), [(String::new(), false)], "a sign-in changes nothing by itself");
    let all = look(&mut w).await;
    assert_eq!((all.all.iter().map(|it| it.signed_in).collect::<Vec<_>>(), &*all.uses), (vec![Some(true); 3], ""));

    // In the middle of a talk: the next message goes on with the other one, which hears what was said.
    w.ok(uses("2")).await;
    says(&mut w, old, "say Two").await;
    let new = w.thread_with(pick()).await;
    says(&mut w, new, "say Three").await;
    assert_eq!(starts(at), [(String::new(), false), ("pretend-2".into(), false), ("pretend-2".into(), false)]);
    assert!(
        told(at).iter().any(|it| it.starts_with("about ") && it.contains("say One")),
        "the other one was told nothing"
    );
    assert_eq!(
        (w.things[&old].account.as_deref(), w.things[&new].account.as_deref()),
        (Some("pretend@2"), Some("pretend@2"))
    );
    let agents: Vec<_> =
        w.all(old).filter_map(|i| if let Body::Ended(it) = &i.body { Some(&*it.agent) } else { None }).collect();
    assert_eq!(agents, ["pretend"; 2], "what is kept of a turn, and may be shared, names the agent alone");
    assert_eq!((speaks(&w, old), speaks(&w, new).len()), (vec!["pretend@2"], 0), "one quiet line, where it changed");
    // Back again it knows its own talk.
    w.ok(uses("")).await;
    says(&mut w, old, "say Four").await;
    assert_eq!(starts(at).last().unwrap(), &(String::new(), true));
    assert_eq!(w.things[&old].account.as_deref(), Some("pretend"));

    // After a restart the one that was chosen counts, and the names are there.
    w.ok(Act::Account(DoAccount::Name { agent: "pretend".into(), account: "3".into(), name: "Work".into() })).await;
    w.ok(uses("3")).await;
    host.kill_and_start();
    let mut w = Window::open(at);
    let all = look(&mut w).await;
    assert_eq!((&*all.uses, &*all.get("3").unwrap().name, &*all.next.id), ("3", "Work", "4"));
    let again = w.thread_with(pick()).await;
    says(&mut w, again, "say Five").await;
    assert_eq!(starts(at).last().unwrap().0, "pretend-3");
}

#[tokio::test]
async fn a_turn_at_work_ends_with_the_account_it_began_with() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "say One\nhold\nsay Still").await;
    w.until("at work", |w| spoke(w, thing, "One")).await;
    w.ok(uses("2")).await;
    // Written into the turn that runs: it is the next message, so it is for the other one.
    w.ok(Act::Say { thing, item: ItemId::new(), text: "say Two".into(), files: vec![], pick: None, how: How::Now })
        .await;
    w.wait(300).await;
    fs::write(at.join("go"), "").unwrap();
    w.until("both are over", |w| w.ends(thing).len() == 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
    assert_eq!(starts(at), [(String::new(), false), ("pretend-2".into(), false)]);
    assert!(spoke(&w, thing, "Still"));
}

/// Its plan is used up and another account has all of its own left. Nothing goes there before the person says so.
#[tokio::test]
async fn nothing_changes_the_account_at_a_limit_but_a_press() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let (one, other) = (w.thread_with(pick()).await, w.thread_with(pick()).await);
    w.say(one, "say One\nlimit 60").await;
    w.until("at its limit", |w| w.things[&one].limit.is_some()).await;
    w.until("a card", |w| w.decisions.iter().any(|it| it.source == "trouble" && it.state == Decided::Open)).await;
    w.say(other, "limit 60").await;
    w.ended(other, 1).await;
    w.wait(500).await;
    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(one).await;
    w.look_at(other).await;
    let all = look(&mut w).await;
    w.wait(500).await;
    assert_eq!((&*all.uses, starts(at).iter().all(|it| it.0.is_empty())), ("", true), "{:?}", starts(at));
    let said = serde_json::to_string(&w.decisions.iter().collect::<Vec<_>>()).unwrap();
    assert!(!said.to_lowercase().contains("account"), "nothing says that this is a way round it: {said}");

    // Chosen: still nothing goes on by itself, and what the person says next is for the other one.
    w.ok(uses("2")).await;
    w.wait(500).await;
    assert_eq!((w.ends(one).len(), starts(at).iter().all(|it| it.0.is_empty())), (1, true));
    // "Go on" for this session, as at a change of the model: its task goes on, without a word of the person.
    w.ok(Act::Switch { thing: one, pick: pick() }).await;
    w.until("it went on", |w| w.ends(one).len() == 2 && !w.busy(one)).await;
    assert_eq!(
        (starts(at).last().unwrap().0.as_str(), w.things[&one].limit, speaks(&w, one)),
        ("pretend-2", None, vec!["pretend@2"])
    );
    assert_eq!(w.ends(other).len(), 1, "the other session waits as before");
}

#[tokio::test]
async fn one_that_is_signed_out_while_its_session_works_says_so_and_nobody_takes_its_place() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    w.ok(uses("2")).await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "say One\nhold\nfail Not logged in. Please run /login").await;
    w.until("at work", |w| spoke(w, thing, "One")).await;
    fs::remove_file(home(at, "2").join("in")).unwrap();
    fs::write(at.join("go"), "").unwrap();
    w.until("a card", |w| w.decisions.iter().any(|it| it.title == "Pretend is not signed in")).await;
    let card = w.decisions.iter().find(|it| it.title == "Pretend is not signed in").unwrap().clone();
    let ways = serde_json::to_string(&card.choices).unwrap();
    assert!(ways.contains("pretend-2"), "it signs in to that one: {ways}");
    let all = look(&mut w).await;
    assert_eq!(
        (&*all.uses, all.all.iter().map(|it| it.signed_in).collect::<Vec<_>>()),
        ("2", vec![Some(true), Some(false)])
    );
    assert_eq!(starts(at), [("pretend-2".to_owned(), false)], "the first one is signed in, and nobody asked for it");
}

#[tokio::test]
async fn a_folder_that_is_gone_is_a_sign_in_that_is_over_and_the_talk_is_not() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    w.ok(uses("2")).await;
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    host.kill();
    fs::remove_dir_all(home(at, "2")).unwrap();
    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    let all = look(&mut w).await;
    assert_eq!((&*all.uses, all.get("2").unwrap().signed_in), ("2", Some(false)));
    w.say(thing, "say Two").await;
    w.until("it was not sent", |w| w.ends(thing).len() == 2).await;
    assert!(matches!(w.ends(thing)[1], Why::Failed(_)), "{:?}", w.ends(thing));
    assert!(starts(at).iter().all(|it| it.0 == "pretend-2"), "{:?}", starts(at));
    fs::write(home(at, "2").join("in"), "").unwrap();
    says(&mut w, thing, "say Three").await;
    assert!(spoke(&w, thing, "Three"));
}

/// Whoever helps works with the account of who started it, also when another one was chosen in the middle.
#[tokio::test]
async fn a_helper_has_the_account_of_who_started_it() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    w.ok(uses("2")).await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "say One\nhold\ntool start {\"name\": \"Hotel\", \"words\": \"say I help\"}").await;
    w.until("at work", |w| spoke(w, thing, "One")).await;
    w.ok(uses("")).await;
    fs::write(at.join("go"), "").unwrap();
    w.until("it helps", |w| w.things.values().any(|it| it.from == Some(thing) && it.account.is_some())).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap();
    assert_eq!(helper.account.as_deref(), Some("pretend@2"));
}

#[tokio::test]
async fn remove_account_a_turn_and_its_next_helper_keep_their_original_home() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    second(&mut w, at, "3").await;
    w.ok(uses("2")).await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "say One\nhold\ntool start {\"name\": \"Hotel\", \"words\": \"say I help\"}").await;
    w.until("at work", |w| spoke(w, thing, "One")).await;
    w.ok(uses("")).await;
    let tried = w.act(remove("2")).await;
    fs::write(at.join("go"), "").unwrap();
    w.until("the helper starts", |w| w.things.values().any(|it| it.from == Some(thing) && it.account.is_some())).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap();
    assert_eq!(helper.account.as_deref(), Some("pretend@2"), "{tried:?}");
    assert!(matches!(tried, Outcome::No(No { code: NoCode::Late, .. })), "{tried:?}");
    let child = helper.id;
    w.look_at(child).await;
    w.ended(child, 1).await;
    assert!(spoke(&w, child, "I help"));
    // The parent can start a new turn to hear its helper's answer.
    w.until("the answer is back", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
    assert_eq!(&starts(at)[..2], &[("pretend-2".into(), false), ("pretend-2".into(), false)]);
    w.ok(remove("2")).await;
    assert!(look(&mut w).await.get("2").is_none());
    assert!(home(at, "2").join("in").is_file());
}

#[tokio::test]
async fn remove_account_a_helper_still_working_alone_counts_only_for_its_own_account() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    second(&mut w, at, "3").await;
    w.ok(uses("2")).await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "tool start {\"name\":\"Hotel\",\"words\":\"say Child\\nhold\\nsay End\"}").await;
    // The parent still shows as working while it waits, even after its turn ended.
    w.until("the parent finished its turn", |w| w.ends(thing) == [Why::Done]).await;
    w.until("the helper works", |w| w.things.values().any(|it| it.from == Some(thing) && w.busy(it.id))).await;
    let child = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(child).await;
    w.until("the child speaks", |w| spoke(w, child, "Child")).await;
    w.ok(uses("")).await;
    w.ok(remove("3")).await;
    assert_eq!(w.no(remove("2")).await, NoCode::Late);
    fs::write(at.join("go"), "").unwrap();
    w.ended(child, 1).await;
    assert!(spoke(&w, child, "End"));
    w.ok(remove("2")).await;
}

#[tokio::test]
async fn remove_account_releases_only_that_cached_agent() {
    use nova_agents::{Agent, Later, Session, Start};
    use nova_host::{Options, Pretend, Within};
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{Arc, Mutex, Weak},
    };

    struct Watch {
        first: Pretend,
        seen: Mutex<HashMap<PathBuf, Weak<dyn Agent>>>,
    }
    impl Agent for Watch {
        fn name(&self) -> &str {
            self.first.name()
        }
        fn look(&self) -> Later<'_, AgentInfo> {
            self.first.look()
        }
        fn start(&self, start: Start) -> Later<'_, Session> {
            self.first.start(start)
        }
        fn at(&self, path: &Path) -> Option<Arc<dyn Agent>> {
            let agent = self.first.at(path)?;
            self.seen.lock().unwrap().insert(path.into(), Arc::downgrade(&agent));
            Some(agent)
        }
    }
    let folder = several();
    let at = folder.path();
    let first = Pretend { log: at.join("pretend.log") };
    let watch = Arc::new(Watch { first, seen: Mutex::default() });
    let options = Options {
        folder: at.into(),
        name: "Here".into(),
        agents: vec![watch.clone()],
        limits: Default::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    second(&mut w, at, "3").await;
    let cached = |id| watch.seen.lock().unwrap()[&home(at, id)].clone();
    let (two, three) = (cached("2"), cached("3"));
    assert!(two.upgrade().is_some() && three.upgrade().is_some());
    w.ok(remove("2")).await;
    assert!(look(&mut w).await.get("2").is_none());
    assert!(two.upgrade().is_none(), "the removed agent is still cached");
    assert!(three.upgrade().is_some());
    assert!(home(at, "2").join("in").is_file());
}

#[tokio::test]
async fn what_cannot_be_done_with_an_account_says_why() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let of = |id: &str| Act::Account(DoAccount::Remove { agent: "pretend".into(), account: id.into() });
    assert_eq!(w.no(uses("2")).await, NoCode::Missing);
    assert_eq!(w.no(new("7")).await, NoCode::Late);
    second(&mut w, at, "2").await;
    w.ok(new("2")).await;
    assert_eq!(look(&mut w).await.all.len(), 2, "pressed twice it is one");
    w.ok(uses("2")).await;
    assert_eq!(
        (w.no(of("")).await, w.no(of("2")).await),
        (NoCode::Invalid, NoCode::Invalid),
        "nothing takes the place of the one in use by itself"
    );
    w.ok(uses("")).await;
    w.ok(of("2")).await;
    let all = look(&mut w).await;
    assert_eq!((all.all.len(), &*all.next.id), (1, "3"), "its folder never becomes that of another one");
}

/// It is a yes to the agent in this session, and that is the same one with another account.
#[tokio::test]
async fn what_i_allowed_for_always_holds_with_the_other_account_too() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "ask npm test").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let ask = w.asks(thing)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    w.ended(thing, 1).await;
    w.ok(uses("2")).await;
    says(&mut w, thing, "ask npm test").await;
    assert_eq!((w.asks(thing).len(), &*starts(at).last().unwrap().0), (1, "pretend-2"));
}

/// "Switch now" while it works. Whoever answers then was started for the other account, and the program of the first one
/// says nothing any more.
#[tokio::test]
async fn in_the_middle_of_a_turn_the_program_of_the_other_account_goes_on() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let thing = w.thread_with(pick()).await;
    w.say(thing, "say One\nhold\nsay Still").await;
    w.until("at work", |w| spoke(w, thing, "One")).await;
    w.ok(uses("2")).await;
    w.wait(300).await;
    assert_eq!(
        (w.ends(thing).len(), starts(at).len(), w.things[&thing].account.as_deref()),
        (0, 1, Some("pretend")),
        "the one at work goes on until somebody presses"
    );
    w.ok(Act::Switch { thing, pick: pick() }).await;
    w.until("the other one had its turn", |w| w.ends(thing).len() == 2 && !w.busy(thing)).await;
    assert_eq!(starts(at), [(String::new(), false), ("pretend-2".into(), false)]);
    assert_eq!((speaks(&w, thing), w.things[&thing].account.as_deref()), (vec!["pretend@2"], Some("pretend@2")));
    assert!(
        told(at).iter().any(|it| it.starts_with("about ") && it.contains("One")),
        "it was not told what came before"
    );
    fs::write(at.join("go"), "").unwrap();
    says(&mut w, thing, "say Two").await;
    assert_eq!(
        (starts(at).len(), spoke(&w, thing, "Still"), speaks(&w, thing).len()),
        (2, false, 1),
        "the same program answers further"
    );
    assert!(
        matches!(&w.things[&thing].kind, Kind::Thread { pick: Some(it) } if it.agent == "pretend"),
        "the choice names no account"
    );
}

/// Another model that cannot begin gives the task back to the one before. Another account does not: that would be a change by
/// itself.
#[tokio::test]
async fn remote_model_a_failed_change_of_account_and_model_keeps_both_choices() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    fs::remove_file(home(at, "2").join("in")).unwrap();
    w.ok(uses("2")).await;
    let chosen = Pick { model: Some("other".into()), ..pick() };
    let item = ItemId::new();
    w.ok(Act::Say { thing, item, text: "say Two".into(), files: vec![], pick: Some(chosen.clone()), how: How::Next })
        .await;
    w.ended(thing, 2).await;
    assert!(matches!(w.ends(thing)[1], Why::Failed(_)));
    assert_eq!(w.things[&thing].kind, Kind::Thread { pick: Some(chosen) });
    assert_eq!(look(&mut w).await.uses, "2");
    assert_eq!(starts(at), [(String::new(), false), ("pretend-2".into(), false)]);
    fs::write(home(at, "2").join("in"), "").unwrap();
    w.ok(Act::SendAgain { item }).await;
    w.ended(thing, 3).await;
    assert!(spoke(&w, thing, "Two"));
    assert_eq!(starts(at), [(String::new(), false), ("pretend-2".into(), false), ("pretend-2".into(), false)]);
}

#[tokio::test]
async fn an_account_that_cannot_begin_gives_nothing_back_to_the_one_before() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    fs::remove_file(home(at, "2").join("in")).unwrap();
    w.ok(uses("2")).await;
    w.say(thing, "say Two").await;
    w.until("it could not", |w| w.ends(thing).len() == 2).await;
    w.wait(500).await;
    assert_eq!(
        (look(&mut w).await.uses.as_str(), starts(at).iter().filter(|it| it.0.is_empty()).count()),
        ("2", 1),
        "{:?}",
        starts(at)
    );
    assert!(matches!(w.ends(thing)[1], Why::Failed(_)) && !spoke(&w, thing, "Two"));
}

/// Whose account has no plan could only fail again. With another account, that the person chose, it goes on without a press.
#[tokio::test]
async fn an_account_without_a_plan_asks_for_another_one_and_then_goes_on() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick()).await;
    w.say(thing, "fail Your account does not have access to Made. Subscribe at https://example.test/upgrade.").await;
    let title = "This account has no plan for it";
    w.until("the card", |w| w.decisions.iter().any(|it| it.title == title && it.state == Decided::Open)).await;
    let card = w.decisions.iter().find(|it| it.title == title).unwrap().clone();
    assert_eq!((&*card.choices[0].label, &card.choices[0].does), ("Another plan", &Does::Model));
    assert!(card.choices.iter().all(|it| it.label != "Go on"), "{:?}", card.choices);
    second(&mut w, at, "2").await;
    w.wait(300).await;
    assert_eq!(starts(at).len(), 1, "nothing goes to another account by itself");
    w.ok(uses("2")).await;
    w.ok(Act::Switch { thing, pick: pick() }).await;
    w.until("it goes on", |_| told(at).iter().any(|l| l.contains("Go on where you stopped."))).await;
    assert_eq!(starts(at).last().unwrap().0, "pretend-2");
    w.until("nobody has to help", |w| w.decisions.iter().all(|it| it.state != Decided::Open)).await;
}
