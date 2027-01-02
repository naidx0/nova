//! Whose sign-in a page has: the person's where they said so, else the agent's own. The same on every system.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use nova_pages::*;

use crate::site::Site;
use crate::world;
use crate::world::{ACCOUNT, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_yes_for_this_time_ends_with_the_sign_in", a_yes_for_this_time_ends_with_the_sign_in),
    ("a_paper_of_a_site_is_asked_about_like_the_site", a_paper_of_a_site_is_asked_about_like_the_site),
    (
        "a_paper_of_no_site_is_not_read_and_its_agent_begins_as_itself",
        a_paper_of_no_site_is_not_read_and_its_agent_begins_as_itself,
    ),
    ("who_signs_out_with_no_page_open_is_signed_out", who_signs_out_with_no_page_open_is_signed_out),
    (
        "what_a_site_ends_with_the_browser_lasts_for_me_whatever_it_is_called",
        what_a_site_ends_with_the_browser_lasts_for_me_whatever_it_is_called,
    ),
    (
        "who_signs_in_on_a_page_of_an_agent_is_signed_in_everywhere",
        who_signs_in_on_a_page_of_an_agent_is_signed_in_everywhere,
    ),
    (
        "an_agent_that_gets_the_page_back_asks_before_it_goes_on_as_me",
        an_agent_that_gets_the_page_back_asks_before_it_goes_on_as_me,
    ),
    (
        "a_page_i_am_handed_is_loaded_anew_only_when_it_is_for_signing_in",
        a_page_i_am_handed_is_loaded_anew_only_when_it_is_for_signing_in,
    ),
    ("a_site_sees_the_same_browser_whoever_has_the_page", a_site_sees_the_same_browser_whoever_has_the_page),
    ("my_other_tabs_keep_the_same_sign_in_across_reopening", my_other_tabs_keep_the_same_sign_in_across_reopening),
    ("a_popup_keeps_the_sign_in_indicator_of_its_page", a_popup_keeps_the_sign_in_indicator_of_its_page),
    ("a_site_says_by_its_own_cookie_that_i_am_signed_in", a_site_says_by_its_own_cookie_that_i_am_signed_in),
    ("who_signs_in_through_another_site_is_signed_in", who_signs_in_through_another_site_is_signed_in),
    (
        "who_only_looks_at_the_door_of_another_site_is_a_visitor",
        who_only_looks_at_the_door_of_another_site_is_a_visitor,
    ),
    ("i_give_an_agent_my_sign_in_with_a_press_at_its_page", i_give_an_agent_my_sign_in_with_a_press_at_its_page),
    ("who_signs_out_is_nobody_there", who_signs_out_is_nobody_there),
    (
        "an_agent_has_my_sign_in_only_where_i_let_it_and_only_there",
        an_agent_has_my_sign_in_only_where_i_let_it_and_only_there,
    ),
    (
        "an_agent_that_is_not_for_my_sign_ins_is_nobody_also_where_all_may",
        an_agent_that_is_not_for_my_sign_ins_is_nobody_also_where_all_may,
    ),
    (
        "my_sign_in_is_offered_once_an_agent_may_have_it_without_a_new_load",
        my_sign_in_is_offered_once_an_agent_may_have_it_without_a_new_load,
    ),
    (
        "goto_ends_when_the_next_page_is_there_whosever_sign_in_it_has",
        goto_ends_when_the_next_page_is_there_whosever_sign_in_it_has,
    ),
];

/// Windows alone: the engine of a Mac asks Nova before it asks a site. A site is asked once for an address, and with the sign-in
/// that counts there.
#[cfg(windows)]
#[test]
fn a_page_of_an_agent_asks_before_it_goes() {
    let (_data, w) = world();
    let there = Site::new();
    let mine = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(mine, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(&w), true), (format!("127.0.0.1:{}", there.port), false)]);
    w.pages.may_use(w.agent, &format!("127.0.0.1:{}", there.port), false);
    let asked = |site: &Site, way: &str| {
        w.wait(Duration::from_millis(400));
        let all: Vec<_> = site.asked().into_iter().filter(|it| it.contains(&format!("/asked-by?{way} "))).collect();
        all.iter().filter_map(|it| it.rsplit(' ').next()).map(str::to_owned).collect::<Vec<_>>()
    };
    let ways = format!("/ways?{}", there.port);
    let mut wrong = vec![];
    for (way, does) in [
        ("goto", format!("goto(\"{}\")", there.at("/asked-by?goto"))),
        ("link", "press(\"Link\")".into()),
        ("leads", "press(\"Sent on\")".into()),
        ("form", "press(\"Send\")".into()),
        ("itself", "press(\"By itself\")".into()),
    ] {
        let its = w.open_as(ACCOUNT, &ways);
        let program = format!("{does}; waitFor({{ address: \"asked-by\" }}); return read(\"css=#who\")");
        let said = w.does(its, &program);
        let by = asked(&there, way);
        // A form that was sent has its words before the name.
        let once = by.len() == 1 && by[0].ends_with("nobody");
        if said != "nobody" || !once {
            wrong.push(format!("{way}: {said}, asked by {by:?}"));
        }
        w.pages.close(its);
    }
    for (way, path) in [("frame", "/frame-at-once"), ("later", "/frame-later")] {
        let its = w.open_as(ACCOUNT, &format!("{path}?{}", there.port));
        w.until("the page", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
        w.wait(Duration::from_millis(900));
        let by = asked(&there, way);
        if !by.is_empty() || !w.look(its, true).contains("Around") {
            wrong.push(format!("{way}: asked by {by:?}"));
        }
        w.pages.close(its);
    }
    // A window that the page opens has the sign-in of the page until it is known where it goes.
    let its = w.open_as(ACCOUNT, &ways);
    w.clear();
    w.run(its, "press(\"In a window\")");
    w.wait(Duration::from_secs(3));
    let by = asked(&there, "window");
    if by != ["nobody"] {
        wrong.push(format!("window: asked by {by:?}, {:?}", w.news.borrow()));
    }
    w.pages.close(its);
    // The other way: from where it is nobody to where it may be the person.
    let its = w.opens(ACCOUNT, &format!("http://localhost:{}/one", w.site.port));
    let to = w.site.at("/asked-by?back#part");
    let said = w.does(its, &format!("goto(\"{to}\"); return read(\"css=#who\")"));
    let by = asked(&w.site, "back");
    let whole = w.heard(its, |n| matches!(n, News::Address(it) if it.ends_with("?back#part")));
    if said != "ada" || by != ["ada"] || !whole {
        wrong.push(format!("back: {said}, asked by {by:?}, with its part: {whole}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The same address by turns, in a page of the person, which asks nobody, and in one of an agent.
#[cfg(windows)]
#[test]
#[ignore = "it only measures"]
fn how_long_a_document_waits_for_the_word() {
    let (_data, w) = world();
    let pages = [Profile::Mine, ACCOUNT].map(|it| w.open_as(it, "/one"));
    let mut took = [vec![], vec![]];
    for n in 0..24 {
        for (page, took) in pages.iter().zip(&mut took) {
            let program = format!("goto(\"{}\")", w.site.at(&format!("/two?{n}")));
            let began = std::time::Instant::now();
            let slot = w.start(*page, Want::Run { program, folder: None }, Duration::from_secs(20));
            w.until("an answer", || slot.borrow().is_some());
            let at = slot.take().expect("an answer").0;
            // The first ones warm it up.
            if n >= 4 {
                took.push((at - began).as_secs_f64() * 1000.0);
            }
        }
    }
    for (who, took) in ["the person's", "an agent's"].iter().zip(&mut took) {
        took.sort_by(f64::total_cmp);
        println!(
            "a page of {who}: middle {:.1} ms, from {:.1} to {:.1}, of {}",
            took[10],
            took[0],
            took[19],
            took.len()
        );
    }
}

fn site(w: &World) -> String {
    format!("127.0.0.1:{}", w.site.port)
}

#[cfg_attr(windows, test)]
fn a_popup_keeps_the_sign_in_indicator_of_its_page() {
    let (_data, w) = world();
    w.pages.sites(vec![(site(&w), true)]);
    let opener = w.open_as(ACCOUNT, "/opens");
    w.until("using the person's sign-in", || w.heard(opener, |n| *n == News::AsPerson(true)));
    w.does(opener, r#"press("Sign in with"); pause(1); return look()"#);
    let events = w.news.borrow();
    let (at, child) = events
        .iter()
        .enumerate()
        .find_map(|(at, (id, n))| match n {
            News::Opened { page, .. } if *id == opener => Some((at, *page)),
            _ => None,
        })
        .expect("it opened a page");
    assert!(
        events[at + 1..].contains(&(child, News::AsPerson(true))),
        "the new tab must show whose sign-in the agent uses"
    );
}

/// With the sign-in of another site, or before Nova looked at any form.
#[cfg_attr(windows, test)]
fn my_other_tabs_keep_the_same_sign_in_across_reopening() {
    let (data, w) = world();
    let check = |w: &World| {
        for (profile, name) in [(Profile::Mine, "ada"), (ACCOUNT, "nobody")] {
            let tab = w.open_as(profile, "/session-check");
            w.until(name, || w.heard(tab, |n| matches!(n, News::Title(t) if t == name)));
        }
    };
    let page = w.open_as(Profile::Mine, "/single");
    w.until("signed in", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    check(&w);
    drop(w);
    check(&World::new(data.path()));
}

/// Nova opens its tabs again, so nobody means to sign out by closing it. No site says which of its cookies that is.
#[cfg_attr(windows, test)]
fn what_a_site_ends_with_the_browser_lasts_for_me_whatever_it_is_called() {
    let (data, w) = world();
    let sees = |w: &World, profile, address: &str| {
        let page = w.pages.open(profile, address);
        w.until("the page", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
        let said = w.does(page, r#"return read("css=#who")"#);
        w.pages.close(page);
        said
    };
    let (here, way) = (w.site.at("/me"), format!("http://localhost:{}", w.site.port));
    for profile in [Profile::Mine, ACCOUNT] {
        w.open_as(profile, "/quiet");
    }
    let page = w.pages.open(Profile::Mine, &format!("{way}/by-way"));
    w.until("the other site", || w.heard(page, |n| matches!(n, News::Address(a) if a.ends_with("/one"))));
    assert_eq!(sees(&w, Profile::Mine, &here), "room=8c1");
    w.wait(Duration::from_secs(3));
    drop(w);
    let w = World::new(data.path());
    // The port is another one, and cookies do not go by it.
    let (here, way) = (w.site.at("/me"), format!("http://localhost:{}/me", w.site.port));
    assert_eq!(sees(&w, Profile::Mine, &here), "room=8c1");
    // Whoever signs in with another site goes over that one, and no page ever stands there.
    assert_eq!(sees(&w, Profile::Mine, &way), "way=5", "what it kept on the way");
    // The engine of a Mac lives on in this program, with what its stores had: there the days of a cookie are what tells it.
    if cfg!(windows) {
        assert_eq!(sees(&w, ACCOUNT, &here), "nobody", "an agent begins anew");
    }
}

/// A computer can have so much to do that the engine gets no turn for a while. When my last page goes just then, what other
/// sites keep only as long as the browser is open is there afterwards: I closed a page, and Nova is open.
#[cfg(windows)]
#[test]
fn a_last_page_that_goes_on_a_full_computer_signs_me_out_nowhere() {
    let (_data, w) = world();
    // An agent works on, so the engine stays.
    w.open_as(ACCOUNT, "/plans");
    let mine = w.open_as(Profile::Mine, "/quiet");
    w.engine_waits(Duration::from_secs(2));
    w.pages.close(mine);
    w.wait(Duration::from_secs(5));
    let page = w.open_as(Profile::Mine, "/me");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "room=8c1");
}

/// The person signs in where they are asked to, and does not think of whose page it is.
#[cfg_attr(windows, test)]
fn who_signs_in_on_a_page_of_an_agent_is_signed_in_everywhere() {
    let (_data, w) = world();
    let its = w.open_as(ACCOUNT, "/door");
    let answer = w.run(its, r#"yourTurn("Sign in, please.")"#);
    assert_eq!(answer.end, End::YourTurn);
    w.until("the page to be mine", || w.heard(its, |n| *n == News::AsPerson(true)));
    w.clear();
    w.pages.go(its, &w.site.at("/session"));
    w.until("the word", || w.heard(its, |n| matches!(n, News::Signed { .. })));
    let page = w.open_as(Profile::Mine, "/me");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "auth_token=8c1");
}

/// What the page asks for says it in every language, and what an agent says beside that may be about anything.
#[cfg_attr(windows, test)]
fn a_page_i_am_handed_is_loaded_anew_only_when_it_is_for_signing_in() {
    let (_data, w) = world();
    for path in ["/anmelden", "/kode"] {
        let its = w.open_as(ACCOUNT, path);
        assert_eq!(w.run(its, r#"yourTurn("Bitte hier weiter.")"#).end, End::YourTurn);
        w.until(path, || w.heard(its, |n| *n == News::AsPerson(true)));
    }
    let its = w.open_as(ACCOUNT, "/plans");
    assert_eq!(w.run(its, r#"yourTurn("Look at my account page and choose the plan.")"#).end, End::YourTurn);
    w.clear();
    w.wait(Duration::from_secs(1));
    assert!(!w.heard(its, |n| matches!(n, News::AsPerson(_) | News::Loading)), "it is left as it stands");
}

#[cfg_attr(windows, test)]
fn an_agent_that_gets_the_page_back_asks_before_it_goes_on_as_me() {
    let (_data, w) = world();
    let who = r#"return read("css=#who")"#;
    let its = w.open_as(ACCOUNT, "/door");
    let mine = |w: &World| {
        w.until("the form", || w.run(its, "return 1").end == End::Done);
        w.clear();
        w.wait(Duration::from_millis(500));
        w.pages.take(its);
        w.until("the page to be mine", || w.heard(its, |n| *n == News::AsPerson(true)));
        w.until("it is there", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
        // What the site keeps before I sign in is looked at when the form is seen, and that comes with a word of its own.
        w.until("its form", || w.heard(its, |n| matches!(n, News::SignIn(Some(_)))));
    };
    // I looked and signed in nowhere: it has its own again.
    mine(&w);
    w.pages.give_back(its);
    assert_eq!(w.run(its, "return 1").end, End::Done);
    w.until("its own again", || w.heard(its, |n| *n == News::AsPerson(false)));
    // I signed in, on a site whose cookies say nothing.
    mine(&w);
    w.pages.go(its, &w.site.at("/quiet"));
    w.until("the door to open", || w.heard(its, |n| matches!(n, News::Address(a) if a.ends_with("/quiet"))));
    w.wait(Duration::from_millis(300));
    w.pages.go(its, &w.site.at("/me"));
    w.wait(Duration::from_millis(500));
    w.pages.give_back(its);
    w.until("the word", || w.heard(its, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(&w), false)]);
    let answer = w.run(its, who);
    assert_eq!((answer.end, &*answer.text), (End::Signed, ""));
    w.pages.may_use(w.agent, &site(&w), false);
    assert_eq!(w.does(its, who), "nobody");
    // It hands me the page after my no: that is asked anew, and a yes lets it go on.
    w.pages.go(its, &w.site.at("/door"));
    mine(&w);
    w.pages.go(its, &w.site.at("/me"));
    w.wait(Duration::from_millis(500));
    w.pages.give_back(its);
    assert_eq!(w.run(its, who).end, End::Signed);
    w.pages.may_use(w.agent, &site(&w), true);
    assert_eq!(w.does(its, who), "room=8c1");
}

/// Else it takes one and the same person for a new device, and asks for everything again.
#[cfg_attr(windows, test)]
fn a_site_sees_the_same_browser_whoever_has_the_page() {
    let (_data, w) = world();
    let says = |page| w.does(page, r#"return read("css=#who")"#);
    let its = says(w.open_as(ACCOUNT, "/browser"));
    assert!(its.contains("Mozilla/5.0"), "{its}");
    assert_eq!(says(w.open_as(Profile::Mine, "/browser")), its);
    w.pages.sites(vec![(site(&w), true)]);
    assert_eq!(says(w.open_as(ACCOUNT, "/browser")), its, "as the person");
}

#[cfg_attr(windows, test)]
fn a_site_says_by_its_own_cookie_that_i_am_signed_in() {
    let (_data, w) = world();
    let said =
        |page| w.heard(page, |n| matches!(n, News::Signed { door: None, marks, .. } if marks == &["auth_token"]));
    // Nobody hears it of a visitor, or of a page that an agent signed in to by itself.
    let guest = w.open_as(Profile::Mine, "/me");
    let its = w.open_as(ACCOUNT, "/single");
    w.until("both", || [guest, its].iter().all(|page| w.heard(*page, |n| matches!(n, News::Loaded { .. }))));
    w.wait(Duration::from_millis(500));
    assert!(!said(its) && !said(guest));
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the page behind it", || w.heard(page, |n| matches!(n, News::Address(a) if a.ends_with("/home"))));
    w.until("the word", || said(page));
    // It was before Nova looked at cookies, and now an agent is the first who comes there.
    let its = w.open_as(ACCOUNT, "/home");
    w.until("the word of the person's own cookies", || said(its));
    // The window knows of it from then on, and what the agent does there meanwhile ends at the door.
    let ask = Ask {
        by: w.agent,
        want: Want::Run { program: "pause(8)".into(), folder: None },
        limit: Duration::from_secs(20),
        alone: None,
    };
    let ended: Rc<RefCell<Option<End>>> = Rc::default();
    let into = ended.clone();
    w.pages.ask(its, ask, move |answer| *into.borrow_mut() = Some(answer.end));
    w.wait(Duration::from_secs(1));
    w.pages.sites(vec![(site(&w), false)]);
    w.until("an end", || ended.borrow().is_some());
    assert_eq!(ended.take(), Some(End::Signed));
}

const WHO: &str = r#"return read("css=#who")"#;

/// The site calls its cookie by a name that says nothing, and never had a form. In a page, and in a small window of it.
#[cfg_attr(windows, test)]
fn who_signs_in_through_another_site_is_signed_in() {
    for small in [false, true] {
        let (_data, w) = world();
        let marks = |n: &News| matches!(n, News::Signed { door: None, address, marks } if marks == &["wl"] && address.ends_with("/shop"));
        let mine = w.open_as(Profile::Mine, "/shop");
        w.until("the shop", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
        w.wait(Duration::from_millis(500));
        // By the agent's hand where no agent has it: the person's press.
        let press = |page, words: &str| {
            let answer = w.run(page, &format!("press({words:?}); pause(1)"));
            assert_eq!(answer.end, End::Done, "{words}: {} {:?}", answer.text, w.news.borrow());
        };
        if small {
            press(mine, "Sign in with a window");
            let child = w
                .news
                .borrow()
                .iter()
                .find_map(|(_, n)| if let News::Opened { page, .. } = n { Some(*page) } else { None });
            let child = child.unwrap_or_else(|| panic!("a small window: {:?}", w.news.borrow()));
            w.until("the other site", || w.heard(child, |n| matches!(n, News::Loaded { .. })));
            // On Windows it is empty first, and that has loaded too.
            if cfg!(windows) {
                let there = |n: &News| matches!(n, News::Address(a) if a.contains("/sign-in"));
                w.until("the other site itself", || w.heard(child, there));
                w.wait(Duration::from_millis(1000));
            }
            press(child, "As Ada, in the window");
            w.pages.close(child);
        } else {
            w.clear();
            w.pages.go(mine, &format!("http://localhost:{}/sign-in?for=shop", w.site.port));
            w.until("the other site", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
            w.wait(Duration::from_millis(500));
            press(mine, "As Ada");
        }
        w.until("the word", || w.heard(mine, marks));
        w.pages.sites(vec![(site(&w), false)]);
        // Now an agent that comes there does not stand before a closed door without a word.
        let its = w.open_as(ACCOUNT, "/shop");
        let answer = w.run(its, WHO);
        assert_eq!((answer.end, &*answer.text), (End::Signed, ""));
        w.pages.may_use(w.agent, &site(&w), true);
        assert_eq!(w.does(its, WHO), "inside");
    }
}

#[cfg_attr(windows, test)]
fn who_only_looks_at_the_door_of_another_site_is_a_visitor() {
    let (_data, w) = world();
    let mine = w.open_as(Profile::Mine, "/shop");
    w.until("the shop", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
    w.wait(Duration::from_millis(500));
    w.clear();
    w.pages.go(mine, &format!("http://localhost:{}/sign-in?for=shop", w.site.port));
    // It has to stand there: an address that one leaves before anybody was asked for it is no door.
    w.until("the other site", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
    w.wait(Duration::from_millis(500));
    w.clear();
    w.pages.go(mine, &w.site.at("/shop?later"));
    w.until("the shop again", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
    w.wait(Duration::from_secs(5));
    assert!(!w.heard(mine, |n| matches!(n, News::Signed { .. })));
}

/// Also where Nova is not sure. It is for this agent, and goes back the same way.
#[cfg_attr(windows, test)]
fn i_give_an_agent_my_sign_in_with_a_press_at_its_page() {
    let (_data, w) = world();
    let its = w.open_as(ACCOUNT, "/shop");
    w.until("nothing of mine", || w.heard(its, |n| *n == News::HasMine(false)));
    let mine = w.open_as(Profile::Mine, "/shop-in");
    w.until("inside", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
    w.pages.reload(its);
    w.until("something of mine", || w.heard(its, |n| *n == News::HasMine(true)));
    assert!(!w.heard(its, |n| matches!(n, News::Signed { .. })), "nobody is sure of it");
    assert_eq!(w.does(its, WHO), "nobody");
    w.clear();
    w.pages.sites(vec![(site(&w), false)]);
    w.pages.as_person(its, w.agent, true);
    w.until("mine", || w.heard(its, |n| *n == News::AsPerson(true)));
    assert_eq!(w.does(its, WHO), "inside");
    w.pages.as_person(its, w.agent, false);
    w.until("its own again", || w.heard(its, |n| *n == News::AsPerson(false)));
    assert_eq!(w.does(its, WHO), "nobody");
}

/// From Connections, without a visit to the site.
#[cfg_attr(windows, test)]
fn who_signs_out_is_nobody_there() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    let still_at = |address: &str| {
        let said: Rc<RefCell<Option<Option<bool>>>> = Rc::default();
        let into = said.clone();
        let marks = vec!["auth_token".to_owned()];
        w.pages.still_signed(address, marks, move |it| *into.borrow_mut() = Some(it));
        w.until("an answer", || said.borrow().is_some());
        said.take().flatten()
    };
    let still = || still_at(&w.site.at("/home"));
    assert_eq!(still(), Some(true));
    assert_eq!(still_at(&format!("http://localhost:{}/home", w.site.port)), Some(false), "that is another site");
    let said = Rc::new(Cell::new(0));
    let says = said.clone();
    w.pages.sign_out(&w.site.at("/home"), move || says.set(says.get() + 1));
    assert_eq!(said.get(), 0, "nothing is gone yet");
    let gone = (0..50).any(|_| {
        w.wait(Duration::from_millis(100));
        said.get() == 1 && still() == Some(false)
    });
    assert!(gone);
    let page = w.open_as(Profile::Mine, "/home");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "nobody");
}

#[cfg_attr(windows, test)]
fn an_agent_has_my_sign_in_only_where_i_let_it_and_only_there() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    let other = format!("http://localhost:{}/home", w.site.port);
    let its = w.open_as(ACCOUNT, "/home");
    assert_eq!(w.does(its, r#"return read("css=#who")"#), "nobody");
    // Known, and I did not say yet whether this agent may: nothing is done before that.
    w.pages.sites(vec![(site(&w), false)]);
    let its = w.open_as(ACCOUNT, "/home");
    let who = r#"return read("css=#who")"#;
    let answer = w.run(its, who);
    assert_eq!((answer.end, &*answer.text), (End::Signed, ""));
    // No is for this one, which hears so.
    w.pages.may_use(w.agent, &site(&w), false);
    assert_eq!(w.does(its, who), "nobody");
    assert!(w.look(its, false).contains("you may not use that"), "{}", w.look(its, false));
    // It is no dead end: who needs the sign-in is told how to give the page to the person.
    assert!(w.look(its, false).contains("yourTurn("), "{}", w.look(its, false));
    // Yes: the page that stands there goes on with my sign-in, and so does the next one that it opens.
    w.pages.may_use(w.agent, &site(&w), true);
    assert_eq!(w.does(its, who), "ada");
    let its = w.open_as(ACCOUNT, "/home");
    assert_eq!(w.does(its, who), "ada");
    // It comes there in the middle of its work: it stops at the door, and says how far it came.
    let theirs = |id| w.pages.leave(id, w.agent);
    theirs(its);
    let asks = |by, program: String| Ask {
        by,
        want: Want::Run { program, folder: None },
        limit: Duration::from_secs(20),
        alone: None,
    };
    let page = w.opens(ACCOUNT, &other);
    let second = Uuid::from_u128(77);
    let said: Rc<RefCell<Option<Answer>>> = Rc::default();
    let into = said.clone();
    let program = format!(r#"read("css=#who"); goto("{}"); press("Over there")"#, w.site.at("/home"));
    w.pages.ask(page, asks(second, program), move |answer| *into.borrow_mut() = Some(answer));
    w.until("the answer", || said.borrow().is_some());
    let answer = said.take().expect("an answer");
    assert_eq!(answer.end, End::Signed);
    assert!(answer.text.contains("goto(") && !answer.text.contains("press("), "{}", answer.text);
    // Open: the same page goes on with the person's sign-in, elsewhere without, and back again.
    w.pages.sites(vec![(site(&w), true)]);
    let its = w.open_as(ACCOUNT, "/home");
    let all = w.does(
        its,
        &format!(
            r#"const who = () => read("css=#who"); say(who()); goto("{other}"); say(who()); goto("{0}"); say(who());
           press("Over there"); waitFor({{ address: "localhost" }}); say(who()); back(); say(who());
           press("At once"); waitFor({{ address: "localhost" }}); say(who()); goto("{0}"); return look()"#,
            w.site.at("/home")
        ),
    );
    assert!(all.starts_with("ada\nnobody\nada\nnobody\nada\nnobody\n"), "{all}");
    assert!(all.contains("the person's own sign-in"), "{all}");
    assert!(
        w.heard(its, |n| matches!(n, News::AsPerson(true))) && w.heard(its, |n| matches!(n, News::AsPerson(false)))
    );
    // Closed while it is there: at once.
    w.news.borrow_mut().clear();
    w.pages.sites(vec![(site(&w), false)]);
    w.until("its own again", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
    assert_eq!(w.run(its, who).end, End::Signed, "a yes from before is gone with it");
    w.pages.may_use(w.agent, &site(&w), false);
    assert_eq!(w.does(its, who), "nobody");
    // A frame of a closed site in one that is open shows nothing.
    let there = Site::new();
    let frames = |open: bool| {
        w.pages.sites(vec![(site(&w), open), (format!("127.0.0.1:{}", there.port), true)]);
        let its = w.opens(ACCOUNT, &there.at(&format!("/frames?{}", w.site.port)));
        w.until("the page", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
        w.look(its, true)
    };
    let (open, closed) = (frames(true), frames(false));
    assert!(open.contains("Around") && open.contains("ada"), "{open}");
    assert!(closed.contains("Around") && !closed.contains("ada"), "{closed}");
}

/// One that works beside others or where nobody sits. Not in its first picture either, for that asks the site as somebody.
#[cfg_attr(windows, test)]
fn an_agent_that_is_not_for_my_sign_ins_is_nobody_also_where_all_may() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(&w), Agents::May)]);
    let home = w.site.at("/home");
    let loaded = |id| w.until("the page", || w.heard(id, |n| matches!(n, News::Loaded { .. })));
    // The specimen: whoever may, is the person at once.
    let its = w.pages.open_for(w.agent, true, ACCOUNT, &home);
    loaded(its);
    assert_eq!(w.does(its, WHO), "ada");
    // One of which nothing is known, and one of which it is known.
    for its in [w.pages.open(ACCOUNT, &home), w.pages.open_for(w.agent, false, ACCOUNT, &home)] {
        loaded(its);
        assert_eq!(w.does(its, WHO), "nobody");
        assert!(!w.heard(its, |n| *n == News::AsPerson(true)));
        // Nor by a yes for this agent alone.
        w.pages.may_use(w.agent, &site(&w), true);
        assert_eq!(w.does(its, WHO), "nobody");
    }
    // Others sit down at its table, and go again.
    w.pages.person(its, w.agent, false);
    assert_eq!(w.does(its, WHO), "nobody");
    w.pages.person(its, w.agent, true);
    assert_eq!(w.does(its, WHO), "ada");
    // Closed without a question, also for one that may.
    w.pages.sites(vec![(site(&w), Agents::Never)]);
    let answer = w.run(its, WHO);
    assert_eq!((answer.end, &*answer.text), (End::Done, "nobody"));
}

/// Others sat at its table when it came there, and went again.
#[cfg_attr(windows, test)]
fn my_sign_in_is_offered_once_an_agent_may_have_it_without_a_new_load() {
    let (_data, w) = world();
    let mine = w.open_as(Profile::Mine, "/shop-in");
    w.until("inside", || w.heard(mine, |n| matches!(n, News::Loaded { .. })));
    let its = w.pages.open_for(w.agent, false, ACCOUNT, &w.site.at("/shop"));
    // What a load asks for itself has come, so that only the change is left to say it.
    w.until("the page", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
    w.until("nothing of mine", || w.heard(its, |n| *n == News::HasMine(false)));
    w.wait(Duration::from_secs(1));
    assert!(!w.heard(its, |n| *n == News::HasMine(true)));
    w.clear();
    w.pages.person(its, w.agent, true);
    w.until("something of mine", || w.heard(its, |n| *n == News::HasMine(true)));
    assert_eq!(w.does(its, WHO), "nobody", "it is only offered");
}

/// Between a site that agents may use as the person and one that they may not, the page starts anew each time.
#[cfg_attr(windows, test)]
fn goto_ends_when_the_next_page_is_there_whosever_sign_in_it_has() {
    let (_data, w) = world();
    w.pages.sites(vec![(site(&w), true)]);
    let page = w.open_as(ACCOUNT, "/one");
    let said = w.does(
        page,
        &format!(
            r#"for (let n = 0; n < 12; n++) for (const at of ["http://localhost:{}/two", "{}"]) {{
                goto(at);
                try {{ waitFor({{ address: at }}, 0) }} catch (e) {{ say("early " + at) }}
            }}
            return "all""#,
            w.site.port,
            w.site.at("/one")
        ),
    );
    assert_eq!(said, "all");
}

#[cfg_attr(windows, test)]
fn a_yes_for_this_time_ends_with_the_sign_in() {
    let (_data, w) = world();
    let who = r#"return read("css=#who")"#;
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(&w), false)]);
    w.pages.may_use(w.agent, &site(&w), true);
    let its = w.open_as(ACCOUNT, "/home");
    assert_eq!(w.does(its, who), "ada");
    // Signed out, as the window says it, and signed in again later.
    w.pages.sites(Vec::<(String, Agents)>::new());
    assert_eq!(w.does(its, who), "nobody");
    w.pages.sites(vec![(site(&w), false)]);
    let answer = w.run(its, who);
    assert_eq!((answer.end, &*answer.text), (End::Signed, ""), "nobody was asked about this sign-in");
}

/// A page of an agent on which the person signed in and that they have in front of them.
#[cfg(target_os = "macos")]
fn signed_in_there(w: &World) -> (nova_pages::PageId, crate::world::Room) {
    let its = w.open_as(ACCOUNT, "/door");
    w.until("the form", || w.run(its, "return 1").end == End::Done);
    w.clear();
    w.wait(Duration::from_millis(500));
    w.pages.take(its);
    w.until("the page to be mine", || w.heard(its, |n| *n == News::AsPerson(true)));
    w.until("it is there", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
    w.pages.go(its, &w.site.at("/session"));
    w.until("the word", || w.heard(its, |n| matches!(n, News::Signed { .. })));
    // The word comes before the page behind the door.
    w.until("the page", || w.heard(its, |n| *n == News::Title("/home".into())));
    w.pages.sites(vec![(site(w), false)]);
    let room = crate::world::Room::new(w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(its, room.place());
    (its, room)
}

/// They leave it on a paper with this address, and its agent goes on.
#[cfg(target_os = "macos")]
fn left_on(w: &World, its: nova_pages::PageId, paper: &str) -> nova_pages::Answer {
    w.until("the paper", || w.heard(its, |n| matches!(n, News::Address(a) if a.starts_with(paper))));
    w.wait(Duration::from_secs(1));
    w.pages.place(its, None);
    w.pages.give_back(its);
    w.wait(Duration::from_secs(1));
    w.run(its, r#"return read("css=body")"#)
}

/// A bank shows a statement as a paper that its page made: `blob:`.
#[cfg(target_os = "macos")]
fn a_paper_of_a_site_is_asked_about_like_the_site() {
    let (_data, w) = world();
    let (its, room) = signed_in_there(&w);
    w.js(
        &room,
        "(fetch('/me').then(r => r.text()).then(t => location.href = URL.createObjectURL(new Blob([t], { type: \
         'text/html' }))), 1)",
    );
    let answer = left_on(&w, its, "blob:");
    assert_eq!((answer.end, &*answer.text), (End::Signed, ""), "nobody was asked");
}

/// Nobody can say what of theirs stands in it, so nobody can be asked.
#[cfg(target_os = "macos")]
fn a_paper_of_no_site_is_not_read_and_its_agent_begins_as_itself() {
    let (_data, w) = world();
    let (its, _room) = signed_in_there(&w);
    w.clear();
    w.pages.go(its, "data:text/html,<p>12 on the account</p>");
    let answer = left_on(&w, its, "data:");
    assert!(!answer.text.contains("12 on the account"), "{answer:?}");
    assert!(w.heard(its, |n| *n == News::AsPerson(false)), "it still has their sign-in");
    // At that site they would be asked. Where nobody knows them it goes on.
    let elsewhere = format!("goto(\"http://localhost:{}/quiet\")\nreturn 1", w.site.port);
    assert_eq!(w.run(its, &elsewhere).end, End::Done, "and it goes on");
}

/// Connections has the row also when no page is loaded.
#[cfg_attr(windows, test)]
fn who_signs_out_with_no_page_open_is_signed_out() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/single");
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    w.pages.close(page);
    let said = Rc::new(Cell::new(0));
    let says = said.clone();
    w.pages.sign_out(&w.site.at("/home"), move || says.set(says.get() + 1));
    w.wait(Duration::from_secs(3));
    assert_eq!(said.get(), 1, "it says when it is done, and once");
    let page = w.open_as(Profile::Mine, "/home");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "nobody");
}
