//! A server that says that it keeps nothing for one session runs once for all of a project. Any other runs for each alone.
use super::*;
use serde_json::Value;

/// So many sessions in one project, and a shop that they all may use.
struct House {
    folder: tempfile::TempDir,
    host: Engine,
    w: Window,
    shop: Shop,
    id: ServerId,
    all: Vec<ThingId>,
}

impl House {
    async fn new(behaves: &str, many: usize, starts: impl Fn(&Path) -> Engine) -> Self {
        let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
        let host = starts(folder.path());
        let mut w = Window::open(folder.path());
        shop.behave(behaves);
        let id = added(&mut w, folder.path(), &shop.config("shop")).await;
        shop.none_runs(Duration::from_secs(10)).await;
        let workspace = w.workspace().await;
        let mut all = vec![];
        for _ in 0..many {
            all.push(within(&mut w, workspace).await);
        }
        Self { folder, host, w, shop, id, all }
    }

    /// For a session. A try has a folder of its own.
    fn starts(&self) -> usize {
        self.shop.log().iter().filter(|line| line.starts_with("start in ") && !line.ends_with("work")).count()
    }

    /// The same one, added once more with other settings. Until it was tried with them.
    async fn anew(&mut self, config: &str) {
        let at = self.folder.path().to_owned();
        assert_eq!(added(&mut self.w, &at, config).await, self.id);
        works(&mut self.w, self.id).await;
    }

    /// The keys of a test end with its engine.
    async fn without_a_key(&mut self) {
        let mut plain: Value = serde_json::from_str(&self.shop.config("shop")).unwrap();
        plain["mcpServers"]["shop"].as_object_mut().unwrap().remove("env");
        self.anew(&plain.to_string()).await;
        self.shop.none_runs(Duration::from_secs(5)).await;
    }

    async fn asks(&mut self, who: usize, text: &str) -> String {
        answer(&mut self.w, self.all[who], text).await
    }

    /// It is asked, and nobody waits here for what comes of it.
    async fn begins(&mut self, who: usize, text: &str) {
        self.w.say(self.all[who], text).await;
    }

    async fn heard(&mut self, who: usize) -> String {
        self.w.ended(self.all[who], 1).await;
        self.w.words(self.all[who]).last().unwrap().to_string()
    }
}

async fn within(w: &mut Window, workspace: WorkspaceId) -> ThingId {
    let id = ThingId::new();
    w.ok(Act::Make { id, workspace, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None }).await;
    w.look_at(id).await;
    id
}

fn find(what: &str) -> String {
    format!("use shop find {{\"what\": \"{what}\"}}")
}

fn buy(what: &str) -> String {
    format!("use shop buy {{\"what\": \"{what}\"}}")
}

#[tokio::test]
async fn two_sessions_of_a_project_use_one_server_and_each_has_its_own_answer() {
    let mut h = House::new("modern", 2, Engine::start).await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    assert_eq!(h.asks(1, &find("milk")).await, "find: milk");
    assert_eq!(h.asks(0, "use shop key {}").await, "The key is right");
    assert_eq!((h.starts(), h.shop.running()), (1, 1));
}

/// Nothing says whether it keeps a basket. So it is taken as if it did.
#[tokio::test]
async fn one_that_speaks_an_older_version_runs_for_each_session_alone() {
    let mut h = House::new("basket", 2, Engine::start).await;
    for (who, what) in [(0, "tea"), (1, "milk")] {
        assert_eq!(h.asks(who, &format!("use shop put {{\"what\": \"{what}\"}}")).await, "Done");
    }
    assert_eq!(h.asks(0, "use shop last {}").await, "Basket: tea");
    assert_eq!(h.asks(1, "use shop last {}").await, "Basket: milk");
    assert_eq!((h.starts(), h.shop.running()), (2, 2));
}

/// Some end when their first word is not hello. That costs a second start, and only the first time.
#[tokio::test]
async fn an_old_one_that_takes_no_other_word_first_is_started_twice_only_once() {
    let mut h = House::new("strict", 1, Engine::start).await;
    let tried = h.shop.times("start in ");
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    assert_eq!((tried, h.starts()), (2, 1));
    h.w.ok(Act::Server(DoServer::Try { id: h.id })).await;
    works(&mut h.w, h.id).await;
    assert_eq!(h.shop.times("start in "), tried + 2);
}

/// A new version can know the hello no more. Then the next try finds the new way, and not only the next start of Nova.
#[tokio::test]
async fn one_that_was_old_and_is_new_works_with_the_next_press() {
    let mut h = House::new("", 1, Engine::start).await;
    h.shop.behave("modern");
    h.w.ok(Act::Server(DoServer::Try { id: h.id })).await;
    fails(&mut h.w, h.id, "Unsupported protocol version").await;
    h.w.ok(Act::Server(DoServer::Try { id: h.id })).await;
    works(&mut h.w, h.id).await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
}

/// The other way round: an older version was put back, and it ends at a word that it does not know. The session that asks next
/// has its answer, and not only the one after the next start of Nova.
#[tokio::test]
async fn one_that_was_new_and_is_old_again_answers_the_next_call() {
    let mut h = House::new("modern", 1, Engine::start).await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    h.w.ok(Act::Server(DoServer::Switch { id: h.id, on: false })).await;
    h.shop.none_runs(Duration::from_secs(5)).await;
    h.shop.behave("strict");
    h.w.ok(Act::Server(DoServer::Switch { id: h.id, on: true })).await;
    works(&mut h.w, h.id).await;
    let thing = h.all[0];
    h.w.say(thing, &find("milk")).await;
    h.w.ended(thing, 2).await;
    assert_eq!(h.w.words(thing).last(), Some(&"find: milk"));
}

/// The newest version keeps nothing between two calls, and a browser stands open all the same: two sessions would click in
/// one page. After a start of the engine it is asked in the way that it knows, too.
#[tokio::test]
async fn a_browser_is_never_shared_whatever_version_it_speaks() {
    let mut h = House::new("modern", 2, Engine::start).await;
    h.without_a_key().await;
    let tool = |name: &str| json!({"name": name, "description": "", "inputSchema": {"type": "object"}});
    fs::write(h.shop.at.path().join("tools.json"), json!([tool("browser_navigate")]).to_string()).unwrap();
    h.w.ok(Act::Server(DoServer::Try { id: h.id })).await;
    works(&mut h.w, h.id).await;
    for (starts, engine) in [(2, "the first"), (4, "the next")] {
        for who in 0..2 {
            let turns = h.w.ends(h.all[who]).len() + 1;
            h.w.say(h.all[who], &find("tea")).await;
            h.w.ended(h.all[who], turns).await;
            assert_eq!(h.w.words(h.all[who]).last(), Some(&"find: tea"), "{engine}");
        }
        assert_eq!((h.starts(), h.shop.running()), (starts, 2), "{engine}");
        h.host.kill_and_start();
        h.shop.none_runs(Duration::from_secs(5)).await;
    }
}

/// Each needs its own, so nobody waits until that of another one has said so.
#[tokio::test]
async fn five_that_need_one_each_start_them_at_the_same_moment() {
    let mut h = House::new("", 10, Engine::start).await;
    h.without_a_key().await;
    // Also as the first thing that a new engine does.
    for five in [0..5, 5..10] {
        h.shop.behave("hang-start");
        for who in five.clone() {
            h.begins(who, &find("tea")).await;
        }
        let shop = &h.shop;
        h.w.until("five that begin", |_| shop.running() == 5).await;
        h.shop.behave("");
        for who in five {
            assert_eq!(h.heard(who).await, "find: tea");
        }
        h.host.kill_and_start();
        h.shop.none_runs(Duration::from_secs(5)).await;
    }
}

#[tokio::test]
async fn another_project_has_another_one_and_a_switch_there_ends_only_that() {
    let mut h = House::new("modern", 1, Engine::start).await;
    let workspace = h.w.workspace().await;
    let other = within(&mut h.w, workspace).await;
    h.all.push(other);
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    assert_eq!(h.asks(1, &find("milk")).await, "find: milk");
    assert_eq!((h.starts(), h.shop.running()), (2, 2), "each in the folder of its project");
    h.w.ok(Act::Server(DoServer::SwitchIn { id: h.id, workspace, on: false })).await;
    let shop = &h.shop;
    h.w.until("that of the other project ends", |_| shop.running() == 1).await;
    assert!(h.asks(1, &find("rice")).await.starts_with("No: "));
    assert_eq!(h.asks(0, &find("bread")).await, "find: bread");
    assert_eq!(h.starts(), 2);
    h.w.ok(Act::Server(DoServer::Switch { id: h.id, on: false })).await;
    h.shop.none_runs(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn who_stops_in_the_middle_of_a_call_ends_only_that_one() {
    let mut h = House::new("modern\nhang-buy\nslow-find", 2, Engine::start).await;
    h.begins(0, &buy("tea")).await;
    let shop = &h.shop;
    h.w.until("the first call came", |_| shop.times("call buy") == 1).await;
    h.begins(1, &find("milk")).await;
    let shop = &h.shop;
    h.w.until("the second call came", |_| shop.times("call find") == 1).await;
    h.w.ok(Act::Stop { thing: h.all[0] }).await;
    assert_eq!(h.heard(1).await, "find: milk");
    let shop = &h.shop;
    h.w.until("the server heard that nobody waits", |_| shop.times("notifications/cancelled") == 1).await;
    assert_eq!((h.starts(), h.shop.running()), (1, 1));
}

#[tokio::test]
async fn one_that_dies_in_a_call_is_told_to_all_who_wait_and_the_next_call_starts_one() {
    let mut h = House::new("modern\nhang-find", 2, Engine::start).await;
    h.begins(0, &find("tea")).await;
    let shop = &h.shop;
    h.w.until("the first call came", |_| shop.times("call find") == 1).await;
    h.shop.behave("modern\nhang-find\ndie-buy");
    let words = h.asks(1, &buy("milk")).await;
    assert!(words.contains("look before you try again"), "{words}");
    let words = h.heard(0).await;
    assert!(words.starts_with("No: ") && words.to_lowercase().contains("before you try again"), "{words}");
    h.shop.behave("modern");
    assert!(!h.w.busy(h.all[0]));
    assert_eq!(h.asks(0, &find("rice")).await, "find: rice");
    assert_eq!(h.asks(1, &find("bread")).await, "find: bread");
    assert_eq!((h.shop.times("call buy"), h.shop.times("call find")), (1, 3), "nothing is done again by itself");
    assert_eq!((h.starts(), h.shop.running()), (2, 1));
}

/// It is silent for one and works for another. Who still waits goes on, and who comes next has one that answers.
#[tokio::test]
async fn one_that_never_answers_costs_only_who_waits_for_that() {
    let mut h = House::new("modern\nhang-buy\nslow-find", 3, Engine::quick).await;
    h.begins(0, &buy("tea")).await;
    let shop = &h.shop;
    h.w.until("the first call came", |_| shop.times("call buy") == 1).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    h.begins(1, &find("milk")).await;
    let words = h.heard(0).await;
    assert!(words.contains("It said nothing for 2 seconds."), "{words}");
    assert_eq!(h.heard(1).await, "find: milk");
    h.shop.behave("modern");
    assert_eq!(h.asks(2, &buy("rice")).await, "buy: rice");
    let shop = &h.shop;
    h.w.until("the silent one is gone", |_| shop.running() == 1).await;
}

#[tokio::test]
async fn twenty_that_ask_at_the_same_moment_start_one() {
    let mut h = House::new("modern", 20, Engine::start).await;
    for who in 0..20 {
        h.begins(who, &find(&format!("tea {who}"))).await;
    }
    for who in 0..20 {
        assert_eq!(h.heard(who).await, format!("find: tea {who}"));
    }
    assert_eq!((h.starts(), h.shop.running()), (1, 1));
}

/// Who waited for one that did not start hears that with the first, and does not wait as long again for a try of their own.
#[tokio::test]
async fn one_that_does_not_start_is_waited_for_once() {
    let mut h = House::new("modern", 5, Engine::quick).await;
    h.shop.behave("modern\nhang-start");
    let words = h.asks(0, &find("tea")).await;
    assert!(words.contains("did not answer within 2 seconds"), "{words}");
    fails(&mut h.w, h.id, "did not answer within 2 seconds").await;
    for who in 1..5 {
        h.begins(who, &find("milk")).await;
    }
    for who in 1..5 {
        let words = h.heard(who).await;
        assert!(words.contains("did not answer within 2 seconds"), "{words}");
    }
    assert_eq!(h.starts(), 2);
}

#[tokio::test]
async fn with_another_key_another_one_answers_the_next_call() {
    let mut h = House::new("modern", 2, Engine::start).await;
    assert_eq!(h.asks(0, "use shop key {}").await, "The key is right");
    let wrong = h.shop.config("shop").replace(SECRET, "nothing");
    h.anew(&wrong).await;
    assert_eq!(h.asks(0, "use shop key {}").await, "No: The key is wrong");
    assert_eq!(h.asks(1, "use shop key {}").await, "No: The key is wrong");
    let shop = &h.shop;
    h.w.until("the old one is gone", |_| shop.running() == 1).await;
}

/// The quick engine keeps an agent for five seconds, and a server for half of that.
#[tokio::test]
async fn it_stops_when_nobody_asks_it_for_a_while_and_the_next_call_waits_for_a_new_one() {
    let mut h = House::new("modern", 2, Engine::quick).await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    // This one is at work all the time, only not there.
    let works = "run make\nsleep 6000\nran make";
    h.begins(1, &format!("{}\n{works}\n{}", find("milk"), find("rice"))).await;
    h.shop.none_runs(Duration::from_secs(5)).await;
    assert!(h.w.busy(h.all[1]), "its agent is still at work");
    assert_eq!(h.heard(1).await, "find: rice");
    assert_eq!(h.starts(), 2);
}

/// Longer than it may be without a call.
#[tokio::test]
async fn a_long_call_is_a_use() {
    let mut h = House::new("modern\nslow-buy", 2, Engine::quick).await;
    assert_eq!(h.asks(0, &buy("tea")).await, "buy: tea");
    assert_eq!(h.asks(1, &find("milk")).await, "find: milk");
    assert_eq!(h.starts(), 1);
}

#[tokio::test]
async fn it_ends_with_the_last_session_that_used_it() {
    let mut h = House::new("modern", 2, Engine::start).await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    assert_eq!(h.asks(1, &find("milk")).await, "find: milk");
    h.w.ok(Act::Delete { id: h.all[0] }).await;
    assert_eq!(h.asks(1, &find("rice")).await, "find: rice");
    assert_eq!((h.starts(), h.shop.running()), (1, 1));
    h.w.ok(Act::Delete { id: h.all[1] }).await;
    h.shop.none_runs(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn an_engine_that_is_killed_leaves_none_and_the_next_one_starts_its_own() {
    let mut h = House::new("modern", 2, Engine::start).await;
    h.without_a_key().await;
    assert_eq!(h.asks(0, &find("tea")).await, "find: tea");
    h.host.kill();
    h.shop.none_runs(Duration::from_secs(5)).await;
    h.host.start_again();
    let one = h.w.thing(h.all[1]).workspace;
    let new = within(&mut h.w, one).await;
    h.all.push(new);
    assert_eq!(h.asks(2, &find("milk")).await, "find: milk");
    let (starts, running) = (h.starts(), h.shop.running());
    assert_eq!((starts, running), (2, 1), "TRACE the log: {:#?}", h.shop.log());
}

/// One may only read, the other may buy, and one server works for both.
#[tokio::test]
async fn each_keeps_its_own_rights() {
    let mut h = House::new("modern", 1, Engine::start).await;
    assert_eq!(h.asks(0, &buy("tea")).await, "buy: tea");
    let workspace = h.w.thing(h.all[0]).workspace;
    let id = RoutineId::new();
    let text = format!("Every day at 8 {}\n{}", find("milk"), buy("milk"));
    let project = Some(workspace);
    h.w.ok(Act::Routine(routines::DoRoutine::Put { id, text, project, name: None })).await;
    h.w.ok(Act::Routine(routines::DoRoutine::Now { id })).await;
    h.w.until("a run", |w| w.things.values().any(|it| it.routine == Some(id))).await;
    let run = h.w.things.values().find(|it| it.routine == Some(id)).unwrap().id;
    h.w.look_at(run).await;
    h.w.ended(run, 1).await;
    let told = told(h.folder.path()).join("\n");
    assert!(told.contains("tool find find: milk"), "{told}");
    assert_eq!(h.shop.times("call buy"), 1);
    assert_eq!((h.starts(), h.shop.running()), (1, 1));
}

/// Whoever holds it, a private value stands in no answer.
#[tokio::test]
async fn both_kinds_are_asked_at_once_and_say_which_they_are() {
    use nova_mcp::client::Client;
    use nova_model::servers::{Patience, Ready};
    for (behaves, alone) in [("modern", false), ("", true), ("strict", true)] {
        let shop = Shop::new();
        shop.behave(behaves);
        let folder = shop.at.path().display().to_string();
        let ready = Ready {
            name: "shop".into(),
            reach: Reach::Program { command: NOVA.into(), args: vec!["pretend-server".into(), folder.clone()] },
            with: vec![("TOKEN".into(), SECRET.into())],
            secrets: vec!["green".into()],
            folder,
            access: None,
            reads: false,
            tools: vec![],
            patience: Patience { start: 5000, silent: 5000 },
        };
        let client = Client::open(&ready).await.unwrap();
        assert_eq!(client.alone(), alone, "{behaves}");
        assert_eq!(client.tools.len(), 3);
        let said: Value = client.call("find", &json!({"what": "green tea"})).await.unwrap();
        assert_eq!(said["content"][0]["text"], "find: ... tea");
    }
}

/// It is the person's own, so it is the same for every session that may read it.
#[tokio::test]
async fn the_persons_own_mailbox_is_open_once_for_all_who_may_read_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let letter = "From: The printer <p@example.com>\nSubject: Paper\n\nIs 300 g right?\n";
    let post = PostOffice::open("abcd", &[letter]).unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else { return };
    let with = |password: &str| json!({"command": command, "args": args, "env": {"PASSWORD": password}}).to_string();
    let logins = || post.heard().iter().filter(|line| line.contains("LOGIN")).count();
    let id = added(&mut w, at, &with("abcd")).await;
    w.ok(Act::Server(DoServer::Agents { id, on: true })).await;
    works(&mut w, id).await;
    let before = logins();
    let workspace = w.workspace().await;
    for _ in 0..3 {
        let one = within(&mut w, workspace).await;
        assert!(answer(&mut w, one, "use mail list_unread_mail {}").await.contains("Is 300 g right?"));
    }
    assert_eq!(logins() - before, 1);
}

/// Who says a wrong password again and again is shut out in the end. So to ask in both ways costs no second one.
#[tokio::test]
async fn a_wrong_password_is_said_once_for_each_try() {
    use nova_mcp::client::Client;
    use nova_model::servers::{MAIL_ADDRESS, Patience, Ready};
    let post = PostOffice::open("abcd", &[]).unwrap();
    let ready = Ready {
        name: "mail".into(),
        reach: Reach::Program {
            command: NOVA.into(),
            args: ["mcp", "mailbox", &post.imap, &post.smtp].map(Into::into).into(),
        },
        with: vec![("PASSWORD".into(), "wrong".into()), (MAIL_ADDRESS.into(), "me@example.com".into())],
        secrets: vec![],
        folder: std::env::temp_dir().display().to_string(),
        access: None,
        reads: false,
        tools: vec![],
        patience: Patience { start: 5000, silent: 5000 },
    };
    let why = Client::open(&ready).await.err().unwrap();
    assert!(why.contains("password"), "{why}");
    assert_eq!(post.heard().iter().filter(|line| line.contains("LOGIN")).count(), 1, "{:?}", post.heard());
}
