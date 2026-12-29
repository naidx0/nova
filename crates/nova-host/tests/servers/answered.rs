//! What the person answers at a service: it is there once, and only their own press puts it there.
use super::{
    came::{Service, ago, came, issue, linear_tools, tool},
    sign_in::Orchard,
    *,
};
use nova_model::servers::Login;
use serde_json::Value;

const FIRST: &str = "Can you look at this today?";

fn asked() -> Value {
    json!({"id": "c1", "body": FIRST, "createdAt": ago(3), "author": {"name": "Ada"}})
}

fn says(decision: DecisionId, text: &str) -> Act {
    Act::Control(DoControl::Reply { decision, text: text.into() })
}

async fn may(w: &mut Window, id: ServerId, may: May) {
    w.ok(Act::Server(DoServer::May { id, may })).await;
}

fn one<'a>(w: &'a Window, about: &str) -> &'a Decision {
    w.decisions.iter().filter(|it| it.title == about).max_by_key(|it| it.made).unwrap()
}

fn is_answered(w: &Window, about: &str) -> bool {
    matches!(&one(w, about).state, Decided::Handled { how, .. } if how == "You answered it.")
}

/// Linear with Ada's question in it, and its card.
async fn linear(w: &mut Window, at: &Path) -> (Service, ServerId, DecisionId) {
    let linear = Service::linear(&[issue(12, 10)], &json!([asked()])).await;
    let id = linear.add(w, at).await;
    w.until("the question", |w| came(w, "linear").len() == 2).await;
    (linear, id, one(w, FIRST).id)
}

#[tokio::test]
async fn my_answer_is_there_once_and_an_agent_can_still_change_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    let it = one(&w, FIRST);
    assert_eq!((it.replies, &it.there, &*it.whole), (true, &Some((id, "PAY-12".into())), FIRST));

    // Nova has only read there so far, whoever asks.
    assert_eq!(w.no(says(card, "Yes")).await, NoCode::Forbidden);
    may(&mut w, id, May::Presses).await;
    let thread = w.thread().await;
    assert_eq!(answer(&mut w, thread, "servers").await, "Servers: linear (list_issues, list_comments)");
    let use_it = r#"use linear create_comment {"issueId": "PAY-12", "body": "From an agent"}"#;
    assert!(answer(&mut w, thread, use_it).await.starts_with("No: "));
    assert_eq!(linear.shop.times("call create_comment"), 0);

    // Two windows, and a press in each at the same moment.
    let mut other = Window::open(at);
    other.until("the card", |w| !came(w, "linear").is_empty()).await;
    let (a, b) = tokio::join!(w.act(says(card, "Yes, at four")), other.act(says(card, "Yes, at four")));
    assert_eq!([&a, &b].into_iter().filter(|it| **it == Outcome::Ok).count(), 1, "{a:?} {b:?}");
    w.until("it is there", |w| is_answered(w, FIRST)).await;
    linear.looks(&mut w, "list_issues").await;
    let said: Vec<_> = linear.shop.log().into_iter().filter(|line| line.contains("create_comment")).collect();
    assert_eq!(said, [r#"call create_comment {"body":"Yes, at four","issueId":"PAY-12"}"#]);
    assert_eq!(came(&w, "linear").len(), 1, "it does not come back, and what I said is no news");

    // On the issue itself, and one that the service refuses.
    let issue = came(&w, "linear")[0].id;
    assert!(came(&w, "linear")[0].whole.is_empty());
    linear.shop.behave("only-listed\nrefuses");
    w.ok(says(issue, "I begin")).await;
    w.until("why not", |w| w.decisions.iter().any(|it| it.title == "Your words were not sent")).await;
    let why = &one(&w, "Your words were not sent").why;
    assert_eq!(why, "I begin\nYou may only read here");
    assert!(!w.decisions.iter().any(|it| it.id == issue && it.busy));
    may(&mut w, id, May::Reads).await;
    assert_eq!(w.no(says(issue, "Again")).await, NoCode::Forbidden, "taken back is taken back");
}

/// Nobody heard whether it is there. It is looked for, and never sent again.
#[tokio::test]
async fn an_answer_that_nobody_heard_of_is_looked_for_and_not_sent_twice() {
    for (behaves, there) in [("hangs-up", true), ("hangs-up-first", false)] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let (linear, id, card) = linear(&mut w, at).await;
        may(&mut w, id, May::Presses).await;
        linear.shop.behave(&format!("only-listed\n{behaves}"));
        w.ok(says(card, "Yes")).await;
        let lost = |w: &Window| w.decisions.iter().any(|it| it.title == "Your words were not sent");
        w.until(behaves, |w| is_answered(w, FIRST) || lost(w)).await;
        assert_eq!((is_answered(&w, FIRST), lost(&w)), (there, !there), "{behaves}");
        assert_eq!(linear.shop.times("call create_comment"), 1, "{behaves}");
        if !there {
            // Only a press sends it once more.
            linear.shop.behave("only-listed");
            let again = one(&w, "Your words were not sent").press(0).unwrap();
            w.ok(again).await;
            w.until("the second time", |_| linear.shop.times("call create_comment") == 2).await;
            linear.looks(&mut w, "list_issues").await;
            assert_eq!(linear.shop.times("call create_comment"), 2);
        }
    }
}

#[tokio::test]
async fn service_a_confirmed_retry_closes_the_original_question_even_after_restart() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    let delayed = says(card, "Yes");
    linear.shop.behave("only-listed\nhangs-up-first");
    w.ok(says(card, "Yes")).await;
    let failed = "Your words were not sent";
    w.until("the first attempt missed", |w| w.decisions.iter().any(|it| it.title == failed)).await;
    assert_eq!(linear.shop.times("call create_comment"), 1);
    linear.shop.behave("only-listed");
    w.ok(one(&w, failed).press(0).unwrap()).await;
    w.until("the retry has finished", |w| !one(w, failed).busy && linear.shop.times("call create_comment") == 2).await;
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    may(&mut w, id, May::Presses).await;
    linear.looks(&mut w, "list_issues").await;
    assert_ne!(w.act(delayed).await, Outcome::Ok);
    assert!(is_answered(&w, FIRST));
    assert!(!one(&w, FIRST).replies);
    assert_eq!(linear.shop.times("call create_comment"), 2);
}

/// What I answer was written anew, and later taken away.
#[tokio::test]
async fn an_answer_goes_to_the_words_that_i_read_or_nowhere() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    let issues = json!({"issues": [issue(12, 0)]});
    let mut other = asked();
    other["body"] = "Can you look at this by four?".into();
    linear.says(&json!({"list_issues": issues, "list_comments": [other]}));
    w.until("the new words", |w| w.decisions.iter().any(|it| it.id == card && it.title.ends_with("by four?"))).await;
    w.ok(says(card, "Yes")).await;
    w.until("the answer to them", |w| is_answered(w, "Can you look at this by four?")).await;

    let second = json!({"id": "c2", "body": "And the other one?", "createdAt": ago(1), "author": {"name": "Ada"}});
    linear.says(&json!({"list_issues": issues, "list_comments": [second]}));
    w.until("one more", |w| came(w, "linear").iter().any(|it| it.title == "And the other one?")).await;
    linear.says(&json!({"list_issues": issues, "list_comments": []}));
    let card = one(&w, "And the other one?").id;
    w.ok(says(card, "Yes")).await;
    w.until("nobody asks that any more", |w| w.decisions.iter().any(|it| it.title == "Your words were not sent")).await;
    assert!(one(&w, "Your words were not sent").why.ends_with("What you answer was changed there, or is gone."));
    assert_eq!(linear.shop.times("call create_comment"), 1);
}

#[tokio::test]
async fn an_engine_that_dies_while_it_answers_sends_nothing_twice() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    linear.shop.behave("only-listed\nhang-write");
    w.ok(says(card, "Yes")).await;
    w.until("it is on its way", |_| linear.shop.times("call create_comment") == 1).await;
    host.kill();
    linear.shop.behave("only-listed");
    host.start_again();
    let mut w = Window::open(at);
    // The pretend key store forgets with its engine.
    assert_eq!(linear.add(&mut w, at).await, id);
    w.until("it was found there", |w| is_answered(w, FIRST)).await;
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(linear.shop.times("call create_comment"), 1);
}

#[tokio::test]
async fn there_is_no_answer_where_nova_does_not_know_the_tool_or_it_destroys() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let body = [("issueId", "string"), ("body", "string")];
    let more = [&body[..], &[("teamKey", "string")]].concat();
    let destroys = {
        let mut it = tool("create_comment", &body, &["issueId", "body"], false);
        it["annotations"]["destructiveHint"] = true.into();
        it
    };
    for (last, answers) in [
        (tool("save_comment", &body, &["body"], false), true),
        (tool("write_comment", &body, &["issueId", "body"], false), false),
        (tool("create_comment", &more, &["issueId", "body", "teamKey"], false), false),
        (tool("create_comment", &[("body", "string")], &["body"], false), false),
        (tool("create_comment", &[("issueId", "string")], &["issueId"], false), false),
        (destroys, false),
    ] {
        let mut tools = linear_tools();
        tools[2] = last.clone();
        let there = json!({"list_issues": {"issues": [issue(12, 10)]}, "list_comments": [asked()]});
        let service = Service::new("linear", tools, &there).await;
        let id = service.add(&mut w, at).await;
        w.until("the question", |w| came(w, "linear").len() == 2).await;
        let has: Vec<_> = came(&w, "linear").iter().map(|it| (it.replies, it.there.is_some())).collect();
        assert_eq!(has, [(answers, answers); 2], "{last}");
        may(&mut w, id, May::Presses).await;
        if !answers {
            let card = one(&w, FIRST).id;
            assert_eq!(w.no(says(card, "Yes")).await, NoCode::Invalid);
        }
        w.ok(Act::Server(DoServer::Drop { id })).await;
        w.until("it is gone", |w| came(w, "linear").is_empty()).await;
    }
}

/// In Notion it stands below the question, in the way that its tool wants words.
#[tokio::test]
async fn an_answer_in_notion_stands_below_the_question() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let on = [("page_id", "string"), ("discussion_id", "string"), ("rich_text", "array")];
    let tools = json!([
        tool("notion-get-users", &[("user_id", "string"), ("page_size", "number")], &[], true),
        tool("notion-search", &[("query", "string"), ("filters", "object")], &["query"], true),
        tool("notion-get-comments", &[("page_id", "string")], &["page_id"], true),
        tool("notion-create-comment", &on, &["page_id", "rich_text"], false),
    ]);
    let asked =
        json!({"id": "c1", "discussion_id": "d1", "created_by": {"id": "ab"}, "created_time": ago(3), "text": FIRST});
    let notion = Service::new(
        "notion",
        tools,
        &json!({"notion-get-users self": {"id": "me"}, "notion-get-users": {"results": [{"id": "ab", "name": "Grace"}]},
            "notion-search": {"results": [{"id": "p1", "title": "Prices", "url": "https://www.notion.so/p1"}]},
            "notion-get-comments": {"results": [asked]}}),
    )
    .await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let it = one(&w, FIRST);
    assert_eq!((&*it.from, &it.there), ("Grace", &Some((id, "Prices".into()))));
    let card = it.id;
    may(&mut w, id, May::Presses).await;
    w.ok(says(card, "Yes [by \"Friday\"]")).await;
    w.until("it is there", |w| is_answered(w, FIRST)).await;
    let said = notion
        .shop
        .log()
        .into_iter()
        .find_map(|line| Some(line.strip_prefix("call notion-create-comment ")?.to_owned()));
    let rich = json!([{"type": "text", "text": {"content": "Yes [by \"Friday\"]"}}]);
    assert_eq!(
        serde_json::from_str::<Value>(&said.unwrap()).unwrap(),
        json!({"page_id": "p1", "discussion_id": "d1", "rich_text": rich})
    );
}

/// A page comment can have a different audience from a reply in an existing discussion.
#[tokio::test]
async fn a_notion_reply_never_turns_into_a_page_comment() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let tools = json!([
        tool("notion-get-users", &[("user_id", "string"), ("page_size", "number")], &[], true),
        tool("notion-search", &[("query", "string"), ("filters", "object")], &["query"], true),
        tool("notion-get-comments", &[("page_id", "string")], &["page_id"], true),
        tool(
            "notion-create-comment",
            &[("page_id", "string"), ("rich_text", "array")],
            &["page_id", "rich_text"],
            false
        ),
    ]);
    let service = Service::new(
        "notion",
        tools,
        &json!({"notion-get-users self": {"id": "me"}, "notion-get-users": {"results": [{"id": "ab", "name": "Grace"}]},
            "notion-search": {"results": [{"id": "p1", "title": "Prices", "url": "https://www.notion.so/p1"}]},
            "notion-get-comments": {"results": [{"id": "c1", "discussion_id": "d1", "created_by": {"id": "ab"},
                "created_time": ago(3), "text": FIRST}]}}),
    )
    .await;
    let id = service.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let it = one(&w, FIRST);
    assert!(!it.replies && it.there.is_none());
    let card = it.id;
    may(&mut w, id, May::Presses).await;
    assert_eq!(w.no(says(card, "Friday")).await, NoCode::Invalid);
    assert_eq!(service.shop.times("call notion-create-comment"), 0);
}

/// The sign-in was only for reading, so the browser asks first. What was pressed goes by itself then, and only when it
/// still is what the person read.
#[tokio::test]
async fn what_i_pressed_waits_for_the_allow_and_goes_only_if_it_is_still_the_same() {
    for (what, goes) in [("allowed", true), ("changed", false), ("cancelled", false), ("done", false)] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let site = Orchard::linear(asked()).await;
        let id = site.signed_in(&mut w, at).await;
        w.until("the question", |w| came(w, "linear").len() == 2).await;
        let card = one(&w, FIRST).id;
        may(&mut w, id, May::Presses).await;
        assert!(w.servers[&id].asks());
        w.ok(says(card, "Yes [today]")).await;
        let it = w.decisions.iter().find(|it| it.id == card).unwrap();
        assert_eq!((it.busy, &*it.came), (false, "Press Allow, and it goes by itself."));
        let back = site.visit_for(at, id, "fruit.read fruit.write").await;
        let said = |n: usize| site.said.as_ref().unwrap().lock().unwrap()[n..].to_vec();
        assert_eq!(said(1), Vec::<Value>::new(), "nothing goes before the Allow");
        match what {
            "changed" => site.said.as_ref().unwrap().lock().unwrap()[0]["body"] = "Can you drop this today?".into(),
            "done" => w.ok(w.press(card, 0)).await,
            _ => {}
        }
        if what == "cancelled" {
            w.ok(Act::Server(DoServer::SignOut { id })).await;
        } else {
            site.allow(back).await;
        }
        w.until("signed in", |w| w.servers[&id].login == Some(Login::Saved) && w.servers[&id].works == Works::Yes)
            .await;
        let of = |w: &Window| w.decisions.iter().find(|it| it.id == card).unwrap().clone();
        let lost = |w: &Window| w.decisions.iter().any(|it| it.title == "Your words were not sent");
        match what {
            "allowed" => {
                w.until("it goes by itself", |w| matches!(of(w).state, Decided::Handled { .. })).await;
                // A second one would come a moment later.
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            // It was found out here, or a moment later there.
            "changed" => w.until("it does not go", |w| of(w).came.starts_with("This was not sent.") || lost(w)).await,
            "cancelled" => {
                let it = of(&w);
                assert!(it.came.starts_with("This was not sent. ") && it.state == Decided::Open, "{it:?}");
                assert_eq!((&*it.draft, w.servers[&id].may()), ("Yes [today]", May::Reads), "my words are still there");
            }
            _ => tokio::time::sleep(Duration::from_millis(500)).await,
        }
        let said: Vec<_> = said(1).iter().map(|it| it["body"].clone()).collect();
        assert_eq!(said, vec!["Yes [today]"; usize::from(goes)], "{what}");
    }
}

fn discussion(id: &str, who: &str, words: &str) -> Value {
    json!({"id":id,"discussion_id":"d1","created_by":{"id":who},"created_time":ago(3),"text":words})
}

fn pages(comments: Value) -> Value {
    json!({
        "get-self":{"id":"me"},
        "notion-get-users":{"results":[{"id":"ab","name":"Grace"},{"id":"me","name":"Mia"}]},
        "notion-search":{"results":[{"id":"p1","title":"Prices","url":"https://www.notion.so/p1"}]},
        "notion-get-comments":comments
    })
}

fn notion_tools() -> Value {
    json!([
        tool("get-self", &[], &[], true),
        tool("notion-get-users", &[("page_size", "number")], &[], true),
        tool("notion-search", &[("query", "string"), ("filters", "object")], &["query"], true),
        tool("notion-get-comments", &[("page_id", "string")], &["page_id"], true),
        tool(
            "notion-create-comment",
            &[("page_id", "string"), ("discussion_id", "string"), ("rich_text", "array")],
            &["page_id", "rich_text"],
            false
        )
    ])
}

#[tokio::test]
async fn notion_knows_me_from_a_self_lookup_and_never_guesses_from_the_directory() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let answers = pages(json!({"results":[discussion("c1","ab",FIRST),discussion("c2","me","My own comment")]}));
    let notion = Service::new("notion", notion_tools(), &answers).await;
    notion.add(&mut w, at).await;
    notion.looks(&mut w, "notion-search").await;
    let all = came(&w, "notion");
    assert_eq!(all.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), [FIRST]);
    assert_eq!(all[0].from, "Grace");
    assert!(!notion.told("get-self").is_empty());
}

#[tokio::test]
async fn ambiguous_notion_identity_cannot_move_other_peoples_words_to_my_side() {
    for multiple in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut tools = notion_tools();
        tools.as_array_mut().unwrap().remove(0);
        if multiple {
            tools[0] = tool("notion-get-users", &[("user_id", "string")], &[], true);
        }
        let answers = pages(json!({"results":[discussion("c2","me","My own comment")]}));
        let notion = Service::new("notion", tools, &answers).await;
        let id = notion.add(&mut w, at).await;
        w.until("what the reader understood", |w| !w.servers[&id].brings.is_empty()).await;
        assert!(notion.told("notion-search").is_empty());
        assert!(came(&w, "notion").is_empty());
        assert!(w.servers[&id].brings.iter().any(|b| b.what == "me" && b.went != Went::Well));
    }
}

fn thread_tools() -> Value {
    let mut tools = notion_tools();
    tools.as_array_mut().unwrap().remove(1);
    tools
}

#[tokio::test]
async fn a_notion_discussion_is_never_the_page_or_an_unrelated_parent() {
    let mut one = discussion("c1", "ab", FIRST);
    one["parent_id"] = "page-other".into();
    let mut parent = one.clone();
    parent.as_object_mut().unwrap().remove("discussion_id");
    let mut grouped = parent.clone();
    grouped.as_object_mut().unwrap().remove("parent_id");
    for (comments, can) in [
        (json!({"results":[one]}), true),
        (json!({"results":[parent]}), false),
        (json!({"discussions":[{"id":"d1","comments":[grouped]}]}), true),
        (json!({"discussions":[{"id":"d2","comments":[one]}]}), false),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let notion = Service::new("notion", thread_tools(), &pages(comments.clone())).await;
        let id = notion.add(&mut w, at).await;
        w.until("the question", |w| came(w, "notion").len() == 1).await;
        let card = one_question(&w, can);
        may(&mut w, id, May::Presses).await;
        if can {
            w.ok(says(card, "Tomorrow")).await;
            w.until("on its way", |w| is_answered(w, FIRST)).await;
            let calls = notion.told("notion-create-comment");
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0]["discussion_id"], "d1", "{comments}");
        } else {
            assert_eq!(w.no(says(card, "Tomorrow")).await, NoCode::Invalid);
            assert!(notion.told("notion-create-comment").is_empty());
        }
    }
}

fn one_question(w: &Window, can: bool) -> DecisionId {
    let it = one(w, FIRST);
    assert_eq!(it.replies, can);
    it.id
}

#[tokio::test]
async fn a_page_only_tool_does_not_hide_a_second_tool_that_can_reply_in_the_discussion() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = thread_tools();
    tools.as_array_mut().unwrap().last_mut().unwrap()["name"] = "create_comment".into();
    tools.as_array_mut().unwrap().push(tool(
        "notion-create-comment",
        &[("page_id", "string"), ("rich_text", "array")],
        &[],
        false,
    ));
    let notion = Service::new("notion", tools, &pages(json!({"results":[discussion("c1","ab",FIRST)]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let card = one_question(&w, true);
    may(&mut w, id, May::Presses).await;
    w.ok(says(card, "Tomorrow")).await;
    w.until("the answer", |w| is_answered(w, FIRST)).await;
    assert_eq!(notion.told("create_comment")[0]["discussion_id"], "d1");
    assert!(notion.told("notion-create-comment").is_empty());
}

#[tokio::test]
async fn an_answer_cannot_follow_a_notion_comment_to_another_discussion() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut message = discussion("c1", "ab", FIRST);
    let notion = Service::new("notion", thread_tools(), &pages(json!({"results":[message]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    may(&mut w, id, May::Presses).await;
    let card = one_question(&w, true);
    message["discussion_id"] = "elsewhere".into();
    notion.says(&pages(json!({"results":[message]})));
    w.ok(says(card, "Tomorrow")).await;
    w.until("the answer", |w| {
        is_answered(w, FIRST) || w.decisions.iter().any(|it| it.title == "Your words were not sent")
    })
    .await;
    assert!(notion.told("notion-create-comment").is_empty());
    assert!(one(&w, "Your words were not sent").why.starts_with("Tomorrow"));
}

#[tokio::test]
async fn another_person_or_another_discussion_cannot_confirm_my_lost_reply() {
    for (who, where_, words, confirmed) in [
        ("ab", "d2", "Yes!", false),
        ("me", "d2", "Yes!", false),
        ("ab", "d1", "Yes!", false),
        ("ab", "d2", "Yes", false),
        ("me", "d2", "Yes", false),
        ("ab", "d1", "Yes", false),
        ("me", "d1", "Yes!", false),
        ("me", "d1", "Yes", true),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let message = discussion("c1", "ab", FIRST);
        let notion = Service::new("notion", thread_tools(), &pages(json!({"results":[message]}))).await;
        let id = notion.add(&mut w, at).await;
        w.until("the question", |w| came(w, "notion").len() == 1).await;
        let card = one_question(&w, true);
        may(&mut w, id, May::Presses).await;
        notion.shop.behave("only-listed\nhang-write\nhangs-up-first");
        w.ok(says(card, "Yes")).await;
        w.until("the call", |_| !notion.told("notion-create-comment").is_empty()).await;
        let mut other = discussion("c2", who, words);
        other["discussion_id"] = where_.into();
        notion.says(&pages(json!({"results":[message,other]})));
        notion.shop.behave("only-listed\nhangs-up-first");
        let lost = "Nobody can say whether your words were sent";
        w.until("check for the answer", |w| {
            is_answered(w, FIRST)
                || w.decisions.iter().any(|it| it.title == lost || it.title == "Your words were not sent")
        })
        .await;
        assert_eq!(is_answered(&w, FIRST), confirmed, "{who} in {where_}");
        if !confirmed {
            assert!(one(&w, lost).why.starts_with("Yes\n"));
        }
        assert_eq!(notion.told("notion-create-comment").len(), 1);
    }
}

#[tokio::test]
async fn service_refresh_upgrades_the_hidden_notion_target_without_losing_the_draft() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let notion = Service::new("notion", thread_tools(), &pages(json!({"results":[discussion("c1","ab",FIRST)]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let card = one_question(&w, true);
    host.kill();
    {
        // A card left open by a version that did not save the account.
        let mut store = nova_store::Store::open(&at.join("nova.db")).unwrap();
        store
            .write(nova_store::Keep::Disk, |w| {
                let mut behind = w.kept::<Value>("behind", card.0)?.unwrap();
                let mut to: Value = serde_json::from_str(behind["to"].as_str().unwrap()).unwrap();
                assert_eq!(to.as_object_mut().unwrap().remove("author"), Some(json!("me")));
                behind["to"] = to.to_string().into();
                w.keep("behind", card.0, Some(&behind))?;
                let mut saved = w.decision(card)?.unwrap();
                saved.draft = "Friday".into();
                w.put_decision(saved)
            })
            .unwrap();
    }
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(notion.add(&mut w, at).await, id);
    notion.looks(&mut w, "notion-get-comments").await;
    assert_eq!(one_question(&w, true), card);
    assert_eq!(one(&w, FIRST).draft, "Friday");
    may(&mut w, id, May::Presses).await;
    w.ok(says(card, "Friday")).await;
    w.until("a result", |w| {
        is_answered(w, FIRST) || w.decisions.iter().any(|it| it.title == "Your words were not sent")
    })
    .await;
    assert!(is_answered(&w, FIRST));
    assert_eq!(notion.told("notion-create-comment").len(), 1);
}

#[tokio::test]
async fn service_never_takes_a_partial_user_directory_for_self() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = notion_tools();
    tools.as_array_mut().unwrap().remove(0);
    tools[0] = tool("notion-get-users", &[("user_id", "string")], &[], true);
    let mut answers = pages(json!({"results":[discussion("c1","ab",FIRST),discussion("c2","me","Mine")]}));
    answers["notion-get-users self"] = json!({"results":[{"id":"ab"}],"has_more":true,"next_cursor":"p2"});
    let notion = Service::new("notion", tools, &answers).await;
    let id = notion.add(&mut w, at).await;
    w.until("the identity check", |w| !w.servers[&id].brings.is_empty()).await;
    assert!(notion.told("notion-search").is_empty());
    assert!(w.servers[&id].brings.iter().any(|b| b.what == "me" && b.went != Went::Well));
    assert!(came(&w, "notion").is_empty());
}

#[tokio::test]
async fn service_uses_notion_ids_even_when_users_have_display_names() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mine =
        json!({"id":"c2","discussion_id":"d1","user":{"id":"me","name":"Mia"},"text":"Mine","created_time":ago(1)});
    let answers = pages(json!({"results":[discussion("c1","ab",FIRST),mine]}));
    let notion = Service::new("notion", notion_tools(), &answers).await;
    notion.add(&mut w, at).await;
    notion.looks(&mut w, "notion-get-comments").await;
    assert_eq!(came(&w, "notion").iter().map(|it| it.title.as_str()).collect::<Vec<_>>(), [FIRST]);
}

#[tokio::test]
async fn service_reads_each_run_of_a_rich_question_beside_plain_comments() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let rich = json!({"id":"c2","discussion_id":"d2","created_by":{"id":"ab"},"created_time":ago(1),
        "rich_text":[{"type":"text","plain_text":"Which ","text":{"content":"Which "}},{"type":"text","text":{"content":"one?"}}]});
    let answers = pages(json!({"results":[discussion("c1","ab",FIRST),rich]}));
    let notion = Service::new("notion", notion_tools(), &answers).await;
    notion.add(&mut w, at).await;
    notion.looks(&mut w, "notion-get-comments").await;
    assert_eq!(came(&w, "notion").iter().map(|it| it.title.as_str()).collect::<Vec<_>>(), ["Which one?", FIRST]);
    assert!(one(&w, "Which one?").replies);
}

#[tokio::test]
async fn service_checks_every_wire_name_even_if_two_spell_the_same_operation() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = thread_tools();
    let all = tools.as_array_mut().unwrap();
    all.last_mut().unwrap()["name"] = "notion_create_comment".into();
    all.insert(0, tool("notion-create-comment", &[("page_id", "string"), ("rich_text", "array")], &[], false));
    let notion = Service::new("notion", tools, &pages(json!({"results":[discussion("c1","ab",FIRST)]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let card = one_question(&w, true);
    may(&mut w, id, May::Presses).await;
    w.ok(says(card, "Tomorrow")).await;
    w.until("the reply", |w| is_answered(w, FIRST)).await;
    assert_eq!(notion.told("notion_create_comment")[0]["discussion_id"], "d1");
    assert!(notion.told("notion-create-comment").is_empty());
}

const UNKNOWN: &str = "Nobody can say whether your words were sent";

fn result(w: &Window, question: &str) -> bool {
    is_answered(w, question)
        || w.decisions.iter().any(|it| matches!(it.title.as_str(), UNKNOWN | "Your words were not sent"))
}

#[tokio::test]
async fn service_a_successful_call_that_only_explains_a_refusal_is_not_a_receipt() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let notion = Service::new("notion", thread_tools(), &pages(json!({"results":[discussion("c1","ab",FIRST)]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let card = one_question(&w, true);
    may(&mut w, id, May::Presses).await;
    notion.shop.behave("only-listed\nonly-says");
    w.ok(says(card, "Tomorrow")).await;
    w.until("the answer", |w| result(w, FIRST)).await;
    assert!(!is_answered(&w, FIRST));
    assert!(one(&w, UNKNOWN).why.starts_with("Tomorrow\nThis needs another plan."));
    assert_eq!(notion.told("notion-create-comment").len(), 1);
}

#[tokio::test]
async fn service_a_newly_visible_old_answer_cannot_confirm_a_lost_reply_even_after_restart() {
    for restart in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        let question = discussion("c1", "ab", FIRST);
        let partial = json!({"results":[question],"has_more":true,"next_cursor":"older"});
        let notion = Service::new("notion", thread_tools(), &pages(partial)).await;
        let id = notion.add(&mut w, at).await;
        w.until("the question", |w| came(w, "notion").len() == 1).await;
        let card = one_question(&w, true);
        may(&mut w, id, May::Presses).await;
        notion.shop.behave("only-listed\nhang-write\nhangs-up-first");
        w.ok(says(card, "Yes")).await;
        w.until("the call", |_| !notion.told("notion-create-comment").is_empty()).await;
        if restart {
            host.kill();
        }
        let mut old = discussion("old", "me", "Yes");
        old["created_time"] = ago(60).into();
        notion.says(&pages(json!({"results":[question,old]})));
        notion.shop.behave("only-listed\nhangs-up-first");
        if restart {
            host.start_again();
            w = Window::open(at);
            assert_eq!(notion.add(&mut w, at).await, id);
        }
        w.until("the result", |w| result(w, FIRST)).await;
        assert!(!is_answered(&w, FIRST), "restart={restart}");
        assert!(one(&w, UNKNOWN).why.starts_with("Yes\n"));
        assert_eq!(notion.told("notion-create-comment").len(), 1);
    }
}

#[tokio::test]
async fn service_linear_cannot_confirm_my_reply_with_someone_elses_words_or_another_thread() {
    for (author, body, parent) in
        [("Ada", "Yes!", "c1"), ("Ada", "Yes", "c1"), ("Me", "Yes!", "c1"), ("Me", "Yes", "other")]
    {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut tools = linear_tools();
        tools[2]["inputSchema"]["properties"]["parentId"] = json!({"type":"string"});
        let mut answers = json!({"list_issues":{"issues":[issue(12,10)]},"list_comments":[asked()]});
        let linear = Service::new("linear", tools, &answers).await;
        let id = linear.add(&mut w, at).await;
        w.until("the question", |w| came(w, "linear").len() == 2).await;
        let card = one_question(&w, true);
        may(&mut w, id, May::Presses).await;
        linear.shop.behave("only-listed\nhang-write\nhangs-up-first");
        w.ok(says(card, "Yes")).await;
        w.until("the call", |_| !linear.told("create_comment").is_empty()).await;
        answers["list_comments"].as_array_mut().unwrap().push(json!({"id":"other","body":body,"parentId":parent,
            "author":{"name":author,"id":author.to_lowercase()},"createdAt":ago(0)}));
        linear.says(&answers);
        linear.shop.behave("only-listed\nhangs-up-first");
        w.until("the result", |w| result(w, FIRST)).await;
        assert!(!is_answered(&w, FIRST), "{author} {body} {parent}");
        assert!(one(&w, UNKNOWN).why.starts_with("Yes\n"));
        assert_eq!(linear.told("create_comment"), [json!({"issueId":"PAY-12","parentId":"c1","body":"Yes"})]);
    }
}

#[tokio::test]
async fn service_the_whole_question_must_still_match_beyond_the_title() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let prefix = "a".repeat(205);
    let mut message = asked();
    message["body"] = format!("{prefix} by Friday?").into();
    let item = issue(12, 10);
    let linear = Service::linear(std::slice::from_ref(&item), &json!([message])).await;
    let id = linear.add(&mut w, at).await;
    w.until("the question", |w| came(w, "linear").len() == 2).await;
    let question = came(&w, "linear").iter().find(|card| card.whole.ends_with("by Friday?")).unwrap().title.clone();
    let card = one(&w, &question).id;
    may(&mut w, id, May::Presses).await;
    message["body"] = format!("{prefix} by noon?").into();
    linear.says(&json!({"list_issues":{"issues":[item]}, "list_comments":[message]}));
    w.ok(says(card, "Yes")).await;
    w.until("the result", |w| result(w, &question)).await;
    assert!(linear.told("create_comment").is_empty());
    assert!(one(&w, "Your words were not sent").why.contains("changed"));
}

#[tokio::test]
async fn service_a_late_second_press_cannot_send_the_answer_again() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    let mut other = Window::open(at);
    other.until("the same question", |w| came(w, "linear").iter().any(|it| it.id == card)).await;
    let delayed = says(card, "Friday");
    w.ok(delayed.clone()).await;
    w.until("the confirmed reply", |w| is_answered(w, FIRST)).await;
    assert_ne!(other.act(delayed).await, Outcome::Ok);
    linear.looks(&mut w, "list_issues").await;
    assert_eq!(linear.told("create_comment").len(), 1);
}

#[tokio::test]
async fn service_refresh_cannot_move_an_existing_reply_to_another_account_or_discussion() {
    for change in ["account", "discussion"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let mut answers = pages(json!({"results":[discussion("c1","ab",FIRST)]}));
        let notion = Service::new("notion", thread_tools(), &answers).await;
        let id = notion.add(&mut w, at).await;
        w.until("the question", |w| came(w, "notion").len() == 1).await;
        let card = one_question(&w, true);
        may(&mut w, id, May::Presses).await;
        if change == "account" {
            answers["get-self"]["id"] = "someone".into();
        } else {
            answers["notion-get-comments"]["results"][0]["discussion_id"] = "elsewhere".into();
        }
        notion.says(&answers);
        notion.looks(&mut w, "notion-get-comments").await;
        w.ok(says(card, "Friday")).await;
        w.until("the check", |w| result(w, FIRST)).await;
        assert!(notion.told("notion-create-comment").is_empty(), "{change}");
        assert!(one(&w, "Your words were not sent").why.starts_with("Friday\n"));
    }
}

#[tokio::test]
async fn service_a_new_display_name_cannot_move_a_reply_to_another_discussion() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut answers = pages(json!({"results":[discussion("c1","ab",FIRST)]}));
    let notion = Service::new("notion", notion_tools(), &answers).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    assert_eq!(one(&w, FIRST).from, "Grace");
    let card = one_question(&w, true);
    may(&mut w, id, May::Presses).await;
    answers["notion-get-users"]["results"][0]["name"] = "Grace H.".into();
    answers["notion-get-comments"]["results"][0]["discussion_id"] = "elsewhere".into();
    notion.says(&answers);
    notion.looks(&mut w, "notion-get-comments").await;
    assert_eq!(one(&w, FIRST).from, "Grace H.");
    w.ok(says(card, "Tomorrow")).await;
    w.until("the check", |w| result(w, FIRST)).await;
    assert!(notion.told("notion-create-comment").is_empty());
    assert!(one(&w, "Your words were not sent").why.starts_with("Tomorrow"));
}

#[tokio::test]
async fn service_comment_pages_keep_both_questions_and_recheck_the_older_one_before_a_reply() {
    for notion in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let older = "What about tomorrow?";
        let (service, list, comments, field, send) = if notion {
            let mut tools = notion_tools();
            tools[3]["inputSchema"]["properties"]["start_cursor"] = json!({"type":"string"});
            let mut answers =
                pages(json!({"results":[discussion("c1","ab",FIRST)],"has_more":true,"next_cursor":"page2"}));
            answers["notion-get-comments page2"] = json!({"results":[discussion("c2","ab",older)],"has_more":false});
            (
                Service::new("notion", tools, &answers).await,
                "notion-search",
                "notion-get-comments",
                "start_cursor",
                "notion-create-comment",
            )
        } else {
            let mut tools = linear_tools();
            tools[1]["inputSchema"]["properties"]["after"] = json!({"type":"string"});
            let mut other = asked();
            other["id"] = "c2".into();
            other["body"] = older.into();
            let answers = json!({"list_issues":{"issues":[issue(12,3)]},
                "list_comments":{"results":[asked()],"pageInfo":{"hasNextPage":true,"endCursor":"page2"}},
                "list_comments page2":{"results":[other],"pageInfo":{"hasNextPage":false}}});
            (Service::new("linear", tools, &answers).await, "list_issues", "list_comments", "after", "create_comment")
        };
        let id = service.add(&mut w, at).await;
        service.looks(&mut w, list).await;
        assert!(service.told(comments).iter().any(|args| args[field] == "page2"), "{:?}", service.told(comments));
        assert_eq!(one(&w, FIRST).state, Decided::Open);
        let card = one(&w, older).id;
        may(&mut w, id, May::Presses).await;
        w.ok(says(card, "Yes")).await;
        w.until("read the older question again", |w| result(w, older)).await;
        assert!(is_answered(&w, older));
        assert_eq!(service.told(send).len(), 1);
        assert!(!is_answered(&w, FIRST));
    }
}

async fn older_discussion(settle: bool) {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let mut tools = notion_tools();
    tools[3]["inputSchema"]["properties"]["start_cursor"] = json!({"type":"string"});
    tools.as_array_mut().unwrap().push(tool(
        "notion-set-discussion-resolved",
        &[("discussion_id", "string"), ("resolved", "boolean")],
        &["discussion_id", "resolved"],
        false,
    ));
    let mut answers = pages(Value::Null);
    for n in 1..=11 {
        let mut comment = discussion(&format!("c{n}"), "ab", &format!("Question {n}?"));
        comment["discussion_id"] = format!("d{n}").into();
        comment["resolved"] = false.into();
        let mut page = json!({"results":[comment],"has_more":n<11});
        if n < 11 {
            page["next_cursor"] = format!("page{}", n + 1).into();
        }
        let key = if n == 1 { "notion-get-comments".to_owned() } else { format!("notion-get-comments page{n}") };
        answers[key] = page;
    }
    let notion = Service::new("notion", tools, &answers).await;
    let id = notion.add(&mut w, at).await;
    w.until("the eleventh page", |w| came(w, "notion").len() == 11).await;
    let question = "Question 11?";
    let card = one(&w, question).id;
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(notion.add(&mut w, at).await, id);
    may(&mut w, id, May::Presses).await;
    assert_eq!(one(&w, question).id, card);
    let tool = if settle {
        let it = one(&w, question);
        let choice = it.choices.iter().position(|way| way.label == "Settled").unwrap();
        w.ok(w.press(card, choice as u32)).await;
        w.until("the discussion check", |w| !one(w, question).busy).await;
        "notion-set-discussion-resolved"
    } else {
        w.ok(says(card, "Yes")).await;
        w.until("the reply check", |w| result(w, question)).await;
        assert!(is_answered(&w, question));
        "notion-create-comment"
    };
    let written = notion.told(tool);
    assert_eq!(written.len(), 1, "{:?}", one(&w, question));
    assert_eq!(written[0]["discussion_id"], "d11");
    assert_eq!(one(&w, "Question 1?").state, Decided::Open);
}

#[tokio::test]
async fn service_a_reply_can_reach_the_eleventh_comment_page_after_restart() {
    older_discussion(false).await;
}

#[tokio::test]
async fn service_settled_can_reach_the_eleventh_comment_page_after_restart() {
    older_discussion(true).await;
}

#[tokio::test]
async fn service_a_removed_connection_ends_the_wait_for_confirmation_without_replaying_a_write() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    linear.shop.behave("only-listed\nhang-write");
    w.ok(says(card, "I can look at four")).await;
    w.until("the one write", |_| linear.shop.times("call create_comment") == 1).await;
    w.ok(Act::Server(DoServer::Drop { id })).await;
    host.kill();
    linear.shop.behave("only-listed");
    host.start_again();
    let mut w = Window::open(at);
    assert_ne!(linear.add(&mut w, at).await, id);
    linear.looks(&mut w, "list_issues").await;
    let original = w.decisions.iter().find(|it| it.id == card).unwrap();
    assert!(!original.busy, "{original:?}");
    assert!(!is_answered(&w, FIRST));
    assert!(one(&w, UNKNOWN).why.starts_with("I can look at four\n"));
    assert_eq!(linear.shop.times("call create_comment"), 1);
}

#[tokio::test]
async fn service_a_retry_and_another_window_share_the_same_reply_in_flight() {
    for retry_first in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let (linear, id, card) = linear(&mut w, at).await;
        may(&mut w, id, May::Presses).await;
        linear.shop.behave("only-listed\nhangs-up-first");
        w.ok(says(card, "Yes")).await;
        let failed = "Your words were not sent";
        w.until("retry offered", |w| w.decisions.iter().any(|it| it.title == failed)).await;
        let mut other = Window::open(at);
        other.until("another view of the question", |w| w.decisions.iter().any(|it| it.id == card)).await;
        let retry = one(&w, failed).press(0).unwrap();
        let direct = says(card, "Yes");
        let (first, late) = if retry_first { (retry, direct) } else { (direct, retry) };
        linear.shop.behave("only-listed\nhang-write");
        w.ok(first).await;
        w.until("a second attempt", |_| linear.shop.times("call create_comment") == 2).await;
        let heard = other.act(late.clone()).await;
        linear.shop.behave("only-listed");
        assert_ne!(heard, Outcome::Ok, "retry first {retry_first}");
        w.until("delivery confirmed", |w| is_answered(w, FIRST)).await;
        assert_ne!(other.act(late).await, Outcome::Ok);
        linear.looks(&mut w, "list_issues").await;
        assert_eq!(linear.shop.times("call create_comment"), 2);
    }
}

#[tokio::test]
async fn service_send_again_checks_whether_the_first_attempt_showed_up_late() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let question = discussion("c1", "ab", FIRST);
    let notion = Service::new("notion", thread_tools(), &pages(json!({"results":[question]}))).await;
    let id = notion.add(&mut w, at).await;
    w.until("the question", |w| came(w, "notion").len() == 1).await;
    let card = one_question(&w, true);
    may(&mut w, id, May::Presses).await;
    notion.shop.behave("only-listed\nhangs-up-first");
    w.ok(says(card, "Yes")).await;
    w.until("unconfirmed reply", |w| result(w, FIRST)).await;
    let retry = one(&w, UNKNOWN).press(0).unwrap();
    let mut late = discussion("delayed", "me", "Yes");
    late["created_time"] = ago(0).into();
    notion.says(&pages(json!({"results":[question,late]})));
    notion.shop.behave("only-listed");
    w.ok(retry).await;
    w.until("the retry has finished", |w| !one(w, UNKNOWN).busy).await;
    assert_eq!(notion.told("notion-create-comment").len(), 1);
    assert!(is_answered(&w, FIRST));
}

#[tokio::test]
async fn service_a_stale_linear_read_is_uncertain_and_the_stored_post_prevents_a_duplicate() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let comment = asked();
    let linear = Service::linear(&[issue(12, 5)], &json!({"comments":[comment]})).await;
    let id = linear.add(&mut w, at).await;
    w.until("the question", |w| came(w, "linear").len() == 2).await;
    may(&mut w, id, May::Presses).await;
    let card = one(&w, FIRST).id;
    w.ok(says(card, "Tomorrow")).await;
    w.until("a stale read back", |w| result(w, FIRST)).await;
    assert!(!is_answered(&w, FIRST));
    let notice = w.decisions.iter().find(|it| it.title == UNKNOWN || it.title == "Your words were not sent").unwrap();
    let title = notice.title.clone();
    let again = notice.press(0).unwrap();
    assert_eq!(linear.told("create_comment").len(), 1);
    host.kill();
    // The pretend service exposes saved posts in results and keeps comments stale.
    linear.says(&json!({"list_issues":{"issues":[issue(12,5)]},"list_comments":{"results":[comment]}}));
    host.start_again();
    let mut w = Window::open(at);
    assert_eq!(linear.add(&mut w, at).await, id);
    may(&mut w, id, May::Presses).await;
    w.ok(again).await;
    w.until("the earlier post is visible", |w| !one(w, &title).busy).await;
    assert_eq!(linear.told("create_comment").len(), 1);
    assert_eq!(title, UNKNOWN);
    assert!(is_answered(&w, FIRST));
}

#[tokio::test]
async fn service_a_late_reply_on_the_original_card_rechecks_an_unconfirmed_post_too() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let comment = asked();
    let linear = Service::linear(&[issue(12, 5)], &json!({"comments":[comment]})).await;
    let id = linear.add(&mut w, at).await;
    w.until("the question", |w| came(w, "linear").len() == 2).await;
    may(&mut w, id, May::Presses).await;
    let card = one(&w, FIRST).id;
    let mut other = Window::open(at);
    other.until("the question in both windows", |w| came(w, "linear").len() == 2).await;
    let delayed = says(card, "Tomorrow");
    w.ok(delayed.clone()).await;
    w.until("the post has not shown up", |w| result(w, FIRST)).await;
    assert!(one(&w, UNKNOWN).why.starts_with("Tomorrow\n"));
    assert_eq!(linear.told("create_comment").len(), 1);
    linear.says(&json!({"list_issues":{"issues":[issue(12,5)]},"list_comments":{"results":[comment]}}));
    linear.looks(&mut w, "list_issues").await;
    other.ok(delayed).await;
    w.until("the first post is now visible", |w| is_answered(w, FIRST)).await;
    assert_eq!(linear.told("create_comment").len(), 1);
    assert_ne!(one(&w, UNKNOWN).state, Decided::Open);
}
