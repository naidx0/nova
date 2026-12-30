//! What Nova's corner of a page says to Nova before the site can do anything with it. On no system does this need a page.

use crate::look::INSIDE;

/// What came to Nova and to the site, in its order. `begins` stands before the corner, as the host of a system has it.
fn order(begins: &str, does: &str) -> Vec<String> {
    let page = include_str!("inside_tests.js");
    let program = format!("{page}\n{begins}\n{INSIDE}\n{does}\nreturn order.join('|')");
    let said = nova_program::run("", || false, |_, _| Ok(serde_json::Value::Null), &program).expect("it runs");
    said.split('|').map(str::to_owned).collect()
}

/// The engine of Windows gives the corner its voice a moment after the document began.
const WINDOWS: &str = "globalThis.novaComes = true;";

#[test]
fn a_site_gets_no_password_before_nova_knows_it() {
    let last = r#"pass.oninput = () => { if (pass.value.length === 4) sends(); };"#;
    for (how, does) in [
        (
            "sent with Enter",
            r#"writes("4711"); happens("submit", form); passes(400); hears(); passes(100);"#.to_owned(),
        ),
        (
            "sent by the site on the last letter",
            format!(r#"{last} writes("4711"); passes(400); hears(); passes(100);"#),
        ),
        ("Nova hears from the first moment", r#"hears(); writes("4711"); happens("submit", form);"#.to_owned()),
    ] {
        let order = order(WINDOWS, &does);
        let (nova, site) = ("nova 4711".to_owned(), "site 4711".to_owned());
        let at = |what| order.iter().position(|it| *it == what);
        assert!(at(nova).is_some_and(|nova| at(site).is_some_and(|site| nova < site)), "{how}: {order:?}");
        assert_eq!(order.iter().filter(|it| it.starts_with("site")).count(), 1, "{how}: once, {order:?}");
    }
}

/// A password manager may write into the fields and send the form, both by script. Then no field says a word.
#[test]
fn what_a_script_fills_in_and_sends_is_known_first() {
    let order = order("", r#"hears(); pass.value = "4711"; form.submit();"#);
    assert_eq!(order, ["nova 4711", "site 4711"]);
}

/// Where nobody listens a person gets in all the same: late where Nova was to come, and at once in a tab of another browser.
#[test]
fn where_nobody_listens_the_site_goes_on() {
    assert_eq!(order("", r#"writes("4711"); happens("submit", form);"#), ["site 4711"]);
    let late = r#"writes("4711"); happens("submit", form); passes(2900); order.push("-"); passes(200);"#;
    assert_eq!(order(WINDOWS, late), ["-", "site 4711"]);
}

/// What was said first is heard first. An older word that came last stood in the place of the whole password.
#[test]
fn what_waits_is_said_in_its_order() {
    let order = order("", r#"writes("47"); passes(1000); writes("4711"); hears(); passes(200);"#);
    assert_eq!(order.last().map(String::as_str), Some("nova 4711"), "{order:?}");
}
