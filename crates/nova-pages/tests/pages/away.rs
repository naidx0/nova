//! A tab that nobody looked at for half an hour is put away: its program ends, and it loads again when somebody comes back. Here
//! that takes seconds. What nobody could get back stays.

use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world::World;

/// Half an hour in here.
const LONG: Duration = Duration::from_secs(4);

fn begins(w: &World) {
    w.pages.has_memory(crate::world::roomy);
    w.pages.away_after(LONG);
}

/// A tab of the person in which somebody did this, and which nobody has in the hand any more.
fn left(w: &World, path: &str, does: &str) -> PageId {
    let page = w.open_as(Profile::Mine, path);
    if !does.is_empty() {
        w.does(page, does);
        w.pages.give_back(page);
    }
    page
}

/// Three that were used after all others. They stay, so one before them can go.
fn three(w: &World) -> [PageId; 3] {
    std::array::from_fn(|_| w.open_as(Profile::Mine, "/me"))
}

/// It rests before it sleeps, and sleeps before it goes.
fn goes(w: &World, page: PageId, what: &str) {
    let end = Instant::now() + Duration::from_secs(80);
    while !w.pages.is_away(page) {
        assert!(Instant::now() < end, "{what} is still loaded; heard {:?}", w.news.borrow());
        w.wait(Duration::from_millis(500));
    }
}

#[cfg_attr(windows, test)]
fn a_tab_that_nobody_looks_at_goes_and_is_where_it_was_when_somebody_comes_back() {
    let (_data, w) = crate::world();
    begins(&w);
    let down = r#"scroll("down"); scroll("down"); return read("css=#out")"#;
    let page = w.open_as(Profile::Mine, "/keeps");
    let who = w.does(page, down);
    let was = w.look(page, false);
    w.pages.give_back(page);
    let last = three(&w);
    goes(&w, page, "one page");
    w.wait(LONG * 2);
    assert!(last.iter().all(|it| !w.pages.is_away(*it)), "the three used last are there");
    w.clear();
    assert_eq!(w.does(page, r#"return read("css=#out")"#), who, "what the site keeps for this page");
    w.until("its first words", || w.heard(page, |n| *n == News::Drawn));
    assert!(w.heard(page, |n| *n == News::Asleep(false)) && w.heard(page, |n| matches!(n, News::Loaded { .. })));
    let sight = |look: &str| look.split("In sight: ").nth(1).and_then(|it| it.lines().next()).map(str::to_owned);
    assert!(sight(&was).is_some(), "{was}");
    w.until("the place where it was", || sight(&w.look(page, false)) == sight(&was));
}

/// The person has it in the window for a while, 700 by 500, and goes on to another.
fn shown(w: &World, path: &str) -> PageId {
    let page = w.open_as(Profile::Mine, path);
    shows(w, page);
    page
}

fn shows(w: &World, page: PageId) {
    let (_room, place) = pane(w, 700, 500);
    w.pages.place(page, place);
    w.wait(Duration::from_secs(1));
    w.pages.place(page, None);
}

/// Room for a page in the window.
#[cfg(windows)]
fn pane(w: &World, wide: i32, high: i32) -> (crate::world::Room, Option<Place>) {
    let room = crate::world::Room::new(w.window);
    let place = room.place([0, 0, wide, high], 1.0, false);
    (room, place)
}

#[cfg(target_os = "macos")]
fn pane(w: &World, wide: i32, high: i32) -> (crate::world::Room, Option<Place>) {
    let room = crate::world::Room::new(w, [0.0, 0.0, wide.into(), high.into()]);
    let place = room.place();
    (room, place)
}

/// The person's wheel over a page there, so many dots down.
#[cfg(windows)]
fn rolls(w: &World, _: &crate::world::Room, page: PageId, down: i32) {
    w.touch(page, crate::site::Touch::Wheel { at: [200.0, 300.0], by: [0.0, down.into()] });
}

#[cfg(target_os = "macos")]
fn rolls(w: &World, room: &crate::world::Room, _: PageId, down: i32) {
    w.wheel(room, (200.0, 300.0), -down);
}

/// Wide and high, as a JPEG says it in its frame.
fn size_of(jpeg: &[u8]) -> (u32, u32) {
    let mut at = 2;
    loop {
        let (kind, long) = (jpeg[at + 1], usize::from(jpeg[at + 2]) << 8 | usize::from(jpeg[at + 3]));
        if matches!(kind, 0xc0..=0xc3) {
            let n = |at: usize| u32::from(jpeg[at]) << 8 | u32::from(jpeg[at + 1]);
            return (n(at + 7), n(at + 5));
        }
        at += 2 + long;
    }
}

/// Out of sight every page is as large as the others. What one saw had the size of its room.
#[cfg_attr(windows, test)]
fn what_one_saw_of_it_last_is_as_large_as_it_was() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = shown(&w, "/keeps");
    three(&w);
    goes(&w, page, "a page that somebody saw");
    let last = w.pages.last(page).expect("what one saw of it");
    assert!(last.starts_with(&[0xff, 0xd8]) && last.len() < 400_000, "a JPEG of {} bytes", last.len());
    let (wide, high) = size_of(&last);
    // A Mac may draw two dots for each point.
    assert_eq!((wide % 700, wide * 5), (0, high * 7), "{wide} by {high}");
    w.clear();
    w.does(page, "");
    w.until("its first words", || w.heard(page, |n| *n == News::Drawn));
    assert!(w.pages.last(page).is_none(), "nobody shows it any longer");
}

/// The window reads no picture that is wider or higher than 4096.
#[cfg_attr(windows, test)]
fn what_one_saw_in_a_very_wide_window_is_no_larger_than_the_window_reads() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = w.open_as(Profile::Mine, "/keeps");
    let (_room, place) = pane(&w, 4600, 700);
    w.pages.place(page, place);
    w.wait(Duration::from_secs(1));
    w.pages.place(page, None);
    three(&w);
    goes(&w, page, "a page that somebody saw");
    let (wide, high) = size_of(&w.pages.last(page).expect("what one saw of it"));
    assert!((3000..=4096).contains(&wide), "{wide} by {high}");
    assert!((wide * 700).abs_diff(high * 4600) <= 4600, "{wide} by {high} is another shape");
}

#[cfg(windows)]
#[test]
fn what_one_saw_of_it_last_is_what_was_there() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = shown(&w, "/loud");
    three(&w);
    goes(&w, page, "a page of one colour");
    let last = w.pages.last(page).expect("what one saw of it");
    let colour = w.colour_of(&last).expect("a colour");
    let near = |at: u32, is: u32| (colour >> at & 255).abs_diff(is) < 12;
    assert!(near(16, 255) && near(8, 0) && near(0, 255), "{colour:06x}");
}

/// One would see its pictures come in one by one where all of them stood a moment ago.
#[cfg_attr(windows, test)]
fn what_one_saw_stands_until_the_pictures_in_sight_are_there() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = shown(&w, "/picture-late");
    three(&w);
    goes(&w, page, "a page with a picture");
    w.clear();
    w.does(page, "");
    w.until("its first words", || w.heard(page, |n| *n == News::Drawn));
    let news = w.news.borrow();
    let at = |what: News| news.iter().position(|(id, n)| *id == page && *n == what);
    assert!(at(News::Title("it came".into())).is_some_and(|came| Some(came) < at(News::Drawn)), "{news:?}");
}

/// A messenger would count a message as read by that.
#[cfg_attr(windows, test)]
fn the_site_never_hears_that_somebody_looks_when_nobody_does() {
    let (_data, w) = crate::world();
    begins(&w);
    let heard =
        || w.site.asked().iter().filter_map(|it| it.split("/is-").nth(1).map(str::to_owned)).collect::<Vec<_>>();
    let page = shown(&w, "/watches");
    w.until("that it is hidden", || heard().last().is_some_and(|it| it.starts_with("hidden")));
    let then = heard().len();
    three(&w);
    goes(&w, page, "one that watches who looks");
    w.wait(Duration::from_secs(2));
    let heard = heard().split_off(then);
    assert!(heard.iter().all(|it| it.starts_with("hidden-false")), "{heard:?}");
}

/// The picture of the first time is still on its way, and must not hide what they look at.
#[cfg(windows)]
#[test]
fn who_comes_straight_back_finds_it_as_it_was() {
    let (_data, w) = crate::world();
    let page = w.open_as(Profile::Mine, "/watches");
    let room = crate::world::Room::new(w.window);
    let place = room.place([0, 0, 700, 500], 1.0, false);
    let heard = || w.site.asked().iter().rev().find_map(|it| it.split("/is-").nth(1).map(str::to_owned));
    w.pages.place(page, place);
    w.until("that it is seen", || heard().is_some_and(|it| it.starts_with("visible")));
    for _ in 0..3 {
        w.pages.place(page, None);
        w.pages.place(page, place);
    }
    // Longer than the picture may take.
    w.wait(Duration::from_secs(7));
    assert!(heard().is_some_and(|it| it.starts_with("visible")), "{:?}", heard());
    w.pages.place(page, None);
    w.until("that it is hidden", || heard().is_some_and(|it| it.starts_with("hidden")));
}

/// Nova's word that it sleeps is one thing. The site hears whether that is so.
#[cfg(windows)]
#[test]
fn one_that_left_the_window_runs_no_more_once_it_sleeps() {
    let (_data, w) = crate::world();
    w.pages.has_memory(crate::world::roomy);
    let page = w.open_as(Profile::Mine, "/beats");
    let room = crate::world::Room::new(w.window);
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    let beats = || w.site.asked().iter().filter(|it| it.contains("/beat") && !it.contains("/beats")).count();
    w.until("its first word", || beats() > 0);
    w.pages.place(page, None);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    w.wait(Duration::from_secs(2));
    let then = beats();
    w.wait(Duration::from_secs(8));
    assert_eq!(beats(), then, "it runs on");
}

/// Its words come late, and nothing else on it scrolls.
#[cfg_attr(windows, test)]
fn a_column_of_a_page_is_where_it_was_too() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = w.open_as(Profile::Mine, "/late-column");
    let title = || {
        let news = w.news.borrow();
        news.iter().rev().find_map(|(id, n)| match n {
            News::Title(title) if *id == page && title.starts_with("at ") => Some(title.clone()),
            _ => None,
        })
    };
    w.until("the column", || title().is_some());
    w.does(page, r#"scroll("down")"#);
    w.until("its place", || title().is_some_and(|it| it != "at 0"));
    w.wait(Duration::from_secs(1));
    let was = title();
    w.pages.give_back(page);
    three(&w);
    goes(&w, page, "a page with a column");
    w.clear();
    w.does(page, "");
    w.until("the place where it was", || title() == was);
}

/// One world for all of them, and one plain tab that shows when their time is over.
#[cfg_attr(windows, test)]
fn what_nobody_could_get_back_stays() {
    let (data, w) = crate::world();
    begins(&w);
    w.pages.downloads_into(&data.path().join("down"));
    let mut stays = vec![
        ("one with words in a field", left(&w, "/count", r#"type("Note", "not sent")"#)),
        ("one that writes each letter itself", left(&w, "/writes", r#"press("Note"); key("a"); key("b")"#)),
        ("one that asks before one leaves it", left(&w, "/draws", r#"press("Draw")"#)),
        ("one that thinks about it for longer than a second", left(&w, "/ponders", r#"press("Think")"#)),
        ("one that plays", left(&w, "/sounds", r#"press("Play")"#)),
        ("the answer to a form", left(&w, "/orders", r#"press("Send"); waitFor("Number 4711")"#)),
        ("an answer that one went back to", {
            let page = left(&w, "/orders", r#"press("Send"); waitFor("Number 4711")"#);
            w.pages.go(page, &w.site.at("/me"));
            w.until("the next one", || w.pages.at(page) == Some(w.site.at("/me")));
            w.wait(Duration::from_secs(1));
            w.pages.back(page);
            w.until("the answer again", || w.pages.at(page) == Some(w.site.at("/answered")));
            page
        }),
        ("one that a page made", left(&w, "/makes", r#"press("Make"); waitFor("Made here")"#)),
        ("a paper", left(&w, "/paper.pdf", "")),
        ("one with words in a part that is closed", left(&w, "/closed", r#"press("Write"); key("a")"#)),
        ("one with a picture in its editor", left(&w, "/pictures", r#"press("Picture")"#)),
        ("one that loads a file", left(&w, "/brings", r#"press("Get it")"#)),
        ("one that an agent has", {
            let page = w.open_as(Profile::Mine, "/count");
            w.does(page, r#"press("Add")"#);
            page
        }),
        ("one that is pinned", {
            let page = w.open_as(Profile::Mine, "/me");
            w.pages.stands(page, Stands::Pinned, None);
            page
        }),
    ];
    // On a Mac the engine itself says what was chosen, and here nobody chooses.
    if cfg!(windows) {
        stays.push(("one with a file from a field that stands nowhere", left(&w, "/uploads", r#"press("Take")"#)));
    }
    let plain = left(&w, "/count", r#"press("Add")"#);
    // What was typed and taken out again keeps nobody.
    let emptied = left(&w, "/count", r#"type("Note", "x"); type("Note", "")"#);
    three(&w);
    goes(&w, plain, "a plain one");
    goes(&w, emptied, "one with an empty field");
    // Longer than it takes to look again.
    w.wait(Duration::from_secs(40));
    let went: Vec<_> = stays.into_iter().filter(|(_, page)| w.pages.is_away(*page)).map(|it| it.0).collect();
    assert_eq!(went, [""; 0], "put away");
}

#[cfg_attr(windows, test)]
fn what_a_page_kept_comes_back_once() {
    let (_data, w) = crate::world();
    begins(&w);
    let who = r#"return read("css=#out")"#;
    let page = left(&w, "/pass", r#"press("Sign in")"#);
    three(&w);
    goes(&w, page, "one with something of its own");
    assert_eq!(w.does(page, who), "4711", "the first page after it came back");
    for again in 1..3 {
        w.does(page, r#"press("Sign out")"#);
        w.until("nobody", || w.does(page, who) == "nobody");
        w.pages.reload(page);
        w.wait(Duration::from_secs(1));
        assert_eq!(w.does(page, who), "nobody", "loaded again, {again}");
    }
}

#[cfg_attr(windows, test)]
fn a_page_that_comes_back_takes_only_what_belongs_to_it() {
    let (_data, w) = crate::world();
    begins(&w);
    let who = r#"return read("css=#out")"#;
    let signed_in = || {
        let page = left(&w, "/pass", r#"press("Sign in")"#);
        shows(&w, page);
        page
    };
    let (away, asleep) = (signed_in(), signed_in());
    three(&w);
    goes(&w, away, "the first one");
    goes(&w, asleep, "the second one");
    assert!(w.pages.last(away).is_some() && w.pages.last(asleep).is_some());
    // The other one sleeps, and goes after that.
    w.does(asleep, "");
    w.pages.give_back(asleep);
    three(&w);
    w.clear();
    w.until("its sleep", || w.heard(asleep, |n| *n == News::Asleep(true)));
    w.pages.sign_out("https://example.org/", || ());
    assert!(w.pages.last(away).is_some(), "that was another site");
    w.pages.sign_out(&w.site.at("/home"), || ());
    assert!(w.pages.last(away).is_none());
    goes(&w, asleep, "the second one, again");
    assert!(w.pages.last(asleep).is_none());
    for page in [away, asleep] {
        assert_eq!(w.does(page, who), "nobody");
    }
}

/// What a page shows when somebody signs out of its site is from before. No picture of that is kept, however the page stood then:
/// awake for a moment longer, in the window, or asleep and looked at once more. What was asked for before that and came after it
/// is from before too. Once the site has loaded again it is one as any.
#[cfg_attr(windows, test)]
fn what_stood_on_a_page_before_a_sign_out_is_never_shown_again() {
    let (_data, w) = crate::world();
    w.pages.has_memory(crate::world::roomy);
    // None of them goes before they signed out.
    w.pages.away_after(Duration::from_secs(600));
    let who = r#"return read("css=#out")"#;
    let enters = |path: &str| left(&w, path, r#"press("Sign in")"#);
    let inside = || enters("/pass");
    let asleep = inside();
    w.until("its sleep", || w.heard(asleep, |n| *n == News::Asleep(true)));
    let [awake, front, anew, sent] = std::array::from_fn(|_| inside());
    let history = enters("/pass-in-history");
    shows(&w, awake);
    let (room, place) = pane(&w, 700, 500);
    w.pages.place(front, place);
    w.wait(Duration::from_secs(1));
    w.clear();
    w.pages.go(sent, &w.site.at("/pass-late"));
    w.until("that it is asked for", || w.site.asked().iter().any(|it| it.contains("/pass-late")));
    w.pages.sign_out(&w.site.at("/home"), || ());
    w.until("what was asked for before", || w.heard(sent, |n| matches!(n, News::Loaded { .. })));
    w.pages.place(front, None);
    // A window has one at a time.
    drop(room);
    shows(&w, asleep);
    w.clear();
    w.pages.reload(anew);
    w.until("the page anew", || w.heard(anew, |n| matches!(n, News::Loaded { .. })));
    shows(&w, anew);
    shows(&w, sent);
    three(&w);
    w.pages.away_after(LONG);
    let all = [
        (asleep, "one that slept, and somebody looked at it once more"),
        (awake, "one that was awake a moment longer"),
        (front, "one that stood in the window"),
        (sent, "one whose next page was on its way"),
        (history, "one that keeps its pass in the history of its tab"),
        (anew, "one that loaded again"),
    ];
    all.iter().for_each(|(page, what)| goes(&w, *page, what));
    let kept: Vec<_> = all.iter().filter(|(page, _)| w.pages.last(*page).is_some()).map(|it| it.1).collect();
    assert_eq!(kept, ["one that loaded again"], "whose picture is kept");
    let inside: Vec<_> = all.iter().filter(|(page, _)| w.does(*page, who) != "nobody").map(|it| it.1).collect();
    assert_eq!(inside, [""; 0], "who is signed in again");
}

/// With hardly any memory left also the page in front goes while other windows cover it, and it kept its place all the time.
#[cfg_attr(windows, test)]
fn nor_when_the_window_was_covered_all_the_while() {
    fn hardly_any() -> Memory {
        Memory { free: Free::Critical, ..crate::world::roomy() }
    }
    let (_data, w) = crate::world();
    begins(&w);
    w.pages.away_after(Duration::from_secs(600));
    let front = left(&w, "/pass", r#"press("Sign in")"#);
    let (_room, place) = pane(&w, 700, 500);
    w.pages.place(front, place);
    w.wait(Duration::from_secs(1));
    w.pages.covered(true);
    // People look at another window for a moment, so that takes half a minute.
    w.wait(Duration::from_secs(20));
    w.until("its sleep", || w.heard(front, |n| *n == News::Asleep(true)));
    w.pages.sign_out(&w.site.at("/home"), || ());
    w.pages.has_memory(hardly_any);
    // The last one that sleeps stays.
    left(&w, "/me", "");
    goes(&w, front, "the one in front");
    assert!(w.pages.last(front).is_none());
}

/// Seats that somebody chose, a day in a calendar, a film in the middle: nothing of that stands in a field.
#[cfg_attr(windows, test)]
fn where_somebody_did_something_it_stays_four_times_as_long() {
    let (_data, w) = crate::world();
    begins(&w);
    // Every half minute it is looked who goes, and at one of those looks the first two have to go alone.
    w.pages.away_after(LONG * 4);
    let read = left(&w, "/count", "");
    let did = left(&w, "/count", r#"press("Add")"#);
    // That press led to another page, and there nobody did anything.
    let went = left(&w, "/brings-on", r#"press("On"); waitFor("Number 4711")"#);
    three(&w);
    goes(&w, read, "one that was only read");
    goes(&w, went, "one behind a link");
    assert!(!w.pages.is_away(did), "it went with the others");
    goes(&w, did, "one with a press, after a while");
}

/// On a flight one reads what one opened before.
#[cfg(windows)]
#[test]
fn without_a_connection_none_goes() {
    let (_data, w) = crate::world();
    begins(&w);
    let pages = [left(&w, "/me", ""), left(&w, "/me", "")];
    pages.iter().for_each(|page| w.pages.goes_offline(*page, true));
    three(&w);
    w.wait(Duration::from_secs(50));
    assert!(pages.iter().all(|page| !w.pages.is_away(*page)), "it went, and nobody can load it");
}

/// Its words lie otherwise at every width, so so many dots from the top is another place there. It was moved sideways too.
#[cfg_attr(windows, test)]
fn in_a_narrow_pane_it_is_where_it_was() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = w.open_as(Profile::Mine, "/lines");
    let (_room, place) = pane(&w, 420, 500);
    let tops =
        || w.site.asked().iter().filter_map(|it| it.split(" /top-").nth(1).map(str::to_owned)).collect::<Vec<_>>();
    w.pages.place(page, place);
    w.wait(Duration::from_secs(2));
    let was = tops().pop().expect("what is on top");
    assert!(!was.starts_with("0-") && !was.trim().ends_with("-0"), "in the middle: {was}");
    w.pages.place(page, None);
    three(&w);
    goes(&w, page, "a page in a narrow pane");
    // What the one before still said is on its way.
    w.wait(Duration::from_secs(1));
    let before = tops().len();
    w.pages.place(page, place);
    w.until("its first words", || w.heard(page, |n| *n == News::Drawn));
    w.wait(Duration::from_secs(1));
    let after = tops().split_off(before);
    assert_eq!(after.last(), Some(&was), "{after:?}");
}

/// It is left for a moment, and then for so long that it sleeps, in which the engine of a Mac forgets where a page stands. In the
/// size that an agent has this one is so much shorter that it could not stand where it does.
#[cfg_attr(windows, test)]
fn one_that_somebody_left_for_a_while_is_where_it_was() {
    let (_data, w) = crate::world();
    begins(&w);
    w.pages.away_after(Duration::from_secs(600));
    let (room, place) = pane(&w, 420, 500);
    let top = || w.site.asked().iter().rev().find_map(|it| it.split(" /top-").nth(1).map(|it| it.trim().to_owned()));
    let page = w.open_as(Profile::Mine, "/lines");
    w.pages.place(page, place);
    w.wait(Duration::from_secs(1));
    rolls(&w, &room, page, 14_000);
    // Where much else runs, the page moves a good second later.
    w.until("near its end, and moved sideways", || {
        top().and_then(|it| it.strip_suffix("-120")?.parse::<u32>().ok()).is_some_and(|line| line > 150)
    });
    w.wait(Duration::from_secs(1));
    let was = top().expect("what is on top");
    for sleeps in [false, true] {
        w.pages.place(page, None);
        w.wait(Duration::from_secs(1));
        if sleeps {
            w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
        }
        assert!(!w.pages.is_away(page));
        w.pages.place(page, place);
        w.wait(Duration::from_secs(1));
        assert_eq!(top().as_deref(), Some(&*was), "it slept: {sleeps}");
    }
}

/// From the first thing that it does there, and however long ago somebody left it.
#[cfg_attr(windows, test)]
fn an_agent_has_one_that_somebody_left_in_the_size_that_it_counts_on() {
    let (_data, w) = crate::world();
    begins(&w);
    w.pages.away_after(Duration::from_secs(600));
    let (_room, place) = pane(&w, 420, 500);
    let page = w.open_as(Profile::Mine, "/paces");
    let says =
        r#"press("Say"); const was = read("css=#out"); pause(0.3); press("Say"); return was + "\n" + read("css=#out")"#;
    for left in ["just now", "a second ago", "and it sleeps"] {
        w.pages.place(page, place);
        w.wait(Duration::from_secs(1));
        w.clear();
        w.pages.place(page, None);
        match left {
            "just now" => {}
            "a second ago" => w.wait(Duration::from_secs(1)),
            _ => w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true))),
        }
        let said = w.does(page, says);
        let (was, is) = said.split_once('\n').expect("before and since");
        assert!(was.contains(",420,500") && is.ends_with(",1280,800") && !is.contains('|'), "left {left}: {said}");
        w.pages.give_back(page);
    }
}

/// An agent takes it while the picture of what one saw is still on its way.
#[cfg_attr(windows, test)]
fn what_one_saw_of_it_last_is_not_as_large_as_an_agent_has_it() {
    let (_data, w) = crate::world();
    begins(&w);
    let (_room, place) = pane(&w, 420, 500);
    let page = w.open_as(Profile::Mine, "/keeps");
    w.pages.place(page, place);
    w.wait(Duration::from_secs(1));
    w.pages.place(page, None);
    w.does(page, "");
    w.pages.give_back(page);
    three(&w);
    goes(&w, page, "a page that an agent took");
    let last = w.pages.last(page).map(|it| size_of(&it));
    assert!(last.is_none_or(|(wide, high)| wide * 500 == high * 420), "{last:?}");
}

/// The way there and back belongs to the tab, and not to the program that drew it.
#[cfg_attr(windows, test)]
fn back_and_forth_go_on_as_before() {
    let (_data, w) = crate::world();
    begins(&w);
    let at = |n: u32| w.site.at(&format!("/me?{n}"));
    let page = shown(&w, "/me?1");
    let there = |n: u32| {
        w.until(&format!("page {n}"), || {
            w.pages.at(page) == Some(at(n)) && w.heard(page, |n| *n == News::Loaded { ok: true })
        });
        w.wait(Duration::from_millis(500));
        w.clear();
    };
    w.clear();
    for n in 2..5 {
        w.pages.go(page, &at(n));
        there(n);
    }
    w.pages.back(page);
    there(3);
    three(&w);
    goes(&w, page, "a page with a way behind it and one before it");
    w.does(page, "");
    w.pages.give_back(page);
    there(3);
    for (n, by) in [(2, -1), (1, -1), (2, 1), (3, 1), (4, 1), (3, -1), (2, -1)] {
        if by < 0 {
            w.pages.back(page)
        } else {
            w.pages.forward(page)
        }
        there(n);
    }
    // Who goes elsewhere from here has nothing before them any more.
    w.pages.go(page, &at(9));
    there(9);
    w.pages.forward(page);
    w.wait(Duration::from_secs(1));
    assert_eq!(w.pages.at(page), Some(at(9)));
    w.pages.back(page);
    there(2);
    w.pages.back(page);
    there(1);
}

/// One presses the first line of a list, and another came to stand there meanwhile. The second one names itself anew as it
/// comes, as many a site does.
#[cfg(windows)]
#[test]
fn no_press_goes_through_the_picture_that_lies_over_a_page() {
    let (_data, w) = crate::world();
    begins(&w);
    let pages = ["/under-late", "/under-renames"].map(|path| (path, shown(&w, path)));
    three(&w);
    pages.iter().for_each(|(path, page)| goes(&w, *page, path));
    let pressed = || w.site.asked().iter().filter(|it| it.contains(" /pressed ")).count();
    let (_room, place) = pane(&w, 700, 500);
    for (path, page) in pages {
        let press = || {
            for does in [Does::Down(Button::Left), Does::Up(Button::Left)] {
                w.pages.mouse(page, Mouse { does, at: (300, 300), held: [false; 3], ctrl: false, shift: false });
            }
        };
        assert!(w.pages.last(page).is_some(), "{path} has a picture that lies over it");
        w.clear();
        let before = pressed();
        w.pages.shows_last(page, true);
        w.pages.place(page, place);
        // Looked at right before each press: between two tries news comes in too.
        w.until("its first words", || {
            let drawn = w.heard(page, |n| *n == News::Drawn);
            if !drawn {
                press();
                w.wait(Duration::from_millis(20));
            }
            drawn
        });
        w.wait(Duration::from_millis(500));
        assert_eq!(pressed() - before, 0, "through the picture of {path}; heard {:?}", w.news.borrow());
        press();
        w.until("a press", || pressed() - before == 1);
        w.pages.place(page, None);
    }
}

/// The window could not read the picture, or never asked for it. A page that one sees takes every press.
#[cfg(windows)]
#[test]
fn where_no_picture_is_shown_the_page_takes_each_press() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = shown(&w, "/under-late");
    three(&w);
    goes(&w, page, "a page that comes back slowly");
    assert!(w.pages.last(page).is_some());
    let (_room, place) = pane(&w, 700, 500);
    w.clear();
    w.pages.shows_last(page, false);
    w.pages.place(page, place);
    w.until("a press before all of it is there", || {
        let drawn = w.heard(page, |n| *n == News::Drawn);
        assert!(!drawn || w.site.asked().iter().any(|it| it.contains(" /pressed ")), "no press came through");
        for does in [Does::Down(Button::Left), Does::Up(Button::Left)] {
            w.pages.mouse(page, Mouse { does, at: (300, 300), held: [false; 3], ctrl: false, shift: false });
        }
        w.wait(Duration::from_millis(20));
        drawn
    });
}

/// One sees what it was while the server is silent, and never waits longer than ten seconds from the press for the page to
/// take one: when its document comes after that, it is the page itself that one sees.
#[cfg_attr(windows, test)]
fn a_server_that_is_silent_holds_no_press_back() {
    let (_data, w) = crate::world();
    begins(&w);
    let page = shown(&w, "/silent");
    three(&w);
    goes(&w, page, "a page whose server grows silent");
    let (_room, place) = pane(&w, 700, 500);
    w.clear();
    w.pages.shows_last(page, true);
    w.pages.place(page, place);
    w.wait(Duration::from_secs(11));
    assert!(w.pages.last(page).is_some() && !w.heard(page, |n| *n == News::Drawn), "nothing else is there yet");
    let came = || w.site.asked().iter().filter(|it| it.contains(" /it-came ")).count() == 2;
    w.until("its document", came);
    w.wait(Duration::from_millis(1500));
    assert!(w.heard(page, |n| *n == News::Drawn), "heard {:?}", w.news.borrow());
    assert!(w.pages.last(page).is_none());
}

/// The microphone is made up by the engine. On a Mac this bare program has none.
#[cfg(windows)]
#[test]
fn one_in_a_call_stays() {
    // SAFETY: this test has its process for itself, and no other thread runs yet.
    unsafe { std::env::set_var("NOVA_PAGES_MADE_UP", "1") };
    let (_data, w) = crate::world();
    begins(&w);
    let plain = left(&w, "/me", "");
    assert!(w.engine_says("--use-fake-device-for-media-stream"), "or it would open the real one");
    w.pages.lets(&format!("http://127.0.0.1:{}", w.site.port), May::Hear, true);
    let call = left(&w, "/hears#audio", "");
    w.until("the microphone", || w.heard(call, |n| *n == News::Title("made up audio".into())));
    three(&w);
    goes(&w, plain, "a plain one");
    w.wait(Duration::from_secs(20));
    assert!(!w.pages.is_away(call), "it was put away");
    assert!(
        w.news.borrow().iter().rev().any(|(id, n)| *id == call && matches!(n, News::Listens(it) if !it.is_empty()))
    );
}

/// Another window counts with this one: the computer has one memory, and the person one way to go to and fro.
#[cfg_attr(windows, test)]
fn the_three_used_last_are_three_of_all_windows() {
    let (data, w) = crate::world();
    begins(&w);
    let other = World::new(data.path());
    begins(&other);
    let first = left(&w, "/me", "");
    let second = left(&other, "/me", "");
    let last = left(&w, "/me", "");
    let there = [left(&other, "/me", ""), left(&other, "/me", "")];
    let end = Instant::now() + Duration::from_secs(80);
    while !(w.pages.is_away(first) && other.pages.is_away(second)) {
        assert!(Instant::now() < end, "they are still loaded");
        w.wait(Duration::from_millis(500));
    }
    w.wait(LONG * 2);
    assert!(!w.pages.is_away(last) && there.iter().all(|it| !other.pages.is_away(*it)));
}

/// The site knows them by what it keeps, and that is the profile's and not the page's. Nova may end while a page goes.
#[cfg_attr(windows, test)]
fn nobody_signs_in_again_also_not_when_nova_ends_in_the_middle() {
    let (data, w) = crate::world();
    begins(&w);
    let page = left(&w, "/single", "");
    let ask = r#"return read("css=#who")"#;
    let who = w.does(page, ask);
    assert_eq!(who, "ada");
    w.pages.give_back(page);
    three(&w);
    goes(&w, page, "the one they signed in to");
    assert_eq!(w.does(page, ask), who, "when they come back");
    w.pages.give_back(page);
    three(&w);
    goes(&w, page, "the same one, again");
    drop(w);
    let next = World::new(data.path());
    // The next one has another site of ours, at another port, and a cookie asks for no port.
    let page = next.open_as(Profile::Mine, "/home");
    assert_eq!(next.does(page, ask), who, "after the restart");
}

/// What stands in the window is in sight, however long nobody touches it. Two pages can stand there.
#[cfg(windows)]
#[test]
fn two_pages_side_by_side_in_the_window_stay() {
    let (_data, w) = crate::world();
    begins(&w);
    let room = crate::world::Room::new(w.window);
    let both = [0, 500].map(|x| {
        let page = w.open_as(Profile::Mine, "/me");
        w.pages.stands(page, Stands::Open, Some(1));
        w.pages.place(page, room.place([x, 0, x + 500, 500], 1.0, false));
        page
    });
    let plain = left(&w, "/me", "");
    three(&w);
    goes(&w, plain, "a plain one");
    w.wait(LONG * 2);
    assert!(both.iter().all(|it| !w.pages.is_away(*it)));
}

#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    (
        "a_tab_that_nobody_looks_at_goes_and_is_where_it_was_when_somebody_comes_back",
        a_tab_that_nobody_looks_at_goes_and_is_where_it_was_when_somebody_comes_back,
    ),
    ("what_one_saw_of_it_last_is_as_large_as_it_was", what_one_saw_of_it_last_is_as_large_as_it_was),
    (
        "what_one_saw_in_a_very_wide_window_is_no_larger_than_the_window_reads",
        what_one_saw_in_a_very_wide_window_is_no_larger_than_the_window_reads,
    ),
    ("a_server_that_is_silent_holds_no_press_back", a_server_that_is_silent_holds_no_press_back),
    (
        "what_one_saw_stands_until_the_pictures_in_sight_are_there",
        what_one_saw_stands_until_the_pictures_in_sight_are_there,
    ),
    (
        "the_site_never_hears_that_somebody_looks_when_nobody_does",
        the_site_never_hears_that_somebody_looks_when_nobody_does,
    ),
    ("what_a_page_kept_comes_back_once", what_a_page_kept_comes_back_once),
    ("a_page_that_comes_back_takes_only_what_belongs_to_it", a_page_that_comes_back_takes_only_what_belongs_to_it),
    (
        "what_stood_on_a_page_before_a_sign_out_is_never_shown_again",
        what_stood_on_a_page_before_a_sign_out_is_never_shown_again,
    ),
    ("nor_when_the_window_was_covered_all_the_while", nor_when_the_window_was_covered_all_the_while),
    (
        "where_somebody_did_something_it_stays_four_times_as_long",
        where_somebody_did_something_it_stays_four_times_as_long,
    ),
    ("in_a_narrow_pane_it_is_where_it_was", in_a_narrow_pane_it_is_where_it_was),
    ("one_that_somebody_left_for_a_while_is_where_it_was", one_that_somebody_left_for_a_while_is_where_it_was),
    (
        "an_agent_has_one_that_somebody_left_in_the_size_that_it_counts_on",
        an_agent_has_one_that_somebody_left_in_the_size_that_it_counts_on,
    ),
    (
        "what_one_saw_of_it_last_is_not_as_large_as_an_agent_has_it",
        what_one_saw_of_it_last_is_not_as_large_as_an_agent_has_it,
    ),
    ("back_and_forth_go_on_as_before", back_and_forth_go_on_as_before),
    ("a_column_of_a_page_is_where_it_was_too", a_column_of_a_page_is_where_it_was_too),
    ("what_nobody_could_get_back_stays", what_nobody_could_get_back_stays),
    (
        "nobody_signs_in_again_also_not_when_nova_ends_in_the_middle",
        nobody_signs_in_again_also_not_when_nova_ends_in_the_middle,
    ),
    ("the_three_used_last_are_three_of_all_windows", the_three_used_last_are_three_of_all_windows),
];
