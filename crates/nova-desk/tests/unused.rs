//! What a computer put away because nobody used it leaves the tabs and the list gently, and one press brings all of it back.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::{
    sees::World,
    uses::{ago, later},
    world::road,
};

const SECOND: Ms = 1_000;
const MINUTE: Ms = 60 * SECOND;

/// Three sessions, the last one in front, and somebody has been here for longer than ten minutes. They know that Nova tidies.
fn three() -> (World, [ThingId; 3]) {
    let mut w = World::new(1);
    w.all[0].make_nova();
    w.rest();
    w.app.desk.close_tabs_after(12);
    let all = ["Till", "Shop", "Stock"].map(|name| w.thread(0, name));
    here(&mut w, 11);
    (w, all)
}

/// Somebody sits here for so many minutes, and then their hands rest.
fn here(w: &mut World, minutes: usize) {
    for _ in 0..minutes {
        later(w, MINUTE);
        w.app.desk.somebody_is_here();
        w.act();
    }
}

/// Its computer puts it away.
fn goes(w: &mut World, id: ThingId) {
    let now = w.app.now;
    w.all[0].change(id, |it| (it.settled, it.settled_at, it.tidied, it.by_itself) = (true, Some(now), true, true));
    w.rest();
}

fn agents(w: &World) -> Vec<String> {
    w.tabs()[0].iter().map(|it| (*it).to_owned()).collect()
}

fn line(w: &World) -> Option<String> {
    w.app.desk.went_away().map(|it| it.says)
}

#[test]
fn what_was_put_away_leaves_the_tabs_and_comes_back_where_it_stood() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(till));
    w.app.desk.start_beside(till, Kind::Terminal { shell: None }, "Terminal");
    w.rest();
    let shape = w.app.desk.tab().unwrap().clone();
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 1);
    goes(&mut w, till);
    goes(&mut w, shop);
    later(&mut w, 10 * SECOND);
    assert_eq!((agents(&w), w.app.desk.front()), (vec!["Stock".to_owned()], View::Thing(stock)));
    assert_eq!(line(&w).unwrap(), "Settled 2 sessions and closed 2 tabs");
    // It stays until somebody says something to it, also in the window that opens tomorrow.
    w.app.close_and_open(&mut w.all);
    w.app.now += 20 * 60 * MINUTE;
    w.rest();
    assert_eq!(line(&w).unwrap(), "Settled 2 sessions and closed 2 tabs");
    w.app.desk.bring_back_tidied();
    w.rest();
    assert_eq!(
        (agents(&w), w.app.desk.front()),
        (["Till", "Shop", "Stock"].map(str::to_owned).to_vec(), View::Thing(stock))
    );
    assert!(line(&w).is_none() && w.all[0].things().iter().all(|it| !it.settled));
    w.app.desk.go(View::Thing(till));
    let back = w.app.desk.tab().unwrap();
    assert_eq!((back.views(), back.id), (shape.views(), shape.id));
}

#[test]
fn the_tab_in_front_never_goes_and_none_does_that_holds_something_else() {
    let (mut w, [till, shop, stock]) = three();
    goes(&mut w, stock);
    // Another session stands beside this one.
    let beside = w.app.desk.tabs().iter().find(|it| it.look.name == "Shop").unwrap().id;
    w.app.desk.put_down(Hold::Thing(till), Onto::Tab(beside));
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 1);
    goes(&mut w, till);
    later(&mut w, MINUTE);
    assert!([till, shop, stock].iter().all(|it| w.app.desk.has_tab(View::Thing(*it))));
    assert_eq!(w.app.desk.front(), View::Thing(stock));
    // Now all of it is over.
    goes(&mut w, shop);
    later(&mut w, MINUTE);
    assert!(!w.app.desk.has_tab(View::Thing(till)) && !w.app.desk.has_tab(View::Thing(shop)));
    assert!(w.app.desk.has_tab(View::Thing(stock)));
}

#[test]
fn nothing_goes_while_somebody_types_or_has_the_pointer_over_the_list() {
    let (mut w, [till, _, stock]) = three();
    w.app.desk.hold(true);
    goes(&mut w, till);
    later(&mut w, MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(till)) && line(&w).is_none());
    w.app.desk.typed(stock, "A");
    w.app.desk.hold(false);
    w.act();
    for _ in 0..10 {
        later(&mut w, 2 * SECOND);
        w.app.desk.typed(stock, "And");
        w.act();
        assert!(w.app.desk.has_tab(View::Thing(till)) && line(&w).is_none());
    }
    later(&mut w, 4 * SECOND);
    assert!(!w.app.desk.has_tab(View::Thing(till)));
    assert_eq!(line(&w).unwrap(), "Settled 1 session and closed 1 tab");
}

/// Whoever types in a page is heard by nobody here.
#[test]
fn nothing_goes_while_a_page_has_the_keyboard_and_the_window_is_in_front() {
    let (mut w, [till, ..]) = three();
    w.app.desk.page_has_keyboard(true);
    goes(&mut w, till);
    later(&mut w, MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(till)));
    // They are in another program now.
    w.app.desk.focus(false);
    w.act();
    later(&mut w, MINUTE);
    assert!(!w.app.desk.has_tab(View::Thing(till)));
}

/// The list does not jump either: one without a tab stands there until then.
#[test]
fn one_that_only_stands_in_the_list_waits_for_the_same_moment() {
    let (mut w, [till, ..]) = three();
    let tab = w.app.desk.tabs().iter().find(|it| it.look.name == "Till").unwrap().id;
    w.app.desk.close_tab(tab);
    w.app.desk.somebody_is_here();
    goes(&mut w, till);
    assert!(w.app.desk.threads().contains(&till) && !w.app.desk.settled().contains(&till));
    later(&mut w, 4 * SECOND);
    assert!(!w.app.desk.threads().contains(&till) && w.app.desk.settled().contains(&till));
    assert_eq!(line(&w).unwrap(), "Settled 1 session");
}

/// On a phone, say, while this window was closed.
#[test]
fn whoever_comes_back_first_sees_what_stood_there() {
    let (mut w, [till, _, stock]) = three();
    w.app.close_and_open(&mut w.all);
    w.app.now += 14 * 60 * MINUTE;
    goes(&mut w, till);
    later(&mut w, 60 * MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(till)), "nobody has seen it yet");
    w.app.desk.focus(true);
    here(&mut w, 9);
    assert!(w.app.desk.has_tab(View::Thing(till)));
    here(&mut w, 2);
    later(&mut w, 4 * SECOND);
    assert!(!w.app.desk.has_tab(View::Thing(till)) && w.app.desk.has_tab(View::Thing(stock)));
}

#[test]
fn whoever_goes_there_before_it_went_keeps_it() {
    let (mut w, [till, shop, _]) = three();
    w.app.desk.hold(true);
    goes(&mut w, till);
    w.app.desk.go(View::Thing(till));
    w.app.desk.hold(false);
    w.act();
    later(&mut w, MINUTE);
    w.app.desk.go(View::Thing(shop));
    later(&mut w, MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(till)));
}

#[test]
fn words_in_an_empty_page_beside_it_keep_the_tab() {
    let (mut w, [till, _, stock]) = three();
    w.app.desk.go(View::Thing(till));
    let pane = w.app.desk.tab().unwrap().at;
    let new = w.app.desk.new_beside(pane).unwrap();
    w.app.desk.typed(new, "shop.exam");
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 1);
    goes(&mut w, till);
    later(&mut w, MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(till)));
}

/// Somebody pressed it in another window, or something new came in. One comes after the other, in any order.
#[test]
fn what_is_brought_back_elsewhere_has_its_tab_again_here() {
    for first in [0, 1] {
        for back in [0, 1] {
            let (mut w, all) = three();
            goes(&mut w, all[first]);
            goes(&mut w, all[1 - first]);
            later(&mut w, MINUTE);
            assert_eq!(agents(&w), ["Stock"]);
            for id in [all[back], all[1 - back]] {
                w.all[0].change(id, |it| (it.settled, it.settled_at, it.tidied) = (false, None, false));
                w.rest();
            }
            assert_eq!((agents(&w).join(" "), w.app.desk.front()), ("Till Shop Stock".into(), View::Thing(all[2])));
            assert!(line(&w).is_none());
        }
    }
}

#[test]
fn a_line_that_was_closed_leaves_all_as_it_is() {
    let (mut w, [till, ..]) = three();
    goes(&mut w, till);
    later(&mut w, MINUTE);
    let at = w.app.desk.thing(till).unwrap().put_away();
    w.app.desk.heard_of_tidied();
    w.rest();
    assert!(line(&w).is_none());
    let it = w.all[0].things().into_iter().find(|it| it.id == till).unwrap();
    assert_eq!((it.settled, it.tidied, it.put_away()), (true, false, at));
    // The last closed tab still is what it is.
    w.press("Ctrl+Shift+T");
    assert_eq!(w.app.desk.front(), View::Thing(till));
}

/// An errand that is done, a routine, another device: no line, but no tab about nothing either.
#[test]
fn a_session_that_was_settled_in_another_way_leaves_its_tab_too() {
    let (mut w, [till, _, stock]) = three();
    let now = w.app.now;
    w.all[0].change(till, |it| (it.settled, it.settled_at) = (true, Some(now)));
    w.rest();
    later(&mut w, MINUTE);
    assert_eq!((agents(&w), line(&w)), (vec!["Shop".to_owned(), "Stock".to_owned()], None));
    // One with a page stays: nobody asked whether something is typed there.
    w.app.desk.page_beside(stock, Kind::Page { url: "https://shop.example".into(), profile: Profile::Mine }, "Shop");
    w.rest();
    w.app.desk.go(View::Control);
    here(&mut w, 1);
    w.all[0].change(stock, |it| (it.settled, it.settled_at) = (true, Some(now + MINUTE)));
    w.rest();
    later(&mut w, MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(stock)));
}

/// Whoever comes from an older Nova has never heard of it, and finds a hundred sessions gone.
#[test]
fn the_first_line_explains_itself_and_has_the_choice_beside_it() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    // They chose while there was one choice for both.
    w.all[0].change(nova, |it| it.tidy = Some(Tidy { hours: 12, tabs: None, at: 1 }));
    w.rest();
    let [till, shop, _] = ["Till", "Shop", "Stock"].map(|name| w.thread(0, name));
    here(&mut w, 11);
    goes(&mut w, till);
    later(&mut w, MINUTE);
    let first = w.app.desk.went_away().unwrap();
    let says = "Nova settled 1 session that you had not used for 12 hours and closed 1 tab. Nothing is deleted.";
    assert_eq!((first.says.as_str(), first.never), (says, true));
    // It is the same line until the person says something to it, also tomorrow.
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.went_away(), Some(first));
    w.app.desk.never_tidy();
    w.rest();
    // What went can still come back.
    let line = w.app.desk.went_away().unwrap();
    assert_eq!((line.says.as_str(), line.never), ("Settled 1 session and closed 1 tab", false));
    w.app.desk.bring_back_tidied();
    w.app.desk.settle_after(24);
    w.rest();
    here(&mut w, 11);
    goes(&mut w, shop);
    later(&mut w, MINUTE);
    assert_eq!(
        w.app.desk.went_away().unwrap(),
        WentAway { says: "Settled 1 session and closed 1 tab".into(), never: false }
    );
}

/// What its agent opened goes with a session. What the person opened there is theirs, and stands where they see it.
#[test]
fn a_session_that_is_settled_by_hand_leaves_the_pages_that_the_person_opened() {
    let (mut w, [_, _, stock]) = three();
    let site = |at: &str| Kind::Page { url: at.into(), profile: Profile::Mine };
    w.app.desk.page_beside(stock, site("https://shop.example"), "Mine");
    w.app.desk.page_beside(stock, site("https://news.example"), "Its");
    w.app.desk.page_beside(stock, site(""), "Empty");
    w.app.desk.start_beside(stock, Kind::Terminal { shell: None }, "Terminal");
    w.rest();
    let called = |w: &World, name: &str| {
        w.app
            .desk
            .tab()
            .unwrap()
            .views()
            .into_iter()
            .filter_map(View::thing)
            .find(|it| w.app.desk.thing(*it).unwrap().name == name)
    };
    let [mine, its, empty, shell] = ["Mine", "Its", "Empty", "Terminal"].map(|name| called(&w, name).unwrap());
    w.all[0].change(its, |it| it.from = Some(stock));
    w.rest();
    w.app.desk.settle(stock, true);
    w.rest();
    let settled = |id| w.app.desk.thing(id).unwrap().settled;
    assert_eq!([stock, mine, its, empty, shell].map(settled), [true, false, true, true, true]);
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(mine)]);
    assert_eq!(w.app.desk.carrier(mine), None, "it belongs to nobody who is away");
    // It is a tab as every other, and no side of a session that is gone.
    let pane = w.app.desk.tab().unwrap().panes()[0].id;
    assert!(w.app.desk.tab().unwrap().tools(pane).is_empty());
}

#[test]
fn one_of_two_side_by_side_is_settled_and_the_person_stays_with_the_other() {
    let (mut w, [tax, _, stock]) = three();
    let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Mine };
    w.app.desk.page_beside(stock, site, "Mine");
    w.rest();
    let mine = w.app.desk.tab().unwrap().views().into_iter().filter_map(View::thing).find(|it| *it != stock).unwrap();
    let pane = w.app.desk.tab().unwrap().pane_of(View::Thing(stock)).unwrap();
    w.app.desk.put_down(Hold::Thing(tax), Onto::Pane(pane, Side::Left));
    w.rest();
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.settle(stock, true);
    w.rest();
    assert_eq!((w.app.desk.tab().unwrap().id, w.app.desk.tab().unwrap().views()), (tab, vec![View::Thing(tax)]));
    assert!(w.app.desk.has_tab(View::Thing(mine)));
}

/// The rows at which a talk begins where the person had read.
fn back(w: &World) -> Vec<(ThingId, usize)> {
    let at = |it: &Show| if let Show::On { thing, row } = it { Some((*thing, *row)) } else { None };
    w.app.shows.iter().filter_map(at).collect()
}

/// The person reads there, with this line on top.
fn reads(w: &mut World, talk: ThingId, line: usize) {
    let says = format!("Line {line}");
    while !w.rows(talk).contains(&Is::Words { text: &says, live: false }) {
        w.app.desk.scrolled_up(talk);
        w.rest();
    }
    let row = w.rows(talk).iter().position(|it| *it == Is::Words { text: &says, live: false }).unwrap();
    w.app.desk.reads_above(talk, true);
    w.app.desk.on_top(talk, row);
    w.act();
}

#[test]
fn a_talk_that_was_closed_opens_where_the_person_read_also_after_a_restart() {
    let mut w = World::new(1);
    let other = w.thread(0, "Other");
    let (talk, _) = w.long_talk(600);
    reads(&mut w, talk, 330);
    w.app.desk.run(Command::Close);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.shows.clear();
    w.app.desk.go(View::Thing(talk));
    w.rest();
    let at = back(&w);
    assert_eq!(at.len(), 1);
    assert_eq!(w.rows(talk)[at[0].1], Is::Words { text: "Line 330", live: false });
    // The same from another tab: out of sight nobody draws it, so nobody but the desk knows the place (decided 81).
    for _ in 0..2 {
        w.app.shows.clear();
        w.app.desk.go(View::Thing(other));
        w.rest();
        w.app.desk.go(View::Thing(talk));
        w.rest();
        let at = back(&w);
        assert_eq!((at.len(), at[0].0), (1, talk));
        assert_eq!(w.rows(talk)[at[0].1], Is::Words { text: "Line 330", live: false });
    }
    // Where it stands in front there is nowhere to go.
    w.app.shows.clear();
    w.app.desk.go(View::Thing(talk));
    w.rest();
    assert_eq!(back(&w), []);
    // At its end there is no place to go back to.
    w.app.desk.reads_above(talk, false);
    w.act();
    w.app.desk.run(Command::Close);
    w.rest();
    w.app.desk.go(View::Thing(talk));
    w.rest();
    assert_eq!(back(&w), []);
}

/// A long talk that nobody looks at lets go of its beginning after a minute, but not of the line that one read there (130). After
/// a new start nothing of it is here, and the place where one read comes back all the same.
#[test]
fn a_long_talk_that_let_go_of_its_beginning_is_there_again_where_one_read() {
    const READ: Is = Is::Words { text: "Line 30", live: false };
    for there in [true, false] {
        let mut w = World::new(1);
        let [other, talk] = ["Other", "Long"].map(|name| w.thread(0, name));
        for turn in 0..120 {
            let says = Body::Words { text: format!("Line {turn}"), done: true };
            for body in [says, Body::Ended(Ended::default())] {
                w.all[0].add(talk, body);
            }
        }
        w.rest();
        w.app.desk.go(View::Thing(talk));
        w.rest();
        reads(&mut w, talk, 0);
        reads(&mut w, talk, 30);
        let first = Is::Words { text: "Line 0", live: false };
        assert!(w.rows(talk).contains(&first));
        w.app.desk.go(View::Thing(other));
        w.rest();
        if there {
            later(&mut w, MINUTE + 30 * SECOND);
        } else {
            w.app.close_and_open(&mut w.all);
            w.rest();
        }
        assert!(!w.rows(talk).contains(&first), "it let go of its beginning");
        assert_eq!(w.rows(talk).contains(&READ), there);
        w.app.shows.clear();
        w.app.desk.go(View::Thing(talk));
        w.rest();
        let at = back(&w);
        assert_eq!(at.len(), 1, "{there}");
        assert_eq!(w.rows(talk)[at[0].1], READ, "{there}");
    }
}

/// The way back to where one read can take a while: each older page is asked for by itself. Who scrolls or sends something in
/// the meantime is not thrown up there when it comes.
#[test]
fn who_does_something_on_the_way_back_to_where_they_read_stays_where_they_are() {
    for does in ["nothing", "scrolls", "sends"] {
        let mut w = World::new(1);
        let [other, talk] = ["Other", "Long"].map(|name| w.thread(0, name));
        for turn in 0..120 {
            let says = Body::Words { text: format!("Line {turn}"), done: true };
            for body in [says, Body::Ended(Ended::default())] {
                w.all[0].add(talk, body);
            }
        }
        w.rest();
        w.app.desk.go(View::Thing(talk));
        w.rest();
        reads(&mut w, talk, 30);
        w.app.desk.go(View::Thing(other));
        w.rest();
        // A minute alone does not let go of where one read.
        w.app.close_and_open(&mut w.all);
        w.rest();
        w.app.shows.clear();
        w.app.desk.go(View::Thing(talk));
        w.act();
        assert!(back(&w).is_empty() && !w.rows(talk).contains(&Is::Words { text: "Line 30", live: false }));
        match does {
            "scrolls" => w.app.desk.reads_above(talk, true),
            "sends" => {
                w.app.desk.typed(talk, "And the plums?");
                w.app.desk.send(talk, None);
            }
            _ => {}
        }
        w.rest();
        assert_eq!(back(&w).len(), usize::from(does == "nothing"), "{does}: {:?}", back(&w));
    }
}

/// Of two that stand side by side each is where one read it, also the one that the keys are not at.
#[test]
fn two_side_by_side_are_both_where_one_read_them() {
    let mut w = World::new(1);
    let other = w.thread(0, "Other");
    let (one, _) = w.long_talk(300);
    reads(&mut w, one, 230);
    let (two, _) = w.long_talk(300);
    reads(&mut w, two, 260);
    let pane = w.app.desk.tab().unwrap().pane_of(View::Thing(two)).unwrap();
    w.app.desk.put_down(Hold::Thing(one), Onto::Pane(pane, Side::Left));
    w.rest();
    assert_eq!(w.app.desk.tab().unwrap().views().len(), 2);
    w.app.shows.clear();
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.desk.go(View::Thing(two));
    w.rest();
    let at = back(&w);
    let read = |of: ThingId, line: &str| {
        at.iter().any(|(thing, row)| *thing == of && w.rows(of)[*row] == Is::Words { text: line, live: false })
    };
    assert!(at.len() == 2 && read(one, "Line 230") && read(two, "Line 260"), "{at:?}");
}

/// The last words of a talk can be taken back, and then nobody looks for them in all of it.
#[test]
fn a_place_that_is_gone_is_not_looked_for_in_the_whole_talk() {
    let mut w = World::new(1);
    let (talk, _) = w.long_talk(1_250);
    reads(&mut w, talk, 1_200);
    w.app.desk.run(Command::Close);
    w.rest();
    w.all[0].file.items.get_mut(&talk).unwrap().truncate(1_190);
    // Of the newest turn the window asks for all by itself, so that one is short.
    w.all[0].add(talk, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    w.all[0].add(talk, Body::Words { text: "Last".into(), done: true });
    w.app.close_and_open(&mut w.all);
    w.app.ups.clear();
    w.app.desk.go(View::Thing(talk));
    w.rest();
    let asked = |up: &Up| if let Up::Get { get: Get::Older { count, .. }, .. } = up { *count } else { 0 };
    let asked: u32 = w.app.ups.iter().map(asked).sum();
    assert!(asked <= 200, "asked for {asked} items");
    assert_eq!(back(&w), []);
}

/// Pages in the bar that belong to no session, the first one longest unused, and a session in front.
fn bar(names: &[&str]) -> (World, Vec<ThingId>, ThingId) {
    let (mut w, [till, shop, stock]) = three();
    for it in [till, shop] {
        w.app.desk.go(View::Thing(it));
        w.app.desk.run(Command::Close);
    }
    let all = names
        .iter()
        .map(|name| {
            let new = w.app.desk.new_tab(Strip::Browser);
            let site = Kind::Page { url: format!("https://{name}.example"), profile: Profile::Mine };
            w.app.desk.start(new, site, name);
            w.rest();
            let View::Thing(it) = w.app.desk.front() else { panic!("{:?}", w.app.desk.front()) };
            it
        })
        .collect();
    w.app.desk.go(View::Thing(stock));
    w.rest();
    (w, all, stock)
}

/// A night, and then somebody sits there again and uses the session in front.
fn night(w: &mut World) {
    later(w, 13 * 60 * MINUTE);
    here(w, 12);
    later(w, 10 * SECOND);
}

fn open(w: &World, all: &[ThingId]) -> Vec<bool> {
    all.iter().map(|it| w.app.desk.has_tab(View::Thing(*it))).collect()
}

#[test]
fn pages_of_the_bar_that_nobody_used_go_and_one_press_brings_them_back() {
    let (mut w, all, stock) = bar(&["news", "maps"]);
    here(&mut w, 12);
    assert_eq!(open(&w, &all), [true, true]);
    night(&mut w);
    assert_eq!((open(&w, &all), w.app.desk.front()), (vec![false, false], View::Thing(stock)));
    assert_eq!(line(&w).unwrap(), "Closed 2 tabs");
    assert!(all.iter().all(|it| !w.app.desk.thing(*it).unwrap().settled));
    // Also after the window was closed.
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(line(&w).unwrap(), "Closed 2 tabs");
    w.app.desk.bring_back_tidied();
    w.rest();
    assert_eq!((open(&w, &all), line(&w)), (vec![true, true], None));
    here(&mut w, 20);
    assert_eq!(open(&w, &all), [true, true], "they are as new");
}

#[test]
fn no_page_of_the_bar_goes_that_is_awake_pinned_or_was_used() {
    let (mut w, all, stock) = bar(&["awake", "pinned", "used", "old"]);
    let [awake, pinned, used, _] = all[..] else { panic!() };
    w.app.desk.pages_awake([awake].into());
    w.all[0].change(pinned, |it| it.pinned = true);
    w.rest();
    later(&mut w, 13 * 60 * MINUTE);
    w.app.desk.go(View::Thing(used));
    w.rest();
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 12);
    later(&mut w, 10 * SECOND);
    assert_eq!(open(&w, &all), [true, true, true, false]);
    assert_eq!(line(&w).unwrap(), "Closed 1 tab");
    // Now it sleeps, and nothing is in it.
    w.app.desk.pages_awake([].into());
    here(&mut w, 1);
    later(&mut w, 10 * SECOND);
    assert_eq!(open(&w, &all), [false, true, true, false]);
}

#[test]
fn with_never_no_page_of_the_bar_goes_and_none_wakes_the_window_before_its_time() {
    let (mut w, all, _) = bar(&["news"]);
    here(&mut w, 1);
    assert_eq!(w.app.desk.due(), None, "a look each minute for twelve hours");
    w.app.desk.never_tidy();
    w.rest();
    night(&mut w);
    assert_eq!((open(&w, &all), line(&w)), (vec![true], None));
}

#[test]
fn the_first_line_says_so_too_when_only_pages_went() {
    let mut w = World::new(1);
    w.all[0].make_nova();
    w.rest();
    let new = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(new, Kind::Page { url: "https://news.example".into(), profile: Profile::Mine }, "News");
    w.rest();
    w.thread(0, "Stock");
    here(&mut w, 1);
    night(&mut w);
    let it = w.app.desk.went_away().unwrap();
    let says = "Nova closed 1 tab that you had not used for 12 hours. Nothing is deleted.";
    assert_eq!((it.says.as_str(), it.never), (says, true));
}

#[test]
fn no_tab_of_the_bar_goes_that_is_in_front_that_an_agent_has_or_that_holds_words() {
    let (mut w, all, stock) = bar(&["front", "alone"]);
    let [front, alone] = all[..] else { panic!() };
    w.all[0].change(stock, |it| it.mark = Mark::Asks);
    // It stands for itself, and an agent is at it.
    w.all[0].change(alone, |it| (it.from, it.with) = (Some(stock), Some(alone)));
    let [empty, words] = ["", "Call the shop"].map(|text| {
        w.app.desk.new_tab(Strip::Agent);
        let view = w.app.desk.front();
        w.app.desk.typed(view.thing().unwrap(), text);
        w.rest();
        view
    });
    w.app.desk.go(View::Thing(front));
    w.rest();
    night(&mut w);
    assert_eq!(open(&w, &all), [true, true]);
    assert!(w.app.desk.has_tab(words) && !w.app.desk.has_tab(empty));
}

#[test]
fn nothing_of_the_bar_goes_before_the_choice_of_the_person_is_known() {
    let mut w = World::new(1);
    let stock = w.thread(0, "Stock");
    let new = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(new, Kind::Page { url: "https://news.example".into(), profile: Profile::Mine }, "News");
    w.rest();
    let page = w.app.desk.front();
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 1);
    night(&mut w);
    assert!(w.app.desk.has_tab(page));
}

#[test]
fn a_page_of_the_bar_that_is_open_again_is_no_longer_among_those_that_went() {
    let (mut w, all, stock) = bar(&["news", "maps", "mail"]);
    night(&mut w);
    assert_eq!(line(&w).unwrap(), "Closed 3 tabs");
    w.app.desk.go(View::Thing(all[0]));
    w.rest();
    assert_eq!(line(&w).unwrap(), "Closed 2 tabs");
    w.app.desk.run(Command::Close);
    w.rest();
    assert_eq!(line(&w).unwrap(), "Closed 2 tabs", "the person closed that one");
    // Also beside a session.
    w.app.desk.go(View::Thing(stock));
    let pane = w.app.desk.tab().unwrap().panes()[0].id;
    w.app.desk.put_down(Hold::Thing(all[1]), Onto::Pane(pane, Side::Right));
    w.rest();
    assert_eq!(line(&w).unwrap(), "Closed 1 tab");
    w.app.desk.shut_tool(View::Thing(all[1]));
    w.rest();
    assert_eq!(line(&w).unwrap(), "Closed 1 tab");
    // Or it was pulled out of the list onto the bar.
    w.app.desk.put_down(Hold::Thing(all[2]), Onto::Strip(None));
    w.rest();
    assert_eq!((open(&w, &all), line(&w)), (vec![false, false, true], None));
    w.app.desk.run(Command::Close);
    w.rest();
    assert_eq!((open(&w, &all), line(&w)), (vec![false, false, false], None));
}

/// The session stays as it is in the list. Only its tab goes, and what stands beside it comes back with it.
#[test]
fn the_tab_of_a_session_that_nobody_used_closes_and_the_session_does_not_settle() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(till));
    w.app.desk.page_beside(till, Kind::Page { url: "https://news.example".into(), profile: Profile::Mine }, "News");
    w.rest();
    let stood = w.app.desk.tab().unwrap().views();
    w.app.desk.go(View::Thing(stock));
    w.rest();
    night(&mut w);
    assert_eq!(open(&w, &[till, shop, stock]), [false, false, true]);
    assert_eq!(line(&w).unwrap(), "Closed 2 tabs");
    assert!([till, shop].iter().all(|it| !w.app.desk.thing(*it).unwrap().settled));
    w.app.desk.bring_back_tidied();
    w.rest();
    assert_eq!((open(&w, &[till, shop]), line(&w)), (vec![true, true], None));
    w.app.desk.go(View::Thing(till));
    assert_eq!(w.app.desk.tab().unwrap().views(), stood);
}

/// One line for each thing that keeps the tab of a session.
#[test]
fn the_tab_of_a_session_stays_that_works_asks_waits_or_is_not_read() {
    type Does = fn(&mut World, ThingId);
    let keeps: [(&str, Does); 11] = [
        ("a server runs for it", |w, it| {
            let (id, folder) = (JobId::new(), String::new());
            let (kind, words, state) = (JobKind::Server, "npm run dev".into(), JobState::Runs);
            let (call, terminal, ports) = (None, None, vec![]);
            let job = nova_model::Job {
                id,
                thing: it,
                kind,
                words,
                folder,
                call,
                terminal,
                ports,
                since: 1,
                state,
                settled: false,
                idle: None,
            };
            w.app.desk.hear(&road(0), Down::Jobs(vec![job]));
        }),
        ("it works", |w, it| w.all[0].change(it, |it| it.mark = Mark::Working { work: Work::Think })),
        ("it asks", |w, it| w.all[0].change(it, |it| it.mark = Mark::Asks)),
        ("it is not read", |w, it| w.all[0].change(it, |it| it.mark = Mark::Fresh)),
        ("a command runs on", |w, it| w.all[0].change(it, |it| it.commands = vec!["Bash".into()])),
        ("it tries again later", |w, it| w.all[0].change(it, |it| it.again = Some(1))),
        ("it is pinned", |w, it| w.all[0].change(it, |it| it.pinned = true)),
        ("one that helps works", |w, it| {
            let helper = w.thread(0, "Helper");
            w.all[0].change(helper, |new| {
                (new.from, new.mark) = (Some(it), Mark::Working { work: Work::Think });
            });
        }),
        ("one that helps asks", |w, it| {
            let helper = w.thread(0, "Helper");
            w.all[0].change(helper, |new| (new.from, new.mark) = (Some(it), Mark::Asks));
        }),
        ("words were not sent", |w, it| w.app.desk.typed(it, "And the prices?")),
        ("a terminal stands beside it", |w, it| {
            w.app.desk.go(View::Thing(it));
            w.app.desk.start_beside(it, Kind::Terminal { shell: None }, "Terminal");
        }),
    ];
    for (why, does) in keeps {
        let (mut w, [till, shop, stock]) = three();
        does(&mut w, till);
        w.rest();
        w.app.desk.go(View::Thing(stock));
        w.rest();
        night(&mut w);
        assert_eq!(open(&w, &[till, shop]), [true, false], "{why}");
    }
}

/// Something new came in there an hour ago, and it was read elsewhere.
#[test]
fn what_came_into_a_session_counts_as_used() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(stock));
    later(&mut w, 12 * 60 * MINUTE);
    let now = w.app.now;
    w.all[0].change(till, |it| it.touched = now);
    w.rest();
    later(&mut w, 60 * MINUTE);
    here(&mut w, 12);
    later(&mut w, 10 * SECOND);
    assert_eq!(open(&w, &[till, shop]), [true, false]);
}

/// Whoever brings a session back wants it. Its tab would else go again after three seconds, and the session with it.
#[test]
fn a_session_that_is_brought_back_counts_as_used_however_that_was_done() {
    type Does = fn(&mut World, ThingId);
    let ways: [(&str, Does); 4] = [
        ("the line", |w, _| w.app.desk.bring_back_tidied()),
        ("all of today", |w, _| w.app.desk.bring_back_today()),
        ("its row", |w, it| w.app.desk.settle(it, false)),
        ("another window", |w, it| {
            w.all[0]
                .change(it, |it| (it.settled, it.settled_at, it.tidied, it.by_itself) = (false, None, false, false));
        }),
    ];
    for (way, does) in ways {
        let (mut w, [till, _, stock]) = three();
        w.app.desk.go(View::Thing(stock));
        w.rest();
        later(&mut w, 13 * 60 * MINUTE);
        goes(&mut w, till);
        here(&mut w, 12);
        later(&mut w, 10 * SECOND);
        assert!(!w.app.desk.has_tab(View::Thing(till)), "{way}");
        let since = w.app.ups.len();
        does(&mut w, till);
        w.rest();
        assert_eq!(ago(&w, since, till), Some(0), "{way}: its computer hears it at once");
        here(&mut w, 5);
        later(&mut w, 10 * SECOND);
        assert!(w.app.desk.has_tab(View::Thing(till)), "{way}");
    }
}

/// What the person closed comes first, and what Nova closed after it.
#[test]
fn the_key_opens_what_the_person_closed_last_and_not_what_went_by_itself() {
    let (mut w, all, stock) = bar(&["news", "maps", "mail"]);
    let tab = |w: &World, it| w.app.desk.tabs().iter().find(|tab| tab.main == View::Thing(it)).unwrap().id;
    let hand = tab(&w, all[1]);
    w.app.desk.close_tab(hand);
    w.app.desk.go(View::Thing(stock));
    w.rest();
    night(&mut w);
    assert_eq!(open(&w, &all), [false; 3]);
    w.app.desk.run(Command::Reopen);
    w.rest();
    assert_eq!(open(&w, &all), [false, true, false]);
    // Also once the person has heard of them.
    w.app.desk.heard_of_tidied();
    w.app.desk.close_tab(hand);
    w.rest();
    // The two sessions that were closed by hand before stand between.
    let own = [false, true, false];
    for stands in [own, own, own, [false, true, true], [true; 3]] {
        w.app.desk.run(Command::Reopen);
        w.rest();
        assert_eq!(open(&w, &all), stands);
    }
}

/// Fifty that the person closed are kept, however many went by themselves, and all of these come back.
#[test]
fn many_that_went_by_themselves_push_out_nothing_and_all_come_back() {
    let names: Vec<_> = (0..71).map(|n| format!("page{n}")).collect();
    let (mut w, all, stock) = bar(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let hand = w.app.desk.tabs().iter().find(|tab| tab.main == View::Thing(all[0])).unwrap().id;
    w.app.desk.close_tab(hand);
    w.app.desk.go(View::Thing(stock));
    w.rest();
    night(&mut w);
    assert_eq!(line(&w).unwrap(), "Closed 70 tabs");
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(w.app.desk.closed_tabs().iter().any(|it| it.main == View::Thing(all[0])));
    w.app.desk.bring_back_tidied();
    w.rest();
    assert_eq!(open(&w, &all).iter().filter(|it| **it).count(), 70);
    w.app.desk.run(Command::Reopen);
    w.rest();
    assert_eq!(open(&w, &all[..1]), [true]);
}

/// The engine from before the update runs on beside the new window while agents work, and knows no such choice.
#[test]
fn never_holds_beside_an_engine_that_does_not_know_it_and_reaches_the_next_one() {
    let (mut w, all, _) = bar(&["news"]);
    w.all[0].old = true;
    w.app.desk.never_tidy();
    w.rest();
    assert_eq!((w.app.desk.closes_tabs_after(), w.app.desk.settles_after()), (0, 0));
    for row in ["tidy-tabs", "tidy-sessions"] {
        let it = w.app.desk.setting(row).unwrap();
        assert_eq!((&*it.now, &*it.about), ("0", "PC 0 needs a newer Nova for it"), "{row}");
    }
    w.app.close_and_open(&mut w.all);
    w.rest();
    here(&mut w, 1);
    night(&mut w);
    assert_eq!((open(&w, &all), w.app.desk.closes_tabs_after()), (vec![true], 0));
    w.away(0);
    w.all[0].old = false;
    w.rest();
    let kept = w.app.desk.nova().and_then(|it| w.app.desk.thing(it)?.tidy).unwrap();
    assert_eq!((kept.hours, kept.tabs()), (0, 0));
    assert_eq!(w.app.desk.setting("tidy-tabs").unwrap().about, "");
}

/// Name, whether it went by itself, and how long ago.
fn closed(w: &World) -> Vec<(String, bool, Option<Ms>)> {
    let all = w.app.desk.closed_tabs();
    all.iter().map(|it| (it.name.to_owned(), it.by_itself, it.at.map(|at| w.app.now - at))).collect()
}

#[test]
fn what_was_closed_stands_in_one_list_and_opens_where_it_stood() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(till));
    w.app.desk.start_beside(till, Kind::Terminal { shell: None }, "Terminal");
    w.app.desk.typed(shop, "Not sent yet");
    w.rest();
    let (shape, front) = (w.app.desk.tab().unwrap().clone(), w.app.desk.front());
    let tab = |w: &World, name: &str| w.app.desk.tabs().iter().find(|it| it.look.name == name).unwrap().id;
    let all = [tab(&w, "Till"), tab(&w, "Shop")];
    w.app.desk.go(View::Thing(stock));
    assert_eq!(closed(&w), []);
    w.app.desk.close_tab(all[0]);
    later(&mut w, MINUTE);
    w.app.desk.close_tab(all[1]);
    w.act();
    assert_eq!(closed(&w), [("Shop".into(), false, Some(0)), ("Till".into(), false, Some(MINUTE))]);
    // Also in the window that opens tomorrow, and in whichever order.
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.desk.open_closed(all[0]);
    w.rest();
    assert_eq!((agents(&w), w.app.desk.front()), (vec!["Till".into(), "Stock".into()], front));
    assert_eq!(w.app.desk.tab().unwrap().views(), shape.views());
    w.app.desk.open_closed(all[1]);
    w.rest();
    assert_eq!(agents(&w), ["Till", "Shop", "Stock"]);
    assert_eq!((w.app.desk.front(), &*w.app.desk.paper(shop).text), (View::Thing(shop), "Not sent yet"));
    assert_eq!(closed(&w), []);
    // It is open in another way by now, or gone for good.
    w.app.desk.close_tab(all[1]);
    w.app.desk.go(View::Thing(shop));
    assert_eq!(closed(&w), []);
    // One that is not there any more does nothing.
    w.app.desk.open_closed(all[1]);
    w.rest();
    assert_eq!(w.app.desk.front(), View::Thing(shop));
}

#[test]
fn what_closed_by_itself_says_so_for_as_long_as_it_is_closed() {
    let (mut w, all, _) = bar(&["Prices", "News"]);
    night(&mut w);
    // Two sessions were closed by hand before.
    let went = |w: &World| closed(w).into_iter().map(|it| (it.0, it.1)).take(2).collect::<Vec<_>>();
    let both = vec![("News".to_owned(), true), ("Prices".to_owned(), true)];
    assert_eq!(went(&w), both);
    w.app.desk.heard_of_tidied();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((line(&w), went(&w)), (None, both));
    let id = w.app.desk.closed_tabs()[1].id.unwrap();
    w.app.desk.open_closed(id);
    w.rest();
    assert_eq!((open(&w, &all), went(&w)), (vec![true, false], vec![("News".into(), true), ("Shop".into(), false)]));
    // Closed by hand it is one as every other.
    w.app.desk.close_tab(id);
    w.act();
    assert_eq!(went(&w), [("Prices".into(), false), ("News".into(), true)]);
}

#[test]
fn what_settled_by_itself_today_comes_back_with_one_press() {
    let (mut w, [till, shop, stock]) = three();
    goes(&mut w, till);
    later(&mut w, 10 * SECOND);
    w.app.desk.heard_of_tidied();
    w.rest();
    let at = w.app.desk.settled_by_itself(till);
    assert!(at.is_some() && !w.app.desk.thing(till).unwrap().tidied, "it still says so");
    assert_eq!(w.app.desk.settled_today(), [till]);
    // The next day another one goes, and one is settled by hand.
    later(&mut w, 24 * 60 * MINUTE);
    here(&mut w, 11);
    goes(&mut w, shop);
    w.app.desk.settle(stock, true);
    later(&mut w, 10 * SECOND);
    assert_eq!((w.app.desk.settled_today(), w.app.desk.settled_by_itself(stock)), (vec![shop], None));
    w.app.desk.bring_back_today();
    w.rest();
    let settled = |id| w.app.desk.thing(id).unwrap().settled;
    assert_eq!([till, shop, stock].map(settled), [true, false, true]);
    assert_eq!((w.app.desk.settled_by_itself(till), w.app.desk.settled_by_itself(shop)), (at, None));
}

#[test]
fn the_word_says_on_which_day_it_went() {
    const HOUR: Ms = 60 * MINUTE;
    // 31 December 2026, at ten in the evening here and at nine by the clock of the world.
    let now = (20_818 * 24 + 21) * HOUR;
    let says = |hours: Ms| words::by_itself(now - hours * HOUR, now, HOUR);
    let all = [0, 22, 23, 46, 47, 6 * 24, 7 * 24].map(says);
    let days = ["today", "today", "yesterday", "yesterday", "Tuesday", "Friday", "24 December"];
    assert_eq!(all, days.map(|it| format!("by itself, {it}")));
}

#[test]
fn the_search_finds_what_is_closed_or_settled_as_all_others_and_opens_it() {
    let (mut w, [till, shop, stock]) = three();
    for (id, name) in [(till, "Milk for the till"), (shop, "Milk for the shop"), (stock, "Milk in stock")] {
        w.all[0].change(id, |it| it.name = name.into());
        later(&mut w, SECOND);
    }
    let tab = w.app.desk.tabs().iter().find(|it| it.look.name == "Milk for the shop").unwrap().id;
    w.app.desk.close_tab(tab);
    w.app.desk.settle(stock, true);
    w.rest();
    w.app.desk.find("milk");
    w.rest();
    let hits: Vec<_> = w.app.desk.hits().map(|it| it.thing).collect();
    let mut all: Vec<_> = [till, shop, stock].map(|id| w.app.desk.thing(id).unwrap()).to_vec();
    all.sort_by_key(|it| (std::cmp::Reverse(it.touched), it.id));
    assert_eq!(hits, all.iter().map(|it| it.id).collect::<Vec<_>>(), "the newest first, whatever is settled or closed");
    w.app.desk.go_to(shop, None);
    w.rest();
    assert_eq!(w.app.desk.front(), View::Thing(shop));
    assert!(!w.app.desk.closed_tabs().iter().any(|it| it.main == View::Thing(shop)));
}

#[test]
fn a_link_leads_there_when_its_tab_is_closed_or_its_session_settled() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(till));
    let page = Kind::Page { url: "https://shop.example/till".into(), profile: Profile::Mine };
    let page = w.app.desk.start_beside(till, page, "The page");
    w.rest();
    w.app.desk.go(View::Thing(stock));
    let tab = w.app.desk.tabs().iter().find(|it| it.look.name == "Shop").unwrap().id;
    w.app.desk.close_tab(tab);
    w.app.desk.shut_tool(View::Thing(page));
    w.app.desk.settle(till, true);
    w.rest();
    let end = |id: ThingId| tools::short(id.0);
    // As an agent writes it, and as it is copied out of a menu.
    for link in [format!("nova:{}", end(till)), format!("nova://{}", end(till)), format!("nova://{}/", end(till))] {
        w.app.desk.go(View::Thing(stock));
        assert!(w.app.desk.follow(stock, &link));
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(till), "{link}");
        assert!(w.app.desk.over() == Over::Nothing && w.app.notes.is_empty(), "at once and without a question");
    }
    for to in [page, shop] {
        w.app.desk.go(View::Thing(stock));
        assert!(w.app.desk.follow(stock, &format!("nova:{}", end(to))));
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(to));
    }
    // Only looked at it stays settled. With a word in it, it is back in the list.
    assert!(w.app.desk.thing(till).unwrap().settled);
    w.app.desk.go(View::Thing(till));
    w.app.desk.typed(till, "Go on");
    w.app.desk.send(till, None);
    w.rest();
    assert!(!w.app.desk.thing(till).unwrap().settled);
}

/// Whoever closes a tab is done with the tab. Only a session is ever settled.
#[test]
fn no_tab_that_is_closed_stands_among_what_is_settled() {
    let (mut w, all, stock) = bar(&["news"]);
    w.app.desk.go(View::Thing(stock));
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.start(new, Kind::Terminal { shell: None }, "Terminal");
    w.rest();
    let tabs: Vec<_> = w.app.desk.tabs().iter().map(|it| it.id).collect();
    for tab in tabs {
        w.app.desk.close_tab(tab);
        w.rest();
    }
    // Also one that was put away, as "Close" beside a session does it.
    w.app.desk.settle(all[0], true);
    w.rest();
    assert_eq!((w.app.desk.put_by(), w.app.desk.many_put_by()), (vec![], 0));
    assert!(w.app.desk.closed_tabs().iter().any(|it| it.main == View::Thing(all[0])), "the arrow has it");
    w.app.desk.settle(stock, true);
    w.rest();
    assert_eq!(w.app.desk.put_by(), [stock]);
    // The terminal runs on, and is found however many were closed since.
    let shell = w.all[0].things().into_iter().find(|it| matches!(it.kind, Kind::Terminal { .. })).unwrap().id;
    let has = |w: &World| w.app.desk.closed_tabs().iter().filter(|it| it.main == View::Thing(shell)).count();
    assert_eq!(has(&w), 1);
    for n in 0..60 {
        let new = w.app.desk.new_tab(Strip::Browser);
        w.app.desk.start(new, Kind::Page { url: format!("https://{n}.example"), profile: Profile::Mine }, "More");
        w.rest();
        w.app.desk.close_tab(w.app.desk.tab().unwrap().id);
    }
    assert_eq!(has(&w), 1);
    assert_eq!(w.app.desk.closed_tabs()[0].main, View::Thing(shell), "what runs is first");
}

#[test]
fn a_sweep_closes_what_nobody_needs_and_one_press_has_all_of_it_back() {
    let (mut w, all, stock) = bar(&["old", "awake", "pinned", "typed"]);
    let [old, awake, pinned, typed] = all[..] else { panic!() };
    for it in ["Till", "Shop"] {
        let id = w.all[0].things().into_iter().find(|one| one.name == it).unwrap().id;
        w.app.desk.go(View::Thing(id));
    }
    let id = |w: &World, name: &str| w.all[0].things().into_iter().find(|it| it.name == name).unwrap().id;
    let (till, shop) = (id(&w, "Till"), id(&w, "Shop"));
    w.all[0].change(shop, |it| it.mark = Mark::Working { work: Work::Think });
    w.all[0].change(pinned, |it| it.pinned = true);
    w.app.desk.typed(typed, "Not sent yet");
    w.app.desk.go(View::Thing(stock));
    w.rest();
    let needed = [awake].into();
    assert!(w.app.desk.can_sweep(&needed).len() == 1, "Till rests, and the pages were in hand just now");
    here(&mut w, 11);
    let order: Vec<_> = w.app.desk.tabs().iter().map(|it| it.id).collect();
    assert_eq!((w.app.desk.can_sweep(&needed).len(), w.app.desk.many_swept()), (2, 0));
    assert_eq!(w.app.desk.sweep(&needed), 2);
    w.rest();
    assert_eq!(open(&w, &[old, till]), [false, false]);
    assert_eq!(open(&w, &[awake, pinned, typed, shop, stock]), [true; 5]);
    assert_eq!((w.app.desk.front(), line(&w)), (View::Thing(stock), None), "it is no news: the person did it");
    assert!(w.app.desk.put_by().is_empty() && w.app.desk.closed_tabs().iter().all(|it| !it.by_itself));
    // It can be had back also after the next start.
    assert_eq!(w.app.desk.many_swept(), 2);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.many_swept(), 2);
    w.app.desk.undo_sweep();
    w.rest();
    assert_eq!(w.app.desk.many_swept(), 0);
    assert_eq!(w.app.desk.tabs().iter().map(|it| it.id).collect::<Vec<_>>(), order);
    assert_eq!(w.app.desk.front(), View::Thing(stock));
    // A second press on it does nothing.
    w.app.desk.undo_sweep();
    w.rest();
    assert_eq!(w.app.desk.tabs().len(), order.len());
}

/// More than the fifty that are kept of those that a person closed.
#[test]
fn a_sweep_of_many_comes_back_as_a_whole() {
    let names: Vec<_> = (0..70).map(|n| format!("page{n}")).collect();
    let (mut w, all, _) = bar(&names.iter().map(String::as_str).collect::<Vec<_>>());
    here(&mut w, 11);
    assert_eq!(w.app.desk.sweep(&Default::default()), 70);
    w.rest();
    assert_eq!(open(&w, &all).iter().filter(|it| **it).count(), 0);
    w.app.desk.undo_sweep();
    w.rest();
    assert_eq!(open(&w, &all), [true; 70]);
}

/// What an agent has in hand is no tab that nobody needs, also while it rests: it goes on there with the next message.
#[test]
fn a_sweep_leaves_what_is_lent_to_an_agent() {
    let (mut w, all, _) = bar(&["old", "opened"]);
    let id = |w: &World, name: &str| w.all[0].things().into_iter().find(|it| it.name == name).unwrap().id;
    let (till, shop) = (id(&w, "Till"), id(&w, "Shop"));
    for it in [till, shop] {
        let front = w.app.desk.front();
        w.app.desk.go(View::Thing(it));
        w.app.desk.go(front);
    }
    w.all[0].change(all[1], |it| it.from = Some(shop));
    w.rest();
    here(&mut w, 11);
    w.app.desk.lent = vec![Lent {
        id: LentId::new(),
        to: till,
        name: "Prices".into(),
        program: "Numbers".into(),
        tab: false,
        whole: false,
        needs: None,
    }];
    w.app.desk.sweep(&Default::default());
    w.rest();
    assert_eq!(open(&w, &[till, shop, all[0], all[1]]), [true, false, false, true]);
    // Whose session is over has no use for it.
    w.app.desk.settle(shop, true);
    w.rest();
    w.app.desk.sweep(&Default::default());
    w.rest();
    assert_eq!(open(&w, &all), [false, false]);
}

/// Two that stood side by side do so again.
#[test]
fn a_view_that_was_split_comes_back_from_a_sweep_as_it_was() {
    let (mut w, [till, shop, stock]) = three();
    w.app.desk.go(View::Thing(till));
    let pane = w.app.desk.tab().unwrap().at;
    w.app.desk.put_down(Hold::Thing(shop), Onto::Pane(pane, Side::Right));
    w.rest();
    let shape = w.app.desk.tab().unwrap().clone();
    let front = w.app.desk.front();
    w.app.desk.go(View::Thing(stock));
    here(&mut w, 11);
    assert_eq!(w.app.desk.sweep(&Default::default()), 1);
    w.rest();
    w.app.desk.undo_sweep();
    w.rest();
    assert_eq!(w.app.desk.front(), View::Thing(stock));
    w.app.desk.go(front);
    assert_eq!(*w.app.desk.tab().unwrap(), shape);
}

/// A page that the agent of this session opens to work in.
fn works_in(w: &mut World, talk: ThingId, name: &str) -> ThingId {
    let (id, space, now) = (ThingId(w.all[0].id()), w.app.desk.thing(talk).unwrap().workspace, w.app.now);
    let site = Kind::Page { url: format!("https://{name}.example"), profile: Profile::Agents };
    let new = Thing::new(id, space, site, name.into(), now);
    w.all[0].put(Thing { from: Some(talk), behind: true, ..new });
    w.rest();
    id
}

fn is(w: &mut World, talk: ThingId, mark: Mark) {
    let now = w.app.now;
    w.all[0].change(talk, |it| (it.mark, it.touched) = (mark, now));
    w.rest();
}

const WORKS: Mark = Mark::Working { work: Work::Run };

/// Till works, is in front, and the person watches its first page. The second one came beside it by itself.
fn watched() -> (World, [ThingId; 3], [ThingId; 2]) {
    let (mut w, all) = three();
    let till = all[0];
    is(&mut w, till, WORKS);
    w.app.desk.go(View::Thing(till));
    let first = works_in(&mut w, till, "first");
    w.app.desk.watch(first);
    w.rest();
    let prices = works_in(&mut w, till, "prices");
    assert_eq!(open(&w, &[first, prices]), [true, true]);
    (w, all, [first, prices])
}

/// They did something, and then their hands rest for a moment.
fn a_moment(w: &mut World) {
    w.app.desk.somebody_is_here();
    w.act();
    later(w, 5 * SECOND);
}

#[test]
fn a_page_its_agent_worked_in_leaves_when_the_work_is_over_and_can_be_opened_again() {
    let (mut w, [till, _, stock], [first, prices]) = watched();
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)), "its agent is at work");
    is(&mut w, till, Mark::Asks);
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)), "it waits for the person, and goes on then");
    w.app.desk.somebody_is_here();
    w.act();
    is(&mut w, till, Mark::Fresh);
    later(&mut w, 2 * SECOND);
    assert!(w.app.desk.has_tab(View::Thing(prices)), "nothing goes under their hands");
    later(&mut w, 2 * SECOND);
    assert_eq!(open(&w, &[till, first, prices]), [true, true, false], "the first one they wanted to see");
    assert!(!w.app.desk.thing(prices).unwrap().settled && !w.app.desk.needs_page(prices));
    assert_eq!(line(&w), None, "nobody has to read that after each piece of work");
    assert_eq!(closed(&w)[0].0, "prices");
    assert!(closed(&w)[0].1, "it closed by itself");
    // It does not come with its session again, also not tomorrow.
    w.app.desk.go(View::Thing(stock));
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.desk.go(View::Thing(till));
    w.rest();
    assert!(!w.app.desk.has_tab(View::Thing(prices)));
    // The key has it back beside its session, and then it is the person's.
    w.app.desk.go(View::Thing(stock));
    w.app.desk.run(Command::Reopen);
    w.rest();
    assert_eq!(w.app.desk.front(), View::Thing(prices));
    assert!(w.app.desk.tab().unwrap().views().contains(&View::Thing(till)));
    w.app.desk.go(View::Thing(stock));
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
}

#[test]
fn with_never_no_page_of_an_agent_leaves_and_with_every_other_choice_it_does() {
    for (hours, stays) in [(0, true), (1, false), (12, false), (168, false)] {
        let (mut w, [till, ..], [_, prices]) = watched();
        w.app.desk.close_tabs_after(hours);
        is(&mut w, till, Mark::Fresh);
        a_moment(&mut w);
        assert_eq!(w.app.desk.has_tab(View::Thing(prices)), stays, "{hours}");
        let says = if stays { "" } else { "Pages your agents are done with close at once" };
        assert_eq!(w.app.desk.setting("tidy-tabs").unwrap().about, says);
    }
}

/// One line for each thing that makes it the person's, or in which something would be lost.
#[test]
fn a_page_of_an_agent_stays_when_the_person_had_it_or_something_is_in_it() {
    type Does = fn(&mut World, ThingId);
    let all: [(&str, Does); 8] = [
        ("chose its tab", |w, it| w.app.desk.choose_tool(View::Thing(it))),
        ("went to it", |w, it| w.app.desk.go(View::Thing(it))),
        ("pulled it into the row", |w, it| w.app.desk.put_down(Hold::Thing(it), Onto::Strip(None))),
        ("pinned it", |w, it| w.all[0].change(it, |t| t.pinned = true)),
        ("put it into a group", |w, it| w.all[0].change(it, |t| t.group = Some("Prices".into()))),
        ("asked for it", |w, it| w.all[0].change(it, |t| t.wanted = true)),
        ("it plays, or holds half a form", |w, it| w.app.desk.pages_awake([it].into())),
        ("nothing", |_, _| {}),
    ];
    for (did, does) in all {
        let (mut w, [till, _, stock], [_, prices]) = watched();
        does(&mut w, prices);
        w.rest();
        w.app.desk.go(View::Thing(stock));
        is(&mut w, till, Mark::Fresh);
        a_moment(&mut w);
        assert_eq!(w.app.desk.has_tab(View::Thing(prices)), did != "nothing", "{did}");
    }
}

#[test]
fn the_work_is_not_over_while_a_session_waits_for_something() {
    type Does = fn(&mut World, ThingId);
    let all: [(&str, Does); 5] = [
        ("a command runs on", |w, it| w.all[0].change(it, |it| it.commands = vec!["Bash".into()])),
        ("it tries again later", |w, it| w.all[0].change(it, |it| it.again = Some(1))),
        ("one that helps works", |w, it| {
            let helper = w.thread(0, "Helper");
            w.all[0].change(helper, |new| (new.from, new.mark) = (Some(it), WORKS));
        }),
        ("one that helps asks", |w, it| {
            let helper = w.thread(0, "Helper");
            w.all[0].change(helper, |new| (new.from, new.mark) = (Some(it), Mark::Asks));
        }),
        ("nothing", |_, _| {}),
    ];
    for (why, does) in all {
        let (mut w, [till, ..], [_, prices]) = watched();
        does(&mut w, till);
        is(&mut w, till, Mark::Seen);
        a_moment(&mut w);
        assert_eq!(w.app.desk.has_tab(View::Thing(prices)), why != "nothing", "{why}");
    }
}

#[test]
fn a_page_of_an_agent_that_stands_in_front_stays_until_the_person_goes_elsewhere() {
    let (mut w, [till, _, stock], [first, prices]) = watched();
    w.app.desk.settle(first, true);
    w.rest();
    assert!(w.app.desk.tab().unwrap().panes().iter().any(|it| it.view == View::Thing(prices)));
    is(&mut w, till, Mark::Fresh);
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
    // Also after a new start. That counts as coming back, with ten minutes in which all stands as it stood.
    w.app.close_and_open(&mut w.all);
    w.rest();
    here(&mut w, 12);
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
    w.app.desk.go(View::Thing(stock));
    a_moment(&mut w);
    assert!(!w.app.desk.has_tab(View::Thing(prices)));
}

/// An agent was done at night. Whoever comes back sees for ten minutes what stood there.
#[test]
fn what_was_done_while_nobody_was_here_waits_for_the_person() {
    let (mut w, [till, ..], [_, prices]) = watched();
    later(&mut w, 120 * MINUTE);
    is(&mut w, till, Mark::Fresh);
    later(&mut w, 60 * MINUTE);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
    here(&mut w, 9);
    later(&mut w, 10 * SECOND);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
    here(&mut w, 2);
    later(&mut w, 10 * SECOND);
    assert!(!w.app.desk.has_tab(View::Thing(prices)));
}

/// Its session had no tab when the page came, and brought it along when the person looked at it.
#[test]
fn a_page_that_came_beside_its_session_later_leaves_as_well() {
    let (mut w, [till, _, stock], _) = watched();
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.rest();
    let tea = works_in(&mut w, till, "tea");
    assert!(!w.app.desk.has_tab(View::Thing(tea)));
    w.app.desk.go(View::Thing(till));
    w.rest();
    assert!(w.app.desk.has_tab(View::Thing(tea)));
    is(&mut w, till, Mark::Fresh);
    w.app.desk.go(View::Thing(stock));
    a_moment(&mut w);
    assert!(!w.app.desk.has_tab(View::Thing(tea)));
}

/// A page of a server on the person's own computer.
fn serves(w: &mut World, talk: ThingId, name: &str, port: u16) -> ThingId {
    let id = works_in(w, talk, name);
    let url = format!("http://localhost:{port}/");
    w.all[0].change(id, |it| it.kind = Kind::Page { url, profile: Profile::Agents });
    w.rest();
    id
}

/// That is mostly what the work was for.
#[test]
fn the_last_page_of_an_own_server_stays_when_the_work_is_over() {
    let (mut w, [till, _, stock], [_, prices]) = watched();
    let [shop, desk] = [("shop", 3000), ("desk", 5173)].map(|(name, port)| serves(&mut w, till, name, port));
    let tea = works_in(&mut w, till, "tea");
    w.app.desk.go(View::Thing(stock));
    is(&mut w, till, Mark::Fresh);
    a_moment(&mut w);
    assert_eq!(open(&w, &[prices, shop, desk, tea]), [false, false, true, false]);
    // The next piece of work ends with the other one: its agent goes there once more.
    is(&mut w, till, WORKS);
    w.app.desk.hear(&road(0), Down::Again { page: shop });
    w.rest();
    assert_eq!(open(&w, &[shop, desk]), [true, true]);
    is(&mut w, till, Mark::Fresh);
    a_moment(&mut w);
    assert_eq!(open(&w, &[shop, desk]), [true, false]);
    // After twelve hours it goes with the tab of its session.
    w.app.desk.somebody_is_here();
    is(&mut w, till, Mark::Seen);
    night(&mut w);
    assert_eq!(open(&w, &[till, shop]), [false, false]);
}

/// The agent looked at it with sign-ins of its own, and a link in an answer is opened with those of the person.
#[test]
fn a_link_to_a_page_that_closed_when_the_work_was_over_opens_that_one_beside_its_session() {
    let (mut w, [till, _, stock], [first, prices]) = watched();
    is(&mut w, till, Mark::Fresh);
    a_moment(&mut w);
    assert!(!w.app.desk.has_tab(View::Thing(prices)));
    let all = w.all[0].things().len();
    let link = |url: &str| Kind::Page { url: url.into(), profile: Profile::Mine };
    w.app.desk.page_beside(till, link("https://prices.example/"), "prices");
    w.rest();
    assert_eq!((w.app.desk.front(), w.all[0].things().len()), (View::Thing(prices), all));
    assert!(w.app.desk.tab().unwrap().views().contains(&View::Thing(till)));
    // It is the person's now.
    w.app.desk.go(View::Thing(stock));
    a_moment(&mut w);
    assert!(w.app.desk.has_tab(View::Thing(prices)));
    // One that stands there with the sign-ins of the agent is another one, as ever, and so is another address.
    for url in ["https://first.example/", "https://prices.example/tea"] {
        w.app.desk.page_beside(till, link(url), "new");
        w.rest();
        assert!(![first, prices].map(View::Thing).contains(&w.app.desk.front()), "{url}");
    }
    assert_eq!(w.all[0].things().len(), all + 2);
}

/// Read by who did not build it: what a person does while an agent is done with its pages.
mod read {
    use super::*;

    /// Till is done, and the person is in another session with still hands.
    fn done(w: &mut World, till: ThingId, stock: ThingId) {
        w.app.desk.go(View::Thing(stock));
        is(w, till, Mark::Fresh);
        a_moment(w);
    }

    /// Of two agents one opened a page and the other one works in it. That it is done says nothing about the other.
    #[test]
    fn a_page_in_which_another_agent_works_stays() {
        let (mut w, [till, shop, stock], [_, prices]) = watched();
        is(&mut w, shop, WORKS);
        w.all[0].change(prices, |it| it.with = Some(shop));
        w.rest();
        done(&mut w, till, stock);
        assert!(w.app.desk.has_tab(View::Thing(prices)));
    }

    #[test]
    fn of_two_agents_only_the_pages_of_the_one_that_is_done_leave() {
        let (mut w, [till, shop, stock], [_, prices]) = watched();
        is(&mut w, shop, WORKS);
        w.app.desk.go(View::Thing(shop));
        let seen = works_in(&mut w, shop, "seen");
        w.app.desk.watch(seen);
        w.rest();
        let bread = works_in(&mut w, shop, "bread");
        done(&mut w, till, stock);
        assert_eq!(open(&w, &[prices, seen, bread]), [false, true, true]);
    }

    /// The key has what the person closed last, whatever went by itself after it.
    #[test]
    fn the_key_opens_first_what_the_person_closed() {
        let (mut w, [till, shop, stock], [_, prices]) = watched();
        w.app.desk.go(View::Thing(shop));
        let tab = w.app.desk.tab().unwrap().id;
        w.app.desk.close_tab(tab);
        w.rest();
        done(&mut w, till, stock);
        assert!(!w.app.desk.has_tab(View::Thing(prices)));
        w.app.desk.run(Command::Reopen);
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(shop));
        w.app.desk.run(Command::Reopen);
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(prices));
    }

    /// In halves beside each other both are in sight, and neither goes.
    #[test]
    fn a_page_in_the_other_half_stays_while_one_looks_at_it() {
        let (mut w, [till, _, stock], [first, prices]) = watched();
        w.app.desk.go(View::Thing(stock));
        let pane = w.app.desk.tab().unwrap().panes()[0].id;
        w.app.desk.put_down(Hold::Thing(prices), Onto::Pane(pane, Side::Right));
        w.rest();
        is(&mut w, till, Mark::Fresh);
        a_moment(&mut w);
        assert!(w.app.desk.has_tab(View::Thing(prices)), "pulled, and in sight");
        assert!(w.app.desk.has_tab(View::Thing(first)));
    }

    /// Stop ends the work, and the agent goes on with the next message: the page is beside it once more, and only once.
    #[test]
    fn after_stop_and_go_on_the_page_is_there_once() {
        let (mut w, [till, _, stock], [_, prices]) = watched();
        for _ in 0..3 {
            w.app.desk.go(View::Thing(stock));
            is(&mut w, till, Mark::Stopped);
            a_moment(&mut w);
            assert!(!w.app.desk.has_tab(View::Thing(prices)));
            assert_eq!(closed(&w).iter().filter(|it| it.0 == "prices").count(), 1);
            is(&mut w, till, WORKS);
            w.app.desk.works_again(prices);
            w.rest();
            assert!(w.app.desk.has_tab(View::Thing(prices)));
            assert!(closed(&w).iter().all(|it| it.0 != "prices"));
            assert_eq!(w.app.desk.front(), View::Thing(stock), "the person stays where they are");
        }
    }

    /// Something is in the hand, a menu is open or the pointer lies on the tabs: nothing goes from under it.
    #[test]
    fn nothing_goes_while_something_is_in_the_hand() {
        let (mut w, [till, _, stock], [_, prices]) = watched();
        w.app.desk.in_hand(true);
        done(&mut w, till, stock);
        later(&mut w, 60 * SECOND);
        assert!(w.app.desk.has_tab(View::Thing(prices)));
        w.app.desk.in_hand(false);
        a_moment(&mut w);
        assert!(!w.app.desk.has_tab(View::Thing(prices)));
    }

    /// Twenty pages leave at once, and nothing the person closed is pushed out of what they can have back.
    #[test]
    fn many_pages_push_out_nothing_that_the_person_closed() {
        let (mut w, [till, shop, stock], _) = watched();
        w.app.desk.go(View::Thing(shop));
        let tab = w.app.desk.tab().unwrap().id;
        w.app.desk.close_tab(tab);
        for round in 0..6 {
            is(&mut w, till, WORKS);
            w.app.desk.go(View::Thing(till));
            (0..20).for_each(|n| _ = works_in(&mut w, till, &format!("p{round}x{n}")));
            done(&mut w, till, stock);
        }
        assert!(closed(&w).iter().any(|it| it.0 == "Shop"), "{:?}", closed(&w).len());
        assert_eq!(line(&w), None);
    }

    /// The session and its pages are on another computer. What is in them shows in this window, so the same holds for them.
    fn far(room: bool) -> (World, ThingId, ThingId, Vec<ThingId>) {
        let mut w = World::new(2);
        w.all[1].room = room;
        w.all[0].make_nova();
        w.rest();
        w.app.desk.close_tabs_after(12);
        let (stock, till) = (w.thread(0, "Stock"), w.thread(1, "Till"));
        here(&mut w, 11);
        w.all[1].change(till, |it| it.mark = WORKS);
        w.rest();
        w.app.desk.go(View::Thing(till));
        let pages = ["first", "prices", "shop"].map(|name| {
            let (id, space, now) = (ThingId(w.all[1].id()), w.app.desk.thing(till).unwrap().workspace, w.app.now);
            let url = if name == "shop" { "http://localhost:3000/".into() } else { format!("https://{name}.example") };
            let new = Thing::new(id, space, Kind::Page { url, profile: Profile::Agents }, name.into(), now);
            w.all[1].put(Thing { from: Some(till), behind: true, ..new });
            w.rest();
            if name == "first" {
                w.app.desk.watch(id);
                w.rest();
            }
            id
        });
        assert_eq!(open(&w, &pages), [true; 3]);
        (w, till, stock, pages.into())
    }

    fn far_is_done(w: &mut World, till: ThingId, stock: ThingId) {
        w.app.desk.go(View::Thing(stock));
        let now = w.app.now;
        w.all[1].change(till, |it| (it.mark, it.touched) = (Mark::Fresh, now));
        w.rest();
        a_moment(w);
    }

    #[test]
    fn a_page_of_another_computer_leaves_as_those_of_this_one() {
        let (mut w, till, stock, pages) = far(false);
        far_is_done(&mut w, till, stock);
        assert_eq!(open(&w, &pages), [true, false, true], "watched, done with, the last one of a server of their own");
        w.app.desk.run(Command::Reopen);
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(pages[1]));
    }

    #[test]
    fn a_page_of_another_computer_in_which_something_is_stays() {
        let (mut w, till, stock, pages) = far(false);
        w.app.desk.pages_awake([pages[1]].into());
        far_is_done(&mut w, till, stock);
        assert_eq!(open(&w, &pages), [true; 3]);
    }

    /// While that computer is not there nobody knows whether its agent is done.
    #[test]
    fn nothing_leaves_while_its_computer_is_away() {
        let (mut w, _, stock, pages) = far(false);
        w.app.desk.go(View::Thing(stock));
        w.away(1);
        a_moment(&mut w);
        later(&mut w, 60 * SECOND);
        assert_eq!(open(&w, &pages), [true; 3]);
    }
}
