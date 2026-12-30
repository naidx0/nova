#![allow(clippy::unwrap_used)]
use super::*;

fn server(name: &str, url: &str) -> Server {
    serde_json::from_value(json!({"id": Uuid::now_v7(), "rev": 0, "name": name, "reach": {"address": url}, "on": true,
        "works": "yes", "made": 0}))
    .unwrap()
}

#[test]
fn only_the_service_itself_is_taken_for_it() {
    let of = |name, url| Which::of(&server(name, url));
    assert_eq!(of("anything", "https://mcp.linear.app/mcp"), Some(Which::Linear));
    assert_eq!(of("x", "https://mcp.sentry.dev/mcp/acme"), Some(Which::Sentry));
    assert_eq!(of("linear", "https://linear.app.example.com/mcp"), None);
    assert_eq!(of("linear", "https://notlinear.app/mcp"), None);
    assert_eq!(of("notion-2", "http://127.0.0.1:4000/mcp"), Some(Which::Notion), "a made-up one, for a walk");
    assert_eq!(of("shop", "http://127.0.0.1:4000/mcp"), None);
    // Of Slack only what Nova itself brings. A server that somebody else made for it has other tools.
    assert_eq!(of("x", "https://slack.com/api"), Some(Which::Slack));
    for url in ["https://mcp.slack.com/mcp", "https://slack.com.example/api", "http://127.0.0.1:4000/mcp"] {
        assert_eq!(of("slack", url), None, "{url}");
    }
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
    let all = errors(&marked);
    assert_eq!(all.len(), 2);
    assert_eq!(
        (&*all[0].title, &*all[0].who, &*all[0].line),
        ("TypeError: price is undefined", "cart in checkout.ts", "SHOP-12, new error")
    );
    assert_eq!(all[0].at, at("2026-12-23T10:00:00Z").unwrap());
    let as_list = json!([{"shortId": "SHOP-12", "title": "TypeError: price is undefined", "permalink": "https://acme.sentry.io/issues/SHOP-12"}]);
    assert_eq!(errors(&as_list)[0].key, all[0].key, "the same one, however it comes");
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
    let all = failed(&all.iter().collect::<Vec<_>>(), "shop");
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((&*all[0].key, &*all[0].who, &*all[0].line), ("deployment c", "shop", "A preview: Pay once"));
    // One that was sent from a folder has no commit.
    let all = failed(&[&json!({"uid": "e", "state": "ERROR", "created": day})], "shop");
    assert_eq!(all[0].line, "A preview");
}

/// A tool that takes a word as before and something else behind it is asked nothing wrong.
#[test]
fn a_value_goes_only_as_the_tool_takes_it() {
    let (name, id) = (json!("In Progress"), json!({"id": "s-1"}));
    let object = json!({"type": "object"});
    let either = json!({"anyOf": [object, {"type": ["string", "null"]}]});
    for (about, value, goes) in [
        (json!({"type": "string"}), &name, Some(name.clone())),
        (json!({"type": "string"}), &id, None),
        (json!({"type": "string"}), &json!(100), Some(json!("100"))),
        (json!({"type": "integer"}), &json!(100), Some(json!(100))),
        (json!({"type": "array"}), &name, Some(json!([name]))),
        (json!({"oneOf": [object]}), &name, None),
        (json!({"oneOf": [object]}), &id, Some(id.clone())),
        (either.clone(), &name, Some(name.clone())),
        (either, &json!(true), None),
        // It does not say which, or not in a way that Nova reads.
        (json!({}), &id, Some(id.clone())),
        (json!({"anyOf": [{"$ref": "#/$defs/State"}, {"type": "string"}]}), &id, Some(id.clone())),
    ] {
        assert_eq!(shaped(&about, value), goes, "{about} {value}");
    }
}
