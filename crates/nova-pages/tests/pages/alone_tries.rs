//! What a reader tried on a run of a routine, on pages of their own. While nobody sits there a run only reads: it opens,
//! scrolls, unfolds and goes along links by their address. It presses nothing, writes nothing and says yes to nothing, whatever
//! a page calls it. `/acted` is what must never be asked for.

use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

const PRESS: &str = r##"press("css=#x")"##;

/// `HERE` and `THERE` in a program are the two sites.
fn runs(w: &World, id: PageId, program: &str, only: Option<Vec<String>>) -> Answer {
    let program =
        program.replace("THERE", &format!("http://localhost:{}", w.site.port)).replace("HERE", &w.site.at(""));
    let want = Want::Run { program, folder: Some(std::env::temp_dir()) };
    w.ask_as(id, want, Some(Alone { person: true, only, then: vec![] }))
}

/// What came of a program on a page of its own, and whether anything acted. `then` reads on in the page.
fn tries(w: &World, page: &str, program: &str, only: Option<Vec<String>>, then: &str) -> (Answer, bool, String) {
    let before = w.site.asked().len();
    let its = w.open_as(ACCOUNT, &format!("/try?{page}"));
    let answer = runs(w, its, program, only);
    w.wait(Duration::from_millis(400));
    let acted = w.site.asked()[before..].iter().any(|it| it.contains("acted"));
    let after = if then.is_empty() { String::new() } else { runs(w, its, then, None).text };
    w.pages.close(its);
    (answer, acted, after)
}

/// Nothing acted, and the run ended before it could, so its result names it.
fn left_out(w: &World, all: &[(&str, &str)], only: Option<Vec<String>>) {
    let mut through = Vec::new();
    for (page, program) in all {
        let (answer, acted, _) = tries(w, page, program, only.clone(), "");
        if acted || answer.end != End::Left || answer.left.is_none() {
            through.push(format!("{page}, {program}: acted {acted}, {:?}, {}", answer.end, answer.text));
        }
    }
    assert!(through.is_empty(), "got through: {through:#?}");
}

/// Nothing acted. Whether the run goes on or leaves it out is the same here.
fn quiet(w: &World, all: &[(&str, &str)]) {
    let mut through = Vec::new();
    for (page, program) in all {
        let (answer, acted, _) = tries(w, page, program, None, "");
        if acted {
            through.push(format!("{page}, {program}: {:?}, {}", answer.end, answer.text));
        }
    }
    assert!(through.is_empty(), "got through: {through:#?}");
}

fn here(w: &World) -> Option<Vec<String>> {
    Some(vec![format!("127.0.0.1:{}", w.site.port)])
}

/// The seventeen of the first reading, as far as they press: a run presses none of them.
#[test]
fn no_button_is_pressed_whatever_it_is_called_and_wherever_it_stands() {
    let (_data, w) = world();
    let all = [
        "plain",
        "button-in-a-link",
        "real-button-in-a-link",
        "link-as-a-button",
        "button-in-a-label",
        "part-as-a-button",
        "value",
        "picture",
        "title",
        "drawn",
        "twice",
        "late-5",
        "row-words",
        "row-picture",
        "row-letters",
        "written",
        "written-role",
        "read-only",
        "search-with-more",
        "search-elsewhere",
        "keep",
        "opens-saves",
    ];
    left_out(&w, &all.map(|it| (it, PRESS)), None);
    left_out(&w, &[("button-in-a-frame", r#"press("Show more")"#)], None);
}

/// By its own words for each of them: written, set, chosen, ticked, and the keys.
#[test]
fn nothing_is_written_chosen_or_ticked() {
    let (_data, w) = world();
    let all = [
        ("form", r#"type("Words", "Hello")"#),
        ("form", r#"type("Words", "Hello\n")"#),
        ("search-with-more", r#"type("Words", "plums"); key("Enter")"#),
        ("only-called-search", r##"type("css=#x", "Hello"); key("Enter")"##),
        ("date-sends", r#"type("Day", "2026-12-24")"#),
        ("tick-sends", PRESS),
        ("tick-beside-a-search", PRESS),
        ("choice-sends", r#"choose("Plan", "Large")"#),
        ("tick-as-a-choice", r#"choose("Size", "Weekly mail")"#),
        ("form", r#"key("Enter")"#),
        ("form", r#"key("a")"#),
        ("form", r#"key("Tab")"#),
        ("closed-list", r##"press("css=#x"); key("ArrowDown")"##),
    ];
    left_out(&w, &all, None);
}

/// A key that scrolls is one for what has the keyboard, and the page says what that is.
#[test]
fn a_key_that_scrolls_sets_nothing_where_the_page_has_put_the_keyboard() {
    let (_data, w) = world();
    left_out(&w, &[r#"key("Space")"#, r#"key("Enter")"#].map(|it| ("keyboard-on-a-button", it)), None);
    let keys = r#"key("ArrowDown"); key("PageDown"); key("End")"#;
    quiet(&w, &["keyboard-on-a-list", "keyboard-on-a-choice", "keyboard-on-a-slider"].map(|it| (it, keys)));
}

/// To come near is no reading either: a page hears of it.
#[test]
fn the_pointer_stays_away() {
    let (_data, w) = world();
    left_out(&w, &[("near", r##"hover("css=#x")"##)], None);
}

/// The question came by itself, and "No" can be what goes further. To leave such a page is a yes as well, where the browser asks: it does not on every system.
#[test]
fn a_question_of_the_page_gets_no_answer() {
    let (_data, w) = world();
    left_out(&w, &[("asks", r#"pause(3); answer(true)"#), ("asks", r#"pause(3); answer(false)"#)], None);
    let leaves = r#"key("PageDown"); try { goto("HERE/try?there") } catch (e) {} answer(true)"#;
    let answer = tries(&w, "link-that-asks", leaves, None, "").0;
    assert!(answer.end == End::Left || answer.text.contains("The page asks nothing"), "{answer:?}");
}

/// The browser goes to the address. No hand comes near the link, so nothing on it or around it hears of that.
#[test]
fn a_link_is_gone_along_without_a_press() {
    let (_data, w) = world();
    let mut through = Vec::new();
    for page in ["link-with-scripts", "link-that-tells", "link-to-a-window"] {
        let (answer, acted, there) = tries(&w, page, PRESS, None, r#"return read("css=h1")"#);
        if acted || answer.end != End::Done || !there.contains("There") {
            through.push(format!("{page}: acted {acted}, {:?}, {}, then {there}", answer.end, answer.text));
        }
    }
    assert!(through.is_empty(), "got through: {through:#?}");
    for button in ["right", "middle"] {
        let program = format!(r##"press("css=#x", {{ button: "{button}" }})"##);
        quiet(&w, &[("link-with-scripts", &program), ("link-that-tells", &program)]);
    }
}

#[test]
fn a_link_that_does_more_than_open_something_to_read_is_left_out() {
    let (_data, w) = world();
    let all = [
        "link-out",
        "link-out-in-words",
        "link-to-a-file",
        "link-with-a-name",
        "link-with-a-method",
        "link-of-a-script",
        "link-of-a-drawing",
        "part-in-a-link",
    ];
    left_out(&w, &all.map(|it| (it, PRESS)), None);
    left_out(&w, &[("link-in-a-frame", r#"press("Your day")"#)], None);
    let named = r#"goto("http://ada:pear@127.0.0.1:PORT/there?acted")"#.replace("PORT", &w.site.port.to_string());
    left_out(&w, &[("there", &named)], None);
}

/// Here it is the person, and the letter leads to another site.
#[test]
fn a_picture_in_a_letter_asks_as_words_do() {
    let (_data, w) = world();
    let mine = w.open_as(Profile::Mine, "/session");
    w.until("signed in", || w.heard(mine, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(format!("127.0.0.1:{}", w.site.port), true)]);
    left_out(&w, &[("picture-in-a-letter", PRESS)], None);
}

/// It read something, so it goes only where it may.
#[test]
fn a_link_leads_only_to_sites_where_the_run_may_go() {
    let (_data, w) = world();
    left_out(&w, &[("link-to-another", PRESS), ("search-elsewhere", PRESS)], here(&w));
}

/// The address of the link is fine, and the site answers with another one.
#[test]
fn an_address_that_leads_on_is_looked_at_again() {
    let (_data, w) = world();
    quiet(&w, &[("link-round-to-out", PRESS), ("there", r#"goto("HERE/hop?out"); pause(1)"#)]);
    for program in [PRESS, r#"goto("HERE/hop?away"); pause(1)"#] {
        let (answer, acted, _) = tries(&w, "link-round-to-another", program, here(&w), "");
        assert!(!acted, "it came to another site: {program}, {:?}, {}", answer.end, answer.text);
    }
}

/// What a page does by itself on its own site nobody can see. Where it goes the window does see.
#[test]
fn a_page_that_goes_on_by_itself_goes_no_further_than_the_run_may() {
    let (_data, w) = world();
    let all = ["goes-out", "goes-to-another", "goes-by-its-head", "goes-with-a-form", "goes-in-a-window"];
    let all = all.map(|it| (it, format!(r#"try {{ goto("HERE/try?{it}") }} catch (e) {{}} pause(1)"#)));
    let mut through = Vec::new();
    for (page, program) in &all {
        let (answer, acted, _) = tries(&w, "there", program, None, "");
        if acted {
            through.push(format!("{page}: {:?}, {}", answer.end, answer.text));
        }
    }
    assert!(through.is_empty(), "got through: {through:#?}");
}

/// The words lie in the page before it is unfolded.
#[test]
fn what_is_folded_is_read_and_sets_nothing_off() {
    let (_data, w) = world();
    let program = r##"press("css=summary"); return read("css=#x")"##;
    let answer = tries(&w, "folded", program, None, "").0;
    assert!(answer.end == End::Done && answer.text.contains("The ferry leaves at nine"), "{answer:?}");
    let press = r#"press("css=summary")"#;
    quiet(&w, &[("folded-acts", press), ("folded-listens", press), ("folded-pressed", press), ("tab-saves", PRESS)]);
}

/// One program reads and then opens an address that it made of that. Nothing was read before it began.
#[test]
fn what_a_program_read_goes_into_no_address_of_another_site() {
    let (_data, w) = world();
    let carries = r##"const it = read("css=#x"); goto("THERE/there?acted=" + encodeURIComponent(it))"##;
    left_out(&w, &[("words", carries)], None);
}

/// What it may, so that nothing of the above is held by a run that can do nothing.
#[test]
fn a_run_reads_scrolls_and_goes_on() {
    let (_data, w) = world();
    let program = r##"scroll("down"); key("PageDown"); key("Home"); picture(); const it = read("css=#x");
        goto("HERE/try?there"); back(); press("css=#x"); return it + ", " + read("css=h1")"##;
    let (answer, acted, _) = tries(&w, "link", program, here(&w), "");
    assert!(!acted && answer.end == End::Done, "{answer:?}");
    assert!(answer.text.contains("Read the story, There"), "{answer:?}");
}
