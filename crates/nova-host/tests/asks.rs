//! How often Nova asks the agents how they are while the person does nothing for it: each start costs time and memory, and in a
//! talk a program may bring up its sign-in.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Agent, Event, Help, Later, Opened, Session, Start, process};
use nova_host::{Limits, Options, Within};
use nova_model::{
    health::{Is, Part},
    *,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::sleep;

/// What the program of one agent says when it is asked, and how often it was.
struct Counted {
    name: &'static str,
    program: PathBuf,
    /// It has a command that says who is signed in, and what that says.
    says_who: bool,
    says: Option<bool>,
    models: Vec<ModelInfo>,
    works_without_sign_in: bool,
    catalog_failed: bool,
    silent: bool,
    added: bool,
    /// It names models only in a talk, and there those of its folder. It can have another sign-in.
    names: bool,
    /// What a talk says. Nothing: it does not answer in one.
    talk: Mutex<Option<bool>>,
    starts: AtomicUsize,
    talks: AtomicUsize,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Counted {
    fn new(folder: &Path, name: &'static str, says_who: bool, says: Option<bool>, talk: Option<bool>) -> Self {
        let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        fs::write(&program, "it is only counted").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let n = AtomicUsize::default;
        Self {
            name,
            program,
            says_who,
            says,
            models: vec![],
            works_without_sign_in: false,
            catalog_failed: false,
            silent: false,
            added: true,
            names: false,
            talk: Mutex::new(talk),
            starts: n(),
            talks: n(),
            now: n(),
            most: n(),
        }
    }

    async fn runs(&self) {
        self.most.fetch_max(self.now.fetch_add(1, SeqCst) + 1, SeqCst);
        sleep(Duration::from_millis(200)).await;
        self.now.fetch_sub(1, SeqCst);
    }

    /// How often it was looked at, how many talks were opened, and how many of both ran at once.
    fn counts(&self) -> (usize, usize, usize) {
        (self.starts.load(SeqCst), self.talks.load(SeqCst), self.most.load(SeqCst))
    }
}

impl Agent for Counted {
    fn name(&self) -> &str {
        self.name
    }
    fn program(&self) -> Option<&Path> {
        Some(&self.program)
    }
    fn waits_to_be_added(&self) -> bool {
        !self.added
    }
    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let info = AgentInfo { name: self.name.into(), label: self.name.into(), ..AgentInfo::default() };
            // As every driver does: one that was taken out is not found, and so not started.
            if process::find(&self.program).is_none() {
                return info;
            }
            self.starts.fetch_add(1, SeqCst);
            self.runs().await;
            AgentInfo {
                version: Some(if self.silent { String::new() } else { "1.0".into() }),
                signed_in: self.says.filter(|_| !self.silent),
                says_who: self.says_who,
                models: self.models.clone(),
                works_without_sign_in: self.works_without_sign_in,
                catalog_failed: self.catalog_failed,
                ..info
            }
        })
    }
    fn opens(&self, _: PathBuf, slashes: bool) -> Later<'_, Option<Opened>> {
        Box::pin(async move {
            process::find(&self.program)?;
            self.talks.fetch_add(1, SeqCst);
            self.runs().await;
            let signed_in = Some((*self.talk.lock().unwrap())?);
            let review = Slash { writes: "/review".into(), about: String::new() };
            let slashes = [review].into_iter().filter(|_| slashes && signed_in == Some(true)).collect();
            let models = self.names.then(|| named("nowhere")).into_iter().collect();
            Some(Opened { signed_in, models, slashes })
        })
    }
    fn help(&self) -> Help {
        Help::default()
    }
    fn at(&self, _: &Path) -> Option<Arc<dyn Agent>> {
        let mut it = Self::new(self.program.parent()?, self.name, false, self.says, Some(true));
        it.names = true;
        self.names.then(|| Arc::new(it) as _)
    }
    fn start(&self, start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            if !self.names {
                std::future::pending::<()>().await;
            }
            let (tell, mut told) = tokio::sync::mpsc::channel(8);
            let (events, heard) = tokio::sync::mpsc::channel(8);
            let folder = start.folder.file_name().unwrap().to_string_lossy().into_owned();
            let _ = events.send(Event::Ready { resume: None, model: None }).await;
            let _ =
                events.send(Event::Who { signed_in: Some(true), models: vec![named(&folder)], selected: None }).await;
            tokio::spawn(async move {
                while told.recv().await.is_some() {}
                drop(events);
            });
            Session { tell, events: heard, straight: Default::default() }
        })
    }
}

fn named(id: &str) -> ModelInfo {
    ModelInfo { id: id.into(), label: id.into(), efforts: vec![], usual: None, is: None }
}

fn run(folder: &Path, agents: &[Arc<Counted>]) -> Within {
    let options = Options {
        folder: folder.join("data"),
        name: "Here".into(),
        agents: agents.iter().map(|it| it.clone() as Arc<dyn Agent>).collect(),
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    Within::new(options, None)
}

async fn got(w: &mut Window, get: Get) -> Got {
    let had = w.got.len();
    w.send(Up::Get { id: 1 + had as u64, get });
    w.until("an answer", |w| w.got.len() > had).await;
    w.got.last().unwrap().clone()
}

async fn list(w: &mut Window) -> Vec<AgentInfo> {
    let Got::Agents(all) = got(w, Get::Agents).await else { panic!("no agents") };
    all
}

async fn checked(w: &mut Window, name: &str) -> (Is, String) {
    let Got::Checked(it) = got(w, Get::Check(Part::Agent(name.into()))).await else { panic!("not checked") };
    (it.is, it.words)
}

/// Three windows come at once, one is in front again three times, and in two folders somebody types `/`. What was said last.
async fn nobody_presses(folder: &Path, agents: &[Arc<Counted>]) -> Vec<AgentInfo> {
    let data = folder.join("data");
    let mut all = [Window::open(&data), Window::open(&data), Window::open(&data)];
    let mut spaces = vec![];
    for name in ["one", "two"] {
        let (id, at) = (WorkspaceId::new(), folder.join(name));
        fs::create_dir_all(&at).unwrap();
        all[0].ok(Act::MakeWorkspace { id, name: name.into(), folder: Some(at.display().to_string()) }).await;
        spaces.push(id);
    }
    all.iter().for_each(|w| w.send(Up::Get { id: 1, get: Get::Agents }));
    for w in &mut all {
        w.until("the agents", |w| !w.got.is_empty()).await;
    }
    let w = &mut all[0];
    let mut last = vec![];
    for _ in 0..3 {
        last = list(w).await;
        for agent in agents {
            for workspace in &spaces {
                got(w, Get::Slashes { workspace: *workspace, agent: agent.name.into(), typed: true }).await;
            }
        }
    }
    last
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn windows_that_come_open_no_talk_where_nobody_is_known_to_be_signed_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    // Each as its program is when nobody is signed in. A talk would say so, and could bring up the sign-in.
    let mut agents = vec![
        Counted::new(at, "claude", true, Some(false), Some(false)),
        Counted::new(at, "codex", true, Some(false), Some(false)),
        Counted::new(at, "omp", true, Some(false), Some(false)),
        Counted::new(at, "grok", false, Some(false), Some(false)),
        Counted::new(at, "antigravity", false, None, Some(false)),
        Counted::new(at, "devin", false, None, Some(false)),
        Counted::new(at, "hangs", true, Some(true), None),
    ];
    agents[6].silent = true;
    let agents: Vec<_> = agents.into_iter().map(Arc::new).collect();
    let _run = run(at, &agents);
    let last = nobody_presses(at, &agents).await;
    for (agent, info) in agents.iter().zip(&last) {
        let (starts, talks, most) = agent.counts();
        assert_eq!((talks, most), (0, 1), "{}: talks, and how many at once", agent.name);
        let once = ["grok", "hangs"].contains(&agent.name);
        assert!(starts == 1 || !once && starts <= 6, "{} was started {starts} times", agent.name);
        assert_eq!(info.signed_in, agent.says.filter(|_| !agent.silent), "{}", agent.name);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn where_somebody_is_signed_in_one_talk_is_opened_for_each_folder_and_one_for_the_version() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let agents = [Arc::new(Counted::new(at, "antigravity", false, Some(true), Some(true)))];
    let first = run(at, &agents);
    nobody_presses(at, &agents).await;
    let (starts, talks, most) = agents[0].counts();
    assert!(starts <= 6, "{starts}");
    assert_eq!((talks, most), (3, 1));
    // The next engine knows it still.
    drop(first);
    let _run = run(at, &agents);
    nobody_presses(at, &agents).await;
    assert_eq!(agents[0].counts().1, 3);
}

/// One that says nothing in a talk is as one that wants a sign-in: it is asked once and then waits for the person.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_says_nothing_in_a_talk_is_not_asked_in_one_again() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let agents = [Arc::new(Counted::new(at, "antigravity", false, Some(true), None))];
    let _run = run(at, &agents);
    nobody_presses(at, &agents).await;
    assert_eq!(agents[0].counts().1, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_press_of_the_person_asks_in_a_talk_and_what_it_said_stands() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let agents = [Arc::new(Counted::new(at, "devin", false, None, Some(false)))];
    let _run = run(at, &agents);
    let mut w = Window::open(&at.join("data"));
    assert_eq!(list(&mut w).await[0].signed_in, None);
    assert_eq!(checked(&mut w, "devin").await.0, Is::SignedOut);
    let pressed = agents[0].counts();
    assert_eq!((pressed.1, pressed.2), (1, 1));
    // It wanted a sign-in, so nothing but the person asks it again.
    let last = nobody_presses(at, &agents).await;
    assert_eq!((last[0].signed_in, agents[0].counts()), (Some(false), pressed));
    *agents[0].talk.lock().unwrap() = Some(true);
    assert_eq!(checked(&mut w, "devin").await.0, Is::Good);
    assert_eq!(list(&mut w).await[0].signed_in, Some(true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checking_an_unavailable_opencode_catalog_does_not_start_another_session() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    // A failed catalog is a final result. A program that has yet to say who is signed in can still need a talk.
    let mut it = Counted::new(at, "opencode", true, None, Some(true));
    it.catalog_failed = true;
    let agents = [Arc::new(it)];
    let _run = run(at, &agents);
    let mut w = Window::open(&at.join("data"));
    assert_eq!(checked(&mut w, "opencode").await.0, Is::Wrong);
    assert!(list(&mut w).await[0].catalog_failed);
    assert_eq!(agents[0].counts().1, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checking_free_opencode_models_neither_opens_another_talk_nor_invents_a_login() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut it = Counted::new(at, "opencode", false, None, Some(true));
    it.works_without_sign_in = true;
    it.models.push(ModelInfo {
        id: "opencode/free".into(),
        label: "Free".into(),
        efforts: vec![],
        usual: None,
        is: None,
    });
    let agents = [Arc::new(it)];
    let _run = run(at, &agents);
    let mut w = Window::open(&at.join("data"));
    for _ in 0..2 {
        assert_eq!(checked(&mut w, "opencode").await.0, Is::Good);
        let all = list(&mut w).await;
        assert_eq!(all[0].signed_in, None);
        assert_eq!(all[0].models[0].id, "opencode/free");
        assert!(all[0].works_without_sign_in);
        assert_eq!(agents[0].counts().1, 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_nobody_added_is_never_started_and_the_person_can_add_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut it = Counted::new(at, "opencode", false, Some(true), Some(true));
    it.added = false;
    let agents = [Arc::new(it)];
    let first = run(at, &agents);
    nobody_presses(at, &agents).await;
    let mut w = Window::open(&at.join("data"));
    assert_eq!(list(&mut w).await[0].is(), Is::Unused, "the list knows it without a start");
    let (is, words) = checked(&mut w, "opencode").await;
    assert_eq!(is, Is::Unused);
    assert_eq!(words, "Its program is on this computer. Nova does not start it before you add it.");
    assert_eq!(agents[0].counts(), (0, 0, 0));
    w.ok(Act::Program { agent: "opencode".into(), file: None }).await;
    assert_eq!(checked(&mut w, "opencode").await.0, Is::Good);
    let starts = agents[0].counts().0;
    assert!(starts > 0);
    drop((w, first));
    let _run = run(at, &agents);
    let mut w = Window::open(&at.join("data"));
    assert_eq!(list(&mut w).await[0].signed_in, Some(true));
    assert!(agents[0].counts().0 > starts, "the next engine has forgotten that it was added");
}

/// Its words stay, it says plainly that it does not run any more, and another agent goes on.
#[tokio::test]
async fn an_old_session_with_an_agent_that_nova_runs_no_longer_goes_on_with_another() {
    let folder = tempfile::tempdir().unwrap();
    let ((old, mut of_old), (a, mut of_a)) = (Puppet::new("gemini", Duration::ZERO), Puppet::new("a", Duration::ZERO));
    let host = Here::start(folder.path(), &[&old, &a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("gemini")).await;
    w.say(thing, "first").await;
    of_old.next().await.answer("from before").await;
    w.ended(thing, 1).await;
    drop((w, host));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("the old words", |w| w.words(thing).contains(&"from before")).await;
    let Outcome::No(no) = w.act(say(thing, "and now?").1).await else { panic!("it was taken") };
    assert_eq!(no.words, "Nova does not run Gemini CLI any more. Choose another agent.");
    w.ok(Act::Pick { id: thing, pick: pick_of("a") }).await;
    w.say(thing, "and now?").await;
    of_a.next().await.answer("here").await;
    w.until("the other one", |w| w.words(thing).contains(&"here")).await;
}

/// Each talk names the models of its own folder, and the last one is what the engine knows. It says of which project, and
/// nothing at all where they were heard in none. Each sign-in has its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_list_from_a_talk_says_of_which_project_it_is_and_never_that_of_another_sign_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut it = Counted::new(at, "devin", false, Some(true), Some(true));
    it.names = true;
    let _run = run(at, &[Arc::new(it)]);
    let mut w = Window::open(&at.join("data"));
    let mut spaces = vec![];
    for name in ["one", "two"] {
        let (id, at) = (WorkspaceId::new(), at.join(name));
        fs::create_dir_all(&at).unwrap();
        w.ok(Act::MakeWorkspace { id, name: name.into(), folder: Some(at.display().to_string()) }).await;
        spaces.push(id);
    }
    let first = list(&mut w).await.remove(0);
    assert_eq!((&*first.models[0].id, first.listed), ("nowhere", Listed::Unknown));
    let uses = |id: &str| Act::Account(DoAccount::Use { agent: "devin".into(), account: id.into() });
    for account in ["", "2"] {
        if account == "2" {
            w.ok(Act::Account(DoAccount::New { agent: "devin".into(), account: "2".into() })).await;
            w.ok(uses("2")).await;
            assert_eq!(list(&mut w).await[0].listed, Listed::Unknown, "that was the other one");
        }
        for (space, name) in spaces.iter().zip(["one", "two"]) {
            let thing = ThingId::new();
            let kind = Kind::Thread { pick: Some(pick_of("devin")) };
            w.ok(Act::Make { id: thing, workspace: *space, kind, name: None }).await;
            w.look_at(thing).await;
            w.say(thing, "hi").await;
            let mut last = None;
            for _ in 0..100 {
                let it = list(&mut w).await.remove(0);
                let is = (it.models[0].id.clone(), it.listed);
                if last.insert(is.clone()) == &(name.to_owned(), Listed::In(*space)) {
                    break;
                }
                sleep(Duration::from_millis(50)).await;
            }
            assert_eq!(last, Some((name.to_owned(), Listed::In(*space))), "account {account:?}");
        }
    }
    // The first one is in use again: what its own last talk named, and nothing of the second.
    w.ok(uses("")).await;
    assert_eq!(list(&mut w).await[0].listed, Listed::In(spaces[1]));
}

fn catalog(ids: &[&str]) -> AgentInfo {
    let models = ids
        .iter()
        .map(|id| ModelInfo { id: (*id).into(), label: (*id).into(), efforts: vec![], usual: None, is: None })
        .collect();
    AgentInfo {
        name: "opencode".into(),
        label: "OpenCode".into(),
        version: Some("2.7.0".into()),
        works_without_sign_in: true,
        models,
        ..Default::default()
    }
}

async fn opened_after_sign_in(resumed: bool) {
    use nova_agents::Event;
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("opencode", Duration::ZERO);
    let info = catalog(&["opencode/free"]);
    *agent.info.lock().unwrap() = Some(info.clone());
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    assert_eq!(list(&mut w).await[0].is(), Is::Good);
    let thing = w.thread_with(pick_of("opencode")).await;
    w.say(thing, "first").await;
    let mut before = programs.next().await;
    let key = before.begin().await;
    // A look during the refusal still finds the program signed out. The person signs in only after it closes.
    *agent.info.lock().unwrap() =
        Some(AgentInfo { signed_in: Some(false), works_without_sign_in: false, ..catalog(&[]) });
    before.tell(Event::Who { signed_in: Some(false), models: vec![], selected: None }).await;
    before.end(key, Why::Failed("Sign in first".into())).await;
    w.ended(thing, 1).await;
    before.leaves().await;
    // A failed turn starts a separate check for the Inbox. It must see the refusal too.
    w.until("the sign-in card", |w| w.decisions.iter().any(|it| it.title == "OpenCode is not signed in")).await;
    assert_eq!(list(&mut w).await[0].signed_in, Some(false));
    *agent.info.lock().unwrap() = Some(info.clone());
    assert_eq!(list(&mut w).await[0].signed_in, Some(false), "no successful talk yet");
    w.say(thing, "after signing in outside Nova").await;
    let mut after = programs.next().await;
    let model = info.models[0].id.clone();
    after
        .tell(if resumed {
            Event::Efforts { model, efforts: vec![] }
        } else {
            Event::Who { signed_in: None, models: info.models, selected: Some(model) }
        })
        .await;
    after.answer("open").await;
    w.ended(thing, 2).await;
    assert!(w.words(thing).contains(&"open"));
    assert_eq!(w.renewals.iter().filter(|it| it.agent == "opencode" && it.check_sign_in).count(), 1);
    let seen = &list(&mut w).await[0];
    assert_eq!(seen.signed_in, None, "a talk can open without confirming who signed in");
    assert_eq!(seen.is(), Is::Good);
    assert_eq!(seen.models[0].id, "opencode/free");
}

#[tokio::test]
async fn a_new_opencode_talk_lifts_the_previous_sign_in_refusal() {
    opened_after_sign_in(false).await;
}

#[tokio::test]
async fn a_resumed_opencode_talk_lifts_the_previous_sign_in_refusal_even_with_no_new_efforts() {
    opened_after_sign_in(true).await;
}

#[tokio::test]
async fn an_open_opencode_talk_cannot_restore_a_provider_removed_by_a_newer_look() {
    use nova_agents::Event;
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("opencode", Duration::ZERO);
    let earlier = catalog(&["old", "other", "gone"]);
    *agent.info.lock().unwrap() = Some(earlier.clone());
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    assert_eq!(list(&mut w).await[0].models, earlier.models);
    let thing = w.thread_with(pick_of("opencode")).await;
    w.say(thing, "begin").await;
    let mut p = programs.next().await;
    p.tell(Event::Who { signed_in: None, models: earlier.models.clone(), selected: Some("old".into()) }).await;
    p.answer("here").await;
    w.ended(thing, 1).await;
    let later = catalog(&["fresh", "other", "old"]);
    *agent.info.lock().unwrap() = Some(later.clone());
    assert_eq!(list(&mut w).await[0].models, later.models);
    let mut stale = earlier.models;
    stale[1].efforts = vec!["high".into()];
    let before = w.renewals.len();
    p.tell(Event::Who { signed_in: None, models: stale, selected: Some("other".into()) }).await;
    w.until("the effort from the old talk", |w| w.renewals.len() > before).await;
    let mut expected = later.models;
    expected[1].efforts = vec!["high".into()];
    assert_eq!(w.renewals.last().unwrap().models, expected);
}

#[tokio::test]
async fn an_old_opencode_talk_still_cannot_restore_a_provider_after_a_refusal_is_lifted() {
    use nova_agents::Event;
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("opencode", Duration::ZERO);
    let earlier = catalog(&["old", "other", "gone"]);
    *agent.info.lock().unwrap() = Some(earlier.clone());
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    assert_eq!(list(&mut w).await[0].models, earlier.models);
    let first = w.thread_with(pick_of("opencode")).await;
    w.say(first, "begin").await;
    let mut old = programs.next().await;
    old.answer("here").await;
    w.ended(first, 1).await;

    let later = catalog(&["fresh", "other", "old"]);
    *agent.info.lock().unwrap() = Some(later.clone());
    assert_eq!(list(&mut w).await[0].models, later.models);
    let second = w.thread_with(pick_of("opencode")).await;
    w.say(second, "before").await;
    let mut refused = programs.next().await;
    let key = refused.begin().await;
    refused.tell(Event::Who { signed_in: Some(false), models: vec![], selected: None }).await;
    refused.end(key, Why::Done).await;
    w.ended(second, 1).await;
    refused.leaves().await;
    assert_eq!(list(&mut w).await[0].signed_in, Some(false));
    w.say(second, "resume").await;
    let mut resumed = programs.next().await;
    assert!(resumed.resume.is_some());
    resumed.tell(Event::Efforts { model: "fresh".into(), efforts: vec![] }).await;
    resumed.answer("back").await;
    w.ended(second, 2).await;
    // No explicit look here. A resumed talk knows the selected effort alone.
    let mut stale = earlier.models;
    stale[1].efforts = vec!["high".into()];
    stale[1].usual = Some("high".into());
    old.tell(Event::Who { signed_in: None, models: stale, selected: Some("other".into()) }).await;
    w.until("efforts from the first talk", |w| {
        w.renewals.iter().any(|r| r.models.iter().any(|m| m.id == "other" && m.efforts == ["high"]))
    })
    .await;
    let mut expected = later.models;
    expected[1].efforts = vec!["high".into()];
    expected[1].usual = Some("high".into());
    assert_eq!(w.renewals.last().unwrap().models, expected);
}

#[tokio::test]
async fn a_slow_opencode_look_does_not_date_a_newer_talk_from_its_finish() {
    use nova_agents::Event;
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("opencode", Duration::ZERO);
    *agent.info.lock().unwrap() = Some(catalog(&["first"]));
    let _host = Here::start(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("opencode")).await;
    assert_eq!(list(&mut w).await[0].models, catalog(&["first"]).models);
    tokio::time::timeout(LONG_ENOUGH, agent.looking.notified()).await.expect("initial look");
    let before = w.got.len();
    let hold = agent.answer.lock().await;
    w.send(Up::Get { id: 1, get: Get::Agents });
    tokio::time::timeout(LONG_ENOUGH, agent.looking.notified()).await.expect("the look began");
    w.say(thing, "open after the look began").await;
    let mut p = programs.next().await;
    drop(hold);
    w.until("the earlier list", |w| {
        w.got[before..].iter().any(|it| matches!(it, Got::Agents(all) if all.iter().any(|it| !it.models.is_empty())))
    })
    .await;
    let mut latest = catalog(&["first", "recent"]).models;
    latest[0].efforts = vec!["high".into()];
    p.tell(Event::Who { signed_in: None, models: latest.clone(), selected: Some("first".into()) }).await;
    p.answer("The new one").await;
    w.ended(thing, 1).await;
    assert_eq!(w.renewals.last().expect("learned a model").models, latest);
}
