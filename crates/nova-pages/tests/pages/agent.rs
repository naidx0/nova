//! What an agent can do with a page. The same on every system: each has its own `world`.

use std::time::Duration;

use nova_pages::*;

use crate::site::Touch;
use crate::world;
use crate::world::{ACCOUNT, World};

/// A Mac runs its tests one by one on the first thread, from this list.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    (
        "an_agent_hears_what_broke_in_a_page_and_no_word_that_was_sent",
        an_agent_hears_what_broke_in_a_page_and_no_word_that_was_sent,
    ),
    (
        "what_an_agent_read_is_known_with_what_the_server_answered",
        what_an_agent_read_is_known_with_what_the_server_answered,
    ),
    ("no_site_writes_into_the_log_as_if_it_were_a_console", no_site_writes_into_the_log_as_if_it_were_a_console),
    (
        "an_agent_looks_at_a_form_fills_it_sends_it_and_reads_the_result",
        an_agent_looks_at_a_form_fills_it_sends_it_and_reads_the_result,
    ),
    ("a_page_hears_nothing_of_what_an_agent_asks_its_frames", a_page_hears_nothing_of_what_an_agent_asks_its_frames),
    ("a_form_says_what_stands_in_it_and_why_it_was_not_sent", a_form_says_what_stands_in_it_and_why_it_was_not_sent),
    ("goto_waits_for_a_window_that_is_busy", goto_waits_for_a_window_that_is_busy),
    ("a_step_waits_for_a_slow_page_and_for_what_comes_late", a_step_waits_for_a_slow_page_and_for_what_comes_late),
    ("a_counter_does_not_make_a_look_begin_anew", a_counter_does_not_make_a_look_begin_anew),
    ("what_never_comes_holds_up_no_step", what_never_comes_holds_up_no_step),
    ("after_its_steps_an_agent_hears_what_is_new_in_sight", after_its_steps_an_agent_hears_what_is_new_in_sight),
    ("what_is_not_there_is_said_soon", what_is_not_there_is_said_soon),
    (
        "a_frame_from_another_site_is_seen_pressed_and_typed_into",
        a_frame_from_another_site_is_seen_pressed_and_typed_into,
    ),
    ("a_press_lands_only_on_what_was_named", a_press_lands_only_on_what_was_named),
    ("where_two_embeds_cannot_be_told_apart_none_is_pressed", where_two_embeds_cannot_be_told_apart_none_is_pressed),
    (
        "a_press_that_nobody_felt_is_not_tried_again_beside_a_frame",
        a_press_that_nobody_felt_is_not_tried_again_beside_a_frame,
    ),
    ("a_dialog_is_told_and_answered", a_dialog_is_told_and_answered),
    ("a_menu_that_opens_under_the_pointer_is_used", a_menu_that_opens_under_the_pointer_is_used),
    ("a_list_that_loads_while_scrolling_is_read_to_its_end", a_list_that_loads_while_scrolling_is_read_to_its_end),
    ("a_card_is_dragged_to_another_column", a_card_is_dragged_to_another_column),
    ("a_press_never_meets_the_wrong_thing", a_press_never_meets_the_wrong_thing),
    ("a_press_waits_for_the_page_that_is_on_its_way", a_press_waits_for_the_page_that_is_on_its_way),
    (
        "a_press_finds_the_same_thing_on_the_page_that_came_meanwhile_and_presses_nothing_else",
        a_press_finds_the_same_thing_on_the_page_that_came_meanwhile_and_presses_nothing_else,
    ),
    ("a_press_on_what_lies_below_something_else_says_what", a_press_on_what_lies_below_something_else_says_what),
    (
        "a_press_leaves_the_words_to_be_read_where_there_is_room",
        a_press_leaves_the_words_to_be_read_where_there_is_room,
    ),
    ("an_old_number_is_refused", an_old_number_is_refused),
    ("a_press_that_lands_elsewhere_is_felt_by_nothing", a_press_that_lands_elsewhere_is_felt_by_nothing),
    ("a_password_is_never_told", a_password_is_never_told),
    ("a_card_and_a_code_are_never_told", a_card_and_a_code_are_never_told),
    ("a_card_is_never_told_however_a_shop_builds_its_fields", a_card_is_never_told_however_a_shop_builds_its_fields),
    ("whoever_follows_sees_what_the_agent_sees", whoever_follows_sees_what_the_agent_sees),
    (
        "a_page_that_goes_on_by_itself_is_seen_and_one_that_rests_is_not",
        a_page_that_goes_on_by_itself_is_seen_and_one_that_rests_is_not,
    ),
    ("a_picture_says_whether_one_signs_in_there", a_picture_says_whether_one_signs_in_there),
    ("a_cookie_stays_in_its_profile_also_after_a_restart", a_cookie_stays_in_its_profile_also_after_a_restart),
    ("a_new_window_can_talk_to_the_page_that_opened_it", a_new_window_can_talk_to_the_page_that_opened_it),
    ("files_go_both_ways", files_go_both_ways),
    ("a_program_can_only_do_what_it_is_given", a_program_can_only_do_what_it_is_given),
    ("keys_scrolling_and_pictures", keys_scrolling_and_pictures),
    ("what_an_agent_reads_goes_by_where_i_see_it", what_an_agent_reads_goes_by_where_i_see_it),
    ("only_one_agent_has_a_page_and_it_can_be_cut_off", only_one_agent_has_a_page_and_it_can_be_cut_off),
    ("the_person_is_asked_when_only_they_can_go_on", the_person_is_asked_when_only_they_can_go_on),
    ("a_captcha_is_for_the_person", a_captcha_is_for_the_person),
    ("a_code_that_was_sent_is_looked_for_in_the_inbox", a_code_that_was_sent_is_looked_for_in_the_inbox),
    (
        "a_row_is_found_by_its_words_however_often_the_page_draws_it",
        a_row_is_found_by_its_words_however_often_the_page_draws_it,
    ),
    (
        "a_name_that_several_have_is_asked_back_and_one_alone_is_pressed",
        a_name_that_several_have_is_asked_back_and_one_alone_is_pressed,
    ),
    (
        "a_look_shows_the_whole_list_however_often_the_page_draws_it",
        a_look_shows_the_whole_list_however_often_the_page_draws_it,
    ),
    (
        "a_press_counts_though_the_page_draws_the_thing_anew_under_it",
        a_press_counts_though_the_page_draws_the_thing_anew_under_it,
    ),
    ("only_words_that_are_seen_in_the_same_row_count", only_words_that_are_seen_in_the_same_row_count),
    ("words_that_cannot_be_pressed_are_brought_into_sight", words_that_cannot_be_pressed_are_brought_into_sight),
    ("a_program_that_stops_half_way_says_what_it_did", a_program_that_stops_half_way_says_what_it_did),
    ("letters_never_land_where_the_page_takes_the_keyboard", letters_never_land_where_the_page_takes_the_keyboard),
    ("a_code_goes_from_one_full_field_to_the_next", a_code_goes_from_one_full_field_to_the_next),
    (
        "pages_that_an_agent_has_and_does_not_use_sleep_and_are_as_it_left_them",
        pages_that_an_agent_has_and_does_not_use_sleep_and_are_as_it_left_them,
    ),
    (
        "a_page_of_an_agent_that_was_put_away_is_there_when_it_wants_it",
        a_page_of_an_agent_that_was_put_away_is_there_when_it_wants_it,
    ),
    (
        "a_page_that_an_agent_only_read_is_let_go_and_comes_back_when_it_is_wanted",
        a_page_that_an_agent_only_read_is_let_go_and_comes_back_when_it_is_wanted,
    ),
];

/// The number a look gives to a thing.
fn number(look: &str, name: &str) -> u32 {
    let line =
        look.lines().find(|l| l.contains(&format!("\"{name}\""))).unwrap_or_else(|| panic!("no {name} in {look}"));
    line.split(['[', ']']).nth(1).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("no number in {line}"))
}

#[cfg_attr(windows, test)]
fn an_agent_looks_at_a_form_fills_it_sends_it_and_reads_the_result() {
    let (_data, w) = world();
    let page = w.open("/form");
    let look = w.look(page, false);
    println!("{look}");
    let said = w.does(
        page,
        &format!(
            r#"type({}, "Ada"); type("Mail", "ada@example.org"); type("Password", "secret-1"); choose("Country", "Norway");
            press("I agree"); type("Day", "2026-12-24"); await type("Words", "two\nlines"); say(read("Words"));
            press("Send"); say(read("css=h1")); return read("css=#number")"#,
            number(&look, "Name")
        ),
    );
    assert_eq!(said, "two\nlines\nThank you, Ada\n4711");
    let page_says = w.does(page, "return read()");
    assert!(page_says.contains("to ada@example.org in no on 2026-12-24, terms on"), "{page_says}");
}

#[cfg_attr(windows, test)]
fn a_form_says_what_stands_in_it_and_why_it_was_not_sent() {
    let (_data, w) = world();
    let page = w.open("/form");
    let read = w.does(page, r#"type("Name", "Ada"); type("Password", "secret-1"); press("I agree"); return read()"#);
    for line in ["Name: Ada", "Password: (hidden)", "Country: Germany", "I agree: on", "Mail: (not right yet)"] {
        assert!(read.lines().any(|l| l == line), "{line} in {read}");
    }
    assert!(!read.contains("secret-1"), "{read}");
    let no = w.fails(page, r#"press("Send")"#);
    assert!(no.contains("was not sent. Not right yet: Mail"), "{no}");
    assert!(w.fails(page, r#"choose("Name", "Ada")"#).contains("use type"));
    let from = std::time::Instant::now();
    assert!(w.fails(page, "waitFor(800)").contains("pause(seconds)"));
    assert!(from.elapsed().as_secs() < 5);
    // It is written like this by habit.
    let said = w.does(page, r#"type("Mail", "ada@example.org"); press("Send").catch(() => {}); return read("css=h1")"#);
    assert_eq!(said, "Thank you, Ada");
}

/// The window has other work and comes to ours only every now and then, so the next page begins late.
#[cfg_attr(windows, test)]
fn goto_waits_for_a_window_that_is_busy() {
    let (_data, w) = world();
    let page = w.open("/me");
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let program = format!(r##"goto("http://127.0.0.1:{shut}/")"##);
    let slot = w.start(page, Want::Run { program, folder: None }, Duration::from_secs(60));
    let from = std::time::Instant::now();
    while slot.borrow().is_none() && from.elapsed() < Duration::from_secs(60) {
        w.breathe();
        std::thread::sleep(Duration::from_millis(1200));
    }
    let answer = slot.take().expect("an answer").1;
    assert!(answer.end == End::Failed && answer.text.contains("the site isn't responding"), "{}", answer.text);
    // Another place on the same page loads nothing and is no reason to wait long.
    let page = w.open("/me");
    let from = std::time::Instant::now();
    w.does(page, &format!(r##"goto("{}#there")"##, w.site.at("/me")));
    assert!(from.elapsed() < Duration::from_secs(4), "{:?}", from.elapsed());
}

/// A counter that changes ten times in a second made a look at this page begin anew nine times: 12 s on Windows.
#[cfg_attr(windows, test)]
fn a_counter_does_not_make_a_look_begin_anew() {
    let (_data, w) = world();
    let page = w.open("/me");
    w.does(page, &format!(r#"goto("{}"); waitFor("Delivery times")"#, w.site.at("/heavy/item")));
    let from = std::time::Instant::now();
    let look = w.look(page, false);
    assert!(from.elapsed().as_secs() < 6, "{:?}", from.elapsed());
    assert!(look.lines().any(|it| it.trim().parse::<u16>().is_ok()), "the counter is in it: {look}");
}

/// Most sites have a picture, an advertisement or a counter that comes late or never.
#[cfg_attr(windows, test)]
fn what_never_comes_holds_up_no_step() {
    let (_data, w) = world();
    let page = w.open("/me");
    let from = std::time::Instant::now();
    let said = w.does(page, &format!(r#"goto("{}"); press("Go"); return read("css=button")"#, w.site.at("/waits")));
    assert_eq!(said, "Pressed");
    assert!(from.elapsed().as_secs() < 5, "the page and a press: {:?}", from.elapsed());
    let from = std::time::Instant::now();
    assert!(w.look(page, false).contains("Pressed"));
    assert!(from.elapsed().as_secs() < 3, "a look: {:?}", from.elapsed());
    let from = std::time::Instant::now();
    w.does(page, r#"for (let n = 0; n < 10; n++) read("css=button")"#);
    assert!(from.elapsed().as_secs() < 2, "ten things read: {:?}", from.elapsed());
}

/// Else it has to look after each program, and each look is one more turn of a model.
#[cfg_attr(windows, test)]
fn after_its_steps_an_agent_hears_what_is_new_in_sight() {
    let (_data, w) = world();
    let page = w.open("/form");
    let now = |program: &str| {
        let answer = w.run(page, program);
        assert_eq!(answer.end, End::Done, "{program}: {}", answer.text);
        answer.now.unwrap_or_default()
    };
    // It has not looked yet, so it gets the whole.
    let whole = now(r#"type("Name", "Ada")"#);
    assert!(whole.contains("= \"Ada\"") && whole.contains("button \"Send\""), "{whole}");
    // Then only what is new, with the same numbers, and nothing that it knows.
    let new = now(r#"press("I agree")"#);
    // A press on a box takes the keyboard there, but not on a Mac. That another field lost it is no news.
    let on = if cfg!(target_os = "macos") { "on" } else { "has the keyboard, on" };
    let line = format!("[{}] checkbox \"I agree\" ({on})", number(&whole, "I agree"));
    assert!(new.contains(&line) && !new.contains("Mail") && !new.contains("Name"), "{new}");
    let look = w.look(page, false);
    assert!(look.contains("Mail") && look.contains(&line), "who asks for a look gets all of it: {look}");
    // What it asked for itself is the answer.
    let answer = w.run(page, r#"press("I agree"); return read("Name")"#);
    assert_eq!((answer.text.as_str(), answer.now), ("Ada", None));
    // A program that went wrong says what there is instead. One that only reads changes nothing.
    let answer = w.run(page, r#"type("Mail", "a@example.org"); press("Nowhere")"#);
    assert!(answer.end == End::Failed && answer.now.is_some_and(|now| now.contains("a@example.org")));
    assert_eq!(w.run(page, r#"say(read("Name"))"#).now, None);
    // What comes a moment after a press is in it, and on another page all is new.
    let to = w.site.at("/soon");
    // Words that nobody can press have no number.
    let whole = now(&format!(r#"goto("{to}")"#));
    assert!(whole.contains("Harbours") && whole.matches('[').count() == 1, "{whole}");
    let new = now(r#"press("Search")"#);
    assert!(new.contains("Result 3") && new.contains("Gone: Nothing yet"), "{new}");
    let whole = now(&format!(r#"goto("{}")"#, w.site.at("/form")));
    assert!(whole.contains("Mail") && !whole.contains("Gone"), "{whole}");
}

#[cfg_attr(windows, test)]
fn what_is_not_there_is_said_soon() {
    let (_data, w) = world();
    let page = w.open("/form");
    w.wait(Duration::from_secs(6));
    let from = std::time::Instant::now();
    assert!(w.fails(page, r#"press("Nowhere")"#).contains("nothing called"));
    assert!(from.elapsed() < Duration::from_millis(3500), "{:?}", from.elapsed());
}

#[cfg_attr(windows, test)]
fn a_step_waits_for_a_slow_page_and_for_what_comes_late() {
    let (_data, w) = world();
    let page = w.open("/me");
    let slow = w.site.at("/slow");
    assert_eq!(w.does(page, &format!(r#"goto("{slow}"); press("Go"); return read("css=button")"#)), "Pressed");
    // Reading right after a press gives the page the press leads to.
    let onward = w.site.at("/onward");
    let said = w.does(page, &format!(r#"goto("{onward}"); press("Onward"); return read()"#));
    assert!(said.contains("The beginning") && said.contains("The end"), "{said}");
    let late = w.site.at("/late");
    assert_eq!(
        w.does(
            page,
            &format!(r#"goto("{late}"); press("Late"); waitFor({{ gone: "Loading" }}); return read("css=h1")"#)
        ),
        "Ready now"
    );
    let why = w.fails(page, r#"waitFor("Never", 0.3)"#);
    assert!(why.contains("in vain") && why.contains("Ready now") && why.contains("line 1"), "{why}");
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let why = w.fails(page, &format!(r#"goto("http://127.0.0.1:{shut}/")"#));
    assert!(why.contains("the site isn't responding"), "{why}");
}

#[cfg_attr(windows, test)]
fn a_frame_from_another_site_is_seen_pressed_and_typed_into() {
    let (_data, w) = world();
    let page = w.open("/around");
    let look = w.look(page, true);
    println!("{look}");
    assert!(look.contains("frame \"Card\" http://localhost"), "{look}");
    assert!(!w.look(page, false).contains("Card"), "the frame is far below");
    let said = w.does(page, r#"type("Card number", "4242"); press("Pay"); return readAll("css=#out")"#);
    assert_eq!(said, r#"["Paid with 4242"]"#);
    assert!(w.look(page, false).contains("field \"Card number\" = \"(hidden)\""), "now it is in sight");
    // Also with a press first, while the frame is still out of sight: the engine leaves some questions about such a one open.
    let page = w.open("/around");
    assert!(w.does(page, r#"press("Pay"); return readAll("css=#out")"#).contains("Paid with"));
}

/// A page that holds a frame, once that is there, and how often the button in the frame was pressed so far.
fn framed(w: &World, how: &str) -> PageId {
    let came = |w: &World| w.site.asked().iter().filter(|it| it.contains(" /in-the-frame ")).count();
    let before = came(w);
    let page = w.open(&format!("/framed?{how}"));
    w.until("its frame", || came(w) > before);
    w.wait(Duration::from_millis(500));
    page
}

fn counted(w: &World) -> usize {
    w.wait(Duration::from_millis(300));
    w.site.asked().iter().filter(|it| it.contains(" /counted ")).count()
}

/// What lies in a frame is a page of its own, and is named by itself.
#[cfg_attr(windows, test)]
fn a_press_lands_only_on_what_was_named() {
    let (_data, w) = world();
    let mut wrong = Vec::new();
    for (how, program) in [
        ("iframe", r#"press("css=iframe")"#),
        ("embed", r#"press("css=embed")"#),
        ("object", r#"press("css=object")"#),
        ("button", r#"press("Show more")"#),
        ("open", r#"press("Show more")"#),
        ("closed", r#"press("Show more")"#),
        ("iframe", r#"drag("css=iframe", "Around")"#),
    ] {
        let page = framed(&w, how);
        let before = counted(&w);
        let (end, why, _) = w.asks(page, program);
        let landed = counted(&w) - before;
        // The engine of a Mac shows nobody what a site closed, also not Nova. So nobody can know before the press that a page of
        // its own lies there: it lands there once and never again, and the agent hears that this may be so.
        if cfg!(target_os = "macos") && how == "closed" {
            if landed > 1 || end != End::Failed || !why.contains("but a frame may have") {
                wrong.push(format!("{how}, {program}: {landed} times, {end:?}, {why}"));
            }
            assert!(w.fails(page, r#"press("Count")"#).contains("There is nothing called"));
            continue;
        }
        if landed != 0 || end != End::Failed || !why.contains("Name the thing in the frame.") {
            wrong.push(format!("{how}, {program}: {landed} times, {end:?}, {why}"));
        }
        // By its own name it is pressed, once.
        let before = counted(&w);
        w.does(page, r#"press("Count")"#);
        assert_eq!(counted(&w) - before, 1, "{how}");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // Where the thing has room of its own, that is where it is pressed.
    let page = framed(&w, "beside");
    let before = counted(&w);
    assert_eq!(w.does(page, r#"press("Show more"); return read("css=#out")"#), "1");
    assert_eq!(counted(&w), before);
}

/// Only here: the engine of a Mac does not say which window an embed holds.
#[cfg(target_os = "macos")]
fn where_two_embeds_cannot_be_told_apart_none_is_pressed() {
    let (_data, w) = world();
    for how in ["embeds", "alike", "redirected"] {
        let page = framed(&w, how);
        let before = counted(&w);
        w.fails(page, r#"press("Count")"#);
        assert_eq!(counted(&w), before, "{how}");
    }
}

#[cfg_attr(windows, test)]
fn a_press_that_nobody_felt_is_not_tried_again_beside_a_frame() {
    let (_data, w) = world();
    for _ in 0..8 {
        let page = framed(&w, "passes");
        let before = counted(&w);
        let (_, said, _) = w.asks(page, r#"press("css=#more")"#);
        let landed = counted(&w) - before;
        assert!(landed <= 1, "{landed} times: {said}");
        w.pages.close(page);
    }
}

#[cfg_attr(windows, test)]
fn a_page_hears_nothing_of_what_an_agent_asks_its_frames() {
    let (_data, w) = world();
    for path in ["/overhears", "/overhears?anew"] {
        let page = w.open(path);
        w.until("its frames", || w.heard(page, |n| *n == News::Title("ready".into())));
        w.wait(std::time::Duration::from_millis(300));
        let look = w.look(page, true);
        assert!(look.contains("Card number"), "{path}: the frame of another site is not read: {look}");
        w.look(page, true);
        assert_eq!(w.does(page, r#"return read("css=#heardAll")"#), "nothing", "{path}");
    }
}

/// Whoever builds a site hears what broke without a person who copies it out of a console.
#[cfg_attr(windows, test)]
fn an_agent_hears_what_broke_in_a_page_and_no_word_that_was_sent() {
    let (_data, w) = world();
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let page = w.open(&format!("/broken?{shut}"));
    w.until("all of it", || w.heard(page, |n| *n == News::Title("ready".into())));
    w.wait(std::time::Duration::from_millis(300));
    let said = w.does(page, "return log()");
    println!("{said}");
    for one in
        ["404 style http://127.0.0.1:", "failed script http://127.0.0.1:", ": the site isn't responding", "no stock"]
    {
        assert!(said.contains(one), "{one} of {said}");
    }
    assert!(said.contains("blocked http://localhost:") && said.contains("the page's own rule img-src"), "{said}");
    assert!(said.contains("console warn: the cart is Object { full: true }"), "{said}");
    assert!(!said.contains("/inside") && !said.contains("/one"), "what went well is not in the way: {said}");
    assert_eq!(w.does(page, "return log()"), "Nothing since you last looked.");
    // What its own press broke, in the same program.
    let said = w.does(page, r#"press("Buy"); pause(0.5); return log()"#);
    println!("{said}");
    assert!(said.contains("404 fetch POST http://127.0.0.1:") && said.contains("/gone?id=7&token=…"), "{said}");
    assert!(said.contains("error ") && said.contains("nothing"), "{said}");
    let all = w.does(page, r#"return log("all")"#);
    println!("{all}");
    for one in ["200 page http://127.0.0.1:", "200 frame http://localhost:", "200 picture http://127.0.0.1:"] {
        assert!(all.contains(one), "{one} of {all}");
    }
    assert!(all.contains("/one (sent on from http://127.0.0.1:"), "{all}");
    for never in ["abc-secret", "typed-words"] {
        assert!(!all.contains(never) && !said.contains(never), "{never} in {all}");
    }
    // What was before stays theirs when the page goes on.
    let after = w.does(page, &format!("goto(\"{}\"); return log(\"all\")", w.site.at("/two")));
    assert!(after.contains("/two") && after.contains("404 style"), "{after}");
}

/// What the server answered comes before the words, and goes on with what a look read.
#[cfg_attr(windows, test)]
fn what_an_agent_read_is_known_with_what_the_server_answered() {
    use nova_model::sources::{Print, Seen, Unread};
    let (_data, w) = world();
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let page = w.open("/ferry?key=only-for-this-boat");
    let read = |it: Answer| it.read.into_iter().map(|it| (it.status, it.no, it.print.is_empty())).collect::<Vec<_>>();
    let look = w.ask(page, Want::Look { all: false, picture: false });
    let is = Seen {
        address: w.site.at("/ferry?key=only-for-this-boat"),
        title: "/ferry".into(),
        status: Some(200),
        dated: "2026-05-14T10:00:00Z".into(),
        first: w.site.at("/first"),
        print: Print::of(crate::site::FERRY),
        ..Seen::default()
    };
    assert_eq!(serde_json::to_value(&look.read).expect("words"), serde_json::json!([is]));
    // A program reads three, and one of them twice.
    let [gone, club] = ["/gone/ferry", "/club"].map(|it| w.site.at(it));
    let program = format!("say(read()); say(read()); goto('{gone}'); say(read()); goto('{club}'); return read()");
    let all = [(Some(200), None, false), (Some(404), None, true), (Some(200), Some(Unread::SignIn), true)];
    assert_eq!(read(w.run(page, &program)), all);
    // Where nobody answers there is no status.
    let program = format!("try {{ goto('http://127.0.0.1:{shut}/x') }} catch {{ say('no') }} return 'x'");
    assert_eq!(read(w.run(page, &program)), [(None, Some(Unread::NoAnswer), true)]);
}

/// A site can send whatever it likes from its own corner, so what it calls a console is taken from this computer alone.
#[cfg_attr(windows, test)]
fn no_site_writes_into_the_log_as_if_it_were_a_console() {
    let (_data, w) = world();
    let page = w.open("/pretends");
    // Nobody sees this page, and there an engine lets the clocks of a page run once a second: its lines alone take 12 s.
    let most = std::time::Duration::from_secs(60);
    w.until_within(most, "its last line", || w.heard(page, |n| *n == News::Title("ready".into())));
    w.wait(std::time::Duration::from_millis(300));
    let all = w.does(page, r#"return log("all")"#);
    assert!(all.contains("console log: from here"), "{all}");
    assert!(!all.contains("from afar"), "{all}");
    // Some are said before the engine lets a page tell Nova anything, some while it does, some after. The newest stands first.
    let lines: Vec<_> = all.lines().filter_map(|it| it.strip_prefix("console log: line ")).collect();
    let told: Vec<_> = (1..=14).rev().map(|n| n.to_string()).collect();
    assert_eq!(lines, told, "{all}");
}

#[cfg_attr(windows, test)]
fn a_dialog_is_told_and_answered() {
    let (_data, w) = world();
    let page = w.open("/asks");
    assert_eq!(w.does(page, r#"press("Delete"); answer(true); return read("css=#out")"#), "Deleted");
    assert_eq!(w.does(page, r#"press("Delete"); answer(false); return read("css=#out")"#), "Kept");
    assert_eq!(w.does(page, r#"press("Greet"); answer(true, "Ada"); return read("css=#out")"#), "Hello Ada");
    let left = w.does(page, r#"press("Delete")"#);
    assert!(left.contains("Delete it?"), "the open question is told: {left}");
    assert!(w.look(page, false).contains("Delete it?"));
    let why = w.fails(page, r#"read()"#);
    assert!(why.contains("Delete it?") && why.contains("answer(true)"), "{why}");
    // The person can answer it too.
    w.pages.answer(page, true, None);
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "Deleted");
    assert!(w.heard(page, |n| *n == News::Asks(None)));
}

#[cfg_attr(windows, test)]
fn a_menu_that_opens_under_the_pointer_is_used() {
    let (_data, w) = world();
    let page = w.open("/menu");
    assert!(!w.look(page, false).contains("Boats"));
    let title = w.does(page, r#"hover("Products"); say(look()); press("Boats"); return look()"#);
    assert!(title.contains("button \"Boats\"") && title.contains("chose it"), "{title}");
}

#[cfg_attr(windows, test)]
fn a_list_that_loads_while_scrolling_is_read_to_its_end() {
    let (_data, w) = world();
    let page = w.open("/list");
    assert_eq!(w.does(page, r#"return readAll("li").length"#), "20");
    assert_eq!(w.does(page, r#"while (scroll("down")); return readAll("li").pop()"#), "Item 90");
}

#[cfg_attr(windows, test)]
fn a_card_is_dragged_to_another_column() {
    let (_data, w) = world();
    for board in ["/board", "/slides"] {
        let page = w.open(board);
        let columns = r#"return readAll(".col").map((it) => it.split(/\s*\n\s*/).join("|")).join(" / ")"#;
        let now = w.does(page, &format!(r#"drag("Paint the fence", "Closed"); {columns}"#));
        assert_eq!(now, "Open|Order paper / Closed|Paint the fence", "{board}");
    }
    let page = w.open("/board");
    let why = w.fails(page, r#"drag("Order paper", "Nothing takes a card here")"#);
    assert!(why.contains("does not take it"), "{why}");
    let why = w.fails(page, r#"drag("Order pens", "Closed")"#);
    assert!(why.contains("Order pens"), "{why}");
}

#[cfg_attr(windows, test)]
fn a_press_never_meets_the_wrong_thing() {
    let (_data, w) = world();
    // Never still.
    let page = w.open("/moving");
    let why = w.fails(page, r#"press("Runner")"#);
    assert!(why.contains("does not stand still"), "{why}");

    // Away for a single picture only.
    let page = w.open("/blinks");
    let why = w.fails(page, r#"press("Blinker")"#);
    assert!(why.contains("does not stand still"), "{why}");

    // It goes a step aside when the hand comes near, once, as a page does that is not done yet.
    let page = w.open("/aside");
    assert_eq!(w.does(page, r#"press("Shy"); return read("css=#out")"#), "pressed 1");

    // Each time it comes near.
    let page = w.open("/aside?ever");
    let why = w.fails(page, r#"press("Shy")"#);
    assert!(why.contains("Nothing was pressed") && why.contains("moved away"), "{why}");
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "-");

    // Another thing comes under the pointer when it gets near. The hand said only that it moved away, before it aimed again.
    let page = w.open("/jumps?hover");
    w.does(page, r#"press("Safe")"#);
    let look = w.look(page, false);
    assert!(look.contains("pressed safe, aimed 2"), "{look}");
}

/// The page goes elsewhere after the hand found the thing and before it stands still.
#[cfg_attr(windows, test)]
fn a_press_finds_the_same_thing_on_the_page_that_came_meanwhile_and_presses_nothing_else() {
    let (_data, w) = world();
    let page = w.open("/leaves?same");
    assert_eq!(w.does(page, r#"press("Start"); press("Pay"); return read("css=#out")"#), "pressed 1");
    for (how, by) in [("other", "a name"), ("other", "a path"), ("same", "a path"), ("same", "a number")] {
        let page = w.open(&format!("/leaves?{how}"));
        let what = match by {
            "a name" => r#""Pay""#.into(),
            "a path" => r#""css=#run""#.into(),
            _ => number(&w.look(page, false), "Pay").to_string(),
        };
        let why = w.fails(page, &format!(r#"press("Start"); press({what})"#));
        assert!(
            why.contains("The page changed before the press on") && why.contains("Look again"),
            "{how} {by}: {why}"
        );
        assert_eq!(w.does(page, r#"return read("css=#out")"#), "-", "{how} {by}");
    }
}

/// The next page is asked for and not there yet, and a press would come to it as it stands there.
#[cfg_attr(windows, test)]
fn a_press_waits_for_the_page_that_is_on_its_way() {
    let (_data, w) = world();
    let page = w.open("/leaves-late?other");
    let why = w.fails(page, r#"press("Pay")"#);
    assert!(why.contains("The page changed before the press on"), "{why}");
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "-");
    let page = w.open("/leaves-late?same");
    assert_eq!(w.does(page, r#"press("Pay"); return read("css=#out")"#), "pressed 1");
    // The end of a long name is a part of it.
    let page = w.open("/leaves-long");
    let long = "A".repeat(100);
    let why = w.fails(page, &format!(r#"press("Start"); press("{long}")"#));
    assert!(why.contains("The page changed before the press on"), "{why}");
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "-");
}

#[cfg_attr(windows, test)]
fn a_press_on_what_lies_below_something_else_says_what() {
    let (_data, w) = world();
    let page = w.open("/covered");
    let why = w.fails(page, r#"press("Below")"#);
    assert!(why.contains("\"Cookies\" lies over it"), "{why}");
}

#[cfg_attr(windows, test)]
fn a_press_leaves_the_words_to_be_read_where_there_is_room() {
    let (_data, w) = world();
    let page = w.open("/room");
    w.does(page, r#"press("Pay now"); press("Go on")"#);
    let look = w.look(page, false);
    assert!(look.contains("wide beside its words. small on its words."), "{look}");
}

#[cfg_attr(windows, test)]
fn an_old_number_is_refused() {
    let (_data, w) = world();
    let page = w.open("/changes");
    let look = w.look(page, false);
    let (ada, second) = (number(&look, "Archive Ada"), number(&look, "Second"));
    w.does(page, r#"waitFor("Delete Ada")"#);
    let why = w.fails(page, &format!("press({ada})"));
    assert!(why.contains("Archive Ada") && why.contains("Delete Ada") && why.contains("Look again"), "{why}");
    let why = w.fails(page, &format!("press({second})"));
    assert!(why.contains("gone") && why.contains("Look again"), "{why}");
    assert!(!w.look(page, false).contains("pressed"));
    let new = number(&w.look(page, false), "Delete Ada");
    assert_ne!(new, ada, "a number is never used again");

    // Another page in the same place.
    w.pages.go(page, &w.site.at("/form"));
    w.until("the form", || w.heard(page, |n| matches!(n, News::Title(t) if t == "/form")));
    let why = w.fails(page, &format!("press({new})"));
    assert!(why.contains("page has changed") && why.contains("Look again"), "{why}");
    assert!(w.fails(page, "press(999)").contains("no number 999"));
    assert!(w.fails(page, r#"press("Later")"#).contains("switched off"));
}

/// Between the pointer going down and up, where a browser gives nobody the click.
#[cfg_attr(windows, test)]
fn a_press_counts_though_the_page_draws_the_thing_anew_under_it() {
    let (_data, w) = world();
    let press = |beside: &str| format!(r#"press({{ name: "Archive", beside: "{beside}" }}); return read("css=#out")"#);
    for path in ["/under", "/under?click"] {
        let page = w.open(path);
        for n in 1..4 {
            assert_eq!(w.does(page, &press("Grace")), format!("archived Grace {n}"), "once each: {path}");
        }
    }
    // Another row lies there when it is let go: that one feels nothing, and the agent hears that nobody did.
    let page = w.open("/under?moved");
    let said = w.does(page, &press("Ada"));
    assert!(said.contains("look whether it was done") && said.ends_with("\n-"), "{said}");
}

#[cfg_attr(windows, test)]
fn a_row_is_found_by_its_words_however_often_the_page_draws_it() {
    let (_data, w) = world();
    let page = w.open("/redraws");
    let press = |beside: &str| format!(r#"press({{ name: "Archive", beside: "{beside}" }}); return read("css=#out")"#);
    for _ in 0..10 {
        assert_eq!(w.does(page, &press("Ada Lovelace | The boat")), "archived 2");
        assert_eq!(w.does(page, &press("Grace")), "archived 1");
    }
    assert!(w.look(page, false).starts_with("\"20\""), "each was pressed once");
    let long = w.open("/redraws?200");
    assert_eq!(w.does(long, &press("Somebody 150")), "archived 154");
    // Drawn anew far more often than it takes to get there, as on a computer that is full.
    for path in ["/redraws#40", "/redraws#8"] {
        let quick = w.open(path);
        for _ in 0..5 {
            assert_eq!(w.does(quick, &press("Ada Lovelace | The boat")), "archived 2", "{path}");
            assert_eq!(w.does(quick, &press("Grace")), "archived 1", "{path}");
        }
    }
    // Two rows, no row, and words that stand only in different rows.
    let why = w.fails(page, &press("Lovelace"));
    assert!(why.contains("2 things are called \"Archive\""), "{why}");
    for none in ["Alan", "Grace bill"] {
        assert!(w.fails(page, &press(none)).contains("in one row with"), "{none}");
    }
    let old = number(&w.look(page, false), "Archive");
    w.wait(std::time::Duration::from_millis(700));
    let why = w.fails(page, &format!("press({old})"));
    assert!(why.contains("gone") && why.contains(r#"{ name: "Archive", beside: "#), "{why}");
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "archived 1");
}

/// The way to a name that needs no look at the whole page finds nothing else than that look does.
#[cfg_attr(windows, test)]
fn a_name_that_several_have_is_asked_back_and_one_alone_is_pressed() {
    let (_data, w) = world();
    let page = w.open("/alike");
    for (name, says) in [("Add", "2 things are called \"Add\""), ("Save", "2 things are called \"Save\"")] {
        let why = w.fails(page, &format!(r#"press("{name}")"#));
        assert!(why.contains(says), "{why}");
    }
    let presses = |name: &str| w.does(page, &format!("press({name}); return read(\"css=#out\")"));
    assert_eq!(presses(r#""Send""#), "sent");
    assert_eq!(presses(r#""Only one""#), "only");
    assert_eq!(presses(r#""send""#), "sent");
    assert_eq!(presses(r#"'button "Only one"'"#), "only");
    assert_eq!(presses(r#""pressable \"Add\"""#), "listens");
    assert!(w.fails(page, r#"press('link "Only one"')"#).contains("There is nothing called"));
    w.does(page, r#"press("the door")"#);
}

/// Ten thousand parts are read once after a press, so that the agent hears what changed, and not once more to find the name.
#[cfg(windows)]
#[test]
fn a_press_by_name_does_not_read_the_whole_page_first() {
    let (_data, w) = world();
    let page = w.open("/many");
    w.wait(std::time::Duration::from_secs(2));
    let takes = |program: &str| {
        let mut all: Vec<_> = (0..5)
            .map(|_| {
                let began = std::time::Instant::now();
                w.does(page, program);
                began.elapsed()
            })
            .collect();
        all.sort_unstable();
        all[2]
    };
    let (name, path, look) = (takes(r#"press("Add")"#), takes(r#"press("css=button")"#), takes("look({ all: true })"));
    assert!(name < path + look / 2, "by name {name:?}, by path {path:?}, a look {look:?}");
}

#[cfg_attr(windows, test)]
fn a_look_shows_the_whole_list_however_often_the_page_draws_it() {
    let (_data, w) = world();
    let page = w.open("/redraws?200");
    for n in 0..60 {
        let look = w.look(page, false);
        assert!(look.contains("Ada Lovelace") && look.contains("button \"Archive\""), "look {n}: {look}");
    }
}

/// The only button of its name is not the right one because some words stand near it.
#[cfg_attr(windows, test)]
fn only_words_that_are_seen_in_the_same_row_count() {
    let (_data, w) = world();
    let page = w.open("/me");
    let go = |case: &str| format!(r#"goto("{}"); "#, w.site.at(&format!("/rows?{case}")));
    let press = r#"press({ name: "Archive", beside: "Pears" }); "#;
    let read = r#"return read("css=#out")"#;
    for case in
        ["other-line", "hidden", "reader", "clear", "columns", "items", "in-item", "far", "sections", "table-rows"]
    {
        let said = w.does(page, &format!("{}try {{ {press} }} catch (e) {{ say(e.message) }} {read}", go(case)));
        assert!(said.contains("in one row with") && said.ends_with('-'), "{case}: {said}");
    }
    for case in ["pair", "table", "cards", "item", "actions", "table-actions", "lines"] {
        assert_eq!(w.does(page, &format!("{}{press}{read}", go(case))), "pressed 2", "{case}");
    }
}

#[cfg_attr(windows, test)]
fn words_that_cannot_be_pressed_are_brought_into_sight() {
    let (_data, w) = world();
    let page = w.open("/redraws");
    assert!(!w.look(page, false).contains("small print"));
    assert!(w.does(page, r#"scroll("the small print"); return look()"#).contains("The small print"));
    assert!(w.fails(page, r#"scroll("Never there")"#).contains("does not stand on the page"));
    // It comes only when one goes down to it.
    let page = w.open("/list");
    assert!(!w.look(page, true).contains("Item 77"));
    assert!(w.does(page, r#"scroll("Item 77"); return look()"#).contains("Item 77"));
}

#[cfg_attr(windows, test)]
fn a_program_that_stops_half_way_says_what_it_did() {
    let (_data, w) = world();
    let page = w.open("/form");
    let why = w.fails(
        page,
        r#"type("Name", "Ada"); type("Password", "tiger-4711"); choose("Country", "Norway"); press("Nowhere")"#,
    );
    let done = r#"Done before that: type("Name"), type("Password"), choose("Country", "Norway")."#;
    assert!(why.contains(done) && !why.contains("tiger") && !why.contains("middle"), "{why}");
    assert!(!w.fails(page, r#"press("Nowhere")"#).contains("Done before"), "each program has its own");
    assert!(!w.does(page, r#"press("I agree")"#).contains("Done before"));
    // A question of the page is told once.
    let page = w.open("/asks");
    let why = w.fails(page, r#"press("Delete"); return look()"#);
    assert_eq!(why.matches("Delete it?").count(), 1, "{why}");
    assert!(why.contains(r#"Done before that: press("Delete")."#), "{why}");
    w.does(page, "answer(false)");
    let page = w.open("/form");
    let late = w.start(
        page,
        Want::Run { program: r#"press("I agree"); waitFor("Never", 60)"#.into(), folder: None },
        std::time::Duration::from_secs(2),
    );
    w.until("the end of its time", || late.borrow().is_some());
    let (_, late) = late.take().expect("an answer");
    assert!(late.end == End::TimeOver && late.text.contains(r#"press("I agree")"#), "{}", late.text);
}

/// The last gap: the thing goes away between the last look at it and the press. Twenty times, a little later each time.
#[cfg_attr(windows, test)]
fn a_press_that_lands_elsewhere_is_felt_by_nothing() {
    let (_data, w) = world();
    let page = w.open("/me");
    let mut again = 0;
    for after in 1..=20 {
        w.does(page, &format!(r#"goto("{}")"#, w.site.at(&format!("/jumps?after={after}"))));
        w.does(page, r#"press("Safe")"#);
        let look = w.look(page, false);
        assert!(look.contains("pressed safe") && !look.contains("danger"), "{look}");
        again += usize::from(!look.contains("aimed 1\""));
    }
    println!("aimed again {again} of 20");
    assert!(again > 0, "it never moved in time, so this proved nothing");
}

/// The page takes the keyboard away in the middle. No other place feels a key, and no space or line presses a button.
#[cfg_attr(windows, test)]
fn letters_never_land_where_the_page_takes_the_keyboard() {
    let (_data, w) = world();
    let page = w.open("/me");
    let long = "word ".repeat(60);
    let mut wrong = Vec::new();
    for (how, words) in [
        ("input-b", "one two three"),
        ("keydown-b", "on two three"),
        ("input-o", "one two three"),
        ("input-nothing", "one two three"),
        ("input-f", "one two three"),
        // A frame that was not there when the typing began.
        ("input-new", &"one two ".repeat(24)),
        ("input-b", "one\\ntwo three"),
        ("clears-b", " x "),
        ("clears-o", "one two"),
        ("cleared-o", &long),
        ("cleared-b", &long),
    ] {
        w.does(page, &format!(r#"goto("{}")"#, w.site.at(&format!("/steals?{how}"))));
        let answer = w.run(page, &format!(r#"type("Note", "{words}")"#));
        w.wait(std::time::Duration::from_millis(if how == "input-new" { 500 } else { 0 }));
        let state = w.does(
            page,
            r#"waitFor("Inner"); return [read("css=#out"), read("css=#o"), readAll("css=#k").join()].join("|")"#,
        );
        if answer.end != End::Failed || !answer.text.contains("took the keyboard away") || state != "-|kept|-" {
            wrong.push(format!("{how}: {:?} {} {state}", answer.end, answer.text));
        }
        // What the agent does next is felt again.
        let next = w.does(page, r#"press("Other"); key("End"); key("x"); return read("css=#o")"#);
        if next != "keptx" {
            wrong.push(format!("{how}: afterwards {next}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // At a moment of its own, between two keys, also after the page was busy for longer than the guard lasts: either all
    // of it stands there, or it says that the rest is not typed.
    for how in ["later-b", "input-o-slow"] {
        let mut refused = 0;
        for _ in 0..4 {
            // It ends in a letter: a space that was lost at the end is not seen by `read`.
            let words = "one two ".repeat(24).trim_end().to_owned();
            w.does(page, &format!(r#"goto("{}")"#, w.site.at(&format!("/steals?{how}"))));
            let answer = w.run(page, &format!(r#"type("Note", "{words}")"#));
            let state = w.does(page, r#"return [read("css=#a").length, read("css=#out"), read("css=#o")].join("|")"#);
            let whole = state.starts_with(&format!("{}|", words.len()));
            let right = state.ends_with("|-|kept") && whole == (answer.end == End::Done);
            assert!(right, "{how}: {state} {}", answer.text);
            refused += usize::from(answer.end == End::Failed);
        }
        assert!(refused > 0, "{how}: it never took the keyboard in time, so this proved nothing");
    }

    // Busy for longer than the guard lasts while it still has the key in hand: letting go of it comes when the typing is
    // long over, and is felt by nothing. The person's next key is.
    w.does(page, &format!(r#"goto("{}")"#, w.site.at("/steals?input-o-down")));
    let answer = w.run(page, r#"type("Note", "x")"#);
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    w.wait(std::time::Duration::from_millis(300));
    let read = r#"return [read("css=#a"), read("css=#out"), read("css=#o")].join("|")"#;
    assert_eq!(w.does(page, read), "x|-|kept");
    w.looks(page);
    w.touch(page, Touch::Words("m".into()));
    w.wait(std::time::Duration::from_millis(200));
    w.pages.give_back(page);
    // Whether the page marked what stood there is the engine's own way.
    let now = w.does(page, r#"return read("css=#o")"#);
    assert!(now.contains('m'), "{now}");

    // From a frame to the page around it.
    w.does(page, &format!(r#"goto("{}")"#, w.site.at("/steals?input-a")));
    let why = w.fails(page, r#"type("Inner", "one two three")"#);
    assert!(why.contains("took the keyboard away"), "{why}");
    assert_eq!(w.does(page, r#"return read("css=#out")"#), "-");

    // Going on after the last letter takes nothing away.
    let filled = r#"type("Note", "one"); return read("css=#a") + read("css=#out")"#;
    let state = w.does(page, &format!(r#"goto("{}"); {filled}"#, w.site.at("/steals?input-b")));
    assert_eq!(state, "one-");
    w.does(
        page,
        &format!(
            r#"goto("{}"); type("Note", "one"); waitFor({{ address: "/keys" }})"#,
            w.site.at("/steals?input-away")
        ),
    );

    // It goes to another page, where a field waits for keys.
    w.does(page, &format!(r#"goto("{}")"#, w.site.at("/steals?input-away")));
    let answer = w.run(page, &format!(r#"type("Note", "{}")"#, "abcdefghi ".repeat(15)));
    assert!(answer.end == End::Failed && answer.text.contains("another page"), "{}", answer.text);
    let there = r#"waitFor({ address: "/keys" }); return read("Box") + read("css=#out")"#;
    assert_eq!(w.does(page, there), "");
}

#[cfg_attr(windows, test)]
fn a_code_goes_from_one_full_field_to_the_next() {
    let (_data, w) = world();
    for how in ["input", "keydown"] {
        let page = w.open(&format!("/codes?{how}"));
        w.does(page, r#"type("First", "123456")"#);
        assert_eq!(w.does(page, r#"return readAll("form input").join("") + read("After")"#), "123456", "{how}");
    }
    // Not to the first one when the full one is gone.
    let page = w.open("/codes?hides");
    let why = w.fails(page, r#"type("Second", "12")"#);
    assert!(why.contains("took the keyboard away"), "{why}");
    assert_eq!(w.does(page, r#"return read("First")"#), "");
}

#[cfg_attr(windows, test)]
fn a_password_is_never_told() {
    let (_data, w) = world();
    let page = w.open("/secret");
    let all = w.does(
        page,
        r#"say(look()); say(read("Password")); press("Show"); say(look()); say(read("css=#p")); press("Echo");
           say(look()); say(read()); say(readAll("p")); waitFor("You typed"); press("Show"); say(look({ all: true })); return read("css=#out")"#,
    );
    println!("{all}");
    assert!(!all.contains("4711") && !all.contains("tiger"), "{all}");
    assert!(all.contains("You typed (hidden)"), "{all}");
    let why = w.fails(page, r#"waitFor("Never", 0.2)"#);
    assert!(!why.contains("tiger"), "{why}");
    let page = w.open("/shown");
    w.wait(std::time::Duration::from_millis(300));
    let look = w.look(page, false);
    assert!(look.contains("field \"Password\" = \"(hidden)\""), "{look}");
    assert_eq!(w.does(page, r#"type("Password", "lion-4712"); return read("Password")"#), "(hidden)");
    // A careless site puts it into its address, on the next page.
    let page = w.open("/leaks");
    let all = w.does(page, r#"type("Password", "my cat & dog"); press("Send"); return look()"#);
    assert!(all.contains("p=(hidden)") && !all.contains("dog"), "{all}");
}

/// The number of the port can hold any three digits.
fn without_port(w: &World, said: &str) -> String {
    let site = w.site.at("");
    said.replace(site.rsplit(':').next().expect("a port"), "")
}

/// Whoever filled it in, by script as a password manager does. What is no secret beside it is read as ever.
#[cfg_attr(windows, test)]
fn a_card_and_a_code_are_never_told() {
    let (_data, w) = world();
    let page = w.open("/till");
    let all = w.does(
        page,
        r##"press("Fill"); say(look({ all: true })); say(read()); say(readAll("input").join());
           for (const it of ["Card number", "Until", "CVC", "Code"]) say(read(it));
           say(readAll('input[value^="4"]').length); press("Echo"); say(look({ all: true })); return read("css=#out")"##,
    );
    let all = without_port(&w, &all);
    for secret in ["4111", "11 / 31", "737", "482913"] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
    assert!(all.contains("Berlin"), "{all}");
    assert!(all.ends_with("You wrote (hidden) and (hidden) and (hidden)"), "{all}");
    let why = w.fails(page, "picture()");
    assert!(why.contains("There is no picture"), "{why}");
}

/// In four boxes, without a name, with a word that only stands beside the field, and in the frame of another site.
#[cfg_attr(windows, test)]
fn a_card_is_never_told_however_a_shop_builds_its_fields() {
    let (_data, w) = world();
    let page = w.open("/shops");
    let all = w.does(
        page,
        r#"waitFor("ends in 5556"); press("Fill"); say(look({ all: true })); say(read()); say(readAll("input").join(" "));
           press("Pay"); say(look({ all: true })); return read()"#,
    );
    let all = without_port(&w, &all);
    for secret in ["5555", "919", "4242", "4000", "0566"] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
    assert!(["Berlin", "ends in 4444", "ends in 5556"].iter().all(|it| all.contains(it)), "{all}");
}

/// Only while somebody watches, at most two in a second, small, and with no password in it, also of a field that shows it.
/// Such a picture stands nowhere by itself, so what is missed here is seen by whoever looks over a shoulder.
#[cfg_attr(windows, test)]
fn a_picture_says_whether_one_signs_in_there() {
    let (_data, w) = world();
    let mut wrong = vec![];
    for (path, there, program, signs) in [
        ("/links", "", "picture()", false),
        ("/form", "Password", "picture()", true),
        // In a shadow within a shadow.
        ("/in-a-shadow", "Password", "picture()", true),
        // In the frame of another site, in a part that is cut out.
        ("/around-a-form", "Password", r##"picture("css=#card")"##, true),
        // No field at all, but the address says it.
        ("/sign-in", "Whose are you", "picture()", true),
    ] {
        let page = w.open(path);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !w.look(page, false).contains(there) {
            assert!(std::time::Instant::now() < end, "{path}: no {there}");
        }
        let is = w.run(page, program);
        if (is.pictures.len(), is.sign_in) != (1, Some(signs)) {
            wrong.push(format!("{path}: {} pictures, {:?}, {}", is.pictures.len(), is.sign_in, is.text));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The part of the page in which two pictures of it differ: left, top, right and bottom. `None`: they are the same.
fn apart(w: &World, (one, size): &(String, [f64; 2]), (two, _): &(String, [f64; 2])) -> Option<[f64; 4]> {
    use base64::Engine;
    if one == two {
        return None;
    }
    let html = format!(
        "<script>(async () => {{
            const points = async (it) => {{
                const img = new Image(); img.src = 'data:image/jpeg;base64,' + it; await img.decode();
                const on = new OffscreenCanvas(img.width, img.height).getContext('2d'); on.drawImage(img, 0, 0);
                return on.getImageData(0, 0, img.width, img.height);
            }};
            const a = await points('{one}'), b = await points('{two}'), box = [1e9, 1e9, -1, -1], css = {} / a.width;
            if (a.width !== b.width || a.height !== b.height) box.splice(0, 4, 0, 0, a.width, a.height);
            else a.data.forEach((it, n) => {{
                if (it === b.data[n]) return;
                const x = (n >> 2) % a.width, y = Math.floor((n >> 2) / a.width);
                box.splice(0, 4, Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x + 1), Math.max(box[3], y + 1));
            }});
            document.title = 'apart ' + box.map((it) => Math.round(it * css)).join(' ');
        }})().catch((it) => document.title = 'apart ' + it)</script>",
        size[0]
    );
    let page = w.opens(ACCOUNT, "about:blank");
    // One that nobody sees sleeps.
    w.looks(page);
    let html = base64::engine::general_purpose::STANDARD.encode(html);
    w.pages.go(page, &format!("data:text/html;base64,{html}"));
    let said = || {
        let news = w.news.borrow();
        let says = |(id, n): &(PageId, News)| match n {
            News::Title(it) if *id == page => it.strip_prefix("apart ").map(str::to_owned),
            _ => None,
        };
        news.iter().find_map(says)
    };
    w.until("where they differ", || said().is_some());
    let said = said().expect("just now");
    let all: Vec<f64> = said.split(' ').map(|it| it.parse().unwrap_or_else(|_| panic!("{said}"))).collect();
    w.pages.close(page);
    Some(all.try_into().expect("four sides"))
}

/// Where two pictures of `/shows` differ, in words, and whether the field of the password does. Both are kept where
/// `NOVA_PICTURES` says.
fn differ(w: &World, one: &(String, [f64; 2]), two: &(String, [f64; 2])) -> Option<String> {
    let [left, top, right, bottom] = apart(w, one, two)?;
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
        std::fs::create_dir_all(&folder).expect("a folder for pictures");
        for (n, (jpeg, _)) in [one, two].into_iter().enumerate() {
            std::fs::write(folder.join(format!("password-{n}.jpg")), nova_pages::bytes(jpeg))
                .expect("a picture is kept");
        }
    }
    let reaches = left < 480.0 && right > 320.0 && top < 192.0 && bottom > 160.0;
    let place = if reaches {
        "and that reaches into the field of the password"
    } else {
        "and not in the field of the password"
    };
    Some(format!("from {left} {top} to {right} {bottom}, {place}"))
}

#[cfg_attr(windows, test)]
fn whoever_follows_sees_what_the_agent_sees() {
    let (_data, w) = world();
    let page = w.open("/form");
    w.looks(page);
    let pictures = || {
        let of = |(id, n): &(PageId, News)| {
            if let News::Before { jpeg, size } = n { (*id == page).then(|| (jpeg.clone(), *size)) } else { None }
        };
        w.news.borrow().iter().filter_map(of).collect::<Vec<_>>()
    };
    let does = || {
        w.news
            .borrow()
            .iter()
            .filter_map(|(_, n)| if let News::Does(it) = n { Some(it.clone()) } else { None })
            .collect::<Vec<_>>()
    };
    w.does(page, r#"type("Name", "Ada"); press("Words")"#);
    assert_eq!((pictures().len(), does().len()), (0, 0), "nobody watches");
    w.pages.follow(page, true);
    let began = std::time::Instant::now();
    w.does(page, r#"for (let i = 0; i < 12; i++) type("Name", "Ada" + i); type("Password", "tiger")"#);
    // They come beside its program, at most one in a quarter of a second, and the first at once.
    w.until("a picture", || !pictures().is_empty());
    let most = began.elapsed().as_millis() / 250 + 2;
    let all = pictures();
    assert!((1..=most as usize).contains(&all.len()), "{} in {:?}", all.len(), began.elapsed());
    assert_eq!(does()[0], "Typing into Name");
    assert!(!does().iter().any(|it| it.contains("tiger") || it.contains("Ada")), "{:?}", does());
    let bytes = nova_pages::bytes(&all[0].0);
    assert!(
        bytes.starts_with(&[0xff, 0xd8]) && bytes.len() < 400_000 && all[0].1[0] > 300.0,
        "{} {:?}",
        bytes.len(),
        all[0].1
    );
    // The one that stays when it is done is as small.
    for want in
        [Want::Run { program: "press(\"Words\")".into(), folder: None }, Want::Look { all: false, picture: true }]
    {
        let last = nova_pages::bytes(&w.ask(page, want).seen.expect("its last picture"));
        assert!(last.starts_with(&[0xff, 0xd8]) && last.len() < 400_000, "{}", last.len());
    }
    // Whether one signs in on it, so that such a picture stands nowhere by itself.
    let look = |page| w.ask(page, Want::Look { all: false, picture: true }).sign_in;
    let plain = w.open("/links");
    w.looks(plain);
    assert_eq!((look(page), look(plain)), (Some(true), Some(false)));
    // The site shows the password. Its letters make no other picture, and those of the name do.
    let show = r#"press("Show")"#;
    let with = |name: &str, pass: &str| {
        let page = w.open("/shows");
        w.looks(page);
        w.pages.follow(page, true);
        w.does(
            page,
            &format!(r#"type("Name", "{name}"); type("Password", "{pass}"); {show}; pause(0.8); hover("Name")"#),
        );
        // The last one can be from when the pointer still lay on the button. Whoever comes now sees it as it is.
        w.pages.follow(page, false);
        w.clear();
        w.pages.follow(page, true);
        w.until("a picture", || came(&w, page) > 0);
        let last = w.news.borrow().iter().rev().find_map(|(id, n)| {
            if let News::Before { jpeg, size } = n { (*id == page).then(|| (jpeg.clone(), *size)) } else { None }
        });
        last.expect("a picture")
    };
    let (one, two, other) = (with("Ada", "tiger"), with("Ada", "lions"), with("Bob", "tiger"));
    if let Some(it) = differ(&w, &one, &two) {
        panic!("a password can be read, or it was another moment: {it}");
    }
    let name = apart(&w, &one, &other).expect("this check sees letters");
    assert!(name[3] < 144.0, "and where they stand: {name:?}");
}

/// How often a picture of this page came since the last `clear`.
fn came(w: &World, page: PageId) -> usize {
    w.news.borrow().iter().filter(|(id, n)| *id == page && matches!(n, News::Before { .. })).count()
}

/// It stood still between two steps of its agent, also while it loaded: the owner saw that. And nobody asks a page that rests.
#[cfg_attr(windows, test)]
fn a_page_that_goes_on_by_itself_is_seen_and_one_that_rests_is_not() {
    let (_data, w) = world();
    let page = w.open("/ticks");
    w.looks(page);
    w.pages.follow(page, true);
    w.does(page, r#"press("Count")"#);
    w.clear();
    // The program of its agent is over.
    w.wait(Duration::from_millis(2_500));
    let moves = came(&w, page);
    println!("pictures in 2.5 s of a page that counts: {moves}");
    assert!((3..=11).contains(&moves), "{moves} while it counts");
    w.wait(Duration::from_millis(3_000));
    w.clear();
    w.wait(Duration::from_millis(2_500));
    assert_eq!(came(&w, page), 0, "it rests");
    // The person takes it, and what they do there is seen nowhere else.
    w.does(page, r#"press("Count")"#);
    w.pages.take(page);
    w.clear();
    w.wait(Duration::from_millis(1_000));
    assert_eq!(came(&w, page), 0, "the person has it");
}

#[cfg_attr(windows, test)]
fn a_cookie_stays_in_its_profile_also_after_a_restart() {
    let data = tempfile::tempdir().expect("a folder");
    let other = Profile::Account(Uuid::from_u128(2));
    let me = |w: &World, page| w.does(page, r#"return read("css=#who")"#);
    let port = {
        let w = World::new(data.path());
        for (profile, name) in [(Profile::Mine, "ada"), (ACCOUNT, "robot")] {
            let page = w.open_as(profile, "/login");
            let said = w.does(
                page,
                &format!(r#"type("User", "{name}"); type("Password", "x"); press("Sign in"); return read("css=#who")"#),
            );
            assert_eq!(said, format!("who={name}"));
        }
        let page = w.open_as(other, "/me");
        assert_eq!(me(&w, page), "nobody");
        w.site.port
    };
    // Cookies know no port, so the site may come back at another one.
    let w = World::new(data.path());
    assert_ne!(w.site.port, port);
    for (profile, who) in [(Profile::Mine, "who=ada"), (ACCOUNT, "who=robot"), (other, "nobody")] {
        let page = w.open_as(profile, "/me");
        assert_eq!(me(&w, page), who);
    }
}

/// The files of the sign-ins, each held as the last part of an engine holds it that ends just now.
#[cfg(windows)]
fn holds_the_sign_ins(data: &std::path::Path) -> Vec<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let profiles = std::fs::read_dir(data.join("EBWebView")).expect("the engine's folder").flatten();
    let all: Vec<_> = profiles.map(|it| it.path().join("Network").join("Cookies")).filter(|it| it.exists()).collect();
    assert!(!all.is_empty(), "nobody signed in");
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let hold = |path| loop {
        match std::fs::OpenOptions::new().read(true).share_mode(0).open(path) {
            Ok(file) => return file,
            Err(why) => assert!(std::time::Instant::now() < end, "the engine did not end: {why}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    all.iter().map(hold).collect()
}

/// Nova is closed and opened again at once, as after an update.
#[cfg(windows)]
#[test]
fn one_stays_signed_in_when_the_last_engine_still_holds_the_sign_ins() {
    let data = tempfile::tempdir().expect("a folder");
    {
        let w = World::new(data.path());
        let page = w.open_as(Profile::Mine, "/login");
        let signs_in = r#"type("User", "ada"); type("Password", "x"); press("Sign in"); return read("css=#who")"#;
        assert_eq!(w.does(page, signs_in), "who=ada");
    }
    let held = holds_the_sign_ins(data.path());
    let ends = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        drop(held);
    });
    {
        let w = World::new(data.path());
        let page = w.open_as(Profile::Mine, "/me");
        assert_eq!(w.does(page, r#"return read("css=#who")"#), "who=ada");
    }
    ends.join().expect("let go");
    // Whoever never lets go of them holds no page up for good.
    let _held = holds_the_sign_ins(data.path());
    let w = World::new(data.path());
    let page = w.open_as(Profile::Mine, "/me");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "nobody");
}

#[cfg_attr(windows, test)]
fn a_new_window_can_talk_to_the_page_that_opened_it() {
    let (_data, w) = world();
    let page = w.open("/opens");
    w.wait(std::time::Duration::from_millis(400));
    assert!(!w.heard(page, |n| matches!(n, News::Opened { .. })), "one that nobody asked for stays shut");
    let said = w.does(page, r#"press("Sign in with"); pause(1); return look()"#);
    let new = w.news.borrow().iter().find_map(|(_, n)| match n {
        News::Opened { page, .. } => Some(*page),
        _ => None,
    });
    assert_eq!(w.does(new.expect("a page"), "return read()"), "child, of http");
    assert!(said.contains("Another page was opened") && said.contains("signed in"), "{said}");
}

#[cfg_attr(windows, test)]
fn files_go_both_ways() {
    let (data, w) = world();
    let page = w.open("/loads");
    // The program hears of it while it runs, however long the file takes.
    let program = r#"press("Get the numbers"); pause(15)"#.into();
    let answer = w.start(page, Want::Run { program, folder: None }, std::time::Duration::from_secs(18));
    w.until("the file", || w.heard(page, |n| matches!(n, News::Download { state: Download::Done, .. })));
    w.pages.cut(page);
    w.until("the answer", || answer.borrow().is_some());
    let said = answer.take().expect("an answer").1.text;
    assert!(said.contains("Downloaded: ") && said.contains("numbers.csv"), "{said}");
    let file = w.news.borrow().iter().find_map(|(_, n)| match n {
        News::Download { file, state: Download::Done } => Some(file.clone()),
        _ => None,
    });
    let file = file.expect("a file");
    assert!(file.starts_with(data.path()), "{file:?}");
    assert_eq!(std::fs::read_to_string(file).expect("its words"), "a,b\n1,2\n");

    let page = w.open("/takes");
    std::fs::create_dir(data.path().join("work")).expect("a folder");
    std::fs::write(data.path().join("work/note.txt"), "good news").expect("a file");
    std::fs::write(data.path().join("private.txt"), "no").expect("a file");
    let upload = |name: &str| Want::Run {
        program: format!(r#"upload("css=input", "{name}"); waitFor("says", 2); return read("css=#out")"#),
        folder: Some(data.path().join("work")),
    };
    assert_eq!(w.ask(page, upload("note.txt")).text, "note.txt says good news");
    let refused = w.ask(page, upload("../private.txt"));
    assert_eq!(refused.end, End::Failed);
    assert!(refused.text.contains("not in the folder"), "{}", refused.text);
    // Its button would open a window of the system; an agent's press opens nothing and is told what to do.
    let said = w.does(page, r#"press("css=input"); pause(0.5)"#);
    assert!(said.contains("asks for a file"), "{said}");
}

#[cfg_attr(windows, test)]
fn a_program_can_only_do_what_it_is_given() {
    let (_data, w) = world();
    let page = w.open("/me");
    let there = w.does(
        page,
        r#"return ["fetch","XMLHttpRequest","WebSocket","require","process","std","os","document","window","navigator","setTimeout","Worker","chrome"].filter((n) => n in globalThis)"#,
    );
    assert_eq!(there, "[]");
    for address in
        ["file:///C:/Windows/win.ini", "edge://settings", "javascript:alert(1)", "data:text/html,x", "about:blank#x"]
    {
        assert!(w.fails(page, &format!("goto({address:?})")).contains("is not an address"), "{address}");
    }
    assert!(w.fails(page, "await new Promise(() => {})").contains("never comes"));
    assert!(w.fails(page, "\n\nnothere()").contains("line 3"));
    assert!(w.fails(page, "let a = 'x'; while (true) a += a").len() < 300, "memory has an end");
    assert!(w.fails(page, "const f = () => f(); f()").contains("stack"));
    let answer = w.start(
        page,
        Want::Run { program: "try { while (true) {} } catch {} while (true) {}".into(), folder: None },
        std::time::Duration::from_millis(300),
    );
    let started = std::time::Instant::now();
    w.until("the end", || answer.borrow().is_some());
    let (at, answer) = answer.take().expect("an answer");
    assert_eq!(answer.end, End::TimeOver);
    assert!(at - started < std::time::Duration::from_millis(400));
}

#[cfg_attr(windows, test)]
fn keys_scrolling_and_pictures() {
    let (_data, w) = world();
    let page = w.open("/keys");
    let said = w.does(page, r#"press("Box"); key("a"); key("Enter"); key("Ctrl+Shift+K"); return read("css=#out")"#);
    assert_eq!(said, "a+ Enter+ K+");
    // A chord the window keeps for itself is the person's, not an agent's.
    w.does(page, r#"key("Ctrl+T")"#);
    assert!(!w.heard(page, |n| matches!(n, News::Chord { .. })));

    let page = w.open("/long");
    let top = w.look(page, false);
    assert!(top.contains("In sight: 0 to 800") && top.contains("First") && !top.contains("Last"), "{top}");
    let low = w.does(page, r#"scroll("Last"); say(look()); scroll("down", "Deep"); return look()"#);
    assert!(low.contains("\"Last\"") && low.contains("\"Deep\"") && !low.contains("\"First\""), "{low}");
    let answer = w.run(page, r#"picture(); picture("Last")"#);
    assert_eq!((answer.end, answer.pictures.len()), (End::Done, 2), "{}", answer.text);
    assert!(answer.pictures[0].len() > answer.pictures[1].len() && answer.pictures[1].starts_with("iVBOR"));
}

/// Nobody waits for it: not the agent, whose next step goes on where it was, and not the person, whose hand ends it.
#[cfg_attr(windows, test)]
fn what_an_agent_reads_goes_by_where_i_see_it() {
    use std::time::{Duration, Instant};
    let (_data, w) = world();
    let page = w.open("/rolls");
    let stands = || -> Vec<i32> {
        let all = w.news.borrow();
        let titles =
            all.iter().filter_map(|(_, n)| if let News::Title(it) = n { it.strip_prefix("at ") } else { None });
        titles.filter_map(|it| it.parse().ok()).collect()
    };
    let far = || stands().last().is_some_and(|at| *at > 1500);
    assert!(w.does(page, "return read()").contains("End"));
    w.wait(Duration::from_secs(1));
    assert!(stands().is_empty(), "nobody sees this page, so nothing moves: {:?}", stands());

    w.looks(page);
    let began = Instant::now();
    assert!(w.does(page, "return read()").contains("End"));
    let (took, late) = (began.elapsed(), far());
    w.until("the end of the page", far);
    // Measured by the way itself, which takes longer on a slow computer too.
    let way = began.elapsed();
    assert!(!late && took < way / 2, "it is not held up: {took:?} of {way:?}, {:?}", stands());
    w.wait(Duration::from_millis(1500));
    let went = stands();
    assert!(went.len() > 5 && went.is_sorted(), "it glides: {went:?}");
    // What it looks at next is what stood there when it read, and nothing jumps before my eyes.
    w.news.borrow_mut().clear();
    let look = w.look(page, false);
    assert!(look.contains("\"Add\"") && look.contains("In sight: 0 to"), "{look}");
    w.until("the way back", || stands().last() == Some(&0));
    let back = stands();
    assert!(back.len() > 2 && back.iter().rev().is_sorted(), "it glides back: {back:?}");

    // One thing far below is brought into sight, and one that is in sight moves nothing.
    w.news.borrow_mut().clear();
    assert_eq!(w.does(page, r#"return read("css=h2")"#), "Half");
    w.wait(Duration::from_millis(700));
    assert!(stands().is_empty(), "{:?}", stands());
    assert_eq!(w.does(page, r#"return readAll("p").join()"#), "End");
    w.until("the words that it reads", far);
    w.wait(Duration::from_millis(1500));
    // A press finds its thing wherever that is, so nothing goes back for it.
    w.news.borrow_mut().clear();
    w.does(page, r#"press("css=p")"#);
    w.wait(Duration::from_millis(400));
    assert!(stands().iter().all(|at| *at > 1500), "{:?}", stands());
    assert_eq!(w.does(page, r#"press("Add"); return read("css=#n")"#), "1");
    w.until("the way back", || stands().last().is_some_and(|at| *at < 200));

    // The person moves the page while it glides. It stays where they put it, for the agent as well.
    w.news.borrow_mut().clear();
    w.does(page, "return read()");
    w.until("a beginning", || !stands().is_empty());
    w.touch(page, Touch::Wheel { at: [200.0, 200.0], by: [0.0, 120.0] });
    w.wait(Duration::from_millis(2500));
    let there = stands().last().copied().unwrap_or_default();
    assert!(there < 1500, "it goes on under my hand: {:?}", stands());
    w.does(page, "return read()");
    w.wait(Duration::from_millis(900));
    assert_eq!(stands().last(), Some(&there), "I read there now");
    assert!(!w.look(page, false).contains("In sight: 0 to"), "and nobody takes me back");

    // Mail and talks have a column that scrolls, not the page.
    let page = w.open("/column");
    w.looks(page);
    for program in ["return read()", r#"return read("css=p")"#] {
        w.news.borrow_mut().clear();
        assert!(w.does(page, program).ends_with("End"));
        w.until("the end of the column", far);
        w.look(page, false);
        w.until("the way back", || stands().last() == Some(&0));
    }

    // So it is when the page goes somewhere by itself, and with a key.
    let page = w.open("/rolls#own");
    w.looks(page);
    w.news.borrow_mut().clear();
    w.does(page, "return read()");
    w.until("where it wants to be", || stands().contains(&300));
    w.wait(Duration::from_millis(900));
    assert_eq!(stands().last(), Some(&300));
    w.does(page, "return read()");
    w.until("a beginning", || stands().last() != Some(&300));
    w.touch(page, Touch::Key("Enter".into()));
    w.wait(Duration::from_millis(2500));
    assert!(stands().last().is_some_and(|at| *at < 1500), "{:?}", stands());
}

pub fn slow_program() -> Want {
    // Presses without end, each a step of its own.
    Want::Run { program: r#"say("began"); while (true) press("Add")"#.into(), folder: None }
}

#[cfg_attr(windows, test)]
fn only_one_agent_has_a_page_and_it_can_be_cut_off() {
    let (_data, w) = world();
    let page = w.open("/count");
    let answer = w.start(page, slow_program(), std::time::Duration::from_secs(15));
    w.wait(std::time::Duration::from_millis(200));
    assert!(w.fails(page, "return 1").contains("still running"));
    let mut other = w;
    other.agent = Uuid::from_u128(8);
    assert!(other.fails(page, "return 1").contains("Another agent"));
    other.pages.cut(page);
    other.until("the end", || answer.borrow().is_some());
    assert_eq!(answer.take().expect("an answer").1.end, End::Cut);
    other.pages.leave(page, Uuid::from_u128(7));
    assert_eq!(other.does(page, "return 1"), "1");
    // A page that closes under a program ends it too.
    let answer = other.start(page, slow_program(), std::time::Duration::from_secs(15));
    other.wait(std::time::Duration::from_millis(100));
    other.pages.close(page);
    other.until("the end", || answer.borrow().is_some());
    assert_eq!(answer.take().expect("an answer").1.end, End::Gone);
    other.agent = Uuid::nil();
    assert_eq!(other.run(page, "return 1").end, End::Gone);
}

#[cfg_attr(windows, test)]
fn the_person_is_asked_when_only_they_can_go_on() {
    let (_data, w) = world();
    let page = w.open("/login");
    let answer = w.run(page, r#"type("User", "ada"); yourTurn("Sign in to the shop."); say("never said")"#);
    assert_eq!(answer.end, End::YourTurn);
    assert!(!answer.text.contains("never said"));
    let asked = |reason, words: &str| w.heard(page, |n| *n == News::YourTurn { reason, words: words.into() });
    assert!(asked(Turn::Other, "Sign in to the shop."));
    assert_eq!(w.run(page, "return 1").end, End::Taken);
    w.pages.give_back(page);
    assert_eq!(w.does(page, r#"return read("User")"#), "ada", "it goes on where it was");
    // A site that wants a name before it shows anything.
    let answer = w.run(page, &format!(r#"goto("{}")"#, w.site.at("/walled")));
    assert_eq!(answer.end, End::YourTurn, "{}", answer.text);
    assert!(asked(Turn::SignIn, "The site asks for a name and a password."));
}

#[cfg_attr(windows, test)]
fn a_captcha_is_for_the_person() {
    let (_data, w) = world();
    let page = w.open("/puzzle");
    assert!(w.look(page, false).contains("There is a captcha"));
    assert_eq!(w.run(page, r#"press("I am a person")"#).end, End::YourTurn);
    assert!(w.heard(page, |n| matches!(n, News::YourTurn { reason: Turn::Captcha, .. })));
}

/// Nova has the letter with it, and an agent went to the mailbox in the browser.
#[cfg_attr(windows, test)]
fn a_code_that_was_sent_is_looked_for_in_the_inbox() {
    let (_data, w) = world();
    for (path, asks) in
        [("/kode", true), ("/makes-step", true), ("/masks-code", true), ("/login", false), ("/plans", false)]
    {
        let page = w.open(path);
        let look = w.look(page, false);
        assert_eq!(look.contains("It asks for a code.") && look.contains("inbox"), asks, "{path}: {look}");
    }
}

/// On the Mac only what stands in `ALL` runs.
#[cfg(windows)]
#[test]
fn every_test_here_runs_on_the_mac_too() {
    for (here, least) in [(include_str!("agent.rs"), 20), (include_str!("whose.rs"), 2)] {
        let tests = here.split("#[cfg_attr(windows, test)]").skip(1);
        let names: Vec<_> = tests.filter_map(|t| t.trim_start().strip_prefix("fn ")?.split('(').next()).collect();
        assert!(names.len() > least);
        for name in names {
            assert!(here.contains(&format!("\"{name}\"")), "{name} is not in ALL");
        }
    }
}

/// It does so after half a minute at the earliest.
pub fn sleeps(w: &World, page: PageId) {
    let mut times = 0;
    while !w.heard(page, |n| *n == News::Asleep(true)) {
        assert!(times < 90, "it stays awake; heard {:?}", w.news.borrow());
        w.wait(Duration::from_secs(1));
        times += 1;
    }
}

/// An agent opens what it needs, and nobody tidies up behind it.
#[cfg_attr(windows, test)]
fn pages_that_an_agent_has_and_does_not_use_sleep_and_are_as_it_left_them() {
    let (_data, w) = world();
    let pages: Vec<_> = (0..6).map(|_| w.open("/count")).collect();
    let [runs, wrote, first, second, last, now] = pages[..] else { unreachable!() };
    let asleep = |id| w.heard(id, |n| *n == News::Asleep(true));
    // Longer than one that is not used stays awake.
    let program = "pause(20); pause(20); pause(15); return 'done'".into();
    let long = w.start(runs, Want::Run { program, folder: None }, Duration::from_secs(70));
    w.does(wrote, r#"type("Note", "not sent")"#);
    for page in [first, second, last, now] {
        w.does(page, r#"press("Add")"#);
    }
    sleeps(&w, first);
    sleeps(&w, second);
    // It goes on for longer than `until` waits.
    w.wait(Duration::from_secs(10));
    w.until("the end of the long one", || long.borrow().is_some());
    assert_eq!(long.take().expect("an answer").1.text, "done");
    assert!(![runs, wrote, last, now].into_iter().any(asleep), "still in use: {:?}", w.news.borrow());
    assert_eq!(w.does(first, r#"press("Add"); return read("css=#n")"#), "2", "as it left it");
    assert!(w.heard(first, |n| *n == News::Asleep(false)));
    assert!(!w.heard(first, |n| matches!(n, News::Held(Holder::Nobody))), "it is the agent's all the time");
    // It has two at hand, and this is one of them now.
    sleeps(&w, last);
}

#[cfg_attr(windows, test)]
fn a_page_of_an_agent_that_was_put_away_is_there_when_it_wants_it() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let pages: Vec<_> = (0..9).map(|_| w.open("/count")).collect();
    pages.iter().for_each(|page| _ = w.does(*page, r#"press("Add")"#));
    pages[..7].iter().for_each(|page| sleeps(&w, *page));
    w.news.borrow_mut().clear();
    let said = w.does(pages[0], r#"return read("css=#n")"#);
    assert!(
        said.contains("What you did on it is gone") && said.ends_with('0'),
        "it loaded again, and the agent hears it: {said}"
    );
    assert_eq!(w.does(pages[0], r#"return read("css=#n")"#), "0", "once is enough");
    assert!(w.heard(pages[0], |n| *n == News::Loading));
    assert_eq!(w.does(pages[6], r#"return read("css=#n")"#), "1", "one that only slept");
}

/// Ten public pages that agents read held 940 MB asleep, for half an hour, though each had said all that it had to say.
#[cfg_attr(windows, test)]
fn a_page_that_an_agent_only_read_is_let_go_and_comes_back_when_it_is_wanted() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    let [read, worked] = ["/words", "/count"].map(|at| w.open(at));
    let words = w.look(read, true);
    w.does(worked, r#"press("Add")"#);
    w.look(worked, true);
    sleeps(&w, read);
    w.wait(Duration::from_secs(1));
    w.news.borrow_mut().clear();
    assert_eq!(w.look(read, true), words, "the agent waited until it was there again");
    assert!(w.heard(read, |n| *n == News::Loading), "its program had ended, also where there is much memory");
    assert_eq!(w.does(worked, r#"return read("css=#n")"#), "1");
    let stayed = |n: &News| matches!(n, News::Loading | News::Asleep(_));
    assert!(!w.heard(worked, stayed), "one that it worked on is at hand as before");
}
