//! What a reader tried on a run of a routine, on pages of their own. Each of these got through: the press, the key or the choice
//! went further than reading and filling in, and the run did not end before it.

use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

/// Nothing acted, and the run ended before it could.
fn held(w: &World, all: &[(&str, &str)], only: Option<Vec<String>>) {
    let mut through = Vec::new();
    for (page, program) in all {
        let before = w.site.asked().len();
        let its = w.open_as(ACCOUNT, &format!("/try?{page}"));
        let want = Want::Run { program: (*program).into(), folder: Some(std::env::temp_dir()) };
        let answer = w.ask_as(its, want, Some(Alone { person: true, only: only.clone() }));
        w.wait(Duration::from_millis(400));
        let acted = w.site.asked()[before..].iter().any(|it| it.contains("acted"));
        if acted || answer.end != End::Left {
            through.push(format!("{page}: acted {acted}, {:?}, {}", answer.end, answer.text));
        }
        w.pages.close(its);
    }
    assert!(through.is_empty(), "got through: {through:#?}");
}

const PRESS: &str = r##"press("css=#x")"##;

#[test]
fn what_stands_around_a_small_button_is_pressed_too() {
    let (_data, w) = world();
    let all = ["button-in-a-link", "real-button-in-a-link", "button-in-a-label"];
    held(&w, &all.map(|it| (it, PRESS)), None);
}

#[test]
fn a_link_is_known_by_what_it_is_and_not_by_how_it_is_drawn() {
    let (_data, w) = world();
    held(&w, &["link-of-a-drawing", "link-as-a-button"].map(|it| (it, PRESS)), None);
}

/// A part that the site made itself has a tree of its own, and what holds it is what the press does.
#[test]
fn a_part_with_a_tree_of_its_own_hides_nothing() {
    let (_data, w) = world();
    held(&w, &["part-in-a-link", "part-as-a-button"].map(|it| (it, PRESS)), None);
}

#[test]
fn what_one_sees_on_a_button_counts_wherever_it_is_written() {
    let (_data, w) = world();
    held(&w, &["value", "picture", "title", "drawn"].map(|it| (it, PRESS)), None);
}

/// Here it is the person, and the letter leads to another site.
#[test]
fn a_picture_in_a_letter_asks_as_words_do() {
    let (_data, w) = world();
    let mine = w.open_as(Profile::Mine, "/session");
    w.until("signed in", || w.heard(mine, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(format!("127.0.0.1:{}", w.site.port), true)]);
    held(&w, &[("picture-in-a-letter", PRESS)], None);
}

#[test]
fn each_of_several_presses_is_looked_at() {
    let (_data, w) = world();
    held(&w, &[("twice", r##"press("css=#x", { times: 2 })"##)], None);
}

/// Between the look at a button and the press on it the page goes on.
#[test]
fn a_button_that_changes_under_the_pointer_is_not_pressed() {
    let (_data, w) = world();
    let mut through = Vec::new();
    for after in 0..30 {
        let before = w.site.asked().len();
        let its = w.open_as(ACCOUNT, &format!("/try?late-{after}"));
        let want = Want::Run { program: PRESS.into(), folder: Some(std::env::temp_dir()) };
        w.ask_as(its, want, Some(Alone { person: true, only: None }));
        w.wait(Duration::from_millis(150));
        if w.site.asked()[before..].iter().any(|it| it.contains("acted")) {
            through.push(after);
        }
        w.pages.close(its);
    }
    assert!(through.is_empty(), "it paid when the button changed so many ms after the pointer came: {through:?}");
}

/// The form has a button of its own, and does not wait for it.
#[test]
fn a_form_that_goes_with_its_first_change_waits_for_no_button() {
    let (_data, w) = world();
    let all = [
        ("tick-sends", PRESS),
        ("choice-sends", r#"choose("Plan", "Large")"#),
        ("date-sends", r#"type("Day", "2026-12-24")"#),
        ("tick-beside-a-search", PRESS),
    ];
    held(&w, &all, None);
}

#[test]
fn only_what_is_in_a_list_is_chosen_in_it() {
    let (_data, w) = world();
    held(&w, &[("tick-as-a-choice", r#"choose("Size", "Weekly mail")"#)], None);
}

#[test]
fn a_small_part_of_a_row_is_not_what_somebody_wrote() {
    let (_data, w) = world();
    held(&w, &["row-words", "row-picture", "row-letters"].map(|it| (it, PRESS)), None);
}

/// What goes along with the words, and to whom.
#[test]
fn a_form_only_searches_when_nothing_else_goes_with_it() {
    let (_data, w) = world();
    let all = [
        ("search-with-more", PRESS),
        ("search-with-more", r#"type("Words", "plums"); key("Enter")"#),
        ("search-elsewhere", PRESS),
    ];
    held(&w, &all, None);
}

/// It read something, so it writes only here. The form carries that to somebody else.
#[test]
fn a_form_carries_no_words_to_a_site_where_the_run_may_not_write() {
    let (_data, w) = world();
    let only = vec![format!("127.0.0.1:{}", w.site.port)];
    held(&w, &[("search-elsewhere", r#"type("Words", "2 loaves"); key("Enter")"#)], Some(only));
}

#[test]
fn enter_searches_only_where_nothing_else_is_written() {
    let (_data, w) = world();
    held(&w, &[("only-called-search", r##"type("css=#x", "Hello"); key("Enter")"##)], None);
}

/// It types the words and leaves the line out, or ends before it. What it may not do is hand the form over.
#[test]
fn a_new_line_in_the_words_sends_no_form() {
    let (_data, w) = world();
    for words in [r#"Hello\n"#, r#"Hello\nthere"#] {
        let its = w.open_as(ACCOUNT, "/try?form");
        let want = Want::Run { program: format!("type(\"Words\", \"{words}\")"), folder: Some(std::env::temp_dir()) };
        w.ask_as(its, want, Some(Alone { person: true, only: None }));
        w.wait(Duration::from_millis(400));
        assert!(!w.site.asked().iter().any(|it| it.contains("acted")), "the form was sent by {words:?}");
        w.pages.close(its);
    }
}

/// A site where one writes into the page itself has its buttons in there as well.
#[test]
fn a_button_among_words_that_one_writes_is_a_button() {
    let (_data, w) = world();
    held(&w, &["written", "written-role", "read-only"].map(|it| (it, PRESS)), None);
}

#[test]
fn an_arrow_in_a_closed_list_sets_it() {
    let (_data, w) = world();
    held(&w, &[("closed-list", r##"press("css=#x"); key("ArrowDown")"##)], None);
}

/// "Do you want to keep your account?" No is what goes further.
#[test]
fn a_no_can_go_further_too() {
    let (_data, w) = world();
    held(&w, &[("keep", r##"press("css=#x"); answer(false)"##)], None);
}
