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

/// The browser is signed in to the first one still, so a second sign-in brings the very same account.
#[tokio::test]
async fn the_same_account_twice_is_said_and_what_is_not_known_is_not() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    second(&mut w, at, "2").await;
    w.ok(new("3")).await;
    for (whose, is) in [
        (["", "", ""], [None, None]),
        (["ada", "", "ada"], [None, Some("")]),
        (["ada", "kim", "kim"], [None, Some("2")]),
        (["ada", "ada", "ada"], [Some(""), Some("")]),
        (["ada", "kim", "me"], [None, None]),
    ] {
        for (file, who) in [at.join("whose"), home(at, "2").join("in"), home(at, "3").join("in")].iter().zip(whose) {
            fs::write(file, who).unwrap();
        }
        let all = look(&mut w).await;
        assert_eq!(all.get("").unwrap().same, None);
        assert_eq!(["2", "3"].map(|id| all.get(id).unwrap().same.as_deref()), is, "{whose:?}");
        assert_eq!(["", "2", "3"].map(|id| all.get(id).unwrap().unsaid), whose.map(str::is_empty), "{whose:?}");
    }
    // Whichever is in use.
    fs::write(home(at, "2").join("in"), "ada").unwrap();
    w.ok(uses("2")).await;
    assert_eq!(look(&mut w).await.get("2").unwrap().same.as_deref(), Some(""));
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
    w.ok(Act::Say {
        thing,
        item: ItemId::new(),
        text: "say Two".into(),
        files: vec![],
        pick: None,
        how: How::Now,
        chosen: vec![],
    })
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
    w.ok(Act::Rights(Rights::Asks)).await;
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
    w.ok(Act::Say {
        thing,
        item,
        text: "say Two".into(),
        files: vec![],
        pick: Some(chosen.clone()),
        how: How::Next,
        chosen: vec![],
    })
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

const ANOTHER: &str = "This is another account";

fn asks(w: &Window) -> Vec<&Decision> {
    w.decisions.iter().filter(|it| it.title == ANOTHER && it.state == Decided::Open).collect()
}

fn resumes(at: &Path) -> Vec<String> {
    let what = |it: String| it.split_once("resume=").map(|(_, it)| it.split(" about").next().unwrap().to_owned());
    told(at).into_iter().filter(|it| it.starts_with("start ")).filter_map(what).collect()
}

/// The program stops before it sends what was said with one account to another. Nova does not get around that by telling the
/// talk anew: it asks the person, once for all of their sessions, and only their yes lets them go on.
#[tokio::test]
async fn the_sessions_of_another_account_go_on_only_when_i_say_so() {
    for (stops, last) in [("", "Some(\"talk-1\")"), ("always", "None")] {
        let folder = several();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), "ada").unwrap();
        let two = [w.thread_with(pick()).await, w.thread_with(pick()).await];
        for thing in two {
            says(&mut w, thing, "say One").await;
        }
        host.kill();
        fs::write(at.join("whose"), "kim").unwrap();
        fs::write(at.join("stops"), stops).unwrap();
        host.kill_and_start();
        let mut w = Window::open(at);
        for (n, thing) in two.into_iter().enumerate() {
            w.look_at(thing).await;
            w.say(thing, "say Two").await;
            w.until("the question", |w| asks(w).first().is_some_and(|it| it.also.len() == n)).await;
            assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())));
        }
        let card = asks(&w)[0].clone();
        assert_eq!((asks(&w).len(), &*card.why), (1, "Go on with your old sessions on it?"));
        let ways: Vec<_> = card.choices.iter().map(|it| &*it.label).collect();
        assert_eq!(ways, ["Go on", "Use the old account", "Leave it"]);
        // One that is new has nothing of the other account, and says nothing of the old ones.
        let new = w.thread_with(pick()).await;
        says(&mut w, new, "say Three").await;
        w.wait(300).await;
        assert_eq!(asks(&w).len(), 1);
        assert_eq!(times_told(at, "Two"), 0, "nobody was told anything of them");
        assert_eq!(resumes(at).len(), 5, "and nothing was tried again: {:?}", resumes(at));

        w.ok(w.press(card.id, 0)).await;
        for thing in two {
            w.until("it goes on", |w| spoke(w, thing, "Two") && !w.busy(thing)).await;
        }
        assert!(asks(&w).is_empty());
        assert_eq!(resumes(at).iter().skip(5).filter(|it| *it == last).count(), 2, "{:?}", resumes(at));
        let switched = told(at).iter().filter(|it| it.starts_with("start ") && it.ends_with(" switched")).count();
        assert_eq!(switched, 2);
    }
}

/// Whoever signs in again as another one is asked once. As the same one, or as the old one after all, they hear nothing.
#[tokio::test]
async fn who_signs_in_as_another_one_is_asked_once_about_their_old_sessions() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let is = |who: &str| fs::write(at.join("whose"), who).unwrap();
    is("ada");
    look(&mut w).await;
    is("kim");
    look(&mut w).await;
    w.wait(200).await;
    assert!(asks(&w).is_empty(), "there is no old session yet");
    is("ada");
    look(&mut w).await;
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    look(&mut w).await;
    assert!(asks(&w).is_empty(), "it is the same one");
    is("kim");
    look(&mut w).await;
    w.until("the question", |w| asks(w).len() == 1).await;
    is("ada");
    look(&mut w).await;
    w.until("nothing to ask any more", |w| asks(w).is_empty()).await;

    is("kim");
    look(&mut w).await;
    w.until("the question", |w| asks(w).len() == 1).await;
    let id = asks(&w)[0].id;
    w.ok(w.press(id, 0)).await;
    w.until("it is answered", |w| asks(w).is_empty()).await;
    for _ in 0..2 {
        look(&mut w).await;
        w.wait(100).await;
        assert!(asks(&w).is_empty(), "they said yes to this one");
    }
    // That was no yes to a third one.
    is("me");
    look(&mut w).await;
    w.until("the question", |w| asks(w).len() == 1).await;
    assert!(!told(at).iter().any(|it| ["ada", "kim"].iter().any(|who| it.contains(who))), "nobody is written down");
}

/// Whose the old sessions are is known after Nova began anew, too. So the old account closes the question as ever.
#[tokio::test]
async fn the_old_account_closes_the_question_also_after_a_new_start() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    look(&mut w).await;
    fs::write(at.join("whose"), "kim").unwrap();
    look(&mut w).await;
    w.until("the question", |w| asks(w).len() == 1).await;
    for (who, open) in [("kim", 1), ("ada", 0)] {
        host.kill_and_start();
        w = Window::open(at);
        look(&mut w).await;
        fs::write(at.join("whose"), who).unwrap();
        look(&mut w).await;
        w.until("it is about who is there", |w| asks(w).len() == open).await;
        w.wait(200).await;
        assert_eq!(asks(&w).len(), open, "{who}");
    }
}

/// Only an open question holds back what waits for a sign-in, not that somebody else was there once.
#[tokio::test]
async fn who_signs_in_as_another_one_and_was_asked_or_needs_not_be_gets_on() {
    for old in [false, true] {
        let folder = several();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), "ada").unwrap();
        look(&mut w).await;
        if old {
            let thing = w.thread_with(pick()).await;
            says(&mut w, thing, "say One").await;
            fs::write(at.join("whose"), "kim").unwrap();
            look(&mut w).await;
            w.until("the question", |w| asks(w).len() == 1).await;
            let id = asks(&w)[0].id;
            w.ok(w.press(id, 2)).await;
        }
        fs::write(at.join("signed-out"), "").unwrap();
        let thing = w.thread_with(pick()).await;
        w.say(thing, "say Two").await;
        w.until("the card", |w| card(w).is_some_and(|it| it.title == "Pretend is not signed in")).await;
        let Does::Open(sign) = card(&w).unwrap().choices[0].does.clone() else { panic!("no sign-in") };
        fs::write(at.join("whose"), "kim").unwrap();
        let terminal = w.make(sign).await;
        let size = nova_model::terminal::Size { cols: 80, rows: 24 };
        let up = nova_model::terminal::TerminalUp::Open { size, front: true, pen: None };
        w.send(Up::Terminal { thing: terminal, up });
        w.until("it goes on by itself", |w| spoke(w, thing, "Two")).await;
        assert!(asks(&w).is_empty(), "{old}");
    }
}

/// A look can be slow, and meanwhile the person changes to their other account. What it says is about the one it asked.
#[tokio::test]
async fn a_slow_look_says_nothing_of_the_account_that_came_in_use_meanwhile() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    second(&mut w, at, "2").await;
    fs::write(home(at, "2").join("in"), "kim").unwrap();
    w.ok(uses("2")).await;
    look(&mut w).await;
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    w.ok(uses("")).await;
    look(&mut w).await;
    fs::write(at.join("silent"), "").unwrap();
    w.send(Up::Get { id: 2, get: Get::Agents });
    w.wait(300).await;
    w.ok(uses("2")).await;
    fs::remove_file(at.join("silent")).unwrap();
    w.wait(300).await;
    look(&mut w).await;
    look(&mut w).await;
    w.wait(200).await;
    assert!(!w.decisions.iter().any(|it| it.title == ANOTHER), "nobody signed in anew: {:?}", w.decisions);
}

/// Its program knows that it is another account, and nobody can say which one. A yes to that is for what waits, and for nobody
/// who comes later.
#[tokio::test]
async fn a_yes_to_an_account_that_nobody_can_name_counts_once() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    host.kill();
    fs::write(at.join("stops"), "").unwrap();
    for n in 0..2 {
        host.kill_and_start();
        w = Window::open(at);
        w.look_at(thing).await;
        let (before, ends) = (told(at).len(), w.ends(thing).len());
        w.say(thing, &format!("say Two {n}")).await;
        w.ended(thing, ends + 1).await;
        assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())), "{n}");
        w.until("the question", |w| !asks(w).is_empty()).await;
        let id = asks(&w)[0].id;
        w.ok(w.press(id, 0)).await;
        w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
        assert!(!told(at)[before..].iter().any(|it| it.ends_with(" switched")), "it is told anew: {n}");
    }
}

/// Whoever takes back their yes is asked as before, whatever Nova saw meanwhile.
#[tokio::test]
async fn a_yes_that_is_taken_back_is_none() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    look(&mut w).await;
    host.kill();
    fs::write(at.join("stops"), "").unwrap();
    fs::write(at.join("whose"), "kim").unwrap();
    host.kill_and_start();
    w = Window::open(at);
    w.look_at(thing).await;
    w.say(thing, "say Two\nsleep 4000").await;
    w.until("the question", |w| asks(w).len() == 1).await;
    w.ended(thing, 2).await;
    let id = asks(&w)[0].id;
    w.ok(w.press(id, 0)).await;
    look(&mut w).await;
    w.ok(Act::Undo { decision: id }).await;
    for _ in 0..2 {
        look(&mut w).await;
        w.wait(200).await;
        assert_eq!(asks(&w).len(), 1, "the question is open again");
    }
}

/// They said yes to one account. A third one gets none of it, and that one has its yes still when it comes back.
#[tokio::test]
async fn a_yes_to_go_on_is_for_that_account_alone() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    host.kill();
    fs::write(at.join("stops"), "").unwrap();
    let switched =
        |from: usize| told(at)[from..].iter().any(|it| it.starts_with("start ") && it.ends_with(" switched"));
    for (who, goes) in [("kim", false), ("bob", false), ("kim", true)] {
        // What waited may begin as soon as Nova does, and what is said then goes into the program that is there.
        let before = told(at).len();
        fs::write(at.join("whose"), who).unwrap();
        host.kill_and_start();
        w = Window::open(at);
        w.look_at(thing).await;
        let ends = w.ends(thing).len();
        let said = w.say(thing, "say Two").await;
        if goes {
            // What waited for the answer about the one before goes too, and may end before this.
            let done = |w: &Window| w.sent(said) == Some(Sent::Taken) && w.ends(thing).len() > ends && !w.busy(thing);
            w.until("it goes on", done).await;
        } else {
            w.ended(thing, ends + 1).await;
        }
        let end = if goes { Why::Done } else { Why::Failed(OTHER_ACCOUNT.into()) };
        assert_eq!((w.ends(thing).last(), switched(before)), (Some(&end), goes), "{who}: {:?}", &told(at)[before..]);
        if !goes && ends == 1 {
            w.until("the question", |w| !asks(w).is_empty()).await;
            let id = asks(&w)[0].id;
            w.ok(w.press(id, 0)).await;
            w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
            assert!(switched(before));
        }
    }
}

/// A third one was there when its program stopped, and Nova ended before it had looked why. That stop says nothing about the
/// one who may go on: once they are back, the old session goes on and is not told anew.
#[tokio::test]
async fn a_stop_with_a_third_account_does_not_end_the_session_of_the_one_who_may_go_on() {
    let folder = several();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, "say One").await;
    host.kill();
    fs::write(at.join("stops"), "").unwrap();
    fs::write(at.join("whose"), "kim").unwrap();
    host.start_again();
    w = Window::open(at);
    w.look_at(thing).await;
    w.say(thing, "say Two").await;
    w.until("the question", |w| !asks(w).is_empty()).await;
    let id = asks(&w)[0].id;
    w.ok(w.press(id, 0)).await;
    w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
    host.kill();
    // It is slow to say how it is, so the look for the reason does not end.
    fs::write(at.join("silent"), "").unwrap();
    fs::write(at.join("whose"), "bob").unwrap();
    host.start_again();
    w = Window::open(at);
    w.look_at(thing).await;
    let ends = w.ends(thing).len();
    w.say(thing, "say Three").await;
    w.ended(thing, ends + 1).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())));
    host.kill();
    let before = told(at).len();
    fs::remove_file(at.join("silent")).unwrap();
    fs::write(at.join("whose"), "kim").unwrap();
    host.start_again();
    w = Window::open(at);
    w.look_at(thing).await;
    w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
    let starts: Vec<_> = told(at)[before..].iter().filter(|it| it.starts_with("start ")).cloned().collect();
    assert!(starts.len() == 1 && starts[0].ends_with(" switched"), "{starts:?}");
}

const TOLD: &str = "blue paint";

/// The talk of one account is told again only to that one. What was said in it is in no start and in no message for another,
/// whatever the program gives as its reason, until the person says so.
#[tokio::test]
async fn a_talk_that_does_not_open_again_is_told_to_nobody_else() {
    let account = "This session was started with one account, and this run would send its history using another.";
    let lost = "Pretend does not have this talk any more. Go on in a new session.";
    let another = Some("Go on");
    let unknown = Some("Tell it all again");
    for (reason, was, then, kill, way) in [
        // Whoever is there, the program knows it better.
        (account, "ada", "ada", false, another),
        (account, "ada", "kim", true, another),
        // Nobody knows why. It is told again only where it is certain who hears it.
        ("Error 500", "ada", "ada", false, None),
        ("Error 500", "ada", "kim", false, another),
        ("Error 500", "ada", "", false, unknown),
        // Who it was is still known when Nova begins again.
        ("Error 500", "ada", "ada", true, None),
        ("Error 500", "ada", "kim", true, another),
        // Only the talk is gone.
        (lost, "ada", "ada", true, None),
        (lost, "ada", "kim", true, another),
        // From before Nova wrote down who it was, or nobody says it now.
        (lost, "", "ada", true, unknown),
        (lost, "ada", "", true, unknown),
    ] {
        let case = format!("{reason}, {was}, {then}, killed: {kill}");
        let folder = several();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), was).unwrap();
        let thing = w.thread_with(pick()).await;
        says(&mut w, thing, &format!("say One {TOLD}")).await;
        // Who that was is asked beside it.
        w.wait(200).await;
        fs::write(at.join("whose"), then).unwrap();
        fs::write(at.join("refuses"), reason).unwrap();
        if kill {
            host.kill_and_start();
            w = Window::open(at);
            w.look_at(thing).await;
        }
        // Its program starts anew with that.
        w.ok(Act::Rights(Rights::Asks)).await;
        let before = told(at).len();
        w.say(thing, "say Two").await;
        w.until("the end", |w| w.ends(thing).len() == 2 && !w.busy(thing)).await;
        let heard = |from: usize| told(at)[from..].iter().any(|it| it.contains(TOLD));
        let Some(way) = way else {
            assert_eq!((w.ends(thing).last(), heard(before)), (Some(&Why::Done), true), "{case}");
            continue;
        };
        assert!(matches!(w.ends(thing).last(), Some(Why::Failed(_))), "{case}: {:?}", w.ends(thing));
        let open = |w: &Window| w.decisions.iter().find(|it| it.state == Decided::Open).cloned();
        w.until("the card", |w| open(w).is_some()).await;
        let card = open(&w).unwrap();
        let labels: Vec<_> = card.choices.iter().map(|it| &*it.label).collect();
        if way == "Go on" {
            assert_eq!(labels, ["Go on", "Use the old account", "Leave it"], "{case}");
        } else {
            assert_eq!((&labels[..], &*card.why), (&["Try again", way, "Leave it"][..], reason), "{case}");
        }
        w.wait(200).await;
        assert!(!heard(before), "{case}: {:?}", &told(at)[before..]);
        // Another message changes nothing in that.
        w.say(thing, "say Three").await;
        w.until("the end", |w| w.ends(thing).len() == 3 && !w.busy(thing)).await;
        assert!(!heard(before), "{case}");
        w.until("the card", |w| open(w).is_some()).await;
        let card = open(&w).unwrap();
        w.ok(w.press(card.id, u32::from(way != "Go on"))).await;
        w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
        assert!(heard(before), "{case}: the person said so");
        w.until("nothing is open", |w| open(w).is_none()).await;
    }
}

/// Its program can say that only when it has the message. The person has the same ways then, and nobody's address, which the
/// program names there, stands in the talk.
#[tokio::test]
async fn a_talk_refused_in_its_turn_for_the_account_gives_the_same_ways() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    fs::write(folder.path().join("whose"), "kim").unwrap();
    let thing = w.thread_with(pick()).await;
    w.say(thing, "fail This session was started with ada, and this run would send its history using kim.").await;
    w.until("the card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
    let card = w.decisions.iter().find(|it| it.state == Decided::Open).unwrap();
    assert_eq!((&*card.why, &*card.choices[0].label), ("Go on with your old sessions on it?", "Go on"));
    assert_eq!(w.ends(thing), [Why::Failed(OTHER_ACCOUNT.into())]);
    // Another program goes on with it, and is told that it may.
    let id = card.id;
    w.ok(w.press(id, 0)).await;
    w.until("a new program", |_| told(folder.path()).iter().filter(|it| it.starts_with("start ")).count() > 1).await;
    let starts: Vec<_> = told(folder.path()).into_iter().filter(|it| it.starts_with("start ")).collect();
    assert!(starts[1].contains("resume=Some") && starts[1].ends_with(" switched"), "{starts:?}");
}

/// Whose program knows only one sign-in is told a lost talk anew as before, and the talk says so. Nobody is asked for nothing.
#[tokio::test]
async fn a_lost_talk_of_a_program_with_one_sign_in_is_told_anew_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick()).await;
    says(&mut w, thing, &format!("say One {TOLD}")).await;
    host.kill();
    fs::write(at.join("refuses"), "Pretend does not have this talk any more. Go on in a new session.").unwrap();
    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    let before = told(at).len();
    w.say(thing, "say Two").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Done));
    assert!(told(at)[before..].iter().any(|it| it.contains(TOLD)));
    let notes = |w: &Window| {
        w.all(thing).filter(|it| matches!(&it.body, Body::Note(it) if it.contains("told it anew"))).count()
    };
    assert_eq!(notes(&w), 1);
}

/// Nothing of an address is in the files of Nova, and the same one has another number in another store.
#[tokio::test]
async fn who_a_talk_was_with_is_written_down_only_as_a_number_of_this_store() {
    let mut numbers = vec![];
    for _ in 0..2 {
        let folder = several();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), "ada-of-the-harbour").unwrap();
        let thing = w.thread_with(pick()).await;
        says(&mut w, thing, "say One").await;
        w.wait(300).await;
        host.kill();
        fs::remove_file(at.join("whose")).unwrap();
        for it in fs::read_dir(at).unwrap().map(|it| it.unwrap().path()).filter(|it| it.is_file()) {
            let has = fs::read(&it).unwrap().windows(18).any(|it| it == b"ada-of-the-harbour");
            assert!(!has, "{}", it.display());
        }
        let store = nova_store::Store::open(&at.join("nova.db")).unwrap();
        let all: Vec<(uuid::Uuid, serde_json::Value)> =
            { store }.write(nova_store::Keep::Soon, |w| w.all_kept("talk-heard")).unwrap().0;
        let [(_, it)] = &all[..] else { panic!("{all:?}") };
        numbers.push(it["who"]["mail"].as_u64().unwrap());
    }
    assert_ne!(numbers[0], numbers[1]);
}

/// Nova drops an old talk by itself too: here because of a sentence that the person made it forget. That says nothing about
/// who is signed in, however often one tries and whether or not Nova began again in between.
#[tokio::test]
async fn a_talk_that_nova_drops_itself_is_told_to_nobody_else_either() {
    for (then, says) in [("kim", OTHER_ACCOUNT), ("", WHICH_ACCOUNT)] {
        let folder = several();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), "ada").unwrap();
        let thing = w.thread_with(pick()).await;
        says_drops(&mut w, thing).await;
        w.wait(200).await;
        fs::write(at.join("whose"), then).unwrap();
        host.kill();
        drops(at, thing);
        host.kill_and_start();
        let mut w = Window::open(at);
        w.look_at(thing).await;
        let before = told(at).len();
        for n in 2..4 {
            w.say(thing, "say Two").await;
            w.ended(thing, n).await;
            assert_eq!(w.ends(thing).last(), Some(&Why::Failed(says.into())), "{then}");
        }
        assert!(!told(at)[before..].iter().any(|it| it.contains(TOLD)), "{then}");
        // The first one again: it is theirs, and nobody has to be asked.
        fs::write(at.join("whose"), "ada").unwrap();
        w.say(thing, "say Three").await;
        w.ended(thing, 4).await;
        assert_eq!(w.ends(thing).last(), Some(&Why::Done), "{then}");
        assert!(told(at)[before..].iter().any(|it| it.contains(TOLD)), "{then}");
    }
}

/// With ada something was said, and the session that her program would go on with is lost. A new window looks at it.
async fn lost(at: &Path, now: &str) -> (Engine, Window, ThingId, usize) {
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let thing = w.thread_with(pick()).await;
    says_drops(&mut w, thing).await;
    w.wait(200).await;
    host.kill();
    drops(at, thing);
    fs::write(at.join("whose"), now).unwrap();
    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    (host, w, thing, told(at).len())
}

fn tells(at: &Path, from: usize) -> bool {
    told(at)[from..].iter().any(|it| it.contains(TOLD))
}

fn card(w: &Window) -> Option<Decision> {
    w.decisions.iter().find(|it| it.state == Decided::Open).cloned()
}

/// The yes of the person is for the one that the card was about. When nothing came of it, a third one has none.
#[tokio::test]
async fn a_yes_to_one_account_is_none_to_the_next() {
    let folder = several();
    let at = folder.path();
    let (_host, mut w, thing, before) = lost(at, "kim").await;
    w.say(thing, "say Two").await;
    w.ended(thing, 2).await;
    w.until("the card", |w| card(w).is_some()).await;
    fs::write(at.join("signed-out"), "").unwrap();
    let id = card(&w).unwrap().id;
    w.ok(w.press(id, 0)).await;
    w.ended(thing, 3).await;
    assert!(matches!(w.ends(thing).last(), Some(Why::Failed(_))), "its program does not start");
    fs::remove_file(at.join("signed-out")).unwrap();
    let before = before.max(told(at).len());
    fs::write(at.join("whose"), "bob").unwrap();
    w.say(thing, "say Three").await;
    w.ended(thing, 4).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())));
    assert!(!tells(at, before));
    fs::write(at.join("whose"), "kim").unwrap();
    w.say(thing, "say Four").await;
    w.ended(thing, 5).await;
    assert_eq!((w.ends(thing).last(), tells(at, before)), (Some(&Why::Done), true));
}

/// After a restart many wait for their turn to start. Whoever is signed in once it comes is who hears it.
#[tokio::test]
async fn an_account_that_changes_while_a_start_waits_hears_nothing() {
    let folder = several();
    let at = folder.path();
    let (_host, mut w, thing, before) = lost(at, "ada").await;
    let starting = || told(at)[before..].iter().filter(|it| it.starts_with("start slow")).count();
    for n in 1..=4 {
        let one = w.thread_with(desk::pick("slow")).await;
        w.say(one, "say Hello").await;
        w.until("one that starts", |_| starting() == n).await;
    }
    w.say(thing, "say Two").await;
    w.wait(500).await;
    assert!(!tells(at, before), "it waits");
    fs::write(at.join("whose"), "kim").unwrap();
    fs::write(at.join("go"), "").unwrap();
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())));
    assert!(!tells(at, before));
    w.until("the card", |w| card(w).is_some_and(|it| it.choices[0].label == "Go on")).await;
}

/// What the person says while its start waits, or while the card stands, goes nowhere before their yes. Then what the card is
/// about goes once. As at each card, what an earlier end left behind stays with the person, and says that it was not sent.
#[tokio::test]
async fn what_i_say_while_another_account_is_asked_about_waits_for_my_yes() {
    for late in [false, true] {
        let folder = several();
        let at = folder.path();
        let (_host, mut w, thing, before) = lost(at, "ada").await;
        let starting = || told(at)[before..].iter().filter(|it| it.starts_with("start slow")).count();
        for n in 1..=4 {
            let one = w.thread_with(desk::pick("slow")).await;
            w.say(one, "say Hello").await;
            w.until("one that starts", |_| starting() == n).await;
        }
        let first = w.say(thing, "say Second").await;
        let (early, act) = desk::say_now(thing, "say Third");
        w.ok(act).await;
        w.wait(500).await;
        fs::write(at.join("whose"), "kim").unwrap();
        fs::write(at.join("go"), "").unwrap();
        w.until("the card", |w| card(w).is_some_and(|it| it.choices[1].label == "Go on with this account")).await;
        let mut all = vec![(first, "say Second"), (early, "say Third")];
        if late {
            let (last, act) = desk::say_now(thing, "say Fourth");
            w.ok(act).await;
            w.ended(thing, 3).await;
            w.until("its card", |w| card(w).is_some()).await;
            all.push((last, "say Fourth"));
        }
        w.wait(500).await;
        let heard = |words: &str| told(at).iter().filter(|it| !it.starts_with("start ") && it.contains(words)).count();
        assert!(!tells(at, before) && all.iter().all(|it| heard(it.1) == 0), "{:?}", &told(at)[before..]);
        assert!(all.iter().all(|it| w.sent(it.0) == Some(Sent::NotSent)));
        assert!(w.ends(thing)[1..].iter().all(|it| *it == Why::Failed(ANOTHER_ACCOUNT.into())));
        let id = card(&w).unwrap().id;
        w.ok(w.press(id, 1)).await;
        let (stay, goes) = all.split_at(if late { 2 } else { 0 });
        w.until("it is there", |w| goes.iter().all(|it| w.sent(it.0) == Some(Sent::Taken)) && !w.busy(thing)).await;
        assert!(goes.iter().all(|it| heard(it.1) == 1), "{:?}", &told(at)[before..]);
        assert!(stay.iter().all(|it| heard(it.1) == 0 && w.sent(it.0) == Some(Sent::NotSent)), "{late}");
    }
}

/// Its program let another account go on with it. That makes it nobody's alone, so once it is lost the person is asked.
#[tokio::test]
async fn a_talk_that_two_accounts_had_is_told_to_none_of_them_unasked() {
    for last in ["kim", "ada"] {
        let folder = several();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), "ada").unwrap();
        let thing = w.thread_with(pick()).await;
        says_drops(&mut w, thing).await;
        w.wait(200).await;
        fs::write(at.join("whose"), "kim").unwrap();
        host.kill_and_start();
        let mut w = Window::open(at);
        w.look_at(thing).await;
        says(&mut w, thing, "say Two").await;
        w.wait(200).await;
        fs::write(at.join("whose"), last).unwrap();
        fs::write(at.join("refuses"), "Pretend does not have this talk any more. Go on in a new session.").unwrap();
        host.kill_and_start();
        let mut w = Window::open(at);
        w.look_at(thing).await;
        let before = told(at).len();
        w.say(thing, "say Three").await;
        w.ended(thing, 3).await;
        assert!(matches!(w.ends(thing).last(), Some(Why::Failed(_))), "{last}");
        assert!(!tells(at, before), "{last}");
    }
}

/// Its program begins with the first letters, and nothing was said to it yet. So there is nothing to ask about, whoever is
/// there when the message goes to a newer one.
#[tokio::test]
async fn a_first_message_goes_out_though_the_program_made_ready_for_it_was_let_go() {
    for (was, now) in [("", ""), ("ada", "kim")] {
        let folder = several();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        fs::write(at.join("whose"), was).unwrap();
        let soon = Soon { thing: ThingId::new(), workspace: w.workspace().await, pick: pick() };
        w.send(Up::Soon(Some(soon.clone())));
        w.until("its program", |_| starts(at).len() == 1).await;
        w.wait(300).await;
        fs::write(at.join("whose"), now).unwrap();
        w.ok(Act::Rights(Rights::Asks)).await;
        let Soon { thing: id, workspace, pick } = soon;
        w.ok(Act::Make { id, workspace, kind: Kind::Thread { pick: Some(pick) }, name: None }).await;
        w.look_at(id).await;
        says(&mut w, id, "say One").await;
        assert_eq!(starts(at).len(), 2, "a newer one");
    }
}

/// What a routine did can be read and gone on with. Who writes there is asked as everywhere, and not left without a way.
#[tokio::test]
async fn who_writes_on_in_a_run_of_a_routine_is_asked_there() {
    let folder = several();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    fs::write(at.join("whose"), "ada").unwrap();
    let id = RoutineId::new();
    let text = format!("Every day at 8: say {TOLD}");
    w.ok(Act::Routine(routines::DoRoutine::Put { id, text, project: None, name: None })).await;
    w.ok(Act::Routine(routines::DoRoutine::Now { id })).await;
    let ran =
        |w: &Window| w.routines.get(&id)?.runs.iter().find(|it| matches!(it.came, routines::Came::Done(_)))?.thing;
    w.until("its run", |w| ran(w).is_some()).await;
    let thing = ran(&w).unwrap();
    w.look_at(thing).await;
    w.wait(300).await;
    fs::write(at.join("whose"), "kim").unwrap();
    fs::write(at.join("refuses"), "Error 500").unwrap();
    // What it had there was guarded, so the person has a program of their own.
    w.ok(Act::Rights(Rights::Asks)).await;
    let (before, ends) = (told(at).len(), w.ends(thing).len());
    w.say(thing, "say Two").await;
    w.ended(thing, ends + 1).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Failed(OTHER_ACCOUNT.into())));
    w.until("the card", |w| card(w).is_some()).await;
    let it = card(&w).unwrap();
    assert_eq!(it.choices[0].label, "Go on");
    assert!(!tells(at, before));
    w.ok(w.press(it.id, 0)).await;
    w.until("it goes on", |w| w.ends(thing).last() == Some(&Why::Done) && !w.busy(thing)).await;
}

async fn says_drops(w: &mut Window, thing: ThingId) {
    says(w, thing, &format!("say One {TOLD}")).await;
}

/// As when a guest comes, a sentence is forgotten or the skills change: what the program would go on with is gone.
fn drops(at: &Path, thing: ThingId) {
    let mut store = nova_store::Store::open(&at.join("nova.db")).unwrap();
    store.write(nova_store::Keep::Disk, |w| w.set_talk(thing, "pretend", None, 0)).unwrap();
}

/// Of an agent with one sign-in: "signed in" stood there after the person had signed out, with the plan of the old account.
#[tokio::test]
async fn who_signs_out_of_the_only_account_is_not_said_to_be_in_and_nothing_of_the_old_one_stays() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let is = |signed_in: bool, model: &str| {
        let all = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": true, "accounts": false,
            "signed_in": signed_in, "models": [model]}]);
        fs::write(at.join("agents.new"), all.to_string()).unwrap();
        fs::rename(at.join("agents.new"), at.join("agents.json")).unwrap();
    };
    async fn other(w: &mut Window) -> AgentInfo {
        checked(w).await;
        heard(w).await
    }
    async fn plans(w: &mut Window) -> Vec<String> {
        let before = w.got.len();
        w.send(Up::Get { id: 2, get: Get::Plans });
        w.until("the plans", |w| w.got[before..].iter().any(|it| matches!(it, Got::Plans(_)))).await;
        let of = |it: &Got| {
            if let Got::Plans(all) = it { Some(all.iter().map(|it| it.agent.clone()).collect()) } else { None }
        };
        w.got[before..].iter().find_map(of).unwrap()
    }
    is(true, "big");
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    assert_eq!(other(&mut w).await.signed_in, Some(true));
    let thing = w.thread_with(Pick { agent: "other".into(), model: None, effort: None }).await;
    says(&mut w, thing, "used 300 100 108\nsay One").await;
    assert_eq!(plans(&mut w).await, ["other"]);
    assert_eq!(starts(at).len(), 1);

    w.ok(Act::Account(DoAccount::SignsOut { agent: "other".into() })).await;
    is(false, "big");
    assert!(plans(&mut w).await.is_empty(), "what is used is that of the old one");
    assert_eq!(other(&mut w).await.signed_in, Some(false));

    // Another one, who has other models. The session goes on, with a program that knows the new one.
    is(true, "new");
    let now = other(&mut w).await;
    assert_eq!((now.signed_in, now.models.iter().map(|it| &*it.id).collect::<Vec<_>>()), (Some(true), vec!["new"]));
    says(&mut w, thing, "say Two").await;
    assert_eq!(starts(at).len(), 2, "one that rests would go on with the old account, and write it back");
}

/// Whatever a window thinks: the engine is what knows.
#[tokio::test]
async fn who_works_with_the_only_account_keeps_it_and_so_does_what_was_left_running() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let all = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": true, "accounts": false,
        "signed_in": true, "models": ["big"]}]);
    fs::write(at.join("agents.json"), all.to_string()).unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(Pick { agent: "other".into(), model: None, effort: None }).await;
    let out = || Act::Account(DoAccount::SignsOut { agent: "other".into() });
    let ends = w.ends(thing).len();
    w.say(thing, "say Slow\nhold").await;
    w.until("at work", |w| w.busy(thing)).await;
    assert_eq!(w.no(out()).await, NoCode::Late);
    fs::write(at.join("go"), "").unwrap();
    w.until("the end", |w| w.ends(thing).len() > ends && !w.busy(thing)).await;
    says(&mut w, thing, "behind npm run watch\nsay It runs").await;
    assert_eq!(w.no(out()).await, NoCode::Late, "what its program still does works with it as well");
}

/// A server that runs on without the program of its agent has nothing to do with the account, and may never end.
#[tokio::test]
async fn a_server_that_runs_by_itself_does_not_keep_the_only_account() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(other()).await;
    let runs = if cfg!(windows) { "ping -n 20 127.0.0.1" } else { "sleep 20" };
    says(&mut w, thing, &format!("serve {runs}\nsay It runs")).await;
    w.until("the server", |w| w.jobs.iter().any(|it| it.thing == thing && it.state == JobState::Runs)).await;
    w.ok(out()).await;
}

/// Nova can close between the two halves of a change. Of some programs only a talk says that nobody is there.
#[tokio::test]
async fn who_signed_out_is_out_after_a_new_start_until_the_program_says_that_somebody_is_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let is = |signed_in: Option<bool>| {
        let all = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": true, "accounts": false,
            "signed_in": signed_in, "models": ["big"]}]);
        fs::write(at.join("agents.json"), all.to_string()).unwrap();
    };
    is(Some(true));
    let host = Engine::start(at);
    let mut w = Window::open(at);
    w.ok(Act::Account(DoAccount::SignsOut { agent: "other".into() })).await;
    drop((w, host));
    is(None);
    let host = Engine::start(at);
    assert_eq!(passing(at).await, Some(false), "it says so, and not that nobody has looked");
    drop(host);
    is(Some(true));
    let host = Engine::start(at);
    // By itself Nova opens no talk where nobody is in: that could bring up a sign-in. The person looks again.
    assert_eq!(passing(at).await, Some(false));
    checked(&mut Window::open(at)).await;
    assert_eq!(passing(at).await, Some(true));
    drop(host);
    let _host = Engine::start(at);
    assert_eq!(passing(at).await, Some(true));
}

fn other() -> Pick {
    Pick { agent: "other".into(), model: None, effort: None }
}

fn out() -> Act {
    Act::Account(DoAccount::SignsOut { agent: "other".into() })
}

/// One agent more, with one sign-in: whether it says that somebody is in, and whether it says that in a talk alone.
fn one(at: &Path, signed_in: Option<bool>, talks: bool) {
    let all = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": talks, "accounts": false,
        "says_who": false, "signed_in": signed_in, "models": ["big"]}]);
    fs::write(at.join("agents.new"), all.to_string()).unwrap();
    fs::rename(at.join("agents.new"), at.join("agents.json")).unwrap();
}

/// How `other` is. The first answer waits for no other agent than the one that would answer, so it is asked until this one
/// has spoken, as the window does.
async fn heard(w: &mut Window) -> AgentInfo {
    loop {
        let before = w.got.len();
        w.send(Up::Get { id: 1, get: Get::Agents });
        let said = |w: &Window| {
            w.got[before..].iter().find_map(|it| if let Got::Agents(all) = it { Some(all.clone()) } else { None })
        };
        w.until("the agents", |w| said(w).is_some()).await;
        let it = said(w).unwrap().into_iter().find(|it| it.name == "other").unwrap();
        if !it.silent() {
            return it;
        }
        w.wait(20).await;
    }
}

/// The person looks again, and a talk may be opened for that.
async fn checked(w: &mut Window) {
    let before = w.got.len();
    w.send(Up::Get { id: 2, get: Get::Check(health::Part::Agent("other".into())) });
    w.until("the check", |w| w.got[before..].iter().any(|it| matches!(it, Got::Checked(_)))).await;
}

/// The same as Nova looks by itself after a new start.
async fn passing(at: &Path) -> Option<bool> {
    heard(&mut Window::open(at)).await.signed_in
}

/// "Signed out" counted until the program said that somebody is in, and came back as soon as it said nothing once.
#[tokio::test]
async fn who_is_in_again_is_not_out_because_the_program_says_nothing_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), false);
    let host = Engine::start(at);
    let mut w = Window::open(at);
    w.ok(out()).await;
    assert_eq!(passing(at).await, Some(true), "the program says it");
    drop((w, host));
    one(at, None, false);
    let _host = Engine::start(at);
    assert_ne!(passing(at).await, Some(false), "somebody was in since");
}

/// Who started it is another agent, or nobody.
#[tokio::test]
async fn a_helper_and_a_routine_at_work_keep_their_only_account_until_they_are_done() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), false);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick()).await;
    let start = r#"tool start {"name":"Hotel","words":"say Child\nhold\nsay End","agent":"other"}"#;
    w.say(thing, start).await;
    let at_it = |w: &Window, id: ThingId| {
        w.busy(id)
            && w.things[&id].at_it.as_ref().or(w.things[&id].answers.as_ref()).is_some_and(|it| it.agent == "other")
    };
    let child = |w: &Window| w.things.values().find(|it| it.from == Some(thing)).map(|it| it.id);
    w.until("the helper works", |w| child(w).is_some_and(|it| at_it(w, it))).await;
    let id = child(&w).unwrap();
    w.look_at(id).await;
    w.until("the helper speaks", |w| spoke(w, id, "Child")).await;
    assert_eq!(w.no(out()).await, NoCode::Late, "a helper");
    fs::write(at.join("go"), "").unwrap();
    w.ended(id, 1).await;
    w.until("all is done", |w| !w.busy(thing) && !w.busy(id)).await;
    fs::remove_file(at.join("go")).unwrap();
    w.ok(out()).await;

    let it = RoutineId::new();
    let text = "Every day at 8: say Morning\nhold\nsay End".to_owned();
    w.ok(Act::Routine(routines::DoRoutine::Put { id: it, text, project: None, name: None })).await;
    w.ok(Act::Routine(routines::DoRoutine::Now { id: it })).await;
    let run = |w: &Window| w.things.values().find(|t| t.routine == Some(it)).map(|t| t.id);
    w.until("its run", |w| run(w).is_some_and(|id| w.busy(id))).await;
    // Whoever does it.
    let agent = |w: &Window, id: ThingId| {
        w.things[&id].at_it.as_ref().or(w.things[&id].answers.as_ref()).map(|it| it.agent.clone())
    };
    w.until("who does it", |w| agent(w, run(w).unwrap()).is_some()).await;
    let agent = agent(&w, run(&w).unwrap()).unwrap();
    assert_eq!(w.no(Act::Account(DoAccount::SignsOut { agent })).await, NoCode::Late, "a routine");
    fs::write(at.join("go"), "").unwrap();
}

/// Both of them see that it was done, and the second one takes nothing back.
#[tokio::test]
async fn who_signs_out_twice_is_out_once_and_the_same_act_again_counts_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let id = ActId::new();
    assert_eq!(w.act_as(id, out()).await, Outcome::Ok);
    w.ok(out()).await;
    // Somebody is in again, and the window of before sends what it never got an answer to.
    checked(&mut w).await;
    assert_eq!(w.act_as(id, out()).await, Outcome::Ok);
    drop(w);
    assert_eq!(passing(at).await, Some(true));
}

/// Of some only a talk says who is in. One that was asked before the sign-out ended after it, and the old account was back.
#[tokio::test]
async fn a_look_from_before_the_sign_out_does_not_bring_the_old_account_back() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let is = |hangs: bool| {
        let all = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": true, "accounts": false,
            "says_who": false, "signed_in": true, "models": ["big"], "hangs": hangs}]);
        fs::write(at.join("agents.new"), all.to_string()).unwrap();
        fs::rename(at.join("agents.new"), at.join("agents.json")).unwrap();
    };
    is(true);
    let host = Engine::start(at);
    let mut w = Window::open(at);
    let before = w.got.len();
    w.send(Up::Get { id: 3, get: Get::Check(health::Part::Agent("other".into())) });
    // One that begins after the sign-out hears what is so then, and that counts.
    w.until("the look has begun", |_| told(at).iter().any(|it| it == "hangs")).await;
    w.ok(out()).await;
    is(false);
    w.until("the check", |w| w.got[before..].iter().any(|it| matches!(it, Got::Checked(_)))).await;
    drop((w, host));
    let _host = Engine::start(at);
    assert_eq!(passing(at).await, Some(false));
}

/// The same agent with more of `agents.json`.
fn one_with(at: &Path, more: serde_json::Value) {
    let mut it = serde_json::json!({"name": "other", "label": "Other", "version": "1", "talks": true, "accounts": false,
        "says_who": false, "signed_in": true, "models": ["big"]});
    more.as_object().unwrap().iter().for_each(|(key, is)| it[key] = is.clone());
    fs::write(at.join("agents.new"), serde_json::json!([it]).to_string()).unwrap();
    fs::rename(at.join("agents.new"), at.join("agents.json")).unwrap();
}

/// Its server lives on, so its program was not let go, and that had the next message with the old account.
#[tokio::test]
async fn a_session_that_left_a_server_running_goes_on_with_the_new_account() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(other()).await;
    let runs = if cfg!(windows) { "ping -n 30 127.0.0.1" } else { "sleep 30" };
    says(&mut w, thing, &format!("serve {runs}\nsay It runs")).await;
    w.until("the server", |w| w.jobs.iter().any(|it| it.thing == thing && it.state == JobState::Runs)).await;
    w.ok(out()).await;
    says(&mut w, thing, "say Two").await;
    assert_eq!(starts(at).len(), 2, "the old program had it");
}

/// The disk did not give whether it ever spoke with that agent, so it did not hear of the sign-out.
#[tokio::test]
async fn a_session_of_which_nobody_can_read_with_whom_it_spoke_goes_on_with_the_new_account() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(other()).await;
    let runs = if cfg!(windows) { "ping -n 30 127.0.0.1" } else { "sleep 30" };
    says(&mut w, thing, &format!("serve {runs}\nsay It runs")).await;
    w.until("the server", |w| w.jobs.iter().any(|it| it.thing == thing && it.state == JobState::Runs)).await;
    let db = rusqlite::Connection::open(at.join("nova.db")).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    let n: i64 = db.query_row("SELECT n FROM talks", [], |it| it.get(0)).unwrap();
    db.execute("UPDATE talks SET n = 'broken'", []).unwrap();
    w.ok(out()).await;
    db.execute("UPDATE talks SET n = ?", [n]).unwrap();
    says(&mut w, thing, "say Two").await;
    assert_eq!(starts(at).len(), 2, "the old program had it");
}

/// Its program was set aside with what runs on in it, while another agent has the turn.
#[tokio::test]
async fn a_program_that_was_set_aside_does_not_come_back_with_the_old_account() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(other()).await;
    says(&mut w, thing, "behind npm run watch\nsay It runs").await;
    w.say_to(thing, "say Mine\nhold", "pretend").await;
    w.until("the other one works", |w| spoke(w, thing, "Mine")).await;
    w.ok(out()).await;
    fs::write(at.join("go"), "").unwrap();
    w.ended(thing, 2).await;
    assert_eq!(starts(at).len(), 2);
    w.say_to(thing, "say Again", "other").await;
    w.ended(thing, 3).await;
    assert_eq!(starts(at).len(), 3, "the old program had it");
}

/// Somebody typed a few words, saw that it is the wrong account, changed it and pressed Enter.
#[tokio::test]
async fn the_program_that_waits_in_a_new_tab_goes_with_the_old_account() {
    for types_on in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        one_with(at, serde_json::json!({"waits_unseen": true}));
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        checked(&mut w).await;
        let soon = Soon { thing: ThingId::new(), workspace: w.workspace().await, pick: other() };
        w.send(Up::Soon(Some(soon.clone())));
        w.until("its program", |_| starts(at).len() == 1).await;
        w.wait(300).await;
        w.ok(out()).await;
        if types_on {
            w.send(Up::Soon(None));
            w.send(Up::Soon(Some(soon.clone())));
            w.wait(300).await;
            assert_eq!(starts(at).len(), 1, "nobody is in, so none waits");
        }
        let Soon { thing: id, workspace, pick } = soon;
        w.ok(Act::Make { id, workspace, kind: Kind::Thread { pick: Some(pick) }, name: None }).await;
        w.look_at(id).await;
        says(&mut w, id, "say One").await;
        assert_eq!(starts(at).len(), 2, "the old program had it");
    }
}

/// Nova types the command that signs out in a new terminal, as the window has it do. What came of it.
async fn types(at: &Path, w: &mut Window) -> Vec<String> {
    let mut asks = begins(at, w, "echo Goodbye").await;
    asks.0.over(asks.1).await
}

/// The same of a command that takes longer: who hears of it, and its name.
async fn begins(at: &Path, w: &mut Window, command: &str) -> (Typed, uuid::Uuid) {
    let shell = Some(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into());
    let (terminal, id) = (w.make(Kind::Terminal { shell }).await, uuid::Uuid::new_v4());
    let mut own = Raw::open(at).await;
    own.say(&Up::Watch { since: None });
    own.say(&Up::Get { id: 9, get: Get::Runs { thing: terminal, id, command: command.into() } });
    (Typed(own), id)
}

struct Typed(Raw);

impl Typed {
    async fn over(&mut self, id: uuid::Uuid) -> Vec<String> {
        loop {
            if let Down::Does { id: of, is: terminal::Does::Over, said, .. } = self.0.hear().await
                && of == id
            {
                return said;
            }
        }
    }
}

/// The engine said yes, and a session began before the command was typed: it was signed out in the middle of its work. Also
/// where the program says without a talk that somebody is in, which is so until the command has run.
#[tokio::test]
async fn what_begins_before_the_command_is_typed_is_not_signed_out() {
    for talks in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        one(at, Some(true), talks);
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let thing = w.thread_with(other()).await;
        w.ok(out()).await;
        if !talks {
            assert_eq!(heard(&mut w).await.signed_in, Some(true), "nothing is typed yet");
        }
        w.say(thing, "say Slow\nhold").await;
        w.until("at work", |w| spoke(w, thing, "Slow")).await;
        let said = types(at, &mut w).await;
        assert_eq!(said, ["A session works with this account. Stop it, or wait until it is done."], "talks: {talks}");
        fs::write(at.join("go"), "").unwrap();
        w.ended(thing, 1).await;
        assert_eq!(types(at, &mut w).await, ["Goodbye"]);
    }
}

/// The disk does not give what one session is at. It may be at work with this account, and nobody can say that it is not.
#[tokio::test]
async fn where_nobody_can_read_who_works_nobody_is_signed_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick()).await;
    w.ok(out()).await;
    w.say(thing, "run npm test\nsay Slow\nhold").await;
    w.until("at work", |w| spoke(w, thing, "Slow")).await;
    let db = rusqlite::Connection::open(at.join("nova.db")).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    let was: Vec<(i64, String)> = db
        .prepare("SELECT key, json FROM items WHERE open = 1")
        .unwrap()
        .query_map([], |it| Ok((it.get(0)?, it.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(!was.is_empty(), "nothing is open");
    db.execute("UPDATE items SET json = 'broken' WHERE open = 1", []).unwrap();
    assert_eq!(types(at, &mut w).await, [KEEPS_ACCOUNT]);
    // It can be read again, and it works with another one.
    for (key, json) in was {
        db.execute("UPDATE items SET json = ?2 WHERE key = ?1", (key, json)).unwrap();
    }
    assert_eq!(types(at, &mut w).await, ["Goodbye"]);
}

/// It was still starting while the command ran, and may have read the old sign-in before.
#[tokio::test]
async fn a_program_that_starts_while_the_command_runs_does_not_go_on_with_the_old_account() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let naps = if cfg!(windows) { "ping -n 5 127.0.0.1 >nul & echo " } else { "sleep 4; echo " };
    one_with(at, serde_json::json!({"models": ["slow"], "sign_in": format!("{naps}login")}));
    fs::write(at.join("go"), "").unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread_with(Pick { model: Some("slow".into()), ..other() }).await;
    says(&mut w, thing, "say One").await;
    w.ok(out()).await;
    fs::remove_file(at.join("go")).unwrap();
    let (mut typed, id) = begins(at, &mut w, &format!("{naps}logout")).await;
    w.wait(1_500).await;
    w.say(thing, "say Two").await;
    w.until("it starts", |_| starts(at).len() == 2).await;
    assert_eq!(typed.over(id).await, ["logout"]);
    fs::write(at.join("go"), "").unwrap();
    w.ended(thing, 2).await;
    says(&mut w, thing, "say Three").await;
    assert_eq!(starts(at).len(), 3);
}

/// Somebody looked between the yes and the command, and "signed in" was kept as the last word: no check opened a talk again.
#[tokio::test]
async fn a_check_before_the_command_is_typed_does_not_outlive_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one(at, Some(true), true);
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    checked(&mut w).await;
    w.ok(out()).await;
    checked(&mut w).await;
    assert_eq!(heard(&mut w).await.signed_in, Some(true), "it was still so");
    assert_eq!(types(at, &mut w).await, ["Goodbye"]);
    assert_eq!(heard(&mut w).await.signed_in, Some(false), "what was said before is of the old one");
    one(at, Some(false), true);
    checked(&mut w).await;
    assert_eq!(heard(&mut w).await.signed_in, Some(false), "a talk has said it");
}

/// The list still waited for another agent, and went on with what this one had said before the check: the check said that somebody
/// is in, and the row beside it that nobody is.
#[tokio::test]
async fn the_list_after_a_check_says_what_the_check_said() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let one = |name: &str, hangs: bool| {
        serde_json::json!({"name": name, "label": name, "version": "1", "talks": !hangs, "accounts": false,
            "says_who": false, "signed_in": true, "hangs": hangs, "models": ["big"]})
    };
    fs::write(at.join("agents.json"), serde_json::json!([one("other", false), one("slow", true)]).to_string()).unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    w.ok(out()).await;
    assert_eq!(heard(&mut w).await.signed_in, Some(false));
    checked(&mut w).await;
    assert_eq!(heard(&mut w).await.signed_in, Some(true));
}

/// It began after the yes and was done before the command was typed, so nothing held the sign-out up. The next message went
/// to that program, with the old account.
#[tokio::test]
async fn a_program_that_began_after_the_yes_does_not_go_on_with_the_old_account() {
    for talks in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        one(at, Some(true), talks);
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let thing = w.thread_with(other()).await;
        w.ok(out()).await;
        says(&mut w, thing, "say One").await;
        says(&mut w, thing, "say Two").await;
        assert_eq!(starts(at).len(), 1, "one program has both");
        assert_eq!(types(at, &mut w).await, ["Goodbye"]);
        says(&mut w, thing, "say Three").await;
        assert_eq!(starts(at).len(), 2, "talks: {talks}");
    }
}

/// The answer was on its way while the person signed out: the limits of the old account stood at the new one.
#[tokio::test]
async fn an_answer_from_before_the_sign_out_brings_no_limits_of_the_old_account_back() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one_with(at, serde_json::json!({"plan": "old"}));
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    checked(&mut w).await;
    async fn plans(w: &mut Window, from: usize) -> Vec<String> {
        w.until("the plans", |w| w.got[from..].iter().any(|it| matches!(it, Got::Plans(_)))).await;
        let of = |it: &Got| {
            if let Got::Plans(all) = it { Some(all.iter().map(|it| it.plan.clone()).collect()) } else { None }
        };
        w.got[from..].iter().find_map(of).unwrap()
    }
    fs::write(at.join("counts"), "").unwrap();
    let before = w.got.len();
    w.send(Up::Get { id: 4, get: Get::Plans });
    w.until("it is asked", |_| told(at).iter().any(|it| it == "plan")).await;
    w.ok(out()).await;
    one_with(at, serde_json::json!({"plan": "new"}));
    fs::remove_file(at.join("counts")).unwrap();
    assert!(plans(&mut w, before).await.is_empty(), "that is of the old one");
    checked(&mut w).await;
    let before = w.got.len();
    w.send(Up::Get { id: 5, get: Get::Plans });
    assert_eq!(plans(&mut w, before).await, ["new"]);
}

/// Nobody was signed in to the first one, and what that said counted for the second one too, until somebody looked at it.
#[tokio::test]
async fn the_plan_of_a_second_sign_in_is_asked_for_though_the_first_is_out() {
    let folder = several();
    let at = folder.path();
    one_with(at, serde_json::json!({"plan": "large", "accounts": true, "signed_in": false}));
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    checked(&mut w).await;
    let of_other = |is: fn(String, String) -> DoAccount| Act::Account(is("other".into(), "2".into()));
    let asks = async |w: &mut Window| -> Vec<String> {
        let before = w.got.len();
        w.send(Up::Get { id: 4, get: Get::Plans });
        let said = |w: &Window| {
            let of = |it: &Got| {
                if let Got::Plans(all) = it { Some(all.iter().map(|it| it.agent.clone()).collect()) } else { None }
            };
            w.got[before..].iter().find_map(of)
        };
        w.until("the plans", |w| said(w).is_some()).await;
        said(w).unwrap()
    };
    assert!(asks(&mut w).await.is_empty(), "nobody is in, so there is no plan");
    w.ok(of_other(|agent, account| DoAccount::New { agent, account })).await;
    fs::write(at.join("accounts/other-2/in"), "").unwrap();
    w.ok(of_other(|agent, account| DoAccount::Use { agent, account })).await;
    let all = asks(&mut w).await;
    assert!(all.contains(&account_key("other", "2")), "{all:?}");
}

/// Through Google Cloud it works without a sign-in, and its command says all the same that nobody is signed in.
#[tokio::test]
async fn one_that_works_without_a_sign_in_is_not_said_to_be_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    one_with(at, serde_json::json!({}));
    let host = Engine::start(at);
    checked(&mut Window::open(at)).await;
    drop(host);
    one_with(at, serde_json::json!({"status": false}));
    let host = Engine::start(at);
    assert_eq!(passing(at).await, Some(true), "its last talk said so");
    let mut w = Window::open(at);
    checked(&mut w).await;
    assert_eq!(passing(at).await, Some(true));
    w.ok(out()).await;
    assert_eq!(passing(at).await, Some(false), "they signed out here");
    drop((w, host));
    // Signed out in a terminal of their own: whoever looks again hears it.
    one_with(at, serde_json::json!({}));
    let host = Engine::start(at);
    checked(&mut Window::open(at)).await;
    drop(host);
    one_with(at, serde_json::json!({"status": false, "signed_in": false}));
    let _host = Engine::start(at);
    checked(&mut Window::open(at)).await;
    assert_eq!(passing(at).await, Some(false));
}
