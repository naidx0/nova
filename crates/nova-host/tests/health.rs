//! What each part of Nova says when it is asked how it stands: also one that hangs, one that lies and one that is gone.
#![allow(clippy::unwrap_used)]

use crate::desk;
use crate::house;

use desk::{Engine, Raw, Window, pick, told};
use nova_agents::{Agent, Help, Later, Session, Start, process};
use nova_host::{Limits, Options, Within};
use nova_link::{Outside, Way};
use nova_model::{
    health::{Device, Health, Is, Part},
    rooms::{May, See},
    servers::AskServer,
    *,
};
use serde_json::json;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::time::sleep;

const NOVA: &str = env!("CARGO_BIN_EXE_nova-host");
/// As long as an engine waits in these tests.
const PATIENCE: Duration = Duration::from_millis(1_500);

/// An agent that is as it is told to be.
struct Made {
    name: &'static str,
    program: PathBuf,
    /// Its program needs so long for an answer, and whether it got to its end.
    takes: Duration,
    over: Arc<AtomicBool>,
    signed_in: Option<bool>,
    /// It has only just come: nothing says yet where its program is, but itself.
    new: bool,
}

impl Made {
    fn new(name: &'static str, program: &Path, takes: u64, signed_in: Option<bool>) -> Self {
        let (program, takes) = (program.into(), Duration::from_millis(takes));
        Self { name, program, takes, over: Arc::default(), signed_in, new: false }
    }
}

impl Agent for Made {
    fn name(&self) -> &str {
        self.name
    }
    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }
    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let there = self.new || process::find(&self.program).is_some();
            if there {
                sleep(self.takes).await;
            }
            self.over.store(true, SeqCst);
            AgentInfo {
                name: self.name.into(),
                label: self.name.into(),
                version: there.then(|| "2.0.1".into()),
                signed_in: self.signed_in.filter(|_| there),
                models: vec![],
                can: Can::default(),
                says_who: true,
                sign_in: String::new(),
                ..AgentInfo::default()
            }
        })
    }
    fn help(&self) -> Help {
        Help::default()
    }
    fn start(&self, _: Start) -> Later<'_, Session> {
        Box::pin(std::future::pending())
    }
}

/// The way outside, as it is told to be. Nothing: it never says.
struct Told(Mutex<Option<io::Result<Option<Way>>>>);

impl Outside for Told {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        let says = self.0.lock().unwrap().take();
        Box::pin(async { if let Some(says) = says { says } else { std::future::pending().await } })
    }
}

struct Door(Arc<Told>);

impl nova_link::Door for Door {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn nova_link::Stream>>> {
        Box::pin(std::future::pending())
    }
    fn outside(&self) -> Option<Arc<dyn Outside>> {
        Some(self.0.clone())
    }
}

fn run(folder: &Path, agents: Vec<Arc<dyn Agent>>, says: Option<io::Result<Option<Way>>>) -> Within {
    let options = Options {
        folder: folder.into(),
        name: "Here".into(),
        agents,
        limits: Limits { check: PATIENCE, looks: PATIENCE, ..Limits::default() },
        tools: None,
        outside: vec![],
        keys: None,
    };
    let door = Door(Arc::new(Told(Mutex::new(says))));
    Within::new(options, Some(Box::new(door)))
}

/// The answers in the order they come, and after how long.
async fn ask(raw: &mut Raw, parts: &[Part]) -> Vec<(Health, Duration)> {
    let began = Instant::now();
    for (id, part) in (1..).zip(parts) {
        raw.say(&Up::Get { id, get: Get::Check(part.clone()) });
    }
    let mut all = vec![];
    while all.len() < parts.len() {
        if let Down::Got { id, got } = raw.hear().await {
            let Ok(Got::Checked(it)) = got else { panic!("{got:?}") };
            assert_eq!(it.part, parts[id as usize - 1], "each answer is for its own question");
            all.push((it, began.elapsed()));
        }
    }
    all
}

async fn one(raw: &mut Raw, part: Part) -> Health {
    ask(raw, &[part]).await.remove(0).0
}

fn agent(name: &str) -> Part {
    Part::Agent(name.into())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_hangs_one_that_lies_and_one_that_is_gone_hold_up_nobody() {
    let folder = tempfile::tempdir().unwrap();
    let here = Path::new(NOVA);
    let hangs = Made::new("hangs", here, 2_500, Some(true));
    let over = hangs.over.clone();
    let agents: Vec<Arc<dyn Agent>> = vec![
        Arc::new(hangs),
        Arc::new(Made::new("lies", here, 0, None)),
        Arc::new(Made::new("gone", Path::new("nova-no-such-agent"), 0, Some(true))),
        Arc::new(Made::new("out", here, 0, Some(false))),
        Arc::new(Made::new("fine", here, 0, Some(true))),
    ];
    let _run = run(folder.path(), agents, Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    let all = ask(&mut raw, &["hangs", "lies", "gone", "out", "fine"].map(agent)).await;
    let of = |name: &str| all.iter().find(|(it, _)| it.part == agent(name)).unwrap();

    assert_eq!(all.last().unwrap().0.part, agent("hangs"), "nobody waits for it");
    for (it, after) in &all[..4] {
        assert!(*after < PATIENCE / 2, "{:?} was held up for {after:?}", it.part);
    }
    let (silent, after) = of("hangs");
    assert_eq!(silent.is, Is::Silent);
    assert!(silent.words.contains("is on this computer") && silent.words.contains("did not answer"), "{silent:?}");
    assert!(*after >= PATIENCE && *after < PATIENCE + Duration::from_secs(1), "{after:?}");
    assert!(!over.load(SeqCst), "it is still at it");

    let lies = &of("lies").0;
    assert_eq!((lies.is, &*lies.version), (Is::Wrong, "2.0.1"), "a version is no sign-in");
    assert!(lies.words.contains("does not say whether somebody is signed in"), "{lies:?}");
    let gone = &of("gone").0;
    assert_eq!(gone.is, Is::Missing);
    assert!(gone.words.starts_with("Nova looked for nova-no-such-agent in "), "{gone:?}");
    assert_eq!((of("out").0.is, of("fine").0.is), (Is::SignedOut, Is::Good));

    // It was not cut off in the middle: it may just have been renewing its sign-in.
    sleep(Duration::from_millis(1_500)).await;
    assert!(over.load(SeqCst), "it came to its own end");
}

/// "You are signed in" is all that a look at one said that works with the models of others, whatever came to it.
#[tokio::test]
async fn a_look_at_one_with_the_models_of_others_says_whose_it_has() {
    let folder = tempfile::tempdir().unwrap();
    let has = |models: &[&str]| {
        let omp = json!([{"name": "omp", "version": "19.9.0", "signed_in": true, "no_model": true, "models": models}]);
        fs::write(folder.path().join("agents.json"), omp.to_string()).unwrap();
    };
    has(&[]);
    let _host = Engine::start(folder.path());
    let mut raw = Raw::open(folder.path()).await;
    for (models, says) in [
        (&["openai-codex/gpt-6.2-sol", "openai-codex/gpt-6.2-luna"][..], "ChatGPT"),
        (&["openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6"], "ChatGPT, Claude"),
    ] {
        has(models);
        let it = one(&mut raw, agent("omp")).await;
        assert_eq!((it.is, &*it.words), (Is::Good, &*format!("Its program answers, and works with {says}.")));
    }
}

/// How each agent is, by name, and after how long that was said.
async fn list(raw: &mut Raw, id: u64) -> (Vec<(String, Is)>, Duration) {
    let began = Instant::now();
    raw.say(&Up::Get { id, get: Get::Agents });
    loop {
        if let Down::Got { id: to, got } = raw.hear().await
            && to == id
        {
            let Ok(Got::Agents(all)) = got else { panic!("{got:?}") };
            return (all.iter().map(|it| (it.name.clone(), it.is())).collect(), began.elapsed());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_answers_is_said_as_soon_as_that_is_clear_and_the_slow_ones_after_it() {
    let folder = tempfile::tempdir().unwrap();
    let here = Path::new(NOVA);
    let agents: Vec<Arc<dyn Agent>> = vec![
        Arc::new(Made::new("out", here, 0, Some(false))),
        Arc::new(Made::new("fine", here, 100, Some(true))),
        Arc::new(Made::new("slow", here, 1_000, Some(true))),
    ];
    let _run = run(folder.path(), agents, Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    let is = |all: [Is; 3]| ["out", "fine", "slow"].map(str::to_owned).into_iter().zip(all).collect::<Vec<_>>();
    let (first, after) = list(&mut raw, 1).await;
    assert_eq!(first, is([Is::SignedOut, Is::Good, Is::Wrong]));
    assert!(after < Duration::from_millis(700), "the slow one held it up: {after:?}");
    let (rest, more) = list(&mut raw, 2).await;
    assert_eq!(rest, is([Is::SignedOut, Is::Good, Is::Good]));
    assert!(after + more < Duration::from_millis(1_700), "it was asked anew: {more:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_one_that_stands_first_is_waited_for_but_not_for_ever() {
    let folder = tempfile::tempdir().unwrap();
    let here = Path::new(NOVA);
    let agents: Vec<Arc<dyn Agent>> =
        vec![Arc::new(Made::new("slow", here, 2_300, Some(true))), Arc::new(Made::new("fine", here, 0, Some(true)))];
    let _run = run(folder.path(), agents, Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    let is = |slow| vec![("slow".to_owned(), slow), ("fine".to_owned(), Is::Good)];
    let (first, after) = list(&mut raw, 1).await;
    assert_eq!(first, is(Is::Wrong));
    assert!(after >= PATIENCE && after < PATIENCE + Duration::from_millis(700), "{after:?}");
    assert_eq!(list(&mut raw, 2).await.0, is(Is::Good));
}

/// Somebody was signing in to it, and Nova took their terminal away: for a moment it was taken for gone.
/// And who opened Nova for the first time was asked for their plan, and never again for it: the others had said sooner that
/// they are not there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_only_itself_knows_of_is_waited_for_each_time() {
    let folder = tempfile::tempdir().unwrap();
    let nowhere = Path::new("nova-no-such-agent");
    let agents: Vec<Arc<dyn Agent>> = vec![
        Arc::new(Made::new("gone", nowhere, 0, None)),
        Arc::new(Made { new: true, ..Made::new("new", nowhere, 300, Some(false)) }),
    ];
    let _run = run(folder.path(), agents, Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    let is = |new| vec![("gone".to_owned(), Is::Missing), ("new".to_owned(), new)];
    for id in 1..6 {
        assert_eq!(list(&mut raw, id).await.0, is(Is::SignedOut), "look {id}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_that_the_person_shows_is_found_from_then_on() {
    let folder = tempfile::tempdir().unwrap();
    let agents = || vec![Arc::new(Made::new("shown", Path::new("nova-shown-agent"), 0, Some(true))) as Arc<dyn Agent>];
    let first = run(folder.path(), agents(), Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Missing);
    let mut w = Window::open(folder.path());
    let show = |agent: &str, file: &str| Act::Program { agent: agent.into(), file: Some(file.into()) };
    assert_eq!(w.no(show("shown", "/nova/not/there")).await, NoCode::Invalid);
    assert_eq!(w.no(show("nobody", NOVA)).await, NoCode::Missing);
    w.ok(show("shown", NOVA)).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Good);

    // Taken out of Nova it is not there for anybody, though its program is. And it comes back.
    w.ok(show("shown", "")).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Unused);
    assert_eq!(list(&mut raw, 90).await.0, [("shown".to_owned(), Is::Missing)]);
    raw.say(&Up::Get { id: 91, get: Get::Agents });
    let out = loop {
        if let Down::Got { id: 91, got: Ok(Got::Agents(all)) } = raw.hear().await {
            break all[0].out;
        }
    };
    assert!(out, "the list tells it from one that is not there");
    // With the file that was shown before, for no search finds that one. Taken out twice it still knows it.
    let looks = || Act::Program { agent: "shown".into(), file: None };
    w.ok(show("shown", "")).await;
    w.ok(looks()).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Good);
    // Of one that is there this forgets the file.
    w.ok(looks()).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Missing);
    w.ok(show("shown", NOVA)).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Good);

    // Also for the next engine.
    drop((raw, w, first));
    process::choose(Path::new("nova-shown-agent"), None);
    sleep(Duration::from_millis(200)).await;
    let _next = run(folder.path(), agents(), Some(Ok(None)));
    let mut raw = Raw::open(folder.path()).await;
    assert_eq!(one(&mut raw, agent("shown")).await.is, Is::Good);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_way_for_phones_says_which_part_of_it_is_broken() {
    let way = |relays, open| Ok(Some(Way { relays, open, may: vec![] }));
    let cases = [
        (Some(Ok(None)), Is::Unused, "yet"),
        (Some(way(4, true)), Is::Good, "A relay answers"),
        (Some(way(4, false)), Is::Wrong, "None of 4 relays answered. This computer has no network"),
        (Some(Err(io::ErrorKind::PermissionDenied.into())), Is::Wrong, "key store"),
        (None, Is::Silent, "within 1 seconds"),
    ];
    for (says, is, words) in cases {
        let folder = tempfile::tempdir().unwrap();
        let _run = run(folder.path(), vec![], says);
        let mut raw = Raw::open(folder.path()).await;
        let it = one(&mut raw, Part::Relay).await;
        assert_eq!(it.is, is, "{it:?}");
        assert!(it.words.contains(words), "{it:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn github_says_only_whether_somebody_is_signed_in() {
    let folder = tempfile::tempdir().unwrap();
    let _engine = Engine::quick(folder.path());
    let mut raw = Raw::open(folder.path()).await;
    assert_eq!(one(&mut raw, Part::Github).await.is, Is::Missing);
    for (does, is) in [("", Is::Good), ("out", Is::SignedOut), ("away", Is::Wrong), ("hangs", Is::Silent)] {
        let none = json!({"nodes": []});
        let all = json!({"data": {"asked": none, "mine": none}, "does": does});
        fs::write(folder.path().join("gh.json"), all.to_string()).unwrap();
        let it = one(&mut raw, Part::Github).await;
        assert_eq!(it.is, is, "{does}: {it:?}");
        assert!(!it.words.contains("someone"), "an account is nobody's business: {it:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_is_started_and_asked_and_the_engine_writes_for_real() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let _engine = Engine::quick(folder.path());
    let mut raw = Raw::open(folder.path()).await;
    let args = ["pretend-server".to_owned(), shop.path().display().to_string()];
    let text = json!({"mcpServers": {"shop": {"command": NOVA, "args": args}}}).to_string();
    raw.say(&Up::Get { id: 1, get: Get::Server(AskServer::Add { text, mail: false }) });
    let id = loop {
        if let Down::Got { got: Ok(Got::Added(ids)), .. } = raw.hear().await {
            break ids[0];
        }
    };
    let it = one(&mut raw, Part::Server(id)).await;
    assert_eq!(it.is, Is::Good, "{it:?}");
    assert!(it.words.contains("tools"), "{it:?}");
    let starts = || {
        let log = fs::read_to_string(shop.path().join("log")).unwrap_or_default();
        log.lines().filter(|line| line.starts_with("start")).count()
    };
    let before = starts();
    one(&mut raw, Part::Server(id)).await;
    assert!(starts() > before, "it is asked each time, not remembered: {}", starts());

    fs::write(shop.path().join("behave"), "hang-start").unwrap();
    let it = one(&mut raw, Part::Server(id)).await;
    assert_eq!(it.is, Is::Silent, "{it:?}");
    assert_eq!(one(&mut raw, Part::Server(ServerId::new())).await.is, Is::Missing);

    let it = one(&mut raw, Part::Here).await;
    assert_eq!(it.is, Is::Good, "{it:?}");
    assert!(it.words.contains("can write") && it.words.contains("GB"), "{it:?}");
}

fn devices(heard: &[Down]) -> Option<Vec<Device>> {
    heard.iter().rev().find_map(|down| if let Down::Devices(all) = down { Some(all.clone()) } else { None })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owner_sees_which_phone_is_here_and_when_another_was_last_heard() {
    let (mut house, mut owner) = house::House::new().await;
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("phone-key".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(door).await.is_ok());
    let (_guest, guest_seat) = house.guest(&mut owner, May::Write, See::FromNow, "Sam").await;
    let phone = house::Seat::at_as(Box::new(near), "iPhone");
    let is = |here: bool| {
        move |s: &house::Seat| {
            devices(&s.heard).is_some_and(|all| all.len() == 1 && all[0].name == "iPhone" && all[0].here == here)
        }
    };
    owner.until("the phone is here", is(true)).await;
    phone.line.end(None);
    owner.until("the phone has gone", is(false)).await;
    let was = devices(&owner.heard).unwrap()[0].heard;
    assert!((nova_store::now() - was).abs() < 10_000);
    assert_eq!(devices(&guest_seat.heard), None, "a guest does not hear of the owner's phones");

    // The next engine still knows.
    house.host.end();
    let (_door, _next) = house::start(house.folder.path());
    let mut owner = house::here(house.folder.path()).await;
    owner.until("the phone of last time", is(false)).await;
    assert_eq!(devices(&owner.heard).unwrap()[0].heard, was);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nova_itself_can_look_and_no_other_agent() {
    let folder = tempfile::tempdir().unwrap();
    let _engine = Engine::quick(folder.path());
    fs::write(folder.path().join("absent"), "").unwrap();
    let mut w = Window::open(folder.path());
    let thread = w.thread_with(pick("fine")).await;
    w.look_at(thread).await;
    w.say(thread, "tool check {}").await;
    w.ended(thread, 1).await;
    let came = || told(folder.path()).into_iter().rfind(|line| line.starts_with("tool check ")).unwrap_or_default();
    assert!(came().contains("Only Nova"), "{}", came());

    w.until("Nova", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    w.look_at(nova).await;
    w.say_to(nova, "tool check {}", "pretend").await;
    w.ended(nova, 1).await;
    let said = came();
    for line in [
        "- MacBook Pro: good. Nova can write",
        "- Agent pretend: not on this computer.",
        "- GitHub: not on this computer.",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
}

/// What is used of a plan belongs to the person who has it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_an_agent_says_of_its_plan_is_kept_and_only_the_owner_hears_it() {
    let plans = |heard: &[Down]| {
        heard.iter().rev().find_map(|down| if let Down::Plans(all) = down { Some(all.clone()) } else { None })
    };
    let (mut house, mut owner) = house::House::new().await;
    let (_guest, mut guest_seat) = house.guest(&mut owner, May::Write, See::FromNow, "Sam").await;
    owner.says(house.thread, "@agent\nused 300 34 60\nsay It is told").await;
    let is = |s: &house::Seat| plans(&s.heard).is_some_and(|all| all.len() == 1 && all[0].spans[0].percent == 34);
    owner.until("it says so", is).await;
    guest_seat.open(house.thread);
    guest_seat.until_said("It is told").await;
    assert_eq!(plans(&guest_seat.heard), None);

    house.host.end();
    let (_door, _next) = house::start(house.folder.path());
    let mut owner = house::here(house.folder.path()).await;
    owner.until("the next engine still knows", is).await;
}

/// One program that spends the plans of two others: one of them is theirs, and the other is of somebody else.
#[tokio::test(flavor = "multi_thread")]
async fn whose_plan_another_program_spends_is_said_and_who_that_is_goes_nowhere() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::{Theirs, Used, Who, Whose};
    let folder = tempfile::tempdir().unwrap();
    let [(a, mut programs), (b, _b), (c, _c), (d, _d)] =
        ["a", "b", "c", "d"].map(|name| Puppet::new(name, std::time::Duration::ZERO));
    let who = |mail| Who { mail, org: Some(1), ..Who::default() };
    let of = |name: &str| Theirs { of: name.into(), who: Some((name.into(), who(71))), ..Theirs::default() };
    *a.plan.lock().unwrap() = Some(Used { others: ["b", "c", "d"].map(of).into(), ..Used::default() });
    (*b.who.lock().unwrap(), *c.who.lock().unwrap()) = (Some(who(71)), Some(who(72)));
    let _host = Here::start(folder.path(), &[&a, &b, &c, &d]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    programs.next().await.answer("Done").await;
    w.until("its plans", |w| w.used.iter().any(|it| it.agent == "a")).await;
    let said = &w.used.iter().find(|it| it.agent == "a").unwrap().others;
    let whose: Vec<_> = said.iter().map(|it| it.whose.clone()).collect();
    assert_eq!(whose, [Whose::Same("b".into()), Whose::Another("c".into()), Whose::Untold]);
    assert!(said.iter().all(|it| it.who.is_none()));
}

/// Told by a person, 31 December: they had signed in with another account in the program itself, and what was used of the one
/// before stood there as if it was of the new one.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_used_of_another_account_is_not_said_of_the_one_that_is_signed_in_now() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::{Span, Used, Who};
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let who = |mail| Some(Who { mail, org: Some(1), ..Who::default() });
    let week = Span { minutes: Some(10_080), model: String::new(), percent: 92, until: None };
    let is = |w: &Window| w.used.iter().any(|it| it.agent == "a" && it.spans[0].percent == 92);
    *a.who.lock().unwrap() = who(71);
    *a.plan.lock().unwrap() = Some(Used { spans: vec![week], ..Used::default() });
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let mut turn = async |w: &mut Window| {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go").await;
        programs.next().await.answer("Done").await;
        w.ended(thing, 1).await;
    };
    turn(&mut w).await;
    w.until("its plan", is).await;
    // From now on it says nothing of it any more, as one does whose maker does not answer.
    *a.plan.lock().unwrap() = None;
    turn(&mut w).await;
    assert!(is(&w), "the same account, so it is still true");
    *a.who.lock().unwrap() = who(72);
    turn(&mut w).await;
    w.until("nothing of the one before", |w| !is(w)).await;
}

/// So much of its week, as a program says it when it is asked.
fn week(percent: u8) -> Option<nova_model::health::Used> {
    let span = nova_model::health::Span { minutes: Some(10_080), model: String::new(), percent, until: None };
    Some(nova_model::health::Used { spans: vec![span], ..Default::default() })
}

/// What a window knows of the plan of the only agent there is.
fn percent(w: &crate::desk::Window) -> Option<u8> {
    w.used.first().and_then(|it| it.spans.first()).map(|it| it.percent)
}

/// The person looks at the plans, and sees that in the end.
async fn looks_at_plans(w: &mut crate::desk::Window, sees: Option<u8>) {
    let before = w.got.len();
    w.send(Up::Get { id: 1, get: Get::Plans });
    w.until("an answer", |w| w.got[before..].iter().any(|it| matches!(it, Got::Plans(_)))).await;
    w.until("what is known of that", |w| percent(w) == sees).await;
}

/// Its talk says what is used until that has the mark of its account. By then Nova has found who is signed in there.
async fn says_whose_it_is(w: &mut crate::desk::Window, program: &crate::desk::puppet::Program, mark: u16) {
    let end = std::time::Instant::now() + crate::desk::LONG_ENOUGH;
    for new in (20..90).cycle() {
        assert!(std::time::Instant::now() < end, "it never had the mark {mark}: {:?}", w.used);
        program.tell(nova_agents::Event::Used(week(new).unwrap().spans, String::new())).await;
        w.until("what its talk says", |w| percent(w) == Some(new)).await;
        if w.used[0].of == Some(mark) {
            return;
        }
    }
}

/// No newer program can come while the one that is there is asked something. Eleven tests of updates were red because the first
/// talk of an account had its plan asked, of which nobody had ever seen anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_talk_has_no_plan_asked_of_which_nothing_was_known() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    *a.who.lock().unwrap() = Some(Who { mail: 71, mark: Some(71), ..Who::default() });
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut program = programs.next().await;
    program.answer("Done").await;
    w.ended(thing, 1).await;
    says_whose_it_is(&mut w, &program, 71).await;
    assert_eq!(a.plan_asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// Two who read that change, 31 December: whoever only looked at the limits was never compared with who was in before, for
/// only the start of a talk did that. What nobody wrote an owner beside, as before that change, counted as that of the next.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_only_looks_at_the_plans_sees_nothing_of_the_account_before() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::{Used, Who};
    let who = |mail| Some(Who { mail, org: Some(1), ..Who::default() });
    let silent = || Some(Used { no: "It did not say.".into(), ..Used::default() });
    for first in [who(71), None] {
        let folder = tempfile::tempdir().unwrap();
        let (a, _programs) = Puppet::new("a", std::time::Duration::ZERO);
        // Each engine asks at once. One that has just asked waits for a minute.
        let looks = async |who, plan, sees| {
            (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who, plan);
            let _host = Here::start(folder.path(), &[&a]);
            looks_at_plans(&mut Window::open(folder.path()), sees).await;
        };
        looks(first, week(92), Some(92)).await;
        // The same account, so it is still true.
        looks(first, silent(), Some(92)).await;
        looks(who(72), silent(), None).await;
        looks(who(72), week(17), Some(17)).await;
        looks(who(71), week(93), Some(93)).await;
    }
}

/// On a desktop of the owner 92 % stood there since the day before, of an account that was gone. Nobody has to begin a session or
/// look at the plans for that to go.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_engine_begins_with_is_not_of_an_account_that_is_gone() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), ..Who::default() });
    for first in [who(71), None] {
        let folder = tempfile::tempdir().unwrap();
        let (a, _programs) = Puppet::new("a", std::time::Duration::ZERO);
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (first, week(92));
        let host = Here::start(folder.path(), &[&a]);
        looks_at_plans(&mut Window::open(folder.path()), Some(92)).await;
        drop(host);
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(17));
        let _host = Here::start(folder.path(), &[&a]);
        Window::open(folder.path()).until("that of who is in now", |w| percent(w) == Some(17)).await;
    }
}

/// The engine was ended between two writes: who is in now stood there, and beside it the numbers of the one before.
#[tokio::test(flavor = "multi_thread")]
async fn numbers_that_were_left_behind_are_not_said_of_who_is_in_now() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, _programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let host = Here::start(folder.path(), &[&a]);
    looks_at_plans(&mut Window::open(folder.path()), Some(92)).await;
    drop(host);
    let mut store = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
    let written = store.write(nova_store::Keep::Disk, |w| {
        let (id, was) = w.all_kept::<Who>("plan-of")?.remove(0);
        w.keep("plan-of", id, who(72).as_ref())?;
        Ok(was)
    });
    assert_eq!(written.unwrap().0.mail, 71);
    drop(store);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(17));
    let _host = Here::start(folder.path(), &[&a]);
    Window::open(folder.path()).until("that of who is in now", |w| percent(w) == Some(17)).await;
}

/// Codex says nothing that tells one team from another, so nobody can say whose its numbers are then. They had the mark of who
/// was in before, and a window took them for one plan with that account on another computer.
#[tokio::test(flavor = "multi_thread")]
async fn what_nobody_can_say_whose_it_is_has_not_the_mark_of_the_one_before() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::{Amount, Used, Who};
    let own = Some(Who { mail: 71, mark: Some(7), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let credits = Used { amounts: vec![Amount { left: Some(42_000), ..Amount::default() }], ..week(33).unwrap() };
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (own, Some(credits));
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    looks_at_plans(&mut w, Some(33)).await;
    assert_eq!((w.used[0].of, w.used[0].amounts.len()), (Some(7), 1));
    // The person goes over to a team in the program itself. First a talk says what is used of it.
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (None, week(92));
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut now = programs.next().await;
    let key = now.begin().await;
    now.tell(nova_agents::Event::Used(week(91).unwrap().spans, String::new())).await;
    w.until("what its talk says", |w| percent(w) == Some(91)).await;
    assert_eq!((w.used[0].of, w.used[0].amounts.len()), (None, 0), "nor are the credits of the other one its own");
    now.words(&key, "Done").await;
    now.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    drop((w, host));
    // And then its program, which a new engine asks at once.
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    looks_at_plans(&mut w, Some(92)).await;
    assert_eq!(w.used[0].of, None);
    drop((w, host));
    // The one from before is there again. Nobody else was named since, and yet the numbers of the team are not its own.
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (own, week(34));
    let _host = Here::start(folder.path(), &[&a]);
    Window::open(folder.path()).until("its own", |w| w.used.first().is_some_and(|it| it.of == Some(7))).await;
}

/// Found by a reader, 31 December: `claude auth logout` in a terminal, and the foot kept the numbers until their week was over.
#[tokio::test(flavor = "multi_thread")]
async fn who_signs_out_in_the_program_itself_leaves_no_numbers_behind() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let folder = tempfile::tempdir().unwrap();
    let (a, _programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (Some(Who { mail: 71, ..Who::default() }), week(92));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    looks_at_plans(&mut w, Some(92)).await;
    a.out.store(true, std::sync::atomic::Ordering::SeqCst);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (None, None);
    w.send(Up::Get { id: 5, get: Get::Agents });
    w.until("they are gone", |w| w.used.is_empty()).await;
}

/// The question went out while the one before was still in, and its answer came when somebody else was.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_about_the_account_before_is_not_said_of_the_one_that_is_in_now() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    // The last one: when the answer comes nobody can say any more who is there, and somebody else was found meanwhile.
    for (talks, told) in [(true, true), (false, true), (true, false)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let waits = a.plan_waits.lock().await;
        w.send(Up::Get { id: 7, get: Get::Plans });
        w.until("it is asked", |_| a.plan_asked.load(std::sync::atomic::Ordering::SeqCst) == 1).await;
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(17));
        if talks {
            let thing = w.thread_with(pick_of("a")).await;
            w.say(thing, "go").await;
            let mut program = programs.next().await;
            program.answer("Done").await;
            w.ended(thing, 1).await;
            if !told {
                says_whose_it_is(&mut w, &program, 72).await;
            }
        }
        if !told {
            *a.who.lock().unwrap() = None;
        }
        drop(waits);
        w.until("that of who is in now", |w| {
            assert_ne!(percent(w), Some(92), "talks: {talks}, told: {told}");
            percent(w) == Some(17)
        })
        .await;
    }
}

/// Who signed in as somebody else within Nova is looked at right after that. The numbers of the plan before stood there until the
/// next talk began a program.
#[tokio::test(flavor = "multi_thread")]
async fn who_signs_in_as_somebody_else_sees_that_plan_before_any_talk() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    use std::sync::atomic::Ordering::SeqCst;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, _programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    looks_at_plans(&mut w, Some(92)).await;
    let looks = |w: &mut Window, id| w.send(Up::Get { id, get: Get::Check(agent("a")) });
    // The same one: nothing is asked of the plan again.
    looks(&mut w, 7);
    w.until("it was looked at", |w| w.got.iter().any(|it| matches!(it, Got::Checked(_)))).await;
    let asked = a.plan_asked.load(SeqCst);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
    looks(&mut w, 8);
    w.until("that of who is in now", |w| percent(w) == Some(3)).await;
    assert_eq!((asked, a.plan_asked.load(SeqCst)), (1, 2));
}

/// Nova types the command that signs somebody in, as the window has it do, and it is over. Nobody looks at the agent after it.
async fn signs_in(at: &Path, w: &mut Window) {
    let (mut typed, id) = crate::accounts::begins(at, w, "echo Welcome").await;
    typed.over(id).await;
}

/// Two who read that, 31 December: the window looks after a sign-in only where nobody had counted as signed in. Whoever signed out
/// first was nobody else than before, for Nova had forgotten that one by then. And of whom nobody can name, as a team in Codex,
/// nothing was asked. The numbers of the plan before stood there, or none.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_signs_in_within_nova_sees_that_plan_without_a_look_and_without_a_talk() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    for (signs_out, by_look, new) in
        [(false, false, who(72)), (true, false, who(72)), (false, false, None), (false, true, who(72))]
    {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let (a, _programs) = Puppet::new("a", Duration::ZERO);
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let says = "echo Welcome".to_owned();
        if by_look {
            // Its program lies where its name alone does not find it, so the command came with the last look.
            let info = AgentInfo { name: "a".into(), signed_in: Some(true), sign_in: says, ..AgentInfo::default() };
            *a.info.lock().unwrap() = Some(info);
        } else {
            *a.sign_in.lock().unwrap() = Some(says);
        }
        let _host = Here::start(at, &[&a]);
        let mut w = Window::open(at);
        looks_at_plans(&mut w, Some(92)).await;
        let looks = async |w: &mut Window, get, is: fn(&Got) -> bool| {
            let before = w.got.len();
            w.send(Up::Get { id: 5, get });
            w.until("a look", |w| w.got[before..].iter().any(is)).await;
        };
        looks(&mut w, Get::Agents, |it| matches!(it, Got::Agents(_))).await;
        if signs_out {
            a.out.store(true, SeqCst);
            (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (None, None);
            looks(&mut w, Get::Check(agent("a")), |it| matches!(it, Got::Checked(_))).await;
            looks(&mut w, Get::Agents, |it| matches!(it, Got::Agents(_))).await;
            w.until("they are gone", |w| w.used.is_empty()).await;
            a.out.store(false, SeqCst);
        }
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (new, week(3));
        signs_in(at, &mut w).await;
        let mark = new.and_then(|it| it.mark);
        w.until("that of who is in now", |w| percent(w) == Some(3) && w.used[0].of == mark).await;
    }
}

/// The same account signs in once more, maybe because its sign-in was over. Its plan is asked anew, and its limit counts as before.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_signs_in_again_as_the_same_one_keeps_the_limit_and_sees_new_numbers() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
    let who = Who { mail: 71, org: Some(1), mark: Some(71), ..Who::default() };
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (Some(who), week(92));
    let _host = Here::start(at, &[&a]);
    let mut w = Window::open(at);
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut program = programs.next().await;
    program.answer("Done").await;
    says_whose_it_is(&mut w, &program, 71).await;
    let until = nova_store::now() + 3 * 86_400_000;
    w.say(thing, "go on").await;
    let key = program.begin().await;
    program.end(key, Why::Limit { until: Some(until) }).await;
    let waits = |w: &Window| w.thing(thing).waits && w.thing(thing).limit == Some(AtLimit { until: Some(until) });
    w.until("it waits", waits).await;
    *a.plan.lock().unwrap() = week(97);
    signs_in(at, &mut w).await;
    w.until("the numbers of now", |w| percent(w) == Some(97)).await;
    w.wait(300).await;
    assert!(waits(&w) && programs.none(), "{:?}", w.thing(thing));
}

/// A session waits at the limit of the account before. Whoever signs in as somebody else within Nova does that for this very session,
/// and it goes on by itself: with a program that begins with the sign-in of now. Also when nobody can name who that is.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_at_a_limit_goes_on_when_somebody_else_signs_in_within_nova() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    for new in [who(72), None] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let _host = Here::start(at, &[&a]);
        let mut w = Window::open(at);
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go").await;
        let mut before = programs.next().await;
        before.answer("Done").await;
        says_whose_it_is(&mut w, &before, 71).await;
        let item = w.say(thing, "go on").await;
        let key = before.begin().await;
        before.end(key, Why::Limit { until: Some(nova_store::now() + 3 * 86_400_000) }).await;
        w.until("it waits", |w| w.thing(thing).waits && w.thing(thing).limit.is_some()).await;
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (new, week(3));
        signs_in(at, &mut w).await;
        // It began with the account of before, and could write that sign-in back over the new one.
        before.gone().await;
        drop(before);
        let mut after = programs.next().await;
        assert_eq!(after.resume.as_deref(), Some("a-talk"), "the same talk");
        after.answer("Here.").await;
        w.until("the answer", |w| w.words(thing).last() == Some(&"Here.") && !w.busy(thing)).await;
        let row = w.thing(thing);
        assert!(w.sent(item) == Some(Sent::Taken) && !row.waits && row.limit.is_none(), "{new:?}: {row:?}");
    }
}

/// Who was in before is still being asked when somebody else signs in, and that answer comes last. It is about the one before, and
/// brings nobody back: neither when the person looked, nor when a talk began.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_word_about_who_was_in_before_does_not_bring_them_back() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    for talks in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let _host = Here::start(at, &[&a]);
        let mut w = Window::open(at);
        looks_at_plans(&mut w, Some(92)).await;
        let late = Arc::new(tokio::sync::Mutex::new(()));
        let waits = late.lock().await;
        let asked = a.who_asked.load(SeqCst);
        let mut program = None;
        if talks {
            // It is asked as the program begins, and once more when it is there. The second word is the late one.
            a.slow.store(600, SeqCst);
            let thing = w.thread_with(pick_of("a")).await;
            w.say(thing, "go").await;
            w.until("it is asked as it begins", |_| a.who_asked.load(SeqCst) == asked + 1).await;
            *a.who_waits.lock().unwrap() = late.clone();
            let mut it = programs.next().await;
            it.answer("Done").await;
            w.ended(thing, 1).await;
            w.until("it is asked once more", |_| a.who_asked.load(SeqCst) == asked + 2).await;
            program = Some(it);
        } else {
            *a.who_waits.lock().unwrap() = late.clone();
            w.send(Up::Get { id: 7, get: Get::Check(agent("a")) });
            w.until("it is asked who is in", |_| a.who_asked.load(SeqCst) == asked + 1).await;
        }
        *a.who_waits.lock().unwrap() = Arc::default();
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
        signs_in(at, &mut w).await;
        w.until("that of who is in now", |w| percent(w) == Some(3)).await;
        let asked = a.plan_asked.load(SeqCst);
        drop(waits);
        w.wait(500).await;
        let now = (percent(&w), w.used.first().and_then(|it| it.of), a.plan_asked.load(SeqCst));
        assert_eq!(now, (Some(3), Some(72), asked), "talks: {talks}");
        drop(program);
    }
}

/// Found by two who read the code, 31 December, as the next four. The button "Sign in" on a card opens a terminal that is nothing but the
/// sign-in, and OMP hears with one more word which of its plans it is. Neither counted as a sign-in.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_counts_by_the_button_on_a_card_and_with_one_more_word() {
    use crate::{desk::puppet::*, terminal::pane::Pane};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let command = if cfg!(windows) { "cmd /d /c echo Welcome" } else { "echo Welcome" };
    for by_button in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let (a, _programs) = Puppet::new("a", Duration::ZERO);
        *a.sign_in.lock().unwrap() = Some(command.into());
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let _host = Here::start(at, &[&a]);
        let mut w = Window::open(at);
        looks_at_plans(&mut w, Some(92)).await;
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
        if by_button {
            let terminal = w.make(Kind::Terminal { shell: Some(command.into()) }).await;
            Pane::open(at, terminal).sees("Welcome").await;
        } else {
            let (mut typed, id) = crate::accounts::begins(at, &mut w, &format!("{command} back")).await;
            typed.over(id).await;
        }
        w.until("that of who is in now", |w| percent(w) == Some(3) && w.used[0].of == Some(72)).await;
    }
}

/// Nobody can name who is in there, as in a team of Codex. A turn goes on with the program of the one before while somebody else signs
/// in. What that program says of its plan is not said of the new one, and where it comes to its limit its message goes to a program
/// that begins with the sign-in of now.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_from_before_a_sign_in_says_no_numbers_and_waits_at_no_limit_also_when_nobody_has_a_name() {
    use crate::desk::puppet::*;
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
    *a.plan.lock().unwrap() = week(92);
    let _host = Here::start(at, &[&a]);
    let mut w = Window::open(at);
    looks_at_plans(&mut w, Some(92)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut before = programs.next().await;
    let key = before.begin().await;
    *a.plan.lock().unwrap() = week(3);
    signs_in(at, &mut w).await;
    w.until("that of who is in now", |w| percent(w) == Some(3)).await;
    before.tell(nova_agents::Event::Used(week(99).unwrap().spans, String::new())).await;
    // Not with words: a message of which something came does not go once more by itself.
    before.tell(nova_agents::Event::Fill(nova_model::Fill { used: 90, all: 100, ..Default::default() })).await;
    w.until("what it says after that", |w| w.thing(thing).fill.is_some()).await;
    assert_eq!(percent(&w), Some(3), "these are of the one before");
    before.end(key, Why::Limit { until: Some(nova_store::now() + 3 * 86_400_000) }).await;
    before.gone().await;
    drop(before);
    let mut after = programs.next().await;
    after.answer("Here.").await;
    w.until("the answer", |w| w.words(thing).last() == Some(&"Here.") && !w.busy(thing)).await;
    let row = w.thing(thing);
    assert!(!row.waits && row.limit.is_none() && percent(&w) == Some(3), "{row:?}: {:?}", w.used);
}

/// Its first program only begins while somebody else signs in, and has perhaps read the sign-in of before. It had every message of
/// that session from then on, because a session without a talk was not told.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_only_begins_when_somebody_else_signs_in_has_no_second_message() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(at, &[&a]);
    let mut w = Window::open(at);
    looks_at_plans(&mut w, Some(92)).await;
    // Longer than a sign-in takes here.
    a.slow.store(2_500, SeqCst);
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    w.until("it begins", |_| a.starts.load(SeqCst) == 1).await;
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
    signs_in(at, &mut w).await;
    w.until("that of who is in now", |w| percent(w) == Some(3)).await;
    a.slow.store(0, SeqCst);
    let mut before = programs.next().await;
    before.answer("One.").await;
    w.ended(thing, 1).await;
    w.say(thing, "go on").await;
    before.gone().await;
    drop(before);
    let mut after = programs.next().await;
    assert_eq!(after.resume.as_deref(), Some("a-talk"), "the same talk");
    after.answer("Two.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["One.", "Two."]);
}

/// Nova asks after a sign-in who is in there now, and before the answer comes a talk begins and finds the new one. Nobody was another
/// one then, and the programs of the one before had the next messages.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_found_by_a_talk_right_after_the_sign_in_is_another_one_all_the_same() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(at, &[&a]);
    let mut w = Window::open(at);
    let old = w.thread_with(pick_of("a")).await;
    w.say(old, "go").await;
    let mut before = programs.next().await;
    before.answer("Done").await;
    w.ended(old, 1).await;
    says_whose_it_is(&mut w, &before, 71).await;
    let late = Arc::new(tokio::sync::Mutex::new(()));
    let waits = late.lock().await;
    let asked = a.who_asked.load(SeqCst);
    *a.who_waits.lock().unwrap() = late.clone();
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
    signs_in(at, &mut w).await;
    w.until("it is asked who is in", |_| a.who_asked.load(SeqCst) == asked + 1).await;
    *a.who_waits.lock().unwrap() = Arc::default();
    let new = w.thread_with(pick_of("a")).await;
    w.say(new, "go").await;
    let mut now = programs.next().await;
    now.answer("Done").await;
    w.until("the talk found who is in now", |w| percent(w) == Some(3)).await;
    drop(waits);
    before.gone().await;
    w.until("the numbers of who is in now", |w| percent(w) == Some(3) && w.used[0].of == Some(72)).await;
}

/// The plan of one agent is asked while somebody signs in to another one. Its answer was not heard then, and nobody asked again. And
/// its program that waits in a new tab is not for the other one to take: it has the message, or goes when the tab does.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_to_one_agent_takes_nothing_from_another() {
    use crate::desk::puppet::*;
    for sends in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let ((a, mut programs), (b, _others)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
        *a.plan.lock().unwrap() = week(40);
        *b.sign_in.lock().unwrap() = Some("echo Welcome".into());
        let _host = Here::start(at, &[&a, &b]);
        let mut w = Window::open(at);
        let soon = Soon { thing: ThingId::new(), workspace: w.workspace().await, pick: pick_of("a") };
        w.send(Up::Soon(Some(soon.clone())));
        let mut waits = programs.next().await;
        let answer = a.plan_waits.lock().await;
        w.send(Up::Get { id: 1, get: Get::Plans });
        w.until("its plan is asked", |_| a.plan_asked.load(SeqCst) == 1).await;
        signs_in(at, &mut w).await;
        drop(answer);
        w.until("its numbers", |w| w.used.iter().any(|it| it.agent == "a" && it.spans[0].percent == 40)).await;
        if !sends {
            w.send(Up::Soon(None));
            waits.gone().await;
            continue;
        }
        let Soon { thing, workspace, pick } = soon;
        w.ok(Act::Make { id: thing, workspace, kind: Kind::Thread { pick: Some(pick) }, name: None }).await;
        w.look_at(thing).await;
        w.say(thing, "go").await;
        waits.answer("Done").await;
        w.ended(thing, 1).await;
        assert!(programs.none(), "the one that waited had it");
    }
}

/// Somebody writes in a session of the account before, and signs in as somebody else before they send it. The message goes to a
/// program that begins with the sign-in of now, also when nobody can name who that is.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_in_an_old_session_goes_to_a_program_of_who_is_in_now() {
    use crate::desk::puppet::*;
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    for new in [who(72), None] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        *a.sign_in.lock().unwrap() = Some("echo Welcome".into());
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
        let _host = Here::start(at, &[&a]);
        let mut w = Window::open(at);
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go").await;
        let mut before = programs.next().await;
        before.answer("Done").await;
        w.ended(thing, 1).await;
        let workspace = w.thing(thing).workspace;
        w.send(Up::Soon(Some(Soon { thing, workspace, pick: pick_of("a") })));
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (new, week(3));
        signs_in(at, &mut w).await;
        w.until("the numbers of now", |w| percent(w) == Some(3)).await;
        // It goes at once and not with the next message: one that rests could write the old sign-in back. Nova waits for its
        // end before it begins another, and a pretend program ends when the test lets go of it.
        before.gone().await;
        drop(before);
        w.say(thing, "go on").await;
        let mut now = programs.next().await;
        now.answer("Done").await;
        w.ended(thing, 2).await;
    }
}

/// A session of the account before goes on in its program, and says after each turn what is used of its plan.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_talk_of_the_account_before_says_of_its_plan_is_not_said_of_the_one_that_is_in_now() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let old = w.thread_with(pick_of("a")).await;
    w.say(old, "go").await;
    let mut before = programs.next().await;
    before.answer("Done").await;
    w.until("its plan", |w| percent(w) == Some(92)).await;
    // Somebody else signs in, and begins to talk.
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(17));
    let new = w.thread_with(pick_of("a")).await;
    w.say(new, "go").await;
    let mut now = programs.next().await;
    now.answer("Done").await;
    w.until("that of who is in now", |w| percent(w) == Some(17)).await;
    w.say(old, "go on").await;
    let key = before.begin().await;
    before.tell(nova_agents::Event::Used(week(93).unwrap().spans, String::new())).await;
    before.words(&key, "Done").await;
    before.end(key, Why::Done).await;
    w.ended(old, 2).await;
    assert_eq!(percent(&w), Some(17));
    // Its own account may say it as before.
    now.tell(nova_agents::Event::Used(week(18).unwrap().spans, String::new())).await;
    w.until("more of the same", |w| percent(w) == Some(18)).await;
}

/// Found by a reader, 31 December. Somebody else signs in outside Nova while an old session still works with the account before,
/// and that one meets the limit of its plan. Every session of that agent waited until then, for days, though the plan of who is in
/// now was hardly used.
#[tokio::test(flavor = "multi_thread")]
async fn a_limit_of_the_account_before_holds_up_nobody_who_works_with_the_one_that_is_in_now() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let old = w.thread_with(pick_of("a")).await;
    w.say(old, "go").await;
    let mut before = programs.next().await;
    before.answer("Done").await;
    says_whose_it_is(&mut w, &before, 71).await;
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
    let new = w.thread_with(pick_of("a")).await;
    w.say(new, "go").await;
    let mut now = programs.next().await;
    now.answer("Done").await;
    w.until("that of who is in now", |w| percent(w) == Some(3)).await;

    let item = w.say(old, "go on").await;
    let key = before.begin().await;
    before.end(key, Why::Limit { until: Some(nova_store::now() + 3 * 86_400_000) }).await;
    // It goes once more at once, to a program that begins with the sign-in of now, and the talk says nothing of a limit.
    let mut after = programs.next().await;
    assert_eq!(after.resume.as_deref(), Some("a-talk"));
    after.answer("Here.").await;
    w.until("the answer", |w| w.words(old).last() == Some(&"Here.") && !w.busy(old)).await;
    let says_so = |w: &Window| {
        w.all(old).any(|it| matches!(&it.body, Body::Ended(it) if it.why != Why::Done && it.goes_on.is_none()))
    };
    let row = w.thing(old);
    assert!(w.sent(item) == Some(Sent::Taken) && !row.waits && row.limit.is_none() && !says_so(&w), "{row:?}");
    before.gone().await;
    // Nor does anybody else wait.
    w.say(new, "go on").await;
    now.answer("Done").await;
    w.ended(new, 2).await;

    // The limit of who is in now counts as ever.
    let until = nova_store::now() + 3 * 86_400_000;
    w.say(new, "once more").await;
    let key = now.begin().await;
    now.end(key, Why::Limit { until: Some(until) }).await;
    let stands =
        |w: &Window, thing| w.thing(thing).waits && w.thing(thing).limit == Some(AtLimit { until: Some(until) });
    w.until("it waits", |w| stands(w, new)).await;
    w.say(old, "once more").await;
    w.until("so does the other one", |w| stands(w, old)).await;
    assert!(programs.none());
}

/// The same the other way round: first the limit, of which the numbers of the plan said nothing, and then somebody else signs in.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_at_a_limit_goes_on_when_somebody_else_is_found_to_be_in() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, org: Some(1), mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(71), week(92));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let old = w.thread_with(pick_of("a")).await;
    w.say(old, "go").await;
    let mut before = programs.next().await;
    before.answer("Done").await;
    says_whose_it_is(&mut w, &before, 71).await;
    let until = nova_store::now() + 3 * 86_400_000;
    let item = w.say(old, "go on").await;
    let key = before.begin().await;
    before.end(key, Why::Limit { until: Some(until) }).await;
    let limit = Some(AtLimit { until: Some(until) });
    w.until("it waits", |w| w.thing(old).waits && w.thing(old).limit == limit).await;

    // Another model has a limit of its own, so this one begins, and with it Nova finds who is in.
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (who(72), week(3));
    let new = w.thread_with(Pick { model: Some("other".into()), ..pick_of("a") }).await;
    w.say(new, "go").await;
    let mut now = programs.next().await;
    now.answer("Done").await;
    // The old program still works with the sign-in of before and says the same once more. Then a new one has the message.
    let key = before.begin().await;
    before.end(key, Why::Limit { until: Some(until) }).await;
    let mut after = programs.next().await;
    after.answer("Here.").await;
    w.until("the answer", |w| w.words(old).last() == Some(&"Here.") && !w.busy(old)).await;
    let row = w.thing(old);
    assert!(w.sent(item) == Some(Sent::Taken) && !row.waits && row.limit.is_none(), "{row:?}");
}

/// What a program that goes on with a talk says of the plan before anything else, as Claude Code does. It is known a moment later
/// whose that is, so it waits for that. Until 31 December the plan was asked once more for each such start, with a program of its
/// own.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_talk_says_before_it_is_known_whose_it_is_counts_once_that_is_known() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    *a.who.lock().unwrap() = Some(Who { mail: 71, mark: Some(71), ..Who::default() });
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let gate = a.who_waits.lock().unwrap().clone();
    let waits = gate.lock().await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut program = programs.next().await;
    program.tell(nova_agents::Event::Used(week(33).unwrap().spans, String::new())).await;
    program.answer("Done").await;
    w.ended(thing, 1).await;
    assert_eq!(percent(&w), None, "nobody knows yet whose it is");
    drop(waits);
    w.until("what it said, and whose it is", |w| percent(w) == Some(33) && w.used[0].of == Some(71)).await;
    assert_eq!(a.plan_asked.load(std::sync::atomic::Ordering::SeqCst), 0, "and nobody had to ask for that");
}

/// Found by a reader, 31 December. Codex says nothing that tells one team from another, so nobody can name whose such a session
/// is. It still ran when somebody else had signed in and was found, and its next word about the plan stood there as that of the
/// one who is in now.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_talk_that_nobody_can_name_says_is_not_said_of_somebody_who_was_found_since() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let team = w.thread_with(pick_of("a")).await;
    w.say(team, "go").await;
    let mut of_team = programs.next().await;
    of_team.answer("Done").await;
    of_team.tell(nova_agents::Event::Used(week(91).unwrap().spans, String::new())).await;
    w.until("what the team used", |w| percent(w) == Some(91)).await;
    // Somebody with a name signs in, and begins to talk.
    let own = Some(Who { mail: 72, mark: Some(72), ..Who::default() });
    (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (own, week(17));
    let new = w.thread_with(pick_of("a")).await;
    w.say(new, "go").await;
    programs.next().await.answer("Done").await;
    w.until("that of who is in now", |w| percent(w) == Some(17)).await;
    w.say(team, "go on").await;
    let key = of_team.begin().await;
    of_team.tell(nova_agents::Event::Used(week(92).unwrap().spans, String::new())).await;
    of_team.words(&key, "Done").await;
    of_team.end(key, Why::Done).await;
    w.ended(team, 2).await;
    assert_eq!((percent(&w), w.used[0].of), (Some(17), Some(72)));
}

/// The other way round: the person went over to a team, and a session with their own account still runs.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_talk_with_a_name_says_is_not_said_of_a_team_that_has_none() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    // They look at the plans, or begin another talk, and by that Nova finds out.
    for looks in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
        *a.who.lock().unwrap() = Some(Who { mail: 71, mark: Some(71), ..Who::default() });
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let old = w.thread_with(pick_of("a")).await;
        w.say(old, "go").await;
        let mut before = programs.next().await;
        before.answer("Done").await;
        w.ended(old, 1).await;
        says_whose_it_is(&mut w, &before, 71).await;
        (*a.who.lock().unwrap(), *a.plan.lock().unwrap()) = (None, week(92));
        if looks {
            looks_at_plans(&mut w, Some(92)).await;
        } else {
            let team = w.thread_with(pick_of("a")).await;
            w.say(team, "go").await;
            let mut now = programs.next().await;
            now.answer("Done").await;
            w.ended(team, 1).await;
            for new in (91..=92).cycle() {
                now.tell(nova_agents::Event::Used(week(new).unwrap().spans, String::new())).await;
                w.until("what the team used", |w| percent(w) == Some(new)).await;
                if new == 92 && w.used[0].of.is_none() {
                    break;
                }
            }
        }
        w.say(old, "go on").await;
        let key = before.begin().await;
        before.tell(nova_agents::Event::Used(week(18).unwrap().spans, String::new())).await;
        before.words(&key, "Done").await;
        before.end(key, Why::Done).await;
        w.ended(old, 2).await;
        assert_eq!((percent(&w), w.used[0].of), (Some(92), None), "looks: {looks}");
    }
}

/// The person signed in anew and goes on with an old session. That is the talk of two accounts now, and still its program works
/// with the new sign-in. So what it says of the plan counts at once, and is not asked for minute by minute.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_talk_that_goes_on_with_a_new_sign_in_says_what_is_used_of_that_one() {
    use crate::desk::{Window, puppet::*};
    use nova_model::health::Who;
    let who = |mail| Some(Who { mail, mark: Some(mail as u16), ..Who::default() });
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    *a.who.lock().unwrap() = who(71);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut before = programs.next().await;
    before.answer("Done").await;
    w.ended(thing, 1).await;
    says_whose_it_is(&mut w, &before, 71).await;
    before.leaves().await;
    *a.who.lock().unwrap() = who(72);
    w.say(thing, "go on").await;
    let mut now = programs.next().await;
    assert!(now.resume.is_some(), "it goes on with the old talk");
    now.answer("Done").await;
    w.ended(thing, 2).await;
    says_whose_it_is(&mut w, &now, 72).await;
}

/// Grok Build and Antigravity say it when a talk begins. What was used stood at the foot until somebody looked at that agent by
/// hand.
#[tokio::test(flavor = "multi_thread")]
async fn a_talk_that_says_nobody_is_in_leaves_no_numbers_behind() {
    use crate::desk::{Window, puppet::*};
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    *a.plan.lock().unwrap() = week(92);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    looks_at_plans(&mut w, Some(92)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut program = programs.next().await;
    program.answer("Done").await;
    w.ended(thing, 1).await;
    assert_eq!(percent(&w), Some(92));
    program.tell(nova_agents::Event::Who { signed_in: Some(false), models: vec![], selected: None }).await;
    w.until("they are gone", |w| w.used.is_empty()).await;
}

/// OMP prints them beside its limits. The answer that nobody can read is that of a program that was ended in the middle, and
/// in the last one it stands in what it complains of.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_a_program_prints_reaches_no_window_and_no_file() {
    use std::os::unix::fs::PermissionsExt;
    const NAMES: [&str; 4] = ["someone@example.com", "The house of Someone", "account-one", "org-one"];
    let whole = json!({"reports": [{"provider": "openai-codex",
        "metadata": {"email": NAMES[0], "orgName": NAMES[1], "accountId": NAMES[2], "orgId": NAMES[3], "planType": "pro"},
        "limits": [{"label": "ChatGPT 7 Day", "amount": {"usedFraction": 0.3, "unit": "percent"},
            "window": {"durationMs": 604_800_000, "resetsAt": 1_798_365_600_000_i64}}]}]})
    .to_string();
    let cut = whole[..whole.find("\"planType\"").unwrap()].replace(',', ", ");
    for (says, fails, expect) in [
        (whole.clone(), "", "ChatGPT"),
        (cut.clone(), "", "Its answer could not be read."),
        (cut, " >&2; exit 1", "Its answer could not be read."),
    ] {
        let there = tempfile::tempdir().unwrap();
        process::lives_in(there.path().join("home"));
        assert!(whole.contains(NAMES[0]) && says.contains(NAMES[0]));
        fs::write(there.path().join("says"), says).unwrap();
        let program = there.path().join("omp");
        let does =
            format!("#!/bin/sh\n[ \"$1\" = usage ] || exit 1\ncat '{}'{fails}\n", there.path().join("says").display());
        fs::write(&program, does).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();

        let folder = tempfile::tempdir().unwrap();
        let options = Options {
            folder: folder.path().into(),
            name: "Here".into(),
            agents: vec![Arc::new(nova_agents::Omp { program })],
            limits: Limits::default(),
            tools: None,
            outside: vec![],
            keys: None,
        };
        let _host = Within::new(options, None);
        let mut raw = Raw::open(folder.path()).await;
        let id = 7;
        raw.say(&Up::Get { id, get: Get::Plans });
        let mut heard = String::new();
        loop {
            let down = raw.hear().await;
            heard += &serde_json::to_string(&down).unwrap();
            if matches!(down, Down::Got { id: to, .. } if to == id) {
                break;
            }
        }
        assert!(heard.contains(expect), "{expect}: {heard}");
        let mut written = vec![];
        let mut folders = vec![folder.path().to_owned()];
        while let Some(at) = folders.pop() {
            for it in fs::read_dir(at).unwrap().map(|it| it.unwrap().path()) {
                match () {
                    () if it.is_dir() => folders.push(it),
                    () if it.is_file() => written.extend(fs::read(it).unwrap()),
                    () => {}
                }
            }
        }
        let written = String::from_utf8_lossy(&written);
        assert!(written.contains("SQLite"), "the store is there and was looked into");
        for name in NAMES {
            assert!(!heard.contains(name) && !written.contains(name), "{name} after {expect}");
        }
    }
}

/// Its numbers would else be from when somebody last looked at them.
#[tokio::test(flavor = "multi_thread")]
async fn who_says_nothing_of_its_plan_while_it_works_is_asked_after_a_turn() {
    use crate::desk::{Window, puppet::*};
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let span = nova_model::health::Span { minutes: Some(300), model: String::new(), percent: 34, until: None };
    let said = nova_model::health::Used { spans: vec![span.clone()], plan: "Premium".into(), ..Default::default() };
    *a.plan.lock().unwrap() = Some(said);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut p = programs.next().await;
    assert!(w.used.is_empty(), "{:?}", w.used);
    p.answer("Done").await;
    w.until("its plan", |w| w.used.iter().any(|it| it.agent == "a" && it.at > 0 && it.spans == [span.clone()])).await;
}
