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

const CARD: &str = "4111111111111111";

/// By what the site calls the field, and a number by itself. Whoever filled it in: a person, a password manager or a site.
#[test]
fn a_card_and_a_code_are_hidden_from_an_agent() {
    for (field, words) in [
        (r#"autocomplete: "section-a billing cc-number""#, CARD),
        (r#"autocomplete: "cc-csc""#, "737"),
        (r#"autocomplete: "cc-exp""#, "11 / 31"),
        (r#"autocomplete: "one-time-code""#, "482913"),
        (r#"name: "cardNumber""#, "4111 1111"),
        (r#"id: "cc-num""#, "4111 1111"),
        (r#"name: "cvv2""#, "737"),
        (r#"placeholder: "Security code (3 digits)""#, "737"),
        (r#"labels: [{ textContent: "Card number *" }]"#, "4111 1111"),
        (r#"name: "otp""#, "482913"),
        (r#"placeholder: "Verification code""#, "482913"),
        (r#"name: "field-7""#, "4111 1111 1111 1111"),
    ] {
        let does = format!(
            r#"Object.assign(name, {{ {field}, value: "{words}", style: {{ setProperty(it) {{ order.push(it); }} }} }});
            pass.style = name.style; pass.value = "";
            order.push(nova.value(name), nova.secrets().includes("{words}")); nova.cover(true);"#
        );
        let said = order("", &does);
        assert_eq!(said[..2], ["(hidden)", "true"], "{field}");
        assert!(said.contains(&"-webkit-text-security".to_owned()), "{field}: in a picture");
    }
    // As the site writes it down again.
    let does = format!(
        r#"Object.assign(name, {{ autocomplete: "cc-number", value: "{CARD}" }}); order.push(...nova.secrets());"#
    );
    assert!(order("", &does).contains(&"4111 1111 1111 1111".to_owned()));
}

#[test]
fn what_is_no_card_and_no_code_is_read_as_ever() {
    for (field, words) in [
        (r#"name: "accNumber""#, "12345678"),
        (r#"name: "postcode""#, "10115"),
        (r#"name: "coupon-code""#, "SPRING"),
        (r#"autocomplete: "cc-name""#, "Ada"),
        (r#"labels: [{ textContent: "Laptop" }]"#, "13 inch"),
        // As long as a card, and not one: the last digit is a check.
        (r#"name: "order""#, "4111111111111112"),
        (r#"name: "tracking""#, "9400111899223100000"),
    ] {
        let said = order(
            "",
            &format!(r#"Object.assign(name, {{ {field}, value: "{words}" }}); order.push(nova.value(name));"#),
        );
        assert_eq!(said, [words], "{field}");
    }
}

/// A password that a person wrote is taken out before an agent comes. A card would be gone from the order they are at, and
/// Nova keeps neither a card nor a code as a password.
#[test]
fn a_card_that_a_person_wrote_stays_and_is_not_kept_as_a_password() {
    for field in [
        r#"autocomplete: "cc-csc", type: "password""#,
        r#"name: "cvc", type: "password""#,
        r#"name: "otp", type: "text""#,
    ] {
        let does = format!(
            r#"pass.type = "text"; pass.name = "city"; Object.assign(name, {{ {field} }});
            globalThis.novaSigns = (what) => {{ const it = JSON.parse(what); if ("words" in it) order.push("kept"); }};
            name.value = "4737"; happens("input", name); order.push(nova.wipe(), name.value); happens("submit", form);"#
        );
        let said = order("", &does);
        assert_eq!(said[..2], ["true", "4737"], "{field}");
        assert!(!said.contains(&"kept".to_owned()), "{field}: {said:?}");
    }
}
