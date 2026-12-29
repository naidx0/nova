//! What the person presses at a service. It is so there once, Undo puts back what was there, and nobody else can press it.
//! The tools are those that the makers describe on their public pages.
use super::{
    came::{Service, ago, came, issue, tool},
    *,
};
use serde_json::Value;

/// A service with one thing in it, what one can press about that, and what its tool is told for it and to put it back.
struct Case {
    name: &'static str,
    tools: Value,
    says: Value,
    /// The name of the tool, and of the thing.
    tool: &'static str,
    on: &'static str,
}

fn linear() -> Case {
    let it = issue(12, 10);
    let state = |name: &str, kind: &str| json!({"id": format!("s-{name}"), "name": name, "type": kind});
    Case {
        name: "linear",
        tools: json!([
            tool("list_issues", &[("assignee", "string"), ("limit", "number")], &[], true),
            tool("get_issue", &[("id", "string")], &["id"], true),
            tool("list_issue_statuses", &[("team", "string")], &["team"], true),
            // Without an id it makes a new one, so none is required.
            tool("save_issue", &[("id", "string"), ("title", "string"), ("state", "string")], &[], false),
        ]),
        says: json!({"list_issues": {"issues": [it]}, "get_issue": it, "list_issue_statuses": [state("Todo", "unstarted"),
            state("In Review", "started"), state("In Progress", "started"), state("Done", "completed")]}),
        tool: "save_issue",
        on: "PAY-12",
    }
}

fn sentry() -> Case {
    let args = [("organizationSlug", "string"), ("regionUrl", "string"), ("issueId", "string")];
    let sets = [&args[..], &[("status", "string"), ("ignoreMode", "string")]].concat();
    let mut set = tool("update_issue", &sets, &[], false);
    // As its maker says it.
    set["annotations"]["destructiveHint"] = true.into();
    let it = json!({"shortId": "SHOP-1", "title": "It is null", "status": "unresolved", "project": "shop",
        "firstSeen": ago(5), "permalink": "https://acme.sentry.io/issues/1/"});
    Case {
        name: "sentry",
        tools: json!([
            tool("find_organizations", &[], &[], true),
            tool("search_issues", &[("organizationSlug", "string"), ("query", "string")], &["organizationSlug"], true),
            tool("get_issue_details", &args, &[], true),
            set,
        ]),
        says: json!({"find_organizations": {"organizations": [{"slug": "acme", "regionUrl": "https://us.sentry.io"}]},
            "search_issues": {"issues": [it]}, "get_issue_details": {"issue": it}}),
        tool: "update_issue",
        on: "SHOP-1",
    }
}

fn notion() -> Case {
    let said = json!({"id": "c1", "discussion_id": "d1", "created_by": {"id": "ab"}, "created_time": ago(3),
        "text": "Is this right?", "resolved": false});
    Case {
        name: "notion",
        tools: json!([
            tool("notion-get-users", &[("user_id", "string")], &[], true),
            tool("notion-search", &[("query", "string"), ("filters", "object")], &["query"], true),
            tool("notion-get-comments", &[("page_id", "string")], &["page_id"], true),
            tool(
                "notion-set-discussion-resolved",
                &[("discussion_id", "string"), ("resolved", "boolean")],
                &["discussion_id", "resolved"],
                false
            ),
        ]),
        says: json!({"notion-get-users self": {"id": "me"}, "notion-get-users": {"results": [{"id": "ab", "name": "Grace"}]},
            "notion-search": {"results": [{"id": "p1", "title": "Prices", "url": "https://www.notion.so/p1"}]},
            "notion-get-comments": {"results": [said]}}),
        tool: "notion-set-discussion-resolved",
        on: "d1",
    }
}

impl Case {
    /// It is connected, and this is its card.
    async fn stands(&self, w: &mut Window, at: &Path) -> (Service, ServerId, DecisionId) {
        let it = Service::new(self.name, self.tools.clone(), &self.says).await;
        let id = it.add(w, at).await;
        w.until("its card", |w| !came(w, self.name).is_empty()).await;
        let card = came(w, self.name)[0].id;
        (it, id, card)
    }

    async fn allowed(&self, w: &mut Window, at: &Path) -> (Service, DecisionId) {
        let (it, id, card) = self.stands(w, at).await;
        w.ok(Act::Server(DoServer::May { id, may: May::Presses })).await;
        (it, card)
    }
}

fn of(w: &Window, id: DecisionId) -> &Decision {
    w.decisions.iter().find(|it| it.id == id).unwrap()
}

fn labels(it: &Decision) -> Vec<&str> {
    it.choices.iter().map(|way| &*way.label).collect()
}

fn press(w: &Window, id: DecisionId, label: &str) -> Act {
    let choice =
        labels(of(w, id)).iter().position(|it| *it == label).unwrap_or_else(|| panic!("no {label}: {:?}", of(w, id)));
    w.press(id, choice as u32)
}

fn is_done(w: &Window, id: DecisionId) -> bool {
    matches!(of(w, id).state, Decided::Chosen { .. }) && !of(w, id).busy
}

fn is_open(w: &Window, id: DecisionId) -> bool {
    of(w, id).state == Decided::Open && !of(w, id).busy
}

#[tokio::test]
async fn what_i_press_is_so_there_once_and_undo_puts_back_what_was_there() {
    let issue = |more: Value| {
        let mut all = json!({"organizationSlug": "acme", "regionUrl": "https://us.sentry.io", "issueId": "SHOP-1"});
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    let state = |state: &str| json!({"id": "PAY-12", "state": state});
    let settled = |is: bool| json!({"discussion_id": "d1", "resolved": is});
    let open = || issue(json!({"status": "unresolved"}));
    for (case, label, does, back) in [
        (linear(), "Start", state("In Progress"), state("Todo")),
        (linear(), "Done there", state("Done"), state("Todo")),
        (sentry(), "Solved", issue(json!({"status": "resolved"})), open()),
        (
            sentry(),
            "Quiet until it grows",
            issue(json!({"status": "ignored", "ignoreMode": "untilEscalating"})),
            open(),
        ),
        (notion(), "Settled", settled(true), settled(false)),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let (service, id, card) = case.stands(&mut w, at).await;
        // Nova has only read there so far, whoever presses.
        let act = press(&w, card, label);
        assert_eq!(w.no(act.clone()).await, NoCode::Forbidden, "{label}");
        w.ok(Act::Server(DoServer::May { id, may: May::Presses })).await;

        let mut other = Window::open(at);
        other.until("the card", |w| w.decisions.iter().any(|it| it.id == card)).await;
        let (a, b) = tokio::join!(w.act(act.clone()), other.act(act));
        assert_eq!([&a, &b].into_iter().filter(|it| **it == Outcome::Ok).count(), 1, "{label}: {a:?} {b:?}");
        w.until("it is so there", |w| is_done(w, card)).await;
        assert_eq!(service.told(case.tool), std::slice::from_ref(&does), "{label}");

        // An agent has none of it: not in its list, and not by its name.
        let thread = w.thread().await;
        assert!(!answer(&mut w, thread, "servers").await.contains(case.tool), "{label}");
        assert!(answer(&mut w, thread, &format!("use {} {} {back}", case.name, case.tool)).await.starts_with("No: "));

        w.ok(Act::Undo { decision: card }).await;
        w.until("it is back", |w| is_open(w, card)).await;
        assert_eq!((service.told(case.tool), &*of(&w, card).came), (vec![does, back], ""), "{label}");
        assert_eq!(w.no(Act::Undo { decision: card }).await, NoCode::Late);
    }
}

/// Somebody else was there meanwhile. What they did stays, and the card says what it is now.
#[tokio::test]
async fn what_somebody_changed_meanwhile_is_never_written_over() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let case = linear();
    let (service, card) = case.allowed(&mut w, at).await;
    let start = press(&w, card, "Start");
    service.sets(case.on, "In Review");
    w.ok(start.clone()).await;
    w.until("why not", |w| is_open(w, card) && !of(w, card).came.is_empty()).await;
    assert_eq!(of(&w, card).came, "It is In Review there now.");
    assert_eq!(service.told(case.tool), Vec::<Value>::new());

    // It is so already: another computer was first, and only that one can take it back.
    service.sets(case.on, "Todo");
    service.looks(&mut w, "list_issues").await;
    w.until("one can start it", |w| labels(of(w, card)).contains(&"Start")).await;
    service.sets(case.on, "In Progress");
    assert_eq!(w.no(start).await, NoCode::Late);
    w.ok(press(&w, card, "Start")).await;
    w.until("the other computer was first", |w| !of(w, card).busy).await;
    assert!(matches!(of(&w, card).state, Decided::Handled { undo: false, .. }), "{:?}", of(&w, card));
    assert_eq!(service.told(case.tool), Vec::<Value>::new());

    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let (service, card) = case.allowed(&mut w, at).await;
    w.ok(press(&w, card, "Start")).await;
    w.until("it is so there", |w| is_done(w, card)).await;
    service.sets(case.on, "In Review");
    w.ok(Act::Undo { decision: card }).await;
    w.until("why not", |w| is_open(w, card)).await;
    assert_eq!(of(&w, card).came, "It is In Review there now.");
    assert_eq!(service.told(case.tool).len(), 1);
}

/// The person read one card, and another one stood there when their press arrived: a computer that was away, or a moment.
#[tokio::test]
async fn a_press_never_becomes_another_one_because_the_card_changed_on_its_way() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let case = linear();
    let (service, card) = case.allowed(&mut w, at).await;
    let start = press(&w, card, "Start");
    let mut begun = issue(12, 10);
    (begun["status"], begun["statusType"]) = ("In Progress".into(), "started".into());
    let mut says = case.says.clone();
    (says["list_issues"], says["get_issue"]) = (json!({"issues": [begun]}), begun);
    service.says(&says);
    w.until("somebody else started it", |w| labels(of(w, card)) == ["Done", "Done there"]).await;
    assert_eq!(w.no(start).await, NoCode::Late);
    w.wait(300).await;
    assert_eq!((service.told(case.tool), is_open(&w, card)), (Vec::<Value>::new(), true));
    // What still stands there counts, wherever it stands.
    w.ok(press(&w, card, "Done there")).await;
    w.until("it is done there", |w| is_done(w, card)).await;
    assert_eq!(service.told(case.tool), [json!({"id": "PAY-12", "state": "Done"})]);
}

/// A service that is asked too often can say so as if all were well. That is no news about what stands there.
#[tokio::test]
async fn an_answer_that_nobody_can_read_is_never_taken_for_settled() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let case = notion();
    let (service, card) = case.allowed(&mut w, at).await;
    let mut says = case.says.clone();
    for odd in [
        json!("Too many requests. Try again in a minute."),
        json!("<discussion id=\"d1\"><comment id=\"c1\">?</comment></discussion>"),
    ] {
        says["notion-get-comments"] = odd.clone();
        service.says(&says);
        w.ok(press(&w, card, "Settled")).await;
        w.until("why not", |w| !of(w, card).busy).await;
        assert_eq!(
            (&of(&w, card).state, &*of(&w, card).came),
            (&Decided::Open, "Notion gave no answer that Nova can read."),
            "{odd}"
        );
        assert_eq!(service.told(case.tool), Vec::<Value>::new(), "{odd}");
    }
}

/// Nobody hears how it went: it is looked for, never sent again, and one sentence says what is so.
#[tokio::test]
async fn what_goes_wrong_says_so_in_one_sentence_and_nothing_goes_twice() {
    for (behaves, there, why) in [
        ("hangs-up", true, ""),
        // The local HTTP transport reports a disconnect, not the loss of a subprocess.
        ("hangs-up-first", false, "The line broke off."),
        ("refuses", false, "You may only read here"),
        ("only-says", false, "This needs another plan."),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let case = notion();
        let (service, card) = case.allowed(&mut w, at).await;
        service.shop.behave(&format!("only-listed\n{behaves}"));
        w.ok(press(&w, card, "Settled")).await;
        w.until(behaves, |w| is_done(w, card) || is_open(w, card)).await;
        let came = &of(&w, card).came;
        assert_eq!(is_done(&w, card), there, "{behaves}: {came}");
        assert!(there || came.contains(why) && !came.contains(". "), "{behaves}: {came}");
        assert_eq!(service.told(case.tool).len(), 1, "{behaves}");
    }
    // The tool is gone, and then all of the service.
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let case = sentry();
    let (service, id, card) = case.stands(&mut w, at).await;
    w.ok(Act::Server(DoServer::May { id, may: May::Presses })).await;
    let act = press(&w, card, "Solved");
    w.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    assert_eq!(w.no(act).await, NoCode::Forbidden, "it is switched off");
    assert_eq!(service.told(case.tool), Vec::<Value>::new());
}

#[tokio::test]
async fn an_engine_that_dies_in_the_middle_does_nothing_twice_and_an_undo_that_comes_early_counts() {
    let case = linear();
    for undone in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let mut host = Engine::start(at);
        let mut w = Window::open(at);
        let (service, card) = case.allowed(&mut w, at).await;
        service.shop.behave("only-listed\nhang-write");
        w.ok(press(&w, card, "Start")).await;
        w.until("it is on its way", |_| service.told(case.tool).len() == 1).await;
        if undone {
            w.ok(Act::Undo { decision: card }).await;
            assert_eq!(w.no(press(&w, card, "Done there")).await, NoCode::Late, "one after the other");
        }
        host.kill();
        service.shop.behave("only-listed");
        host.start_again();
        let mut w = Window::open(at);
        // The pretend key store forgets with its engine.
        service.add(&mut w, at).await;
        w.until("one knows how it is", |w| if undone { is_open(w, card) } else { is_done(w, card) }).await;
        service.looks(&mut w, "list_issues").await;
        let states: Vec<_> = service.told(case.tool).into_iter().map(|it| it["state"].clone()).collect();
        assert_eq!(states, if undone { vec!["In Progress", "Todo"] } else { vec!["In Progress"] });
    }
}

/// A way back is a state that Nova read itself. Where it cannot read one, or not say which thing it means, it offers
/// nothing. A tool that says that it destroys may set such a state, and never says words for the person.
#[tokio::test]
async fn there_is_no_button_where_nova_could_not_put_it_back() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let without = |mut case: Case, name: &str| {
        case.tools.as_array_mut().unwrap().retain(|it| it["name"] != name);
        case
    };
    let instead = |case: Case, new: Value| {
        let mut case = without(case, new["name"].as_str().unwrap());
        case.tools.as_array_mut().unwrap().push(new);
        case
    };
    let says = |mut case: Case, name: &str, new: Value| {
        case.says[name] = new;
        case
    };
    let (state, id) = (("state", "string"), ("id", "string"));
    let mut destroys = tool("save_issue", &[id, state], &[], false);
    destroys["annotations"]["destructiveHint"] = true.into();
    let mut words = tool("create_comment", &[("issueId", "string"), ("body", "string")], &["issueId", "body"], false);
    words["annotations"]["destructiveHint"] = true.into();
    let begun = {
        let mut it = issue(12, 10);
        (it["status"], it["statusType"]) = ("In Progress".into(), "started".into());
        json!({"issues": [it]})
    };
    for (case, all, replies) in [
        (linear(), &["Done", "Start", "Done there"][..], false),
        (instead(linear(), destroys), &["Done", "Start", "Done there"], false),
        (instead(linear(), words), &["Done", "Start", "Done there"], false),
        (says(linear(), "list_issues", begun), &["Done", "Done there"], false),
        (says(linear(), "list_issue_statuses", json!([{"name": "Todo", "type": "unstarted"}])), &["Done"], false),
        (without(linear(), "get_issue"), &["Done"], false),
        (without(linear(), "list_issue_statuses"), &["Done"], false),
        (without(linear(), "save_issue"), &["Done"], false),
        // It would make a new one.
        (instead(linear(), tool("save_issue", &[("title", "string"), state], &[], false)), &["Done"], false),
        (instead(linear(), tool("save_issue", &[id, state, ("why", "string")], &["why"], false)), &["Done"], false),
        (without(notion(), "notion-set-discussion-resolved"), &["Done"], false),
        (
            instead(
                sentry(),
                tool(
                    "update_issue",
                    &[("organizationSlug", "string"), ("issueId", "string"), ("status", "string")],
                    &[],
                    false,
                ),
            ),
            &["Done", LOOKS, SOLVED],
            false,
        ),
    ] {
        let (_service, id, card) = case.stands(&mut w, at).await;
        assert_eq!((&labels(of(&w, card))[..], of(&w, card).replies), (all, replies), "{}", case.tools);
        w.ok(Act::Server(DoServer::Drop { id })).await;
        w.until("it is gone", |w| came(w, case.name).is_empty()).await;
    }
}

/// An agent finds out why, in the project that is called so. Where that says nothing the person is asked once.
#[tokio::test]
async fn an_agent_looks_in_the_project_that_fits_and_else_one_asks_which() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut case = sentry();
    let (service, _, card) = case.stands(&mut w, at).await;
    let does = |w: &Window, id| of(w, id).choices.iter().find(|way| way.label == LOOKS).unwrap().does.clone();
    assert_eq!((labels(of(&w, card))[..2].to_vec(), does(&w, card)), (vec!["Done", LOOKS], Does::Which));
    let look = press(&w, card, LOOKS);
    assert_eq!(w.no(look.clone()).await, NoCode::Invalid, "nobody said where");
    let space = |name: &str| (WorkspaceId::new(), name.to_owned());
    let made = |(id, name): (WorkspaceId, String)| Act::MakeWorkspace { id, name, folder: None };
    let (code, gone) = (space("The code"), space("Gone"));
    for it in [&code, &gone] {
        w.ok(made(it.clone())).await;
    }
    w.ok(Act::CloseWorkspace { id: gone.0, closed: true }).await;
    let look_in = |decision, workspace| Act::Control(DoControl::LookIn { decision, workspace });
    assert_eq!(w.no(look_in(card, gone.0)).await, NoCode::Missing);
    w.ok(look_in(card, code.0)).await;
    w.until("an agent has it", |_| told(at).iter().any(|it| it.contains("SHOP-1"))).await;
    let words = told(at).join("\n");
    assert!(
        words.contains("https://acme.sentry.io/issues/1") && !words.contains("It is null"),
        "nothing that others wrote"
    );
    assert!(is_done(&w, card) && w.things.values().any(|it| it.workspace == code.0));
    w.ok(Act::Undo { decision: card }).await;
    w.until("it is put away", |w| is_open(w, card) && w.things.values().any(|it| it.workspace == code.0 && it.settled))
        .await;

    // The next one from there needs no question.
    let mut next = case.says["get_issue_details"]["issue"].clone();
    (next["shortId"], next["permalink"]) = ("SHOP-2".into(), "https://acme.sentry.io/issues/2/".into());
    case.says["search_issues"]["issues"].as_array_mut().unwrap().push(next);
    service.says(&case.says);
    let second = |w: &Window| came(w, "sentry").iter().find(|it| it.why.starts_with("SHOP-2")).map(|it| it.id);
    w.until("the next", |w| second(w).is_some()).await;
    let second = second(&w).unwrap();
    assert_eq!((does(&w, second), does(&w, card)), (Does::Back, Does::Back));
    assert_eq!(service.told(case.tool), Vec::<Value>::new(), "nothing went out");

    // One that is called so is the one. Of two nobody knows which.
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    w.ok(made(space("Shop"))).await;
    let (_service, _, card) = sentry().stands(&mut w, at).await;
    assert_eq!(does(&w, card), Does::Back);
    w.ok(made(space("shop"))).await;
    w.until("one asks", |w| does(w, card) == Does::Which).await;
}

#[tokio::test]
async fn service_an_incomplete_discussion_list_cannot_prove_a_question_settled() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let case = notion();
    let (service, card) = case.allowed(&mut w, at).await;
    let mut says = case.says.clone();
    for odd in [
        json!({"results":[],"has_more":true,"next_cursor":"pg2"}),
        json!(r#"<discussions total-count="1">"#),
        json!(r#"<discussions total-count="1"></discussions>"#),
        json!({"results":[{"id":"missing-text"}]}),
    ] {
        says["notion-get-comments"] = odd.clone();
        service.says(&says);
        w.ok(press(&w, card, "Settled")).await;
        w.until("the result of the check", |w| !of(w, card).busy).await;
        assert!(is_open(&w, card), "{odd}: {:?}", of(&w, card));
        assert_eq!(of(&w, card).came, "Notion gave no answer that Nova can read.");
        assert!(service.told(case.tool).is_empty());
    }
    says = case.says.clone();
    says["notion-get-comments"]["results"][0]["resolved"] = true.into();
    service.says(&says);
    w.ok(press(&w, card, "Settled")).await;
    w.until("already settled", |w| !of(w, card).busy).await;
    assert!(matches!(of(&w, card).state, Decided::Handled { undo: false, .. }));
    assert!(service.told(case.tool).is_empty());
}

#[tokio::test]
async fn service_marked_discussions_end_at_tag_boundaries() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut case = notion();
    case.tools.as_array_mut().unwrap().push(tool(
        "notion-create-comment",
        &[("page_id", "string"), ("rich_text", "array"), ("discussion_id", "string")],
        &[],
        false,
    ));
    let when = ago(1);
    let comment = |id: &str| format!(r#"<comment id="{id}" user="ab" datetime="{when}">Question {id}?</comment>"#);
    let marked = format!(
        r#"<discussion id="d1" resolved="true">{}</discussion >{}<discussion id="d2" />{}<discussion id="d3">{}</discussion>"#,
        comment("a"),
        comment("b"),
        comment("c"),
        comment("d")
    );
    case.says["notion-get-comments"] = marked.into();
    let (service, _, _) = case.stands(&mut w, at).await;
    service.looks(&mut w, "notion-get-comments").await;
    let all = came(&w, "notion");
    assert_eq!(all.len(), 3, "{all:?}");
    for it in all {
        let own = it.title == "Question d?";
        assert_eq!((it.replies, labels(it).contains(&"Settled")), (own, own), "{it:?}");
        assert_ne!(it.title, "Question a?");
    }
}

#[tokio::test]
async fn service_keeps_the_words_but_never_uses_a_blank_or_ambiguous_discussion() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut case = notion();
    case.tools.as_array_mut().unwrap().push(tool(
        "notion-create-comment",
        &[("page_id", "string"), ("rich_text", "array"), ("discussion_id", "string")],
        &[],
        false,
    ));
    let headers = [r#"id="""#, r#"id=" ""#, r#"id="d1" id="d2""#];
    let marked = headers
        .iter()
        .enumerate()
        .map(|(i, head)| {
            format!(
                r#"<discussion {head}><comment id="c{i}" user="ab" datetime="{}">Question {i}?</comment></discussion>"#,
                ago(1)
            )
        })
        .collect::<String>();
    case.says["notion-get-comments"] = marked.into();
    let (service, _, _) = case.stands(&mut w, at).await;
    service.looks(&mut w, "notion-get-comments").await;
    let all = came(&w, "notion");
    assert_eq!(all.len(), headers.len());
    for it in all {
        assert!(!it.replies && it.there.is_none() && labels(it) == ["Done"], "{it:?}");
    }
}

#[tokio::test]
async fn service_settled_rechecks_the_actual_question_before_changing_a_discussion() {
    for change in ["moved", "changed", "account", "refreshed"] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _host = Engine::start(at);
        let mut w = Window::open(at);
        let case = notion();
        let (service, card) = case.allowed(&mut w, at).await;
        let act = press(&w, card, "Settled");
        let mut says = case.says.clone();
        let mut other = says["notion-get-comments"]["results"][0].clone();
        other["id"] = "c2".into();
        other["text"] = "Another question?".into();
        match change {
            "changed" => says["notion-get-comments"]["results"][0]["text"] = "Will you publish it?".into(),
            "account" => says["notion-get-users self"]["id"] = "another".into(),
            _ => says["notion-get-comments"]["results"][0]["discussion_id"] = "d2".into(),
        }
        says["notion-get-comments"]["results"].as_array_mut().unwrap().push(other);
        if change == "refreshed" {
            says["notion-get-users"]["results"][0]["name"] = "Grace H.".into();
        }
        service.says(&says);
        if change == "refreshed" {
            service.looks(&mut w, "notion-get-comments").await;
            assert_eq!(of(&w, card).from, "Grace H.");
        }
        w.ok(act).await;
        w.until("the discussion was rechecked", |w| !of(w, card).busy).await;
        assert!(service.told(case.tool).is_empty(), "{change}");
        assert!(is_open(&w, card), "{change}: {:?}", of(&w, card));
    }
}
