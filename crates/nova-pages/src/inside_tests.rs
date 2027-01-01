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

/// What Nova hears of words, without what else a hand did.
fn of_words(does: &str) -> String {
    order("", &format!("tells(); {does}")).into_iter().filter(|it| it != "typed did").collect::<Vec<_>>().join("|")
}

/// Only a page in which nothing was typed is put away, so Nova hears of the first letter, and when a hand took all of it out.
#[test]
fn nova_knows_whether_words_of_a_hand_stand_there() {
    let writes = r#"name.value = "x"; happens("input", name);"#;
    let empties = r#"name.value = ""; happens("input", name);"#;
    let also = r#"key(paper, "a");"#;
    for (how, does, told) in [
        ("a letter, and another", format!("{writes}{writes}"), "typed here"),
        ("taken out by hand", format!("{writes}{empties}"), "typed here|typed none"),
        ("and written again", format!("{writes}{empties}{writes}"), "typed here|typed none|typed here"),
        ("another place still has some", format!("{writes}{also}{empties}"), "typed here"),
        ("emptied by the site", format!(r#"{writes} name.value = ""; passes(9000);"#), "typed here"),
        ("in a frame", format!("globalThis.top = {{}}; {writes}{empties}"), "typed inside"),
    ] {
        assert_eq!(of_words(&does), told, "{how}");
    }
}

/// What cannot be seen from outside is taken for written, and a picture is no word.
#[test]
fn what_nobody_can_look_into_counts_as_written() {
    let host = r#"const host = element({ localName: "x-field" }); delete host.value;"#;
    for (how, does, told) in [
        ("a part that is closed", format!(r#"{host} happens("input", host);"#), "typed here"),
        ("a picture alone", r#"paper.querySelector = () => ({}); happens("input", paper);"#.into(), "typed here"),
        ("an editor that is empty", r#"paper.querySelector = () => null; happens("input", paper);"#.into(), ""),
    ] {
        assert_eq!(of_words(&does), told, "{how}");
    }
}

/// One who tried a filter and took it back left nothing there. A site may have changed it by itself before the hand came.
#[test]
fn a_choice_counts_only_when_it_is_other_than_the_page_had_it() {
    let has = r#"const input = { localName: "input" }, box = element({ ...input, type: "checkbox", value: "on", checked: true });
        const slider = element({ ...input, type: "range", value: "50" }), list = element({ localName: "select", value: "a", options: [{ selected: true }, { selected: false }] });
        const a = element({ ...input, type: "radio", name: "size", value: "a", checked: true }), b = element({ ...a, value: "b", checked: false });
        a.form = b.form = { elements: [name, a, b] };
        const hand = (it, does, at = it) => { happens("pointerdown", at); does(); happens("input", it); };
        const ticks = () => hand(box, () => box.checked = !box.checked);
        const slides = (to) => hand(slider, () => slider.value = to);
        const picks = (n) => hand(list, () => list.options.forEach((it, at) => it.selected = at === n));
        const takes = (it) => hand(it, () => { a.checked = it === a; b.checked = it === b; });"#;
    for (how, does, told) in [
        ("a box", "ticks()", "typed here"),
        ("a box, and back", "ticks(); ticks()", "typed here|typed none"),
        ("three times", "ticks(); ticks(); ticks()", "typed here|typed none|typed here"),
        (
            "by its words",
            "hand(box, () => box.checked = false, element({ closest: (it) => it === 'label' ? { control: box } : null })); ticks()",
            "typed here|typed none",
        ),
        (
            "with the keys",
            r#"key(box, " "); box.checked = false; happens("input", box); ticks()"#,
            "typed here|typed none",
        ),
        ("a slider", "slides('70')", "typed here"),
        ("a slider, and back", "slides('70'); slides('50')", "typed here|typed none"),
        ("a list", "picks(1)", "typed here"),
        ("a list, and back", "picks(1); picks(0)", "typed here|typed none"),
        ("one of two", "takes(b)", "typed here"),
        ("one of two, and back", "takes(b); takes(a)", "typed here|typed none"),
        ("back, but words stand there", r#"ticks(); name.value = "x"; happens("input", name); ticks()"#, "typed here"),
        ("changed by nobody knows what", r#"box.checked = false; happens("input", box)"#, "typed here"),
    ] {
        assert_eq!(of_words(&format!("{has} {does}")), told, "{how}");
    }
}

/// A page that was only read goes after half an hour. Nova hears once of each document that somebody did something in it.
#[test]
fn nova_knows_whether_a_hand_did_something_there() {
    let press = r#"happens("pointerdown", element({ localName: "p" }));"#;
    for (how, does, told) in [
        ("a press", press.to_owned(), "did"),
        ("another one", format!("{press}{press}"), "did"),
        ("a key", r#"key(element({ localName: "p" }), "j");"#.into(), "did"),
        ("a film that is stopped", r#"happens("pause", element({ localName: "video", muted: false }));"#.into(), "did"),
        ("one without sound that begins by itself", r#"happens("play", element({ muted: true }));"#.into(), ""),
        ("the wheel", r#"happens("wheel", element({}));"#.into(), ""),
        ("on the way out of the tab", r#"key(paper, "Control"); key(paper, "Tab", { ctrlKey: true });"#.into(), ""),
        ("by a script", r#"happens("pointerdown", paper, { isTrusted: false });"#.into(), ""),
    ] {
        let said = order("", &format!("tells(); {does}"));
        let did: Vec<_> = said.iter().filter_map(|it| it.strip_prefix("typed ")).filter(|it| *it == "did").collect();
        assert_eq!(did.join("|"), told, "{how}");
    }
}

/// Many an editor takes the key for itself and writes the letter by script. The engine says nothing of an input then.
#[test]
fn a_letter_that_the_site_writes_itself_counts_as_typed() {
    for (how, does, told) in [
        ("a letter", r#"key(paper, "a")"#, "typed here"),
        ("one that needs two keys", r#"key(paper, "@", { ctrlKey: true, altKey: true })"#, "typed here"),
        ("in a field", r#"key(name, "a")"#, "typed here"),
        ("what was copied", r#"happens("paste", paper)"#, "typed here"),
        ("copies", r#"key(paper, "c", { ctrlKey: true }); key(paper, "c", { metaKey: true })"#, ""),
        ("goes down", r#"key(paper, "ArrowDown")"#, ""),
        ("where nothing is written", r#"key(element({ localName: "p" }), " ")"#, ""),
        ("on a box to tick", r#"key(element({ localName: "input", type: "checkbox" }), " ")"#, ""),
        ("by a script", r#"key(paper, "a", { isTrusted: false })"#, ""),
    ] {
        assert_eq!(of_words(does), told, "{how}");
    }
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
            order.push(nova.value(name), [nova.secrets()].some((it) => [...it.all, ...it.alone].includes("{words}"))); nova.cover(true);"#
        );
        let said = order("", &does);
        assert_eq!(said[..2], ["(hidden)", "true"], "{field}");
        assert!(said.contains(&"-webkit-text-security".to_owned()), "{field}: in a picture");
    }
    // As the site writes it down again.
    let does = format!(
        r#"Object.assign(name, {{ autocomplete: "cc-number", value: "{CARD}" }}); order.push(...nova.secrets().all);"#
    );
    assert!(order("", &does).contains(&"4111 1111 1111 1111".to_owned()));
    // One of fifteen digits stands in three groups, also on the card itself.
    let does = r#"Object.assign(name, { autocomplete: "cc-number", value: "378282246310005" }); order.push(...nova.secrets().all);"#;
    let said = order("", does);
    assert!(["3782 822463 10005", "3782-822463-10005"].iter().all(|it| said.contains(&(*it).to_owned())), "{said:?}");
}

/// Also where the site has no name for it that every browser knows.
#[test]
fn a_field_for_a_code_that_was_sent_is_told_from_every_other_field() {
    let asks = |field: &str| {
        order("", &format!(r#"Object.assign(name, {{ {field} }}); order.push(nova.asksCode());"#)) == ["true"]
    };
    for field in [
        r#"autocomplete: "one-time-code""#,
        r#"name: "otp""#,
        r#"placeholder: "Verification code""#,
        r#"labels: [{ textContent: "Enter the 6-digit code" }]"#,
        r#"labels: [{ textContent: "Confirmation code" }]"#,
        r#"placeholder: "Login code""#,
        r#"labels: [{ textContent: "Code" }]"#,
        r#"name: "code", labels: [{ textContent: "Enter the code to restore access" }]"#,
        // So many sites call it, and it is also what stands on the back of a card. Its own mark says which one it is.
        r#"autocomplete: "one-time-code", labels: [{ textContent: "Security code" }]"#,
    ] {
        assert!(asks(field), "{field}");
    }
    for field in [
        r#"name: "user""#,
        r#"name: "postcode""#,
        r#"labels: [{ textContent: "Promo code" }]"#,
        r#"labels: [{ textContent: "Country code" }]"#,
        r#"name: "code", labels: [{ textContent: "Product code" }]"#,
        r#"name: "code", placeholder: "Invitation code""#,
        // Nobody can type into these.
        r#"type: "checkbox", labels: [{ textContent: "Two-factor authentication" }]"#,
        r#"type: "radio", name: "otp_method""#,
        r#"placeholder: "Security code (3 digits)""#,
        r#"autocomplete: "cc-csc""#,
        r#"autocomplete: "one-time-code", getClientRects: () => []"#,
        r#"autocomplete: "one-time-code", disabled: true"#,
    ] {
        assert!(!asks(field), "{field}");
    }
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

/// A password and a code that a person wrote are taken out before an agent comes. A card would be gone from the order they are
/// at. Nova keeps neither a card nor a code as a password.
#[test]
fn a_card_that_a_person_wrote_stays_and_is_not_kept_as_a_password() {
    for (field, stays) in [
        (r#"autocomplete: "cc-csc", type: "password""#, true),
        (r#"name: "cvc", type: "password""#, true),
        (r#"name: "otp", type: "password""#, false),
    ] {
        let does = format!(
            r#"pass.type = "text"; pass.name = "city"; Object.assign(name, {{ {field} }});
            globalThis.novaSigns = (what) => {{ const it = JSON.parse(what); if ("words" in it) order.push("kept"); }};
            Object.getOwnPropertyDescriptor = () => ({{ set(it) {{ this.value = it; }} }}); globalThis.Event = InputEvent;
            name.value = "4737"; happens("input", name); happens("submit", form); order.push(nova.wipe(), name.value);"#
        );
        let said = order("", &does);
        assert!(!said.contains(&"kept".to_owned()), "{field}: {said:?}");
        assert_eq!(said[said.len() - 2..], ["true", if stays { "4737" } else { "" }], "{field}");
    }
}

/// The first says what it is, or all of them do together. Each box alone is what one knows one's card by.
#[test]
fn a_number_in_four_boxes_is_one_number() {
    for (first, last) in [("", "1111"), (r#"id: "card-number-1","#, "9")] {
        let does = format!(
            r#"const boxes = ["4111", "1111", "1111", "{last}"].map((value, n) => element({{
                localName: "input", type: "tel", maxLength: 4, form, value, ...(n ? {{}} : {{ {first} }}) }}));
            const city = element({{ localName: "input", type: "text", maxLength: 40, form, value: "Berlin" }});
            document.querySelectorAll = (path) => path === "input" ? [name, ...boxes, city] : [];
            const {{ all, alone }} = nova.secrets();
            order.push(...boxes.map(nova.value), nova.value(city), all.includes("4111111111111111"), all.includes("1111"), alone.includes("1111"));"#
        );
        let said = order("", &does);
        let whole = if first.is_empty() { "true" } else { "false" };
        assert_eq!(said, ["(hidden)", "(hidden)", "(hidden)", "(hidden)", "Berlin", whole, "false", "true"], "{first}");
    }
    // Three short fields that are something else.
    let date = r#"const all = ["24", "12", "2026"].map((value) => element({ localName: "input", type: "text", maxLength: 4, form, value }));
        document.querySelectorAll = (path) => path === "input" ? all : []; nova.secrets(); order.push(...all.map(nova.value));"#;
    assert_eq!(order("", date), ["24", "12", "2026"]);
}

/// Many shops put a word over a field and tie the two together by their look alone.
#[test]
fn a_label_that_only_stands_beside_a_field_counts() {
    let is = |words: &str, between: &str| {
        let does = format!(
            r#"const label = {{ localName: "div", textContent: "{words}", previousSibling: null }};
            name.value = "4111 11"; name.previousSibling = {{ textContent: "  ", previousSibling: {between} }}; order.push(nova.value(name));"#
        );
        order("", &does).remove(0)
    };
    assert_eq!(is("Card number *", "label"), "(hidden)");
    assert_eq!(
        is("Card number", r#"{ localName: "input", previousSibling: label }"#),
        "4111 11",
        "it belongs to the field before"
    );
    assert_eq!(is("Customer number", "label"), "4111 11");
}

/// A timetable or a list of a stock. Nobody waits for it, neither an agent nor the person whose page it is.
#[test]
fn a_page_of_two_thousand_small_fields_is_looked_through_once() {
    let does = r#"let reads = 0;
        const all = Array.from({ length: 2000 }, (_, n) => {
            const it = element({ localName: "input", type: "text", maxLength: 4, form });
            return Object.defineProperty(it, "value", { get() { if (++reads > 60000) throw new Error("again and again"); return String(1000 + n); } });
        });
        document.querySelectorAll = (path) => path === "input" ? all : [];
        nova.secrets(); nova.secrets(); order.push(nova.value(all[7]));"#;
    assert_eq!(order("", does), ["1007"]);
}

/// What one field says of itself goes no further with each look.
#[test]
fn a_card_in_a_row_of_small_fields_hides_no_more_with_each_look() {
    let does = r#"const all = Array.from({ length: 30 }, (_, n) => element({ localName: "input", type: "text", maxLength: 4, form, value: String(1000 + n) }));
        all[0].name = "card-number"; all[20].name = "cvc";
        document.querySelectorAll = (path) => path === "input" ? all : [];
        for (let n = 0; n < 5; n++) nova.secrets();
        order.push(all.flatMap((it, n) => nova.value(it) === "(hidden)" ? [n] : []).join(" "));"#;
    assert_eq!(order("", does), ["0 1 2 3 4 20"]);
}
