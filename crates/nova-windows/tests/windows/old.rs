//! A window with the controls of Windows itself.

use crate::world::{Specimen, World, hidden};

#[test]
fn a_window_is_read_in_words_and_its_password_is_not() {
    if !hidden("old::a_window_is_read_in_words_and_its_password_is_not") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let open = w.windows.open();
    println!("{open:#?}");
    let one = open.iter().find(|o| o.id == it.id()).expect("it is listed");
    assert_eq!((one.name.as_str(), one.no), (it.title.as_str(), None));
    let id = w.windows.lend(it.id()).unwrap();
    let look = w.look(id);
    println!("{look}");
    for line in [
        "field \"Name\" = \"Ada\"",
        "password \"Password\" = (hidden)",
        "field \"Number\" = \"A-1001\" (read only)",
        "checkbox \"Remember me\" (off)",
        "radio \"Red\" (off)",
        "choice \"Country\"",
        "option \"Fruit 1\"",
        "button \"Save\"",
        "button \"Never\" (switched off)",
        "Saved 0 times",
        "menu File > New, Save, Close all (switched off), More > (Deep)",
    ] {
        assert!(look.contains(line), "no {line} in\n{look}");
    }
    assert!(!look.contains("swordfish"), "{look}");
    let all = w.does(id, "say(look({ all: true })); say(read()); return read(\"Password\")");
    assert!(!all.contains("swordfish") && all.ends_with("(hidden)"), "{all}");
}

/// A yes for one of them is none for the other, though both say the same of themselves.
#[test]
fn two_that_run_of_the_same_program_are_told_apart() {
    if !hidden("old::two_that_run_of_the_same_program_are_told_apart") {
        return;
    }
    let (w, one, two) = (World::new(), Specimen::new("old", &[]), Specimen::new("old", &[]));
    let of = |it: &Specimen| {
        let open = w.windows.open().into_iter().find(|o| o.id == it.id()).expect("it is listed");
        (open.program, open.of.expect("Windows says when it began"))
    };
    let (first, second) = (of(&one), of(&two));
    assert_eq!(first.0, second.0);
    assert!(first.1 != second.1 && first.1.since > 0, "{first:?} {second:?}");
    assert_eq!(of(&one), first, "and it stays the same one");
}

#[test]
fn an_agent_fills_a_form_in_the_background() {
    if !hidden("old::an_agent_fills_a_form_in_the_background") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let said = w.does(
        id,
        r#"type("Name", "Grace"); type("Name", " Hopper", { add: true }); type("Password", "new one");
           type("Notes", "one\ntwo"); press("Remember me"); press("Blue"); choose("Country", "norway");
           choose("Fruits", "Fruit 3"); menu("File > Save"); menu("File > More > Deep"); press("Save");
           waitFor("Saved 1 times"); say(read("Name")); say(read("Notes")); return look()"#,
    );
    println!("{said}");
    println!("{:?}", it.did());
    assert!(said.starts_with("Grace Hopper\none"), "{said}");
    for line in [
        "checkbox \"Remember me\" (on)",
        "radio \"Blue\" (on)",
        "choice \"Country\" = \"Norway\"",
        "\"Fruit 3\" (chosen",
    ] {
        assert!(said.contains(line), "no {line} in\n{said}");
    }
    let did = it.did();
    for line in [
        "text 101 5",
        "text 101 12",
        "password",
        "remember 1",
        "color 106",
        "country 1",
        "fruit 2",
        "menu save",
        "menu deep",
        "save",
    ] {
        assert!(did.iter().any(|d| d == line), "no {line} in {did:?}");
    }
}

#[test]
fn what_was_chosen_far_down_a_list_is_told() {
    if !hidden("old::what_was_chosen_far_down_a_list_is_told") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    // One that is walked to, and one that is not.
    for fruit in ["Fruit 20", "Fruit 33"] {
        let look = w.does(id, &format!("choose('Fruits', '{fruit}'); return look()"));
        println!("{look}");
        assert!(look.contains(&format!("list \"Fruits\" = \"{fruit}\"")), "{look}");
        assert!(look.contains(&format!("\"{fruit}\" (chosen")) && !look.contains("\"Fruit 1\""), "{look}");
    }
    let away = w.does(id, "while (scroll('up', 'Fruits')); return look()");
    assert!(away.contains("list \"Fruits\" = \"Fruit 33\"") && away.contains("\"Fruit 1\""), "{away}");
}

#[test]
fn what_cannot_be_done_is_said_and_not_done() {
    if !hidden("old::what_cannot_be_done_is_said_and_not_done") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    for (program, why) in [
        ("press('Nothing')", "nothing called \"Nothing\""),
        ("press('Never')", "switched off"),
        ("press(900)", "no number 900"),
        ("type('Number', 'x')", "read only"),
        ("choose('Country', 'Peru')", "There is \"Austria\", \"Norway\", \"Portugal\""),
        ("menu('File > Close all')", "switched off"),
        ("menu('File > Print')", "There is \"New\", \"Save\", \"Close all\", \"More\""),
        ("key('Ctrl+Q')", "closes or quits"),
        ("key('Ctrl+V')", "clipboard"),
        ("press('Save', { times: 2 })", "needs the person's mouse"),
        ("waitFor('Peace', 0.5)", "in vain"),
        ("goto('x')", "goto"),
    ] {
        let said = w.fails(id, program);
        println!("{program}: {said}");
        assert!(said.contains(why), "{program}: {said}");
    }
    assert_eq!(it.did(), Vec::<String>::new());
}

#[test]
fn a_dialog_of_the_window_belongs_to_it() {
    if !hidden("old::a_dialog_of_the_window_belongs_to_it") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let said = w.does(id, r#"press("Delete"); waitFor("cannot be undone"); say(look()); press("Yes, delete"); waitFor({ gone: "undone" })"#);
    println!("{said}");
    assert!(said.contains("dialog \"Really delete?\"") && said.contains("button \"Yes, delete\""), "{said}");
    assert_eq!(it.did(), ["dialog", "deleted"]);
}

/// A key that is for nothing in particular goes where a person's would: to the dialog, not to the window under it.
#[test]
fn escape_closes_the_dialog() {
    if !hidden("old::escape_closes_the_dialog") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let keys = r#"press("Delete"); waitFor("cannot be undone"); key("Escape"); waitFor({ gone: "undone" }, 3)"#;
    w.does(id, &format!(r#"type("Name", "Grace"); {keys}"#));
    let did: Vec<_> = it.did().into_iter().filter(|did| !did.starts_with("text")).collect();
    assert_eq!(did, ["dialog", "kept"]);
}
