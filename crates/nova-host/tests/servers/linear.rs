//! Linear with the tools that it has since December 2026: a view for the list, everything about an issue in one answer, and
//! ids where names were enough. The shapes are those of the real service, with made-up values.
use super::{
    answered::{is_answered, may, one, says},
    came::{Service, ago, came, tool},
    pressed::{is_done, is_open, labels, of, press},
    slack::talks,
    *,
};
use serde_json::Value;

const ASKED: &str = "Can you look at this today?";
const LOST: &str = "Your words were not sent";
const PAGE: usize = 50;

/// `kind` keeps ids of issues, people, states and comments apart.
fn id(kind: u8, n: usize) -> String {
    format!("{kind:08}-0000-4000-8000-{n:012}")
}

fn ada() -> Value {
    json!({"id": id(1, 1), "name": "Ada"})
}

fn bo() -> Value {
    json!({"id": id(1, 2), "name": "Bo"})
}

fn team() -> Value {
    json!({"id": id(2, 1), "name": "Shop", "key": "SHOP"})
}

/// Given to Ada by Bo.
fn issue(n: usize, minutes: i64, comments: &[Value]) -> Value {
    json!({"id": id(3, n), "createdAt": ago(minutes), "updatedAt": ago(minutes), "title": format!("The till {n}"),
        "url": format!("https://linear.app/acme/issue/SHOP-{n}/till"), "identifier": format!("SHOP-{n}"), "status": "Todo",
        "statusType": "unstarted", "team": team(), "creator": bo(), "assignee": ada(), "comments": comments})
}

fn comment(n: usize, who: &Value, body: &str, minutes: i64) -> Value {
    json!({"id": id(4, n), "createdAt": ago(minutes), "url": format!("https://linear.app/acme/issue/SHOP-25/till#comment-{n}"),
        "author": {"id": who["id"], "type": "User", "name": who["name"]}, "body": body, "isResolved": false, "replies": []})
}

/// It has no address of its own, and says nothing of whether it is settled.
fn reply(n: usize, who: &Value, body: &str, minutes: i64) -> Value {
    let mut it = comment(n, who, body, minutes);
    ["url", "isResolved", "replies"].iter().for_each(|name| _ = it.as_object_mut().unwrap().remove(*name));
    it
}

fn anew(name: &str, args: &Value, must: &[&str], reads: bool) -> Value {
    json!({"name": name, "description": name, "annotations": {"readOnlyHint": reads},
        "inputSchema": {"type": "object", "properties": args, "required": must, "additionalProperties": false}})
}

fn tools() -> Value {
    let one = |kind: &str| json!({"type": "object", "properties": {"type": {"const": kind}, "id": {"type": "string"}}});
    let text = json!({"type": "string"});
    let state = json!({"anyOf": [{"type": "object", "properties": {"id": text}, "required": ["id"]},
        {"type": "object", "properties": {"type": text}}, {"type": "object", "properties": {"name": text}}]});
    json!([
        anew("GetCurrentUser", &json!({}), &[], true),
        anew(
            "ListIssues",
            &json!({"view": {"anyOf": [one("User"), one("Team")]}, "limit": {"type": "integer", "maximum": PAGE},
                "orderBy": {"type": "string", "enum": ["createdAt", "updatedAt"]}, "select": {"type": "object"}}),
            &["view"],
            true
        ),
        anew("QueryIssueActivity", &json!({"issue": text}), &["issue"], true),
        anew("SuggestIssueProperties", &json!({"field": text, "scope": one("Team")}), &["field", "scope"], true),
        anew("UpdateIssue", &json!({"id": text, "title": text, "state": state}), &["id"], false),
        anew("PostComment", &json!({"body": text, "target": {"anyOf": [one("Issue")]}}), &["body", "target"], false),
    ])
}

/// These tools with one of them otherwise.
fn instead(new: &Value) -> Value {
    let mut all = tools();
    for it in all.as_array_mut().unwrap().iter_mut().filter(|it| it["name"] == new["name"]) {
        it.clone_from(new);
    }
    all
}

fn state(n: usize, name: &str, kind: &str) -> Value {
    json!({"id": id(5, n), "type": "WorkflowState", "name": name, "stateType": kind, "position": n, "team": team()})
}

fn there(issues: &[Value]) -> Value {
    let states = [
        state(1, "Todo", "unstarted"),
        state(2, "In Review", "started"),
        state(3, "In Progress", "started"),
        state(4, "Done", "completed"),
    ];
    let mut me = ada();
    (me["timezone"], me["status"]) = ("Europe/London".into(), "active".into());
    json!({"GetCurrentUser": {"user": me}, "ListIssues": {"issues": issues},
        "SuggestIssueProperties": {"options": states, "pageInfo": {"skip": 0, "limit": 25, "totalCount": 4, "hasMore": false}}})
}

/// Everything that Nova wants to know, in one call.
fn asks_for_all() -> Value {
    let said = json!({"id": true, "body": true, "author": true, "createdAt": true});
    let mut first = said.clone();
    (first["url"], first["isResolved"], first["replies"]) = (true.into(), true.into(), json!({"select": said}));
    json!({"view": {"type": "User", "userId": ada()["id"], "facet": "assigned"}, "limit": PAGE, "orderBy": "updatedAt",
        "select": {"id": true, "identifier": true, "title": true, "url": true, "status": true, "statusType": true,
            "createdAt": true, "updatedAt": true, "assignee": true, "creator": true, "team": true,
            "comments": {"limit": 20, "select": first}}})
}

fn went(w: &Window, id: ServerId) -> Vec<(&str, Went)> {
    w.servers[&id].brings.iter().map(|it| (&*it.what, it.went.clone())).collect()
}

fn has(w: &Window, title: &str) -> bool {
    came(w, "linear").iter().any(|it| it.title == title)
}

/// It took them, or says why not.
fn ended(w: &Window, card: DecisionId) -> bool {
    is_done(w, card) || is_open(w, card) && !of(w, card).came.is_empty()
}

/// The tools of the service are others from now on.
fn turns(linear: &Service, tools: &Value) {
    fs::write(linear.shop.at.path().join("tools.json"), tools.to_string()).unwrap();
}

/// What the Inbox keeps of this issue itself.
async fn kept(w: &mut Window, name: &str) -> String {
    let id = talks(w, "").await.iter().find(|it| it.title.starts_with(name)).unwrap().id;
    let had = w.got.len();
    w.send(Up::Get { id: 72, get: Get::Inbox(brain::AskBrain::Talk(id)) });
    w.until("the talk", |w| w.got.len() > had).await;
    let Some(Got::Inbox(brain::GotBrain::Talk { entries, .. })) = w.got.last() else { panic!("{:?}", w.got.last()) };
    entries[0].text.clone()
}

/// It is connected anew, and what came stays where it is.
async fn again(w: &mut Window, id: ServerId) {
    w.ok(Act::Server(DoServer::Try { id })).await;
    works(w, id).await;
}

#[tokio::test]
async fn issues_and_all_that_was_said_on_them_come_with_one_call() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut asked = comment(1, &bo(), ASKED, 9);
    asked["replies"] = json!([reply(2, &ada(), "Which till?", 8), reply(3, &bo(), "The left one", 7)]);
    let mut settled = comment(4, &bo(), "Is it on?", 6);
    settled["isResolved"] = true.into();
    settled["replies"] = json!([reply(5, &bo(), "Yes, it is", 5)]);
    // Another Ada, whose words are none of mine.
    let other = json!({"id": id(1, 3), "name": "Ada"});
    let all = [asked, settled, comment(6, &other, "I am the other Ada", 4)];
    let (mut done, mut others) = (issue(26, 20, &[]), issue(27, 20, &[comment(7, &bo(), "Not for me", 3)]));
    (done["status"], done["statusType"]) = ("Done".into(), "completed".into());
    others["assignee"] = bo();
    let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &all), done, others])).await;
    let id = linear.add(&mut w, at).await;
    w.until("all of it", |w| came(w, "linear").len() == 4).await;
    linear.looks(&mut w, "ListIssues").await;
    let cards: Vec<_> = came(&w, "linear").into_iter().map(|it| (&*it.from, &*it.title, &*it.why)).collect();
    let on = "On SHOP-25 The till 25";
    let issue_is = ("Bo", "The till 25", "SHOP-25, assigned to you");
    assert_eq!(
        cards,
        [("Ada", "I am the other Ada", on), ("Bo", "The left one", on), ("Bo", ASKED, on), issue_is],
        "neither mine, nor what is settled, done or somebody else's"
    );
    let url = |title: &str| came(&w, "linear").iter().find(|it| it.title == title).unwrap().url.clone().unwrap();
    assert_eq!(url("The till 25"), "https://linear.app/acme/issue/SHOP-25/till");
    assert_eq!([url(ASKED), url("The left one")], ["https://linear.app/acme/issue/SHOP-25/till#comment-1"; 2]);
    assert!(linear.told("ListIssues").iter().all(|it| *it == asks_for_all()), "{:?}", linear.told("ListIssues"));
    assert_eq!(linear.shop.times("call GetCurrentUser"), 1, "who I am does not change with each look");
    let teams: Vec<_> = linear.told("SuggestIssueProperties");
    assert!(teams.iter().all(|it| *it == json!({"field": "state", "scope": {"type": "Team", "id": team()["id"]}})));
    assert_eq!(went(&w, id), [("me", Went::Well), ("issues", Went::Well), ("comments", Went::Well)]);

    // What is settled there meanwhile needs nobody, and with nothing given to me nothing went wrong.
    let mut all = all;
    all[0]["isResolved"] = true.into();
    linear.says(&there(&[issue(25, 10, &all)]));
    w.until("it is settled", |w| came(w, "linear").len() == 2 && !has(w, ASKED)).await;
    linear.says(&there(&[]));
    w.until("the issue is over", |w| !has(w, "The till 25")).await;
    linear.looks(&mut w, "ListIssues").await;
    assert!(went(&w, id).iter().all(|it| it.1 == Went::Well), "{:?}", went(&w, id));
    assert_eq!(linear.told("PostComment").len() + linear.told("UpdateIssue").len(), 0, "it only read");
}

/// The issue has its name for people, and an id for the tool.
#[tokio::test]
async fn my_answer_goes_to_the_issue_once_whatever_the_line_does() {
    for (behaves, there_is) in [("", true), ("hangs-up", true), ("hangs-up-first", false), ("refuses", false)] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &[comment(1, &bo(), ASKED, 9)])])).await;
        let server = linear.add(&mut w, at).await;
        w.until("the question", |w| has(w, ASKED)).await;
        assert_eq!((one(&w, ASKED).replies, &one(&w, ASKED).there), (true, &Some((server, "SHOP-25".into()))));
        may(&mut w, server, May::Presses).await;
        linear.shop.behave(&format!("only-listed\n{behaves}"));
        w.ok(says(one(&w, ASKED).id, "Yes, at four")).await;
        let lost = |w: &Window| w.decisions.iter().any(|it| it.title == LOST);
        w.until(behaves, |w| is_answered(w, ASKED) || lost(w)).await;
        assert_eq!((is_answered(&w, ASKED), lost(&w)), (there_is, !there_is), "{behaves}");
        linear.looks(&mut w, "ListIssues").await;
        let said = json!({"body": "Yes, at four", "target": {"type": "Issue", "id": id(3, 25)}});
        assert_eq!(linear.told("PostComment"), [said], "{behaves}");
        assert!(!has(&w, "Yes, at four"), "what I said is no news");
    }
}

/// Twenty comments come at most, so nobody can say that mine is not among the others.
#[tokio::test]
async fn an_answer_that_nobody_can_look_for_is_not_called_lost() {
    for behaves in ["hangs-up", "gateway"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut all: Vec<_> = (2..=21).map(|n| comment(n, &ada(), "So it is", 60)).collect();
        all.insert(0, comment(1, &bo(), ASKED, 9));
        let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &all)])).await;
        let id = linear.add(&mut w, at).await;
        w.until("the question", |w| has(w, ASKED)).await;
        let cut = Went::Lacks(vec!["comments beyond 20 of an issue".into()]);
        w.until("it says what is cut", |w| went(w, id).contains(&("comments", cut.clone()))).await;
        may(&mut w, id, May::Presses).await;
        linear.shop.behave(&format!("only-listed\n{behaves}"));
        w.ok(says(one(&w, ASKED).id, "Yes")).await;
        let unknown = "Nobody can say whether your words were sent";
        w.until(behaves, |w| w.decisions.iter().any(|it| it.title == unknown)).await;
        assert_eq!(linear.told("PostComment").len(), 1);
    }
}

#[tokio::test]
async fn an_issue_is_begun_and_done_there_once_and_put_back_as_it_was() {
    for (label, to) in [("Start", 3), ("Done there", 4)] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &[])])).await;
        let server = linear.add(&mut w, at).await;
        w.until("its card", |w| has(w, "The till 25")).await;
        may(&mut w, server, May::Presses).await;
        let card = one(&w, "The till 25").id;
        assert_eq!(labels(of(&w, card)), ["Done", "Start", "Done there"]);
        w.ok(press(&w, card, label)).await;
        w.until("it is so there", |w| is_done(w, card)).await;
        w.ok(Act::Undo { decision: card }).await;
        w.until("it is back", |w| is_open(w, card)).await;
        let sets = |state: usize| json!({"id": id(3, 25), "state": {"id": id(5, state)}});
        assert_eq!((linear.told("UpdateIssue"), &*of(&w, card).came), (vec![sets(to), sets(1)], ""), "{label}");

        // Somebody else was there meanwhile, before a press and before an Undo.
        linear.sets(&id(3, 25), "In Review");
        w.until("it is begun", |w| labels(of(w, card)) == ["Done", "Done there"]).await;
        linear.sets(&id(3, 25), "Todo");
        w.until("it is not", |w| labels(of(w, card)).len() == 3).await;
        w.ok(press(&w, card, label)).await;
        w.until("it is so there", |w| is_done(w, card)).await;
        linear.sets(&id(3, 25), "In Review");
        w.ok(Act::Undo { decision: card }).await;
        w.until("why not", |w| is_open(w, card)).await;
        assert_eq!(of(&w, card).came, "It is In Review there now.");
        assert_eq!(linear.told("UpdateIssue").len(), 3, "{label}");
    }
}

/// The card was made with the old tools, and what stands behind it was, too.
#[tokio::test]
async fn what_came_with_the_old_tools_stands_once_and_is_still_answered_at_its_issue() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let said = comment(1, &bo(), ASKED, 9);
    let mut new = issue(25, 10, std::slice::from_ref(&said));
    let mut old = new.clone();
    (old["id"], old["team"], old["createdBy"], old["assignee"]) =
        ("SHOP-25".into(), "Shop".into(), "Bo".into(), "Ada".into());
    ["identifier", "comments", "creator"].iter().for_each(|name| _ = old.as_object_mut().unwrap().remove(*name));
    let text = [("issueId", "string"), ("body", "string")];
    let before = json!([
        tool("list_issues", &[("assignee", "string"), ("limit", "number")], &[], true),
        tool("list_comments", &[("issueId", "string")], &["issueId"], true),
        tool("get_issue", &[("id", "string")], &["id"], true),
        tool("list_issue_statuses", &[("team", "string")], &["team"], true),
        tool("save_issue", &[("id", "string"), ("state", "string")], &[], false),
        tool("create_comment", &text, &["issueId", "body"], false),
    ]);
    let states = json!([{"name": "Todo", "type": "unstarted"}, {"name": "In Progress", "type": "started"}, {"name": "Done", "type": "completed"}]);
    let mut had = json!({"id": id(4, 1), "body": ASKED, "createdAt": said["createdAt"], "author": {"name": "Bo"}});
    had["url"] = said["url"].clone();
    let answers = json!({"list_issues": {"issues": [old]}, "list_comments": [had], "get_issue": old, "list_issue_statuses": states});
    let linear = Service::new("linear", before, &answers).await;
    let server = linear.add(&mut w, at).await;
    w.until("both", |w| came(w, "linear").len() == 2).await;
    may(&mut w, server, May::Presses).await;
    let cards = |w: &Window| -> Vec<DecisionId> { came(w, "linear").iter().map(|it| it.id).collect() };
    let (first, asked, till) = (cards(&w), one(&w, ASKED).id, one(&w, "The till 25").id);

    fs::write(linear.shop.at.path().join("tools.json"), tools().to_string()).unwrap();
    new["updatedAt"] = ago(0).into();
    linear.says(&there(&[new]));
    again(&mut w, server).await;
    linear.looks(&mut w, "ListIssues").await;
    assert_eq!(cards(&w), first, "each stands once, and it is the same one");
    w.ok(press(&w, till, "Start")).await;
    w.until("it is begun there", |w| is_done(w, till)).await;
    w.ok(says(asked, "Yes")).await;
    w.until("it is answered", |w| is_answered(w, ASKED)).await;
    assert_eq!(linear.told("UpdateIssue"), [json!({"id": id(3, 25), "state": {"id": id(5, 3)}})]);
    let target = json!({"type": "Issue", "id": id(3, 25)});
    assert_eq!(linear.told("PostComment"), [json!({"body": "Yes", "target": target})]);
    assert_eq!(linear.told("save_issue").len() + linear.told("create_comment").len(), 0);
}

/// A page has fifty. The next one is asked for only where the tool says that it takes the word, and else it is said that
/// something is cut, and nothing is over because it is not in the list.
#[tokio::test]
async fn more_than_a_page_comes_when_one_can_ask_for_it_and_else_nothing_is_taken_for_over() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let all: Vec<_> = (1..=60).map(|n| issue(n, n as i64, &[])).collect();
    let linear = Service::new("linear", tools(), &there(&all)).await;
    let id = linear.add(&mut w, at).await;
    let cut = Went::Lacks(vec!["issues beyond the newest 50".into()]);
    w.until("a page", |w| came(w, "linear").len() == PAGE).await;
    assert!(went(&w, id).contains(&("issues", cut)), "{:?}", went(&w, id));
    let turned: Vec<_> = all.iter().rev().cloned().collect();
    linear.says(&there(&turned));
    w.until("the others", |w| came(w, "linear").len() == 60).await;

    let mut list = tools()[1].clone();
    list["inputSchema"]["properties"]["offset"] = json!({"type": "integer"});
    fs::write(linear.shop.at.path().join("tools.json"), instead(&list).to_string()).unwrap();
    linear.says(&there(&all[1..]));
    again(&mut w, id).await;
    w.until("the first is over", |w| came(w, "linear").len() == 59).await;
    assert!(went(&w, id).contains(&("issues", Went::Well)), "{:?}", went(&w, id));
    let pages = linear.told("ListIssues");
    let next = pages.iter().filter(|it| it.get("offset").is_some());
    assert!(next.clone().count() > 0 && next.clone().all(|it| it["offset"] == PAGE));
}

/// No news about an issue is no word that it is over.
#[tokio::test]
async fn an_answer_that_nobody_can_read_ends_nothing_and_a_field_that_is_missing_costs_only_itself() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &[])])).await;
    let id = linear.add(&mut w, at).await;
    w.until("its card", |w| has(w, "The till 25")).await;
    let mut odd = there(&[]);
    for says in [json!("Too many requests. Try again in a minute."), json!({"page": {}, "rows": []})] {
        odd["ListIssues"] = says;
        linear.says(&odd);
        let strange = Went::Strange(vec!["issues".into()]);
        w.until("it says so", |w| went(w, id).contains(&("issues", strange.clone()))).await;
        linear.looks(&mut w, "ListIssues").await;
        assert!(has(&w, "The till 25"));
        linear.says(&there(&[issue(25, 10, &[])]));
        w.until("it is well again", |w| went(w, id).contains(&("issues", Went::Well))).await;
    }
    let mut bare = issue(26, 5, &[]);
    for name in ["url", "status", "statusType", "team", "creator", "assignee", "comments", "createdAt"] {
        bare.as_object_mut().unwrap().remove(name);
    }
    linear.says(&there(&[bare]));
    w.until("what there is of it", |w| has(w, "The till 26")).await;
    let it = one(&w, "The till 26");
    assert_eq!((labels(it), &*it.from), (vec!["Done"], "Linear"));
}

/// The list of one person is never asked for with the sign-in of another.
#[tokio::test]
async fn who_signs_in_anew_is_asked_for_anew() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &[])])).await;
    let id = linear.add(&mut w, at).await;
    w.until("mine", |w| has(w, "The till 25")).await;
    let mut other = issue(26, 5, &[comment(1, &ada(), ASKED, 4)]);
    other["assignee"] = bo();
    let mut now = there(&[other]);
    now["GetCurrentUser"]["user"] = bo();
    w.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    linear.says(&now);
    w.ok(Act::Server(DoServer::Switch { id, on: true })).await;
    w.until("what is Bo's", |w| has(w, "The till 26") && has(w, ASKED) && !has(w, "The till 25")).await;
    assert_eq!(linear.told("ListIssues").last().unwrap()["view"]["userId"], bo()["id"]);
}

/// What Nova does not know is never guessed. It is said which word that is, also of a tool that nobody pressed yet.
#[tokio::test]
async fn a_word_that_nova_does_not_know_is_named_and_the_rest_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let wants = |tool: usize, word: &str| {
        let mut new = tools()[tool].clone();
        new["inputSchema"]["properties"][word] = json!({"type": "string"});
        new["inputSchema"]["required"].as_array_mut().unwrap().push(word.into());
        instead(&new)
    };
    let known = |tool: usize, word: &str, kind: &str| {
        let mut new = tools()[tool].clone();
        new["inputSchema"]["properties"][word] = json!({"type": kind});
        instead(&new)
    };
    let all = [issue(25, 10, &[comment(1, &bo(), ASKED, 9)])];
    let named = |what: &'static str, word: &str| (what, Went::Wants(vec![word.into()]));
    for (tools, tells, answers, buttons) in [
        (wants(1, "region"), named("issues", "region"), false, 0),
        // The word is the old one, and what it takes is not.
        (known(1, "view", "string"), named("issues", "view"), false, 0),
        (wants(5, "audience"), named("answers", "audience"), false, 3),
        (known(5, "target", "string"), named("answers", "target"), false, 3),
        (wants(4, "why"), named("states", "why"), true, 1),
        (known(4, "state", "string"), ("issues", Went::Well), true, 3),
        (wants(3, "why"), named("states", "why"), true, 1),
    ] {
        let linear = Service::new("linear", tools.clone(), &there(&all)).await;
        let id = linear.add(&mut w, at).await;
        w.until("what it wants", |w| went(w, id).contains(&tells)).await;
        if buttons > 0 {
            w.until("the rest", |w| came(w, "linear").len() == 2).await;
            let it = one(&w, "The till 25");
            assert_eq!((it.replies, it.choices.len()), (answers, buttons), "{tells:?}");
        } else {
            assert!(came(&w, "linear").is_empty());
        }
        w.ok(Act::Server(DoServer::Drop { id })).await;
        w.until("it is gone", |w| came(w, "linear").is_empty()).await;
    }
}

/// Not being in a list that is cut says nothing. That it stands in it as done does.
#[tokio::test]
async fn an_issue_that_is_done_there_goes_also_when_i_have_more_than_a_page() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut all: Vec<_> = (1..=60).map(|n| issue(n, n as i64, &[])).collect();
    let linear = Service::new("linear", tools(), &there(&all)).await;
    linear.add(&mut w, at).await;
    w.until("a page", |w| came(w, "linear").len() == PAGE).await;
    (all[0]["status"], all[0]["statusType"], all[0]["updatedAt"]) = ("Done".into(), "completed".into(), ago(0).into());
    linear.says(&there(&all));
    w.until("the first is over", |w| !has(w, "The till 1")).await;
    linear.looks(&mut w, "ListIssues").await;
    assert_eq!(came(&w, "linear").len(), PAGE - 1, "and none whose name only begins like that one");
}

/// Others were touched after it, so it is not on the first page any more. Its buttons look on, where that can be asked for,
/// and else say what is so.
#[tokio::test]
async fn a_card_of_an_issue_that_is_further_down_does_what_its_buttons_say_or_tells_why_not() {
    let mut further = tools()[1].clone();
    further["inputSchema"]["properties"]["offset"] = json!({"type": "integer"});
    let why = "SHOP-1 is not among your newest 50 issues, so Nova cannot see how it stands.";
    for (tools, says, sets) in [(tools(), why, 0), (instead(&further), "", 1)] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut all: Vec<_> = (1..=130).map(|n| issue(n, n as i64, &[])).collect();
        let linear = Service::new("linear", tools, &there(&all)).await;
        let id = linear.add(&mut w, at).await;
        w.until("its card", |w| has(w, "The till 1")).await;
        may(&mut w, id, May::Presses).await;
        all.rotate_left(1);
        linear.says(&there(&all));
        w.until("the next one", |w| has(w, "The till 51")).await;
        linear.looks(&mut w, "ListIssues").await;
        let card = one(&w, "The till 1").id;
        assert_eq!(labels(of(&w, card)), ["Done", "Start", "Done there"]);
        w.ok(press(&w, card, "Done there")).await;
        w.until("it ended", |w| ended(w, card)).await;
        assert_eq!((&*of(&w, card).came, linear.told("UpdateIssue").len()), (says, sets));
        assert!(linear.told("ListIssues").iter().all(|it| it["limit"] == PAGE), "a page at a time");
    }
}

/// The new tool brings a description only where it says that it can. What the Inbox has of it already stays.
#[tokio::test]
async fn what_an_issue_says_stays_when_the_new_tools_do_not_bring_it() {
    let yes = json!({"type": "boolean"});
    let mut more = tools()[1].clone();
    more["inputSchema"]["properties"]["select"] = json!({"anyOf": [{"type": "null"},
        {"type": "object", "properties": {"id": yes, "description": yes, "priority": yes, "project": yes}}]});
    let was = "It gives too much back.\nStatus: Todo\nPriority: High\nProject: Tills";
    for (tools, asked, now) in [
        (tools(), Value::Null, "It gives too much back.\nStatus: In Review\nPriority: High\nProject: Tills"),
        (instead(&more), true.into(), "It gives too little back.\nStatus: In Review\nPriority: Low\nProject: Tills"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut it = issue(25, 10, &[]);
        (it["description"], it["priority"], it["project"]) =
            ("It gives too much back.".into(), json!({"value": 2, "name": "High"}), "Tills".into());
        let mut old = it.clone();
        (old["id"], old["team"]) = ("SHOP-25".into(), "Shop".into());
        let answers = json!({"list_issues": {"issues": [old]}, "list_comments": []});
        let linear = Service::new("linear", super::came::linear_tools(), &answers).await;
        let id = linear.add(&mut w, at).await;
        w.until("its card", |w| has(w, "The till 25")).await;
        assert_eq!(kept(&mut w, "SHOP-25").await, was);

        turns(&linear, &tools);
        (it["description"], it["priority"]) = ("It gives too little back.".into(), json!({"value": 4, "name": "Low"}));
        (it["status"], it["statusType"], it["updatedAt"]) = ("In Review".into(), "started".into(), ago(0).into());
        linear.says(&there(&[it]));
        again(&mut w, id).await;
        linear.looks(&mut w, "ListIssues").await;
        assert_eq!(kept(&mut w, "SHOP-25").await, now);
        let select = linear.told("ListIssues").pop().unwrap()["select"].take();
        assert!(["description", "priority", "project"].iter().all(|name| select[*name] == asked), "{select}");
    }
}

/// What I answer is there as it was, and others wrote after it. When all that was said is there and it is not, it is gone.
#[tokio::test]
async fn a_question_is_answered_also_when_many_wrote_after_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut all = vec![comment(1, &bo(), ASKED, 9), comment(30, &bo(), "And the other one?", 9)];
    let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &all)])).await;
    let id = linear.add(&mut w, at).await;
    w.until("the questions", |w| has(w, ASKED) && has(w, "And the other one?")).await;
    may(&mut w, id, May::Presses).await;
    // The newest first.
    for n in 2..=21 {
        all.insert(0, comment(n, &bo(), &format!("And {n}"), 8));
    }
    linear.says(&there(&[issue(25, 10, &all)]));
    w.until("the others", |w| has(w, "And 21")).await;
    assert!(one(&w, ASKED).replies);
    w.ok(says(one(&w, ASKED).id, "Yes")).await;
    let lost = |w: &Window| w.decisions.iter().find(|it| it.title == LOST).map(|it| it.why.clone());
    w.until("it ended", |w| is_answered(w, ASKED) || lost(w).is_some()).await;
    assert_eq!((lost(&w), linear.told("PostComment").len()), (None, 1));

    all.truncate(3);
    linear.says(&there(&[issue(25, 10, &all)]));
    linear.looks(&mut w, "ListIssues").await;
    w.ok(says(one(&w, "And the other one?").id, "No")).await;
    w.until("it is gone", |w| lost(w).is_some()).await;
    assert_eq!(lost(&w).unwrap(), "No\nWhat you answer was changed there, or is gone.");
    assert_eq!(linear.told("PostComment").len(), 1);
}

/// It said no, clearly, and nothing went there. That is known, however many comments there are.
#[tokio::test]
async fn words_that_it_refused_are_not_called_unknown() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut all: Vec<_> = (2..=21).map(|n| comment(n, &ada(), "So it is", 60)).collect();
    all.insert(0, comment(1, &bo(), ASKED, 9));
    let linear = Service::new("linear", tools(), &there(&[issue(25, 10, &all)])).await;
    let id = linear.add(&mut w, at).await;
    w.until("the question", |w| has(w, ASKED)).await;
    may(&mut w, id, May::Presses).await;
    linear.shop.behave("only-listed\nrefuses");
    w.ok(says(one(&w, ASKED).id, "Yes")).await;
    let trouble =
        |w: &Window| w.decisions.iter().find(|it| it.source == "trouble").map(|it| (it.title.clone(), it.why.clone()));
    w.until("it ended", |w| trouble(w).is_some()).await;
    assert_eq!(trouble(&w).unwrap(), (LOST.into(), "Yes\nYou may only read here".into()));
}

/// That is no word about what states there are: the buttons stand, and a press says what the service said.
#[tokio::test]
async fn a_list_of_states_that_does_not_load_takes_no_button_and_is_not_called_empty() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut says = there(&[issue(25, 10, &[])]);
    let linear = Service::new("linear", tools(), &says).await;
    let id = linear.add(&mut w, at).await;
    w.until("its card", |w| has(w, "The till 25")).await;
    may(&mut w, id, May::Presses).await;
    let card = one(&w, "The till 25").id;
    says["ListIssues"]["issues"] = json!([issue(25, 10, &[]), issue(26, 1, &[])]);
    let states = says["SuggestIssueProperties"].take();
    says["SuggestIssueProperties"] = json!({"refuses": "Too many requests"});
    linear.says(&says);
    w.until("a new one comes all the same", |w| has(w, "The till 26")).await;
    linear.looks(&mut w, "ListIssues").await;
    assert_eq!(labels(of(&w, card)), ["Done", "Start", "Done there"]);
    w.ok(press(&w, card, "Start")).await;
    w.until("it ended", |w| ended(w, card)).await;
    assert_eq!((&*of(&w, card).came, linear.told("UpdateIssue").len()), ("Too many requests", 0));
    says["SuggestIssueProperties"] = states;
    linear.says(&says);
    w.until("its buttons, too", |w| labels(one(w, "The till 26")).len() == 3).await;
    says["ListIssues"]["issues"] = json!([]);
    linear.says(&says);
    w.until("they are over", |w| came(w, "linear").is_empty()).await;
}

/// The list of its tools changes while Nova runs, and what reads goes on as before. So only the refusal shows it.
#[tokio::test]
async fn a_tool_that_wants_more_while_nova_runs_is_told_after_it_refused() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let all = [issue(25, 10, &[comment(1, &bo(), ASKED, 9)])];
    for (tool, what) in [(5, "answers"), (4, "states")] {
        let linear = Service::new("linear", tools(), &there(&all)).await;
        let id = linear.add(&mut w, at).await;
        w.until("the question", |w| has(w, ASKED) && has(w, "The till 25")).await;
        may(&mut w, id, May::Presses).await;
        // The line to it is another one after that, and this one stays.
        linear.looks(&mut w, "ListIssues").await;
        let mut new = tools()[tool].clone();
        new["inputSchema"]["properties"]["audience"] = json!({"type": "string"});
        new["inputSchema"]["required"].as_array_mut().unwrap().push("audience".into());
        turns(&linear, &instead(&new));
        linear.looks(&mut w, "ListIssues").await;
        let does =
            if tool == 5 { says(one(&w, ASKED).id, "Yes") } else { press(&w, one(&w, "The till 25").id, "Start") };
        w.ok(does).await;
        w.until("it is told", |w| went(w, id).contains(&(what, Went::Wants(vec!["audience".into()])))).await;
        w.ok(Act::Server(DoServer::Drop { id })).await;
        w.until("it is gone", |w| came(w, "linear").is_empty()).await;
    }
}

/// There is no field for an answer then, and somebody has to say why.
#[tokio::test]
async fn a_tool_for_answers_that_says_it_destroys_is_not_used_and_that_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut post = tools()[5].clone();
    post["annotations"]["destructiveHint"] = true.into();
    let all = [issue(25, 10, &[comment(1, &bo(), ASKED, 9)])];
    let linear = Service::new("linear", instead(&post), &there(&all)).await;
    let id = linear.add(&mut w, at).await;
    w.until("the question", |w| has(w, ASKED)).await;
    assert!(!one(&w, ASKED).replies);
    w.until("it is told", |w| went(w, id).contains(&("answers", Went::Changes))).await;
}

/// The old tools go while Nova runs, and nobody presses anything.
#[tokio::test]
async fn new_tools_are_found_while_nova_runs() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let linear = Service::linear(&[super::came::issue(12, 10)], &json!([])).await;
    linear.add(&mut w, at).await;
    w.until("the old", |w| came(w, "linear").len() == 1).await;
    turns(&linear, &tools());
    linear.says(&there(&[issue(25, 10, &[])]));
    w.until("the new", |w| has(w, "The till 25") && came(w, "linear").len() == 1).await;
}
