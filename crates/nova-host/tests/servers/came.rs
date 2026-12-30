//! What came in at the services: by fixed calls that read, once each, and nobody waits for one that is away.
use super::*;
use serde_json::Value;

pub(super) fn tool(name: &str, args: &[(&str, &str)], must: &[&str], reads: bool) -> Value {
    let all: serde_json::Map<String, Value> =
        args.iter().map(|(name, kind)| ((*name).to_owned(), json!({"type": kind}))).collect();
    json!({"name": name, "description": name, "annotations": {"readOnlyHint": reads},
        "inputSchema": {"type": "object", "properties": all, "required": must}})
}

pub(super) fn ago(minutes: i64) -> String {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let at = chrono::DateTime::from_timestamp_millis(at - minutes * 60_000).unwrap();
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(super) fn issue(n: usize, minutes: i64) -> Value {
    json!({"id": format!("PAY-{n}"), "title": format!("Never charge twice {n}"), "url": format!("https://linear.app/acme/issue/PAY-{n}/never"),
        "createdAt": ago(minutes), "updatedAt": ago(minutes), "status": "Todo", "statusType": "unstarted",
        "createdBy": "Ada", "assignee": "Me", "team": "Payments"})
}

pub(super) fn linear_tools() -> Value {
    json!([
        tool("list_issues", &[("assignee", "string"), ("limit", "number"), ("orderBy", "string")], &[], true),
        tool("list_comments", &[("issueId", "string"), ("limit", "number")], &["issueId"], true),
        tool("create_comment", &[("issueId", "string"), ("body", "string")], &["issueId", "body"], false),
    ])
}

/// A made-up service at an address of its own, under this name.
pub(super) struct Service {
    pub(super) shop: Shop,
    at: Address,
    name: &'static str,
}

impl Service {
    pub(super) async fn new(name: &'static str, tools: Value, answers: &Value) -> Self {
        let shop = Shop::new();
        shop.behave("only-listed");
        fs::write(shop.at.path().join("tools.json"), tools.to_string()).unwrap();
        let it = Self { at: Address::new(&shop).await, shop, name };
        it.says(answers);
        it
    }

    pub(super) async fn linear(issues: &[Value], comments: &Value) -> Self {
        Self::new("linear", linear_tools(), &json!({"list_issues": {"issues": issues}, "list_comments": comments}))
            .await
    }

    pub(super) fn says(&self, answers: &Value) {
        let new = self.shop.at.path().join("answers.new");
        fs::write(&new, answers.to_string()).unwrap();
        fs::rename(new, self.shop.at.path().join("answers.json")).unwrap();
    }

    /// Somebody sets this there.
    pub(super) fn sets(&self, id: &str, state: impl Into<Value>) {
        fs::write(self.shop.at.path().join("states.json"), json!({id: state.into()}).to_string()).unwrap();
    }

    /// What this tool was told, from the first time to the last.
    pub(super) fn told(&self, tool: &str) -> Vec<Value> {
        let of = |line: &String| Some(serde_json::from_str(line.strip_prefix(&format!("call {tool} "))?).unwrap());
        self.shop.log().iter().filter_map(of).collect()
    }

    pub(super) async fn add(&self, w: &mut Window, at: &Path) -> ServerId {
        let config = json!({"mcpServers": {self.name: {"url": self.at.1, "headers": {"Authorization": format!("Bearer {SECRET}")}}}});
        let id = add(at, &config.to_string()).await.unwrap()[0];
        works(w, id).await;
        id
    }

    pub(super) async fn looks(&self, w: &mut Window, tool: &str) {
        let before = self.shop.times(&format!("call {tool}"));
        w.until("two more looks", |_| self.shop.times(&format!("call {tool}")) > before + 2).await;
    }
}

pub(super) fn came<'a>(w: &'a Window, source: &str) -> Vec<&'a Decision> {
    let mut all: Vec<_> = w.decisions.iter().filter(|it| it.source == source && it.state == Decided::Open).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.made));
    all
}

#[tokio::test]
async fn what_is_given_to_me_and_said_to_me_comes_once_and_goes_when_it_is_done_there() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let said = json!([{"id": "c1", "body": "Can you look at this today?", "createdAt": ago(3), "author": {"name": "Ada"}},
        {"id": "c2", "body": "Yes", "createdAt": ago(2), "author": {"name": "Me"}}]);
    let old = 60 * 24 * 40;
    let linear = Service::linear(&[issue(12, 10), issue(3, old)], &said).await;
    let id = linear.add(&mut w, at).await;
    assert_eq!(w.servers[&id].mail, Some(true), "nobody has to switch it on");
    w.until("both", |w| came(w, "linear").len() == 2).await;
    let all: Vec<_> = came(&w, "linear").into_iter().map(|it| (&*it.from, &*it.title, &*it.why)).collect();
    assert_eq!(all[0], ("Ada", "Can you look at this today?", "On PAY-12 Never charge twice 12"));
    assert_eq!(all[1], ("Ada", "Never charge twice 12", "PAY-12, assigned to you"));
    let url = came(&w, "linear")[1].url.clone();
    assert_eq!(url.as_deref(), Some("https://linear.app/acme/issue/PAY-12/never"));

    // The Inbox has more than the cards: also the old issue, and what I said. Nobody was asked twice for that.
    for (n, words) in [(1, "today charge"), (2, "never charge")] {
        let look = brain::Look { words: words.into(), count: 9, ..brain::Look::default() };
        let had = w.got.len();
        w.send(Up::Get { id: 70 + n, get: Get::Inbox(brain::AskBrain::Now) });
        w.send(Up::Get { id: 80 + n, get: Get::Inbox(brain::AskBrain::Look(look)) });
        w.until("the inbox", |w| w.got.len() > had + 1).await;
        let found = w.got.iter().rev().find_map(|it| match it {
            Got::Inbox(brain::GotBrain::Stream(it)) => Some(it.talks.clone()),
            _ => None,
        });
        let found = found.unwrap();
        assert_eq!(found.len(), n as usize, "{found:?}");
        let one = found.iter().find(|it| it.title.starts_with("PAY-12")).unwrap();
        assert!(one.many == 3 && !one.waits && one.card.is_some(), "I answered, and it stands as a card: {one:?}");
    }

    // Done is done: after more looks, and after a restart. What was there long before one connected is no news.
    let first = came(&w, "linear")[1].id;
    w.ok(w.press(first, 0)).await;
    linear.looks(&mut w, "list_issues").await;
    host.kill_and_start();
    let mut w = Window::open(at);
    // The pretend key store forgets with its engine. The service is the same one.
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    let all: Vec<_> = came(&w, "linear").into_iter().map(|it| &*it.title).collect();
    assert_eq!(all, ["Can you look at this today?"]);

    // An old one that is given to me now is news, and one that is finished there needs nobody.
    linear.says(&json!({"list_issues": {"issues": [issue(12, 1), issue(3, old), issue(4, old)]}, "list_comments": []}));
    w.until("the new one", |w| came(w, "linear").iter().any(|it| it.title.ends_with(" 4"))).await;
    assert_eq!(came(&w, "linear").len(), 2, "what was said stands until I have seen it");
    linear.says(&json!({"list_issues": {"issues": [issue(12, 1), issue(3, old)]}, "list_comments": []}));
    w.until("it is over", |w| came(w, "linear").len() == 1).await;

    let tools: std::collections::BTreeSet<String> =
        linear.shop.log().iter().filter_map(|l| Some(l.strip_prefix("call ")?.split(' ').next()?.to_owned())).collect();
    assert_eq!(tools.into_iter().collect::<Vec<_>>(), ["list_comments", "list_issues"], "only what reads");
    assert!(told(at).is_empty(), "no agent and no model had anything to do with it");
}

/// Its card is there, so the search has it, also right after another one. It once waited up to two minutes for the next round.
#[tokio::test]
async fn what_has_a_card_is_found_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(1, 5)], &json!([])).await;
    linear.add(&mut w, at).await;
    for n in 1..=4 {
        let all: Vec<_> = (1..=n).map(|it| issue(it, 5)).collect();
        linear.says(&json!({"list_issues": {"issues": all}, "list_comments": []}));
        w.until("its card", |w| came(w, "linear").len() == n).await;
        let look = brain::Look { words: "never charge".into(), count: 9, ..brain::Look::default() };
        let had = w.got.len();
        w.send(Up::Get { id: 80 + n as u64, get: Get::Inbox(brain::AskBrain::Look(look)) });
        w.until("what is found", |w| w.got.len() > had).await;
        let Some(Got::Inbox(brain::GotBrain::Stream(it))) = w.got.last() else { panic!("{:?}", w.got.last()) };
        assert_eq!(it.talks.len(), n, "{:?}", it.talks);
    }
}

/// What `two` brings, and a third one.
const LETTERS: [&str; 3] = ["Is the paper 300 g or 350?", "Urgent", "Your invoice"];

async fn asks(w: &mut Window, ask: brain::AskBrain) -> Vec<String> {
    let had = w.got.len();
    w.send(Up::Get { id: 70, get: Get::Inbox(ask) });
    w.until("the inbox", |w| w.got.len() > had).await;
    let Some(Got::Inbox(brain::GotBrain::Stream(it))) = w.got.last() else { return vec![] };
    let one = |it: &brain::Talk| format!("{}{}", it.title, if it.waits { " waits" } else { "" });
    let mut all: Vec<_> = it.talks.iter().map(one).collect();
    all.sort();
    all
}

/// What stands there after one more look.
async fn looks(w: &mut Window, which: brain::Which) -> Vec<String> {
    asks(w, brain::AskBrain::Now).await;
    asks(w, brain::AskBrain::Look(brain::Look { which, count: 9, ..brain::Look::default() })).await
}

/// Each look wrote every letter again that a mail server had ever brought, also those that were done long ago.
#[tokio::test]
async fn a_look_writes_no_letter_again_that_is_done() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let host = Engine::start(at);
    let mut w = Window::open(at);
    let (mut all, whole) = (two(), |it: &Decision| !it.whole.is_empty());
    let [paper, urgent, invoice] = LETTERS;
    shop.letters(all.clone());
    add_with(at, &shop.mail(), true).await.unwrap();
    // The rest of a letter comes after its beginning.
    w.until("two mails", |w| mails(w).len() == 2 && mails(w).into_iter().all(whole)).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent]);
    w.ok(w.press(from(&w, "The printer").id, 0)).await;
    assert_eq!(looks(&mut w, brain::Which::Done).await, [paper]);

    let inbox = rusqlite::Connection::open(at.join("brain.db")).unwrap();
    let again = "CREATE TABLE written (title);
        CREATE TRIGGER again AFTER UPDATE ON talks BEGIN INSERT INTO written VALUES (NEW.title); END";
    inbox.execute_batch(again).unwrap();
    let written = || {
        let mut all = inbox.prepare("DELETE FROM written RETURNING title").unwrap();
        let mut all: Vec<String> = all.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        all.sort();
        all.dedup();
        all
    };
    looks(&mut w, brain::Which::Open).await;
    assert_eq!(written(), [urgent], "only what is not done");

    let new = json!({"id": "m3", "from": "The hosting <h@example.com>", "subject": invoice, "text": "Is it paid?"});
    all.as_array_mut().unwrap().push(new);
    shop.letters(all);
    w.until("a new one", |w| mails(w).len() == 2 && mails(w).into_iter().all(whole)).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [urgent, invoice]);
    // Its server is still connected. So what is taken away here is back with the next look, also what is done.
    asks(&mut w, brain::AskBrain::Feed { key: MAIL.into(), does: brain::DoFeed::On(false) }).await;
    assert_eq!(looks(&mut w, brain::Which::Done).await, [paper]);
    // The person wrote to them from another mailbox.
    inbox.execute("UPDATE people SET wrote = 1", []).unwrap();
    assert_eq!(looks(&mut w, brain::Which::Open).await, [urgent, "Your invoice waits"]);

    // A newer Nova may rate them otherwise.
    drop((w, host));
    written();
    let (_host, mut w) = (Engine::start(at), Window::open(at));
    looks(&mut w, brain::Which::Open).await;
    assert_eq!(written(), [paper, urgent, invoice], "all of them once more after a start");
}

/// A letter waits as long as its card stands open, whichever servers there are now.
#[tokio::test]
async fn letters_that_wait_still_wait_beside_a_mailbox() {
    let (folder, shop, other) = (tempfile::tempdir().unwrap(), Shop::new(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let [paper, urgent, invoice] = LETTERS;
    // It can only list them. So nobody can say which server they are from.
    let search = tool("search_emails", &[("query", "string")], &["query"], true);
    fs::write(shop.at.path().join("tools.json"), json!([search]).to_string()).unwrap();
    shop.behave("only-listed");
    shop.letters(two());
    add_with(at, &shop.mail(), true).await.unwrap();
    w.until("two mails", |w| mails(w).len() == 2).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent]);

    let post = PostOffice::open("abcd", &[]).unwrap();
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else { return };
    let text = json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
    add_with(at, &text, true).await.unwrap();
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent]);

    other.letters(json!([{"id": "m3", "from": "The hosting <h@example.com>", "subject": invoice}]));
    add_with(at, &other.mail(), true).await.unwrap();
    w.until("three mails", |w| mails(w).len() == 3).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent, invoice]);
    // Read elsewhere.
    shop.letters(json!([two()[0]]));
    w.until("two mails", |w| mails(w).len() == 2).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, invoice]);
}

/// It was updated, say, and offers no mail for a moment. Another one does, and never brought any.
#[tokio::test]
async fn letters_that_wait_still_wait_while_their_server_has_no_tools() {
    let (folder, shop, other) = (tempfile::tempdir().unwrap(), Shop::new(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let [paper, urgent, _] = LETTERS;
    added(&mut w, at, &other.mail()).await;
    shop.letters(two());
    let id = add_with(at, &shop.mail(), true).await.unwrap()[0];
    w.until("two mails", |w| mails(w).len() == 2).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent]);
    shop.behave("only-listed");
    w.ok(Act::Server(DoServer::Try { id })).await;
    w.until("their cards are gone", |w| mails(w).is_empty()).await;
    assert_eq!(looks(&mut w, brain::Which::Open).await, [paper, urgent]);
}

/// A minute without a network, and nothing came in from there any more until somebody pressed.
#[tokio::test]
async fn a_service_that_nobody_reached_for_a_while_is_read_again_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut linear = Service::linear(&[issue(1, 5)], &json!([])).await;
    linear.shop.behave("only-listed\nsame-port");
    let id = linear.add(&mut w, at).await;
    w.until("the first", |w| came(w, "linear").len() == 1).await;
    _ = linear.at.0.kill();
    _ = linear.at.0.wait();
    w.until("nobody reaches it", |w| matches!(w.servers[&id].works, Works::No(_))).await;
    linear.says(&json!({"list_issues": {"issues": [issue(1, 5), issue(2, 1)]}, "list_comments": []}));
    linear.at = Address::new(&linear.shop).await;
    w.until("the one that came meanwhile", |w| came(w, "linear").len() == 2).await;
}

/// The rounds are as seldom here as in the real one, and what is connected again is looked at at once.
#[tokio::test]
async fn an_agent_finds_what_has_a_card_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    fs::write(at.join("seldom"), "").unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(1, 5)], &json!([])).await;
    linear.add(&mut w, at).await;
    w.until("the first", |w| came(w, "linear").len() == 1).await;
    let may = brain::AskBrain::Feed { key: "linear".into(), does: brain::DoFeed::Agents(true) };
    for (id, ask) in [(70, brain::AskBrain::Now), (71, may), (72, brain::AskBrain::Now)] {
        let had = w.got.len();
        w.send(Up::Get { id, get: Get::Inbox(ask) });
        w.until("the inbox", |w| w.got.len() > had).await;
    }
    let thread = w.thread().await;
    for (n, tool) in [(2, "find"), (3, "inbox")] {
        let all: Vec<_> = (1..=n).map(|it| issue(it, 5)).collect();
        linear.says(&json!({"list_issues": {"issues": all}, "list_comments": []}));
        linear.add(&mut w, at).await;
        w.until("its card", |w| came(w, "linear").len() == n).await;
        let said = answer(&mut w, thread, &format!("tool {tool} {{\"words\": \"never charge\"}}")).await;
        assert!(said.contains(&format!("PAY-{n} ")), "{tool}: {said}");
    }
}

async fn a_failed_deployment() -> Service {
    let team = [("teamId", "string")];
    let tools = json!([
        tool("list_teams", &[], &[], true),
        tool("list_projects", &team, &["teamId"], true),
        tool(
            "list_deployments",
            &[("teamId", "string"), ("projectId", "string"), ("since", "number")],
            &["teamId", "projectId"],
            true
        )
    ]);
    let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let answers = json!({"list_teams": {"teams": [{"id": "team_1", "name": "Acme"}]}, "list_projects": {"projects": [{"id": "prj_1", "name": "shop"}]},
        "list_deployments": {"deployments": {"deployments": [{"uid": "dpl_1", "state": "ERROR", "created": made, "url": "shop-1.vercel.app",
            "meta": {"githubCommitOrg": "small", "githubCommitRepo": "shop", "githubCommitMessage": "Press Approve"}}]}}});
    Service::new("vercel", tools, &answers).await
}

/// What one source brought cannot be written. Those after it in the alphabet are there all the same, also for an agent, and
/// the one is there as soon as it can be written again.
#[tokio::test]
async fn a_source_that_cannot_be_written_holds_up_no_other() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let asks = async |w: &mut Window, ask: brain::AskBrain| -> Vec<String> {
        let had = w.got.len();
        w.send(Up::Get { id: 70, get: Get::Inbox(ask) });
        w.until("the inbox", |w| w.got.len() > had).await;
        let Some(Got::Inbox(brain::GotBrain::Stream(it))) = w.got.last() else { return vec![] };
        // The session of the agent is in there, too.
        let mut all: Vec<_> = it.talks.iter().map(|it| it.feed.clone()).filter(|it| it != "agents").collect();
        all.sort();
        all
    };
    let look = || brain::AskBrain::Look(brain::Look { count: 9, ..brain::Look::default() });
    // Its file is there with the first answer.
    assert!(asks(&mut w, look()).await.is_empty());
    let inbox = rusqlite::Connection::open(at.join("brain.db")).unwrap();
    inbox
        .execute_batch(
            "CREATE TRIGGER broken BEFORE INSERT ON entries WHEN NEW.feed = 'linear' BEGIN SELECT RAISE(ABORT, 'broken'); END",
        )
        .unwrap();
    let (linear, vercel) = (Service::linear(&[issue(1, 5)], &json!([])).await, a_failed_deployment().await);
    linear.add(&mut w, at).await;
    w.until("the first card", |w| came(w, "linear").len() == 1).await;
    vercel.add(&mut w, at).await;
    w.until("the second card", |w| came(w, "vercel").len() == 1).await;
    assert_eq!(asks(&mut w, look()).await, ["vercel"]);
    for key in ["linear", "vercel"] {
        asks(&mut w, brain::AskBrain::Feed { key: key.into(), does: brain::DoFeed::Agents(true) }).await;
    }
    let thread = w.thread().await;
    let said = answer(&mut w, thread, "tool inbox {}").await;
    assert!(said.contains("| vercel |") && !said.contains("| linear |"), "{said}");
    inbox.execute_batch("DROP TRIGGER broken").unwrap();
    assert_eq!(asks(&mut w, look()).await, ["linear", "vercel"]);
}

#[tokio::test]
async fn one_that_is_away_holds_nobody_up_and_what_stood_there_stands() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(1, 5)], &json!([])).await;
    linear.add(&mut w, at).await;
    w.until("the first", |w| came(w, "linear").len() == 1).await;
    drop(linear.at);
    let vercel = a_failed_deployment().await;
    vercel.add(&mut w, at).await;
    w.until("what failed", |w| came(w, "vercel").len() == 1).await;
    vercel.looks(&mut w, "list_deployments").await;
    let deployment = came(&w, "vercel")[0].clone();
    assert!(deployment.choices.iter().any(|way| way.label == "Let an agent look"), "{deployment:?}");
    let folder = at.join("code");
    fs::create_dir_all(folder.join(".git")).unwrap();
    fs::write(folder.join(".git/config"), "[remote \"origin\"]\n\turl = git@example.com:small/shop.git\n").unwrap();
    let id = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id, name: "Store".into(), folder: Some(folder.display().to_string()) }).await;
    let looks = |w: &Window| {
        came(w, "vercel")[0].choices.iter().position(|way| way.label == "Let an agent look" && way.does == Does::Back)
    };
    w.until("the repository fits", |w| looks(w).is_some()).await;
    w.ok(w.press(deployment.id, looks(&w).unwrap() as u32)).await;
    w.until("the log", |w| {
        w.things.values().any(|it| it.workspace == id)
            && told(at).iter().any(|s| s.contains("dpl_1") && s.contains("build log"))
    })
    .await;
    assert!(!told(at).join("\n").contains("Press Approve"));
    assert_eq!(came(&w, "linear").len(), 1, "nobody can say that it is over");
}

/// From one day to the next Linear called its tool otherwise and wanted to be told more. What was well before said for ever
/// that comments come, and a call without an answer said nothing at all.
#[tokio::test]
async fn a_load_that_fails_is_never_silent_and_nothing_older_hides_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(12, 10)], &json!([])).await;
    let id = linear.add(&mut w, at).await;
    w.until("both are well", |w| w.servers[&id].brings.len() == 2).await;
    linear.shop.behave("only-listed\nrefuses-calls");
    let went = |w: &Window| -> Vec<(String, Went)> {
        w.servers[&id].brings.iter().map(|it| (it.what.clone(), it.went.clone())).collect()
    };
    w.until("the service said no", |w| went(w) == [("issues".into(), Went::Refused)]).await;
    linear.shop.behave("only-listed");
    let tools = json!([tool("ListIssues", &[("view", "object"), ("limit", "integer")], &["view"], true)]);
    fs::write(linear.shop.at.path().join("tools.json"), tools.to_string()).unwrap();
    // Its tools are looked at again each time it is connected.
    for on in [false, true] {
        w.ok(Act::Server(DoServer::Switch { id, on })).await;
    }
    w.until("what it wants", |w| went(w) == [("issues".into(), Went::Wants(vec!["view".into()]))]).await;
}

/// The issues were read and thrown away with every look, as long as nobody could read what was said on them.
#[tokio::test]
async fn issues_come_also_while_their_comments_do_not_load_and_those_come_later() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let issues = json!({"issues": [issue(12, 10)]});
    let no = json!({"refuses": "Not today"});
    let linear = Service::new("linear", linear_tools(), &json!({"list_issues": issues, "list_comments": no})).await;
    let id = linear.add(&mut w, at).await;
    w.until("the issue", |w| came(w, "linear").iter().any(|it| it.title == "Never charge twice 12")).await;
    let went =
        |w: &Window, what: &str| w.servers[&id].brings.iter().find(|it| it.what == what).map(|it| it.went.clone());
    assert_eq!((went(&w, "issues"), went(&w, "comments")), (Some(Went::Well), Some(Went::Refused)));
    linear.looks(&mut w, "list_issues").await;
    let said =
        json!([{"id": "c1", "body": "Can you look at this today?", "createdAt": ago(8), "author": {"name": "Ada"}}]);
    linear.says(&json!({"list_issues": issues, "list_comments": said}));
    w.until("what was said meanwhile", |w| came(w, "linear").len() == 2).await;
    w.until("nothing is wrong any more", |w| went(w, "comments") == Some(Went::Well)).await;
}

/// The oldest one that nobody could read was the end of every look, so nothing came of those after it.
#[tokio::test]
async fn an_issue_whose_comments_do_not_load_holds_up_no_other() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let no = json!({"refuses": "Not today"});
    let says = |issues: [Value; 2], twelve: &Value, thirteen: &Value| json!({"list_issues": {"issues": issues}, "list_comments PAY-12": twelve, "list_comments PAY-13": thirteen});
    let all = || [issue(12, 10), issue(13, 5)];
    let linear = Service::new("linear", linear_tools(), &says(all(), &no, &json!([]))).await;
    linear.add(&mut w, at).await;
    w.until("both issues", |w| came(w, "linear").len() == 2).await;
    linear.looks(&mut w, "list_issues").await;
    let said = |id: &str| json!([{"id": id, "body": "Can you look at this today?", "createdAt": ago(0), "author": {"name": "Ada"}}]);
    let mut now = all();
    for it in &mut now {
        it["updatedAt"] = ago(-1).into();
    }
    linear.says(&says(now.clone(), &no, &said("c1")));
    w.until("what was said on the other one", |w| came(w, "linear").len() == 3).await;
    linear.says(&says(now, &said("c2"), &said("c1")));
    w.until("and on this one, once it loads", |w| came(w, "linear").len() == 4).await;
}

/// The next look was ten seconds away, and the row said until then what was no longer so.
#[tokio::test]
async fn who_presses_try_again_has_it_read_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    fs::write(at.join("seldom"), "").unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(12, 10)], &json!([])).await;
    linear.shop.behave("only-listed\nrefuses-calls");
    let id = linear.add(&mut w, at).await;
    let went = |w: &Window| w.servers[&id].brings.first().map(|it| it.went.clone());
    w.until("it says no", |w| went(w) == Some(Went::Refused)).await;
    linear.shop.behave("only-listed\nslow-call");
    let before = linear.shop.times("call list_issues");
    let pressed = std::time::Instant::now();
    w.ok(Act::Server(DoServer::Try { id })).await;
    w.until("what was so before is not said any more", |w| went(w).is_none()).await;
    w.until("it is asked", |_| linear.shop.times("call list_issues") > before).await;
    assert!(pressed.elapsed() < Duration::from_secs(8), "{:?}", pressed.elapsed());
    linear.shop.behave("only-listed");
    w.until("it is well again", |w| went(w) == Some(Went::Well)).await;
}

/// After a look that failed Nova tries the service again by itself. Its row went from "did not load" to "Loading" and back,
/// though nobody had pressed and nothing had answered.
#[tokio::test]
async fn what_went_wrong_stands_while_nova_tries_again_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[issue(12, 10)], &json!([])).await;
    linear.shop.behave("only-listed\nslow-call\nrefuses-calls");
    let id = linear.add(&mut w, at).await;
    let went = |w: &Window| w.servers[&id].brings.first().map(|it| it.went.clone());
    w.until("it says no", |w| went(w) == Some(Went::Refused)).await;
    let calls = || linear.shop.times("call list_issues");
    let before = calls();
    w.until("it tries by itself", |w| w.servers[&id].works == Works::Trying).await;
    w.until("two more answers", |w| {
        assert_eq!(went(w), Some(Went::Refused), "what stood there stands until something answers");
        calls() > before + 2
    })
    .await;
    linear.shop.behave("only-listed");
    w.until("it is well again", |w| went(w) == Some(Went::Well)).await;
}

/// A tool that was gone, and nothing to ask it for since it is back.
#[tokio::test]
async fn what_went_wrong_before_is_not_said_after_a_good_look() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let says = json!({"list_issues": {"issues": [issue(12, 10)]}, "list_comments": {"refuses": "Not today"}});
    let linear = Service::new("linear", linear_tools(), &says).await;
    let id = linear.add(&mut w, at).await;
    let no = |w: &Window| w.servers[&id].brings.iter().any(|it| it.went == Went::Refused);
    w.until("the comments are refused", no).await;
    linear.says(&json!({"list_issues": {"issues": []}}));
    let well = |w: &Window| w.servers[&id].brings.iter().all(|it| it.went == Went::Well);
    w.until("only what is so now", well).await;
}

/// Which of the fixed calls found their tool stands with the service, and nothing of the person does.
#[tokio::test]
async fn each_fixed_call_says_how_it_went_and_nothing_of_what_came() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let brings = |w: &Window, id: ServerId| -> Vec<(String, Option<String>, Went)> {
        w.servers[&id].brings.iter().map(|it| (it.what.clone(), it.tool.clone(), it.went.clone())).collect()
    };
    let one = |what: &str, tool: Option<&str>, went: Went| (what.to_owned(), tool.map(str::to_owned), went);
    let linear = Service::linear(&[issue(12, 10)], &json!([])).await;
    let id = linear.add(&mut w, at).await;
    let well = [one("issues", Some("list_issues"), Went::Well), one("comments", Some("list_comments"), Went::Well)];
    w.until("both are well", |w| brings(w, id) == well).await;

    // It answers otherwise from one day to the next.
    let bare = json!({"id": "PAY-9", "title": "Of Ada alone", "assignee": "Me", "updatedAt": ago(0)});
    linear.says(&json!({"list_issues": {"issues": [bare]}, "list_comments": {"remarks": [{"text": "Of Ada alone"}]}}));
    let strange = |what: &[&str]| Went::Strange(what.iter().map(|it| (*it).to_owned()).collect());
    let now = [
        one("issues", Some("list_issues"), Went::Lacks(vec!["state".into(), "url".into()])),
        one("comments", Some("list_comments"), strange(&["comments"])),
    ];
    w.until("what it lacks now", |w| brings(w, id) == now).await;
    w.until("it came in all the same", |w| came(w, "linear").iter().any(|it| it.title == "Of Ada alone")).await;
    let nobody = json!({"id": "PAY-9", "title": "Of Ada alone", "state": "Todo", "url": "https://linear.app/x/PAY-9", "updatedAt": ago(0)});
    linear.says(&json!({"list_issues": {"issues": [nobody]}, "list_comments": []}));
    // Without knowing who the person is no comment is asked for, and that is said, too.
    let now = [well[0].clone(), one("comments", None, strange(&["assignee of an issue"]))];
    w.until("why no comment comes", |w| brings(w, id) == now).await;
    let untitled = json!({"id": "PAY-9", "assignee": "Me", "state": "Todo", "url": "https://linear.app/x/PAY-9", "updatedAt": ago(0)});
    linear.says(&json!({"list_issues": {"issues": [untitled]}, "list_comments": []}));
    w.until("nothing can come in", |w| brings(w, id)[0].2 == strange(&["title"])).await;
    let told = serde_json::to_string(&w.servers[&id].brings).unwrap();
    assert!(!told.contains("Ada") && !told.contains("PAY"), "{told}");
    linear.says(&json!({"list_issues": {"issues": []}, "list_comments": []}));
    w.until("nothing is there, and that is no fault", |w| brings(w, id)[0] == well[0]).await;
    let rev = w.servers[&id].rev;
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(w.servers[&id].rev, rev, "the same once more is not written");

    // One without the tool, one that would change something, and one that wants to know what Nova does not.
    let team = [("teamId", "string")];
    let tools = |projects: Value| json!([tool("list_teams", &[], &[], true), projects]);
    let teams = json!({"list_teams": {"teams": [{"id": "team_ada"}]}, "list_projects": {"projects": []}});
    let vercel = one("teams", Some("list_teams"), Went::Well);
    for (tools, went) in [
        (json!([tool("list_teams", &[], &[], true)]), one("projects", None, Went::NoTool)),
        (
            tools(tool("list_projects", &team, &["teamId"], false)),
            one("projects", Some("list_projects"), Went::Changes),
        ),
        (
            tools(tool("list_projects", &[("teamId", "string"), ("region", "string")], &["teamId", "region"], true)),
            one("projects", Some("list_projects"), Went::Wants(vec!["region".into()])),
        ),
    ] {
        let service = Service::new("vercel", tools, &teams).await;
        let id = service.add(&mut w, at).await;
        w.until("how it went", |w| brings(w, id) == [vercel.clone(), went.clone()]).await;
        w.ok(Act::Server(DoServer::Drop { id })).await;
    }
}

/// Somebody has five hundred.
#[tokio::test]
async fn five_hundred_things_come_and_an_answer_is_as_quick_as_before() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let all: Vec<_> = (0..500).map(|n| issue(n, n as i64)).collect();
    let linear = Service::linear(&all, &json!([])).await;
    linear.add(&mut w, at).await;
    w.until("all of them", |w| came(w, "linear").len() == 500).await;
    linear.looks(&mut w, "list_issues").await;
    let thread = w.thread().await;
    let began = Instant::now();
    assert_eq!(answer(&mut w, thread, "say Quick").await, "Quick");
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
}
