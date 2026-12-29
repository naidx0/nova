#![allow(clippy::unwrap_used)]
use super::*;

fn comments(of: &Value) -> Vec<Said> {
    notion::comments(of).all
}

fn service(key: &str) -> Which {
    ALL.iter().copied().find(|s| s.name() == key).unwrap()
}

fn server(name: &str, url: &str) -> Server {
    serde_json::from_value(json!({"id": Uuid::now_v7(), "rev": 0, "name": name, "reach": {"address": url}, "on": true,
        "works": "yes", "made": 0}))
    .unwrap()
}

#[test]
fn only_the_service_itself_is_taken_for_it() {
    let of = |name, url| Which::of(&server(name, url));
    assert_eq!(of("anything", "https://mcp.linear.app/mcp"), Some(service("linear")));
    assert_eq!(of("x", "https://mcp.sentry.dev/mcp/acme"), Some(service("sentry")));
    assert_eq!(of("linear", "https://linear.app.example.com/mcp"), None);
    assert_eq!(of("linear", "https://notlinear.app/mcp"), None);
    assert_eq!(of("notion-2", "http://127.0.0.1:4000/mcp"), Some(service("notion")), "a made-up one, for a walk");
    assert_eq!(of("shop", "http://127.0.0.1:4000/mcp"), None);
    // Of Slack only what Nova itself brings. A server that somebody else made for it has other tools.
    assert_eq!(of("x", "https://slack.com/api"), Some(service("slack")));
    for url in ["https://mcp.slack.com/mcp", "https://slack.com.example/api", "http://127.0.0.1:4000/mcp"] {
        assert_eq!(of("slack", url), None, "{url}");
    }
}

#[test]
fn an_inbox_belongs_to_the_configured_server_and_never_to_someones_page() {
    for url in [
        "https://notes.linear.app/mcp",
        "https://vercel.com",
        "https://workshop.notion.com/mcp",
        "https://mcp.notion.com/elsewhere",
        "http://mcp.linear.app/mcp",
    ] {
        assert_eq!(Which::of(&server("linear", url)), None, "{url}");
    }
    assert_eq!(Which::of(&server("any", "https://mcp.notion.com/mcp/")), Some(service("notion")));
    assert_eq!(Which::of(&server("any", "https://mcp.vercel.com")), Some(service("vercel")));
}

#[test]
fn times_and_addresses_are_read_as_they_come() {
    assert_eq!(at("2026-12-23T10:00:00.000Z"), at("2026-12-23T11:00:00+01:00"));
    let two = now() - at("2 hours ago").unwrap();
    assert!((two - 2 * 60 * MINUTE).abs() < 5000, "{two}");
    assert_eq!((at("soon"), at("3 moons ago"), at("99999999999999999 years ago")), (None, None, None));
    assert_eq!(page("https://linear.app/acme/issue/PAY-12/a-new-title?x=1"), "https://linear.app/acme/issue/PAY-12");
    assert_eq!(page("https://acme.sentry.io/issues/7#event"), "https://acme.sentry.io/issues/7");
    let url = |it: &str| link(&json!({"url": it}), &["url"]);
    assert_eq!(url("shop-git-main.vercel.app").as_deref(), Some("https://shop-git-main.vercel.app"));
    assert_eq!((url("javascript://x"), url("http://a.example"), url("a b")), (None, None, None));
}

#[test]
fn comments_are_read_as_text_with_marks_and_as_a_list() {
    let marked = json!({"text": "<discussions total-count=\"1\"><discussion id=\"discussion://1\" context=\"Prices\">\
        <comment id=\"c1\" user=\"user://ab-12\" datetime=\"2026-12-23T10:00:00.000Z\">Is <mention-page url=\"x\">Prices</mention-page> right &amp; new?</comment>\
        <comment id=\"c2\" user=\"user://cd-34\">When?</comment></discussion></discussions>"});
    let all = comments(&marked);
    assert_eq!(all.len(), 1, "one without a time is left out");
    assert_eq!(all[0].under.as_deref(), Some("discussion://1"), "an answer goes below it");
    assert_eq!((&*all[0].id, &*bare(&all[0].who), &*all[0].text), ("c1", "ab12", "Is Prices right & new?"));
    let listed = json!({"results": [{"id": "c1", "created_by": {"id": "ab-12"}, "created_time": "2026-12-23T10:00:00Z", "text": "Is it right?"}]});
    assert_eq!(comments(&listed)[0].at, all[0].at);
}

#[test]
fn errors_are_read_from_a_list_that_is_made_to_be_read() {
    let marked = Value::from(
        "# Issues in **acme**\n\nFound **2** issues:\n\n## 1. [SHOP-12](https://acme.sentry.io/issues/SHOP-12)\n\n\
         **TypeError: price is undefined**\n\n- **Status**: unresolved\n- **Users**: 5\n- **First seen**: 2026-12-23T10:00:00.000Z\n\
         - **Culprit**: `cart in checkout.ts`\n\n## 2. [SHOP-13](https://acme.sentry.io/issues/SHOP-13)\n\n**Timeout**\n\n\
         ## Next steps\n\nAsk for one of them.",
    );
    let all = errors(service("sentry"), &marked);
    assert_eq!(all.len(), 2);
    assert_eq!(
        (&*all[0].title, &*all[0].who, &*all[0].line),
        ("TypeError: price is undefined", "cart in checkout.ts", "SHOP-12, new error")
    );
    assert_eq!(all[0].at, at("2026-12-23T10:00:00Z").unwrap());
    let as_list = json!([{"shortId": "SHOP-12", "title": "TypeError: price is undefined", "permalink": "https://acme.sentry.io/issues/SHOP-12"}]);
    assert_eq!(errors(service("sentry"), &as_list)[0].key, all[0].key, "the same one, however it comes");
    let found = "# Organizations\n\n## **acme**\n**Web URL:** https://acme.sentry.io\n**Region URL:** https://us.sentry.io\n\n# Using this\n";
    assert_eq!(organizations(&found.into()), [("acme".into(), Some("https://us.sentry.io".into()))]);
}

#[test]
fn a_deployment_that_failed_is_over_when_a_later_one_went_well() {
    let one = |id: &str, state: &str, created: Ms, target: &str| {
        json!({"uid": id, "state": state, "created": created, "target": target, "url": format!("shop-{id}.vercel.app"),
            "meta": {"githubCommitMessage": "Pay once\n\nMore"}})
    };
    let day = 1_766_000_000_000;
    let all = [
        one("a", "ERROR", day, "production"),
        one("b", "READY", day + 1, "production"),
        one("c", "ERROR", day + 2, ""),
        one("d", "READY", day - 1, ""),
    ];
    let (mut ready, mut closed) = (BTreeMap::new(), HashSet::new());
    let all = failed(service("vercel"), &all.iter().collect::<Vec<_>>(), "shop", &mut ready, &mut closed);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((&*all[0].key, &*all[0].who, &*all[0].line), ("deployment c", "shop", "A preview: Pay once"));
    // One that was sent from a folder has no commit.
    let all = failed(
        service("vercel"),
        &[&json!({"uid": "e", "state": "ERROR", "created": day})],
        "shop",
        &mut ready,
        &mut closed,
    );
    assert_eq!(all[0].line, "A preview");
}

#[test]
fn a_closed_discussion_does_not_own_the_next_comment() {
    let all = comments(&json!(
        r#"<discussion id="d1" resolved="true"><comment id="a" user="one" datetime="2026-12-23T10:00:00Z">Done</comment></discussion>
        <comment id="b" user="two" datetime="2026-12-23T10:01:00Z">Still open</comment>"#
    ));
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].under.as_deref(), all[0].over), (Some("d1"), true));
    assert_eq!((all[1].under.as_deref(), all[1].over), (None, false));
    let grouped = comments(
        &json!({"discussions":[{"id":"d1","resolved":true,"comments":[{"id":"a","text":"Done","author":"Name","created_by":{"id":"one"}}]}]}),
    );
    assert_eq!(grouped.len(), 1);
    assert_eq!((grouped[0].under.as_deref(), grouped[0].over, grouped[0].who.as_str()), (Some("d1"), true, "one"));
}

#[test]
fn only_a_whole_discussion_list_can_prove_absence() {
    let one = r#"<discussion id="d1" context="a > b"><comment id='c1' user="user://aa" datetime="2026-12-23T10:00:00Z">What?</comment></discussion >"#;
    let marked = |count, body| json!(format!(r#"<discussions total-count="{count}">{body}</discussions>"#));
    assert!(notion::comments(&marked(0, "")).whole);
    let valid = notion::comments(&marked(1, one));
    assert!(valid.whole);
    assert_eq!(valid.all[0].under.as_deref(), Some("d1"));
    for fragment in [marked(2, one), marked(0, one), json!(one), json!(r#"<discussions total-count="0">"#)] {
        assert!(!notion::comments(&fragment).whole, "{fragment}");
    }
    let row = json!({"id":"c1","discussion_id":"d1","created_by":{"id":"ab"},"created_time":"2026-12-23T10:00:00Z","text":"One"});
    assert!(notion::comments(&json!({"results":[row]})).whole);
    let mixed = notion::comments(&json!({"results":[row, {"id":"c2","rich_text":[{"unsupported":"run"}]}]}));
    assert!(!mixed.whole);
    assert_eq!(mixed.all.len(), 1);
}

#[test]
fn the_end_of_a_page_must_agree_with_its_envelope() {
    use paging::{Next, next};
    let names = &["issues", "nodes"];
    let page = json!({"issues":{"nodes":[], "pageInfo":{"hasNextPage":true,"endCursor":"after-10"}}});
    assert_eq!(next(&page, names), Next::More(&json!("after-10")));
    assert!(!complete(&page, names, &[], MOST));
    let mut last = page.clone();
    last["issues"]["pageInfo"]["hasNextPage"] = false.into();
    assert!(complete(&last, names, &[], MOST));
    for key in ["pageInfo", "page_info", "pagination"] {
        for info in [json!([]), json!("lost"), json!({}), json!({"has_next_page":true}), json!({"next":"more"})] {
            let mut bad = last.clone();
            bad[key] = info;
            assert_eq!(next(&bad, names), Next::Unknown, "{bad}");
        }
    }
    let mut contradictory = page;
    contradictory["pagination"] = json!({"next":"another-page"});
    assert_eq!(next(&contradictory, names), Next::Unknown);
}

#[test]
fn only_a_new_message_can_confirm_a_reply_across_a_restart() {
    let to: To = serde_json::from_value(json!({
        "service":ServerId::new(),"on":"page","name":"Prices","under":"d1",
        "said":["question","Ship?"],"author":"me","prior":["question","old"]
    }))
    .unwrap();
    let note = |id, who, text, at| {
        json!({
            "id":id,"user":{"id":who,"name":"Me"},"discussion_id":"d1","text":text,"created_time":at
        })
    };
    let question = note("question", "ada", "Ship?", 10);
    let old = note("old", "me", "Wait", 11);
    let new = note("new", "me", "Yes", 12);
    let delivered = |rows| to.delivery(Reader::Pages, &notion::comments(&rows), "Yes");
    assert_eq!(delivered(json!({"results":[question,old,new]})), There::Yes);
    for rows in [
        json!({"results":[question,note("old","me","Yes",12)]}),
        json!({"results":[question,old,note("new","someone","Yes",12)]}),
        json!({"results":[question,old,note("new","me","Yes",9)]}),
        json!({"results":[question,old,new,new]}),
        json!({"results":[question,new]}),
        json!({"results":[question,old,new],"has_more":true}),
    ] {
        assert_eq!(delivered(rows), There::Unknown);
    }
}

#[test]
fn an_identical_answer_needs_the_actual_sender() {
    let mut to: To = serde_json::from_value(json!({
        "service":ServerId::new(),"on":"place","name":"Prices",
        "said":["question","Ship?"],"author":"me","prior":["question"]
    }))
    .unwrap();
    let history = |author: Value, mine: bool| {
        let rows = json!([
            {"id":"question","body":"Ship?","createdAt":10},
            {"id":"answer","body":"Yes","createdAt":11,"author":author,"mine":mine}
        ]);
        History::read(&rows, SAID, list(&rows, SAID))
    };
    let mine = history(json!({"id":"me","name":"Max"}), true);
    let other = history(json!({"id":"ada","name":"Me"}), false);
    for reader in [Reader::Issues, Reader::Messages] {
        assert_eq!(to.delivery(reader, &mine, "Yes"), There::Yes);
        assert_eq!(to.delivery(reader, &other, "Yes"), There::Unknown);
    }
    let name_only = history(json!({"name":"Me"}), false);
    assert_eq!(to.delivery(Reader::Issues, &name_only, "Yes"), There::Unknown);
    to.author = None;
    assert_eq!(to.delivery(Reader::Issues, &name_only, "Yes"), There::Unknown);
    assert_eq!(to.delivery(Reader::Issues, &mine, "Yes"), There::Unknown);
}

#[test]
fn only_the_same_reply_to_the_same_question_can_reuse_a_delivery_check() {
    let target = json!({"service":ServerId::new(),"on":"page","name":"Prices","under":"d1",
        "said":["c1","Ship?"],"author":"me"});
    let reply = |to: &Value, text: &str| Out::Say { url: to.to_string(), text: text.into() };
    let mut baseline = target.clone();
    baseline["prior"] = json!(["c1"]);
    let sent = reply(&baseline, "Yes");
    let checked = |mut out| {
        recheck(&mut out, &sent);
        out
    };
    let mut renamed = target.clone();
    renamed["name"] = "New prices".into();
    assert_eq!(checked(reply(&renamed, "Yes")), sent);
    let other = reply(&target, "Yes!");
    assert_eq!(checked(other.clone()), other);
    for (field, value) in [
        ("service", json!(ServerId::new())),
        ("on", json!("another")),
        ("under", json!("d2")),
        ("author", json!("somebody")),
        ("said", json!(["c2", "Ship?"])),
        ("said", json!(["c1", "Ship today?"])),
    ] {
        let mut changed = target.clone();
        changed[field] = value;
        let other = reply(&changed, "Yes");
        assert_eq!(checked(other.clone()), other, "{field}");
    }
}
