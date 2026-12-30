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

pub(super) fn says(decision: DecisionId, text: &str) -> Act {
    Act::Control(DoControl::Reply { decision, text: text.into() })
}

pub(super) async fn may(w: &mut Window, id: ServerId, may: May) {
    w.ok(Act::Server(DoServer::May { id, may })).await;
}

pub(super) fn one<'a>(w: &'a Window, about: &str) -> &'a Decision {
    w.decisions.iter().filter(|it| it.title == about).max_by_key(|it| it.made).unwrap()
}

pub(super) fn is_answered(w: &Window, about: &str) -> bool {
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

/// The person took the service away while an answer was on its way there. Nobody can ask it any more, so nobody waits.
#[tokio::test]
async fn an_answer_whose_service_is_gone_is_on_its_way_no_longer() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    linear.shop.behave("only-listed\nhang-write");
    w.ok(says(card, "Yes, at four")).await;
    w.until("it is on its way", |_| linear.shop.times("call create_comment") == 1).await;
    w.ok(Act::Server(DoServer::Drop { id })).await;
    host.kill();
    host.start_again();
    let mut w = Window::open(at);
    let unknown = "Nobody can say whether your words were sent";
    w.until("it says so", |w| w.decisions.iter().any(|it| it.title == unknown)).await;
    assert!(one(&w, unknown).why.starts_with("Yes, at four\n"), "{}", one(&w, unknown).why);
    assert!(w.decisions.iter().all(|it| !it.busy), "{:?}", w.decisions);
    assert_eq!(linear.shop.times("call create_comment"), 1);
}

/// The service said no, clearly, and after that nothing more. That it was taken away then does not make this unknown.
#[tokio::test]
async fn an_answer_that_was_refused_before_its_service_is_gone_was_not_sent() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let (linear, id, card) = linear(&mut w, at).await;
    may(&mut w, id, May::Presses).await;
    linear.shop.behave("only-listed\nslow-call");
    w.ok(says(card, "Yes, at four")).await;
    w.until("it is on its way", |_| linear.shop.times("call create_comment") == 1).await;
    let looks = linear.shop.times("call list_comments");
    linear.shop.behave("only-listed\nrefuses-calls");
    w.until("Nova looks and hears nothing", |_| linear.shop.times("call list_comments") > looks + 1).await;
    w.ok(Act::Server(DoServer::Drop { id })).await;
    let ended = |w: &Window| w.decisions.iter().find(|it| it.source == "trouble").map(|it| it.title.clone());
    w.until("it says so", |w| ended(w).is_some()).await;
    assert_eq!(ended(&w).unwrap(), "Your words were not sent");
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
