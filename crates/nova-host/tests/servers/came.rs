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
        "createdBy": "Ada", "assignee": "Me", "assigneeId": "me", "team": "Payments"})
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
    let vercel = Service::new("vercel", tools, &answers).await;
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

/// A short page or a changed format is not evidence that a failure was repaired.
#[tokio::test]
async fn a_deployment_stays_open_while_projects_are_read_in_turn() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let tools = json!([
        tool("list_teams", &[], &[], true),
        tool("list_projects", &[("teamId", "string")], &["teamId"], true),
        tool("list_deployments", &[("teamId", "string"), ("projectId", "string")], &["teamId", "projectId"], true)
    ]);
    let project = json!({"id":"shop","name":"Shop"});
    let mut reply = json!({
        "list_teams":{"teams":[{"id":"us"}]},
        "list_projects":{"projects":[project]},
        "list_deployments shop":{"deployments":[{"id":"build","state":"ERROR","createdAt":ago(3)}]},
        "list_deployments":{"deployments":[]}
    });
    let vercel = Service::new("vercel", tools, &reply).await;
    vercel.add(&mut w, at).await;
    w.until("a failed build", |w| came(w, "vercel").len() == 1).await;
    let first = came(&w, "vercel")[0].id;
    let stays = |w: &Window| assert_eq!(came(w, "vercel").iter().map(|it| it.id).collect::<Vec<_>>(), [first]);
    let mut projects: Vec<_> = (0..20).map(|i| json!({"id":format!("other-{i}"),"name":"Other"})).collect();
    projects.push(project.clone());
    reply["list_projects"]["projects"] = projects.clone().into();
    vercel.says(&reply);
    let calls = vercel.told("list_deployments").len();
    vercel.looks(&mut w, "list_projects").await;
    stays(&w);
    assert!(vercel.told("list_deployments").iter().skip(calls).any(|args| args["projectId"] == "shop"));
    for page in [
        json!({"projects":[],"pagination":{"next":25}}),
        json!({"projects":[{"otherId":"shop"}]}),
        json!({"unreadable":true}),
    ] {
        reply["list_projects"] = page;
        vercel.says(&reply);
        vercel.looks(&mut w, "list_projects").await;
        stays(&w);
    }
    reply["list_projects"] = json!({"projects":[project]});
    reply["list_deployments shop"] = json!({"deployments":[{"id":"build","state":"ERROR","createdAt":ago(3)},{"id":"fixed","state":"READY","createdAt":ago(1)}]});
    vercel.says(&reply);
    w.until("the new build passed", |w| came(w, "vercel").is_empty()).await;
    reply["list_projects"]["projects"] = projects.into();
    reply["list_deployments shop"] = json!({"deployments":[{"id":"later","state":"ERROR","createdAt":ago(3)}]});
    vercel.says(&reply);
    w.until("a later failure among 21 projects", |w| came(w, "vercel").len() == 1).await;
    reply["list_deployments shop"] = json!({"deployments":[],"has_more":true});
    vercel.says(&reply);
    vercel.looks(&mut w, "list_projects").await;
    assert_eq!(came(&w, "vercel").len(), 1);
    reply["list_deployments shop"] = json!({"deployments":[{"id":"later","state":"ERROR","createdAt":ago(3)},{"id":"new","state":"READY","createdAt":ago(1)}]});
    vercel.says(&reply);
    w.until("a complete deployment list for just this project", |w| came(w, "vercel").is_empty()).await;
}

#[tokio::test]
async fn an_error_stays_open_when_the_organization_moves_to_another_batch() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let tools = json!([
        tool("find_organizations", &[], &[], true),
        tool("search_issues", &[("organizationSlug", "string"), ("query", "string")], &["organizationSlug"], true)
    ]);
    let mut reply = json!({
        "find_organizations":{"organizations":[{"slug":"shop"}]},
        "search_issues shop":{"issues":[{"shortId":"SHOP-1","title":"Crash","firstSeen":ago(3)}]},
        "search_issues":{"issues":[]}
    });
    let sentry = Service::new("sentry", tools, &reply).await;
    sentry.add(&mut w, at).await;
    w.until("a new error", |w| came(w, "sentry").len() == 1).await;
    let first = came(&w, "sentry")[0].id;
    let mut orgs: Vec<_> = (0..10).map(|i| json!({"slug":format!("other-{i}")})).collect();
    orgs.push(json!({"slug":"shop"}));
    reply["find_organizations"]["organizations"] = orgs.clone().into();
    sentry.says(&reply);
    let calls = sentry.told("search_issues").len();
    sentry.looks(&mut w, "find_organizations").await;
    assert_eq!(came(&w, "sentry").iter().map(|it| it.id).collect::<Vec<_>>(), [first]);
    assert!(sentry.told("search_issues").iter().skip(calls).any(|args| args["organizationSlug"] == "shop"));
    reply["find_organizations"] = json!({"organizations":[{"slug":"shop"}]});
    for page in
        [json!({"issues":[],"hasMore":true}), json!({"issues":[{"name":"new shape"}]}), json!({"unreadable":true})]
    {
        reply["search_issues shop"] = page;
        sentry.says(&reply);
        sentry.looks(&mut w, "search_issues").await;
        assert_eq!(came(&w, "sentry").len(), 1);
    }
    reply["search_issues shop"] = json!({"issues":[]});
    sentry.says(&reply);
    w.until("nothing unresolved", |w| came(w, "sentry").is_empty()).await;
    reply["find_organizations"]["organizations"] = orgs.into();
    reply["search_issues shop"] = json!({"issues":[{"shortId":"SHOP-2","title":"Crash again","firstSeen":ago(1)}]});
    sentry.says(&reply);
    w.until("a new error among 11 organizations", |w| came(w, "sentry").len() == 1).await;
    reply["search_issues shop"] = json!({"issues":[]});
    sentry.says(&reply);
    w.until("its own list has no errors left", |w| came(w, "sentry").is_empty()).await;
}

#[tokio::test]
async fn linear_reads_the_next_ten_even_when_every_issue_changed_at_the_same_time() {
    for equal in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        let mut many = (1..=23).map(|n| issue(n, n as i64 + 2)).collect::<Vec<_>>();
        if equal {
            let at = ago(3);
            for item in &mut many {
                item["updatedAt"] = at.clone().into();
            }
        }
        let linear=Service::new("linear", linear_tools(), &json!({
            "list_issues":{"issues":many},
            "list_comments":[],
            "list_comments PAY-23":[{"id":"c23","body":"Is it fixed yet?","createdAt":ago(2),"author":{"name":"Ada"}}]
        })).await;
        let id = linear.add(&mut w, at).await;
        w.until("the assignments", |w| came(w, "linear").len() >= 23).await;
        host.kill_and_start();
        let mut w = Window::open(at);
        assert_eq!(linear.add(&mut w, at).await, id);
        linear.looks(&mut w, "list_issues").await;
        let looked = linear
            .told("list_comments")
            .iter()
            .map(|it| it["issueId"].as_str().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(looked.len(), 23, "{looked:?}, equal={equal}");
        assert_eq!(came(&w, "linear").iter().filter(|it| it.title == "Is it fixed yet?").count(), 1);
        linear.says(&json!({"list_issues":{"issues":[],"hasNextPage":true},"list_comments":[]}));
        linear.looks(&mut w, "list_issues").await;
        assert_eq!(came(&w, "linear").len(), 24, "a partial response cannot close the assignments");
    }
}

fn deployment_tools() -> Value {
    json!([
        tool("list_teams", &[], &[], true),
        tool("list_projects", &[("teamId", "string"), ("until", "number")], &["teamId"], true),
        tool(
            "list_deployments",
            &[("teamId", "string"), ("projectId", "string"), ("until", "number")],
            &["teamId", "projectId"],
            true
        )
    ])
}

fn deployments() -> Value {
    json!({"list_teams":{"teams":[{"id":"us"}]},"list_projects":{"projects":[{"id":"shop","name":"Shop"}]},
        "list_deployments":{"deployments":[]},
        "list_deployments shop":{"deployments":[{"id":"build","state":"ERROR","createdAt":ago(3)}]}})
}

fn error_tools() -> Value {
    json!([
        tool("find_organizations", &[("cursor", "string")], &[], true),
        tool(
            "search_issues",
            &[("organizationSlug", "string"), ("query", "string"), ("cursor", "string")],
            &["organizationSlug"],
            true
        )
    ])
}

fn errors() -> Value {
    json!({"find_organizations":{"organizations":[{"slug":"shop"}]},"search_issues":{"issues":[]},
        "search_issues shop":{"issues":[{"shortId":"SHOP-1","title":"Crash","firstSeen":ago(3)}]}})
}

#[tokio::test]
async fn service_a_deployment_without_a_date_is_not_older_than_a_success() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = deployments();
    let rows = "list_deployments shop";
    replies[rows]["deployments"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"before","state":"READY","createdAt":ago(4)}));
    let vercel = Service::new("vercel", deployment_tools(), &replies).await;
    vercel.add(&mut w, at).await;
    w.until("an error", |w| came(w, "vercel").len() == 1).await;
    let first = came(&w, "vercel")[0].id;
    for time in [Value::Null, json!("yesterday"), json!(ago(3))] {
        replies[rows]["deployments"][0]["createdAt"] = time;
        vercel.says(&replies);
        vercel.looks(&mut w, "list_deployments").await;
        assert_eq!(came(&w, "vercel").iter().map(|it| it.id).collect::<Vec<_>>(), [first]);
    }
    replies[rows]["deployments"][1]["createdAt"] = ago(1).into();
    vercel.says(&replies);
    w.until("a later success", |w| came(w, "vercel").is_empty()).await;
}

#[tokio::test]
async fn service_bad_or_incomplete_page_metadata_never_proves_a_deployment_passed() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = deployments();
    let vercel = Service::new("vercel", deployment_tools(), &replies).await;
    vercel.add(&mut w, at).await;
    w.until("an error", |w| came(w, "vercel").len() == 1).await;
    let first = came(&w, "vercel")[0].id;
    for page in [
        json!({"pagination":"truncated"}),
        json!({"page_info":{"has_next_page":true}}),
        json!({"pageInfo":[]}),
        json!({"has_next_page":true}),
        json!({"pagination":{"next":false,"more":"unknown"}}),
    ] {
        let mut reply = page.clone();
        reply["deployments"] = json!([]);
        replies["list_deployments shop"] = reply;
        vercel.says(&replies);
        vercel.looks(&mut w, "list_deployments").await;
        assert_eq!(came(&w, "vercel").iter().map(|it| it.id).collect::<Vec<_>>(), [first], "{page}");
    }
    replies["list_deployments shop"] = json!({"deployments":[],"page_info":{"has_next_page":false}});
    vercel.says(&replies);
    w.until("the complete answer", |w| came(w, "vercel").is_empty()).await;
}

#[tokio::test]
async fn service_sentry_needs_a_coherent_result_count_and_all_the_titles() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = errors();
    let sentry = Service::new("sentry", error_tools(), &replies).await;
    sentry.add(&mut w, at).await;
    w.until("an error", |w| came(w, "sentry").len() == 1).await;
    let first = came(&w, "sentry")[0].id;
    for marked in [
        "Found **0** issues:\n## 1. [SHOP-1](https://acme.sentry.io/issues/1)",
        "Could not run search. Previous message: Found **0** issues:",
        "Found **1** issue:\n## 1. [SHOP-1](https://acme.sentry.io/issues/1)",
        "Found **0** issues:\nFound **1** issue:",
        "Found **0** issues:\n## 1. [broken",
    ] {
        replies["search_issues shop"] = marked.into();
        sentry.says(&replies);
        sentry.looks(&mut w, "search_issues").await;
        assert_eq!(came(&w, "sentry").iter().map(|it| it.id).collect::<Vec<_>>(), [first], "{marked}");
    }
    replies["search_issues shop"] = "# Issues in **shop**\n\nFound **0** issues:".into();
    sentry.says(&replies);
    w.until("a real zero", |w| came(w, "sentry").is_empty()).await;
}

#[tokio::test]
async fn service_sentry_short_ids_belong_to_their_organization() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = errors();
    replies["find_organizations"]["organizations"] = json!([{"slug":"shop"},{"slug":"second"}]);
    replies["search_issues second"] =
        json!({"issues":[{"shortId":"SHOP-1","title":"Another crash","firstSeen":ago(2)}]});
    let sentry = Service::new("sentry", error_tools(), &replies).await;
    sentry.add(&mut w, at).await;
    sentry.looks(&mut w, "find_organizations").await;
    let two = came(&w, "sentry");
    assert_eq!(two.iter().map(|it| it.title.as_str()).collect::<Vec<_>>(), ["Another crash", "Crash"]);
    assert_ne!(two[0].same, two[1].same);
    let first = two[1].id;
    replies["find_organizations"] = json!({"organizations":[{"slug":"second"}],"has_more":true});
    replies["search_issues second"] = json!({"issues":[]});
    sentry.says(&replies);
    sentry.looks(&mut w, "find_organizations").await;
    assert_eq!(came(&w, "sentry").iter().map(|it| it.id).collect::<Vec<_>>(), [first]);
}

#[tokio::test]
async fn service_one_denied_group_never_blocks_other_groups_or_removes_its_own_error() {
    for name in ["sentry", "vercel"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let (tools, mut replies, list, field, key, read, count) = if name == "sentry" {
            (error_tools(), errors(), "find_organizations", "organizations", "slug", "search_issues", 10)
        } else {
            (deployment_tools(), deployments(), "list_projects", "projects", "id", "list_deployments", 20)
        };
        let problem = |id: &str| {
            if name == "sentry" {
                json!({"issues":[{"shortId":id,"title":id,"firstSeen":ago(2)}]})
            } else {
                json!({"deployments":[{"id":id,"state":"ERROR","createdAt":ago(2)}]})
            }
        };
        replies[list][field] = json!([{(key):"denied"}]);
        replies[format!("{read} denied")] = problem("blocked");
        let service = Service::new(name, tools, &replies).await;
        let id = service.add(&mut w, at).await;
        w.until("one error", |w| came(w, name).len() == 1).await;
        let first = came(&w, name)[0].id;
        let mut groups = vec![json!({(key):"first"}), json!({(key):"denied"})];
        groups.extend((2..count).map(|n| json!({(key):format!("other-{n}")})));
        groups.push(json!({(key):"last"}));
        replies[list][field] = groups.into();
        replies[format!("{read} first")] = problem("earlier");
        replies[format!("{read} last")] = problem("later");
        service.shop.behave("only-listed\nrefuse-one");
        service.says(&replies);
        service.looks(&mut w, list).await;
        let all = came(&w, name);
        assert_eq!(all.len(), 3, "{name}: {all:?}, {:?}", w.servers[&id].brings);
        assert!(all.iter().any(|it| it.id == first));
        assert!(
            service.told(read).iter().any(|args| args["organizationSlug"] == "last" || args["projectId"] == "last")
        );
    }
}

#[tokio::test]
async fn service_follows_project_and_organization_pages_instead_of_repeating_the_first() {
    for name in ["sentry", "vercel"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let (tools, mut replies, list, key, value) = if name == "sentry" {
            let mut replies = errors();
            replies["find_organizations pg2"] = replies["find_organizations"].clone();
            replies["find_organizations"] =
                json!({"organizations":[{"slug":"first"}],"has_more":true,"next_cursor":"pg2"});
            (error_tools(), replies, "find_organizations", "cursor", json!("pg2"))
        } else {
            let mut replies = deployments();
            let projects = (0..20).map(|n| json!({"id":format!("p{n}")})).collect::<Vec<_>>();
            replies["list_projects 123"] = replies["list_projects"].clone();
            replies["list_projects"] = json!({"projects":projects,"pagination":{"next":123}});
            (deployment_tools(), replies, "list_projects", "until", json!(123))
        };
        let service = Service::new(name, tools, &replies).await;
        service.add(&mut w, at).await;
        service.looks(&mut w, list).await;
        let calls = service.told(list);
        assert!(calls.iter().any(|args| args[key] == value), "{name}: {calls:?}");
        assert_eq!(came(&w, name).len(), 1);
        // Missing from an unrelated first page means nothing.
        replies[list][if name == "sentry" { "next_cursor" } else { "pagination" }] = Value::Null;
        replies[list]["has_more"] = true.into();
        service.says(&replies);
        service.looks(&mut w, list).await;
        assert_eq!(came(&w, name).len(), 1);
    }
}

#[tokio::test]
async fn service_notion_visits_every_returned_page_and_continues_the_search() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let tools = json!([
        tool("get-self", &[], &[], true),
        tool("notion-search", &[("filters", "object"), ("start_cursor", "string")], &["filters"], true),
        tool("notion-get-comments", &[("page_id", "string")], &["page_id"], true)
    ]);
    let page =
        |n| json!({"id":format!("p{n}"),"title":format!("Page {n}"),"url":format!("https://www.notion.so/p{n}")});
    let question = |n| {
        json!({"results":[{"id":format!("c{n}"),"discussion_id":format!("d{n}"),
        "created_by":{"id":"ab"},"created_time":ago(n),"text":format!("Question {n}?")}]})
    };
    let replies = json!({
        "get-self":{"id":"me"},
        "notion-search":{"results":(1..=11).map(page).collect::<Vec<_>>(),"has_more":true,"next_cursor":"pg2"},
        "notion-search pg2":{"results":[page(12)],"has_more":false},
        "notion-get-comments":{"results":[]},
        "notion-get-comments p11":question(11),
        "notion-get-comments p12":question(12)
    });
    let notion = Service::new("notion", tools, &replies).await;
    notion.add(&mut w, at).await;
    notion.looks(&mut w, "notion-search").await;
    let calls = notion.told("notion-search");
    assert!(calls.iter().any(|args| args["start_cursor"] == "pg2"), "{calls:?}");
    w.until("both pages are in the Inbox", |w| came(w, "notion").len() == 2).await;
    assert_eq!(
        came(&w, "notion").iter().map(|it| it.title.as_str()).collect::<Vec<_>>(),
        ["Question 11?", "Question 12?"]
    );
}

fn pending_question() -> Value {
    json!({"id":"c23","body":"Did it work?","createdAt":ago(2),"author":{"name":"Ada"}})
}

fn questions(w: &Window) -> usize {
    came(w, "linear").iter().filter(|it| it.title == "Did it work?").count()
}

#[tokio::test]
async fn service_linear_catches_up_after_a_partial_assignment_list_and_restart() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut items: Vec<_> = (1..=10).map(|n| issue(n, 3)).collect();
    let mut reply = json!({"list_issues":{"issues":items,"hasNextPage":true},"list_comments":[],
        "list_comments PAY-23":[pending_question()]});
    let linear = Service::new("linear", linear_tools(), &reply).await;
    let id = linear.add(&mut w, at).await;
    w.until("the first ten", |w| came(w, "linear").len() == 10).await;
    host.kill();
    items.push(issue(23, 3));
    reply["list_issues"] = json!({"issues":items});
    linear.says(&reply);
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(questions(&w), 1, "{:?}", linear.told("list_comments"));
}

#[tokio::test]
async fn service_linear_retries_an_issue_that_was_missing_its_assignee_or_comments() {
    for missing in ["assignee", "comments"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut items: Vec<_> = (1..=10).map(|n| issue(n, 3)).collect();
        items.push(issue(23, 4));
        let mut reply =
            json!({"list_issues":{"issues":items},"list_comments":[],"list_comments PAY-23":[pending_question()]});
        if missing == "assignee" {
            reply["list_issues"]["issues"][10]["assignee"] = Value::Null;
        } else {
            reply["list_comments PAY-23"] = json!({"unreadable":true});
        }
        let linear = Service::new("linear", linear_tools(), &reply).await;
        linear.add(&mut w, at).await;
        linear.looks(&mut w, "list_issues").await;
        assert_eq!(questions(&w), 0);
        reply["list_issues"]["issues"] = items.into();
        reply["list_comments PAY-23"] = json!([pending_question()]);
        linear.says(&reply);
        linear.looks(&mut w, "list_issues").await;
        assert_eq!(questions(&w), 1, "{missing}: {:?}", linear.told("list_comments"));
    }
}

#[tokio::test]
async fn service_linear_finishes_old_work_even_when_twenty_issues_keep_changing() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut items: Vec<_> = (1..=20).map(|n| issue(n, 0)).collect();
    items.push(issue(23, 5));
    let linear = Service::new(
        "linear",
        linear_tools(),
        &json!({"list_issues":{"issues":items},"list_comments":[],
        "list_comments PAY-23":[pending_question()]}),
    )
    .await;
    linear.add(&mut w, at).await;
    w.until("the assignments", |w| came(w, "linear").len() >= 21).await;
    linear.looks(&mut w, "list_issues").await;
    let read = linear.told("list_comments");
    assert_eq!(questions(&w), 1, "{read:?}");
    assert_eq!(read.iter().position(|args| args["issueId"] == "PAY-23"), Some(20));
}

#[tokio::test]
async fn service_each_linear_connection_gets_its_own_first_look() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let first = Service::linear(&[issue(1, 3)], &json!([])).await;
    let a = first.add(&mut w, at).await;
    first.looks(&mut w, "list_issues").await;
    let second = Service::new(
        "linear-2",
        linear_tools(),
        &json!({"list_issues":{"issues":[issue(23,5)]},
        "list_comments":[pending_question()]}),
    )
    .await;
    let b = second.add(&mut w, at).await;
    assert_ne!(a, b);
    second.looks(&mut w, "list_issues").await;
    assert_eq!(questions(&w), 1, "{:?}", second.told("list_comments"));
    assert_eq!(came(&w, "linear").iter().find(|it| it.title == "Did it work?").unwrap().there.as_ref().unwrap().0, b);
}

#[tokio::test]
async fn service_linear_reads_a_server_cursor_even_when_the_first_page_keeps_changing() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = linear_tools();
    tools[0]["inputSchema"]["properties"]["after"] = json!({"type":"string"});
    let items: Vec<_> = (1..=10).map(|n| issue(n, 0)).collect();
    let reply = json!({"list_issues":{"issues":{"nodes":items,"pageInfo":{"hasNextPage":true,"endCursor":"pg2"}}},
        "list_issues pg2":{"issues":{"nodes":[issue(23,5)],"pageInfo":{"hasNextPage":false,"endCursor":"last"}}},
        "list_comments":[],"list_comments PAY-23":[pending_question()]});
    let linear = Service::new("linear", tools, &reply).await;
    linear.add(&mut w, at).await;
    linear.looks(&mut w, "list_issues").await;
    assert!(linear.told("list_issues").iter().any(|args| args["after"] == "pg2"));
    assert_eq!(questions(&w), 1);
    assert_eq!(came(&w, "linear").len(), 12);
}

async fn interrupted_intake(file: &str, target: &str) {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    drop(nova_store::Store::open(&at.join("nova.db")).unwrap());
    drop(nova_brain::Brain::open(&at.join("brain.db")).unwrap());
    let db = || rusqlite::Connection::open(at.join(file)).unwrap();
    // Abort precisely when the last question would become durable. Leave earlier batches alone.
    db().execute_batch(&format!(
        "CREATE TRIGGER stop_here BEFORE INSERT ON {target}
        BEGIN SELECT RAISE(ABORT, 'no room left for this question'); END;"
    ))
    .unwrap();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let items: Vec<_> = (1..=23).map(|n| issue(n, n as i64 + 3)).collect();
    let linear = Service::new(
        "linear",
        linear_tools(),
        &json!({"list_issues":{"issues":items},"list_comments":[],
        "list_comments PAY-23":[pending_question()]}),
    )
    .await;
    let id = linear.add(&mut w, at).await;
    w.until("the last batch", |_| linear.told("list_comments").iter().any(|args| args["issueId"] == "PAY-23")).await;
    linear.looks(&mut w, "list_issues").await;
    host.kill();
    let count = |file: &str, sql: &str| {
        let db = rusqlite::Connection::open(at.join(file)).unwrap();
        db.query_row(sql, [], |row| row.get::<_, usize>(0)).unwrap()
    };
    let saved = "SELECT count(*) FROM kept WHERE kind='source' AND instr(json, 'said c23') > 0";
    let intake = "SELECT count(*) FROM entries WHERE feed='linear' AND text='Did it work?'";
    assert_eq!(count("nova.db", saved), 0, "a cursor passed the failed write in {file}");
    db().execute_batch("DROP TRIGGER stop_here").unwrap();
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(questions(&w), 1, "{file}");
    assert_eq!(count("nova.db", saved), 1);
    assert_eq!(count("brain.db", intake), 1);
}

#[tokio::test]
async fn service_linear_recovers_if_the_engine_cannot_commit_the_last_card() {
    interrupted_intake("nova.db", r#"kept WHEN NEW.kind='behind' AND instr(NEW.json, '\"c23\"') > 0"#).await;
}

#[tokio::test]
async fn service_linear_recovers_if_the_engine_cannot_commit_the_inbox_entry() {
    interrupted_intake("brain.db", "entries WHEN NEW.feed='linear' AND NEW.text='Did it work?'").await;
}

#[tokio::test]
async fn service_linear_keeps_the_entire_batch_while_the_comments_tool_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = linear_tools();
    tools.as_array_mut().unwrap().remove(1);
    let items = (1..=10).map(|n| issue(n, 5)).collect::<Vec<_>>();
    let replies = json!({"list_issues":{"issues":items},"list_comments":[],"list_comments PAY-8":[pending_question()]});
    let linear = Service::new("linear", tools, &replies).await;
    let id = linear.add(&mut w, at).await;
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(came(&w, "linear").len(), 10);
    assert!(w.servers[&id].brings.iter().any(|it| it.what == "comments" && it.went == Went::NoTool));
    host.kill();
    fs::write(linear.shop.at.path().join("tools.json"), linear_tools().to_string()).unwrap();
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(questions(&w), 1);
    assert_eq!(linear.told("list_comments").len(), 10);
}

#[tokio::test]
async fn service_many_remote_pages_resume_after_restart_without_replaying_page_one() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = errors();
    let list = "find_organizations";
    for n in 0..20 {
        let on = if n == 0 { list.to_owned() } else { format!("{list} pg{n}") };
        replies[on] = json!({"organizations":[{"slug":format!("org{n}")}],"next_cursor":format!("pg{}",n+1)});
    }
    replies["find_organizations pg20"] = json!({"organizations":[{"slug":"shop"}]});
    let sentry = Service::new("sentry", error_tools(), &replies).await;
    let id = sentry.add(&mut w, at).await;
    sentry.looks(&mut w, list).await;
    host.kill();
    let calls = sentry.told(list);
    assert!(calls.iter().any(|args| args["cursor"] == "pg2"), "{calls:?}");
    assert!(calls.len() < 20, "the first look must be bounded: {calls:?}");
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(sentry.add(&mut w, at).await, id);
    w.until("the last organization", |w| came(w, "sentry").len() == 1).await;
    let calls = sentry.told(list);
    let last = calls.iter().position(|args| args["cursor"] == "pg20").unwrap();
    assert_eq!(calls[..=last].iter().filter(|args| args["cursor"].is_null()).count(), 1, "{calls:?}");
    assert_eq!(came(&w, "sentry")[0].title, "Crash");
}

#[tokio::test]
async fn service_an_expired_server_cursor_does_not_hide_later_changes() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut replies = errors();
    let list = "find_organizations";
    replies[list] = json!({"organizations":[{"slug":"first"}],"next_cursor":"denied"});
    let sentry = Service::new("sentry", error_tools(), &replies).await;
    sentry.shop.behave("only-listed\nrefuse-one");
    sentry.add(&mut w, at).await;
    sentry.looks(&mut w, list).await;
    assert!(sentry.told(list).iter().any(|args| args["cursor"] == "denied"));
    assert!(came(&w, "sentry").is_empty());
    sentry.says(&errors());
    sentry.looks(&mut w, list).await;
    assert_eq!(came(&w, "sentry").len(), 1, "{:?}", sentry.told(list));
}

#[tokio::test]
async fn service_deployments_compare_repairs_across_pages_only_for_the_same_target() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let replies = json!({
        "list_teams":{"teams":[{"id":"us"}]},
        "list_projects":{"projects":[{"id":"shop","name":"Shop"}]},
        "list_deployments":{"deployments":[{"id":"fixed","target":"production","state":"READY","createdAt":ago(1)}],
            "pagination":{"next":123}},
        "list_deployments 123":{"deployments":[
            {"id":"fixed-already","target":"production","state":"ERROR","createdAt":ago(2)},
            {"id":"preview","target":"preview","state":"ERROR","createdAt":ago(3)}],"pagination":{"next":null}}
    });
    let vercel = Service::new("vercel", deployment_tools(), &replies).await;
    let id = vercel.add(&mut w, at).await;
    vercel.looks(&mut w, "list_deployments").await;
    assert!(vercel.told("list_deployments").iter().any(|args| args["until"] == 123));
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(vercel.add(&mut w, at).await, id);
    vercel.looks(&mut w, "list_deployments").await;
    let open: Vec<_> = came(&w, "vercel").iter().map(|it| it.same.as_str()).collect();
    assert_eq!(open, ["deployment preview"]);
}

#[tokio::test]
async fn service_a_new_assignment_of_an_older_issue_counts_after_a_full_two_page_read() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = linear_tools();
    tools[0]["inputSchema"]["properties"]["after"] = json!({"type":"string"});
    let old = 40 * 24 * 60;
    let mut reply = json!({"list_issues":{"issues":[issue(12,5)],"pageInfo":{"hasNextPage":true,"endCursor":"pg2"}},
        "list_issues pg2":{"issues":[issue(3,old)],"pageInfo":{"hasNextPage":false}},"list_comments":[]});
    let linear = Service::new("linear", tools, &reply).await;
    let id = linear.add(&mut w, at).await;
    linear.looks(&mut w, "list_issues").await;
    assert!(linear.told("list_issues").iter().any(|it| it["after"] == "pg2"));
    assert_eq!(came(&w, "linear").len(), 1, "the old issue was already assigned before connecting");
    host.kill();
    let mut new = issue(4, old);
    new["updatedAt"] = ago(0).into();
    reply["list_issues"]["issues"] = json!([new, issue(12, 5)]);
    linear.says(&reply);
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    let mut assigned: Vec<_> = came(&w, "linear").iter().map(|it| it.title.as_str()).collect();
    assigned.sort_unstable();
    assert_eq!(assigned, ["Never charge twice 12", "Never charge twice 4"]);
}

#[tokio::test]
async fn service_linear_workspaces_with_the_same_issue_number_keep_separate_inbox_talks() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let answers = |place: &str| {
        let mut item = issue(12, 5);
        item["id"] = format!("issue-{place}").into();
        item["identifier"] = "PAY-12".into();
        item["url"] = format!("https://linear.app/{place}/issue/PAY-12/never").into();
        item["description"] = format!("Charge for {place}").into();
        let mut comment = pending_question();
        comment["id"] = format!("said-{place}").into();
        comment["body"] = format!("Did it work for {place}?").into();
        json!({"list_issues":{"issues":[item]},"list_comments":[comment]})
    };
    let a = Service::new("linear", linear_tools(), &answers("north")).await;
    let b = Service::new("linear-2", linear_tools(), &answers("south")).await;
    let north = a.add(&mut w, at).await;
    let south = b.add(&mut w, at).await;
    assert_ne!(north, south);
    w.until("both assignments and questions", |w| came(w, "linear").len() == 4).await;
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(a.add(&mut w, at).await, north);
    assert_eq!(b.add(&mut w, at).await, south);
    b.looks(&mut w, "list_issues").await;
    let had = w.got.len();
    let look = brain::Look { words: "never charge".into(), count: 9, ..brain::Look::default() };
    w.send(Up::Get { id: 71, get: Get::Inbox(brain::AskBrain::Now) });
    w.send(Up::Get { id: 81, get: Get::Inbox(brain::AskBrain::Look(look)) });
    w.until("the inbox", |w| w.got.len() > had + 1).await;
    let talks = w
        .got
        .iter()
        .rev()
        .find_map(|it| match it {
            Got::Inbox(brain::GotBrain::Stream(it)) => Some(&it.talks),
            _ => None,
        })
        .unwrap();
    assert_eq!(talks.len(), 2, "{talks:?}");
    for (place, connection) in [("north", north), ("south", south)] {
        let url = format!("https://linear.app/{place}/issue/PAY-12/never");
        let talk = talks.iter().find(|it| it.url.as_deref() == Some(&*url)).unwrap();
        assert_eq!(talk.many, 2, "{talk:?}");
        let card = w.decisions.iter().find(|it| Some(it.id) == talk.card).unwrap();
        assert_eq!(card.there, Some((connection, "PAY-12".into())));
    }
}

#[tokio::test]
async fn service_explicit_completion_retires_only_that_issue_on_a_later_page() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = linear_tools();
    tools[0]["inputSchema"]["properties"]["after"] = json!({"type":"string"});
    let mut reply = json!({"list_issues":{"issues":[issue(1,3)],"hasNextPage":true,"endCursor":"pg2"},
        "list_issues pg2":{"issues":[issue(2,1),issue(23,5)],"hasNextPage":false},"list_comments":[]});
    let linear = Service::new("linear", tools, &reply).await;
    let id = linear.add(&mut w, at).await;
    w.until("both pages", |w| came(w, "linear").len() == 3).await;
    let mut completed = issue(2, 1);
    completed["statusType"] = "completed".into();
    completed["status"] = "Done".into();
    // PAY-23 is missing on an incomplete response and has a common prefix with PAY-2.
    reply["list_issues pg2"] = json!({"issues":[completed],"hasNextPage":true});
    linear.says(&reply);
    linear.looks(&mut w, "list_issues").await;
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    let mut assigned: Vec<_> = came(&w, "linear").iter().map(|it| it.title.as_str()).collect();
    assigned.sort_unstable();
    assert_eq!(assigned, ["Never charge twice 1", "Never charge twice 23"]);
}

#[tokio::test]
async fn service_a_repair_on_another_page_closes_a_previously_open_failure() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let failed = json!({"id":"failed","target":"production","state":"ERROR","createdAt":ago(3)});
    let mut replies = json!({
        "list_teams":{"teams":[{"id":"us"}]},
        "list_projects":{"projects":[{"id":"shop","name":"Shop"}]},
        "list_deployments":{"deployments":[failed],"pagination":{"next":123}},
        "list_deployments 123":{"deployments":[],"pagination":{"next":null}}
    });
    let vercel = Service::new("vercel", deployment_tools(), &replies).await;
    vercel.add(&mut w, at).await;
    w.until("the deployment failed", |w| came(w, "vercel").len() == 1).await;
    let ready = json!({"id":"repair","target":"production","state":"READY","createdAt":ago(1)});
    replies["list_deployments 123"]["deployments"] = json!([ready]);
    vercel.says(&replies);
    vercel.looks(&mut w, "list_deployments").await;
    vercel.looks(&mut w, "list_deployments").await;
    assert!(came(&w, "vercel").is_empty());
}

#[tokio::test]
async fn service_missing_a_known_repair_on_the_next_look_does_not_revive_an_older_error() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut reply = deployments();
    let list = "list_deployments shop";
    let old = json!({"id":"old","target":"production","state":"ERROR","createdAt":ago(3)});
    let ready = json!({"id":"fixed","target":"production","state":"READY","createdAt":ago(2)});
    reply[list]["deployments"] = json!([ready, old]);
    let vercel = Service::new("vercel", deployment_tools(), &reply).await;
    let id = vercel.add(&mut w, at).await;
    vercel.looks(&mut w, "list_deployments").await;
    assert!(came(&w, "vercel").is_empty());
    host.kill();
    let new = json!({"id":"new","target":"production","state":"ERROR","createdAt":ago(1)});
    reply[list] = json!({"deployments":[old,new],"has_more":true});
    vercel.says(&reply);
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(vercel.add(&mut w, at).await, id);
    vercel.looks(&mut w, "list_deployments").await;
    let open: Vec<_> = came(&w, "vercel").iter().map(|it| it.same.as_str()).collect();
    assert_eq!(open, ["deployment new"]);
}
