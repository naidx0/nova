//! What a person can do with a page on a Mac.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Duration;

use block2::RcBlock;
use nova_pages::*;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadOnly, class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectView, NSWindow, NSWindowOcclusionState,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSHTTPCookie, NSString, NSUInteger};

use crate::world::{ACCOUNT, Data, Room, World, main_thread, nothing_leaves, rect};

macro_rules! all {
    ($($name:ident,)*) => { pub const ALL: &[(&str, fn())] = &[$((stringify!($name), $name)),*]; };
}

all! {
    title_address_icon_history_and_zoom,
    a_session_that_a_site_renews_lasts_when_nova_closes,
    a_session_that_a_site_renews_lasts_when_its_tab_closes,
    the_newest_key_comes_back_after_a_restart,
    a_session_that_a_site_renews_is_there_after_a_restart,
    sign_ins_of_another_browser_are_there_after_a_restart,
    where_the_person_is_signed_in_already_nothing_comes_in,
    the_address_is_that_of_the_page_one_sees,
    in_a_light_system_the_glass_stays_dark_and_a_page_hears_light,
    a_page_that_does_not_come_says_why_and_the_one_before_is_still_there,
    a_load_that_is_cancelled_on_the_way_says_that_it_did_not_come,
    a_site_that_thinks_again_keeps_its_page_and_an_empty_tab_says_so,
    a_page_behind_does_not_fall_asleep_before_its_first_word,
    a_tab_that_was_put_away_goes_where_it_is_sent,
    a_site_that_proves_nothing_opens_when_the_person_says_so_and_only_as_it_was,
    a_page_says_that_it_is_heard_can_be_silenced_and_is_still_once_it_is_closed,
    what_the_engine_throws_ends_nothing,
    a_page_in_the_background_runs_at_full_speed_as_long_as_an_agent_has_it,
    a_page_that_one_rests_on_is_seen_and_one_that_sleeps_is_not_woken,
    a_line_ahead_of_the_person_asks_for_nothing_and_is_the_one_they_use,
    a_page_lies_in_the_room_it_is_given_and_grows_with_it,
    a_live_page_below_the_window_takes_only_uncovered_presses,
    two_pages_below_the_window_each_keep_their_own_controls,
    a_covered_link_gets_no_movement_from_the_tracking_area,
    glass_lies_between_the_pages_and_the_picture_and_moves_at_once,
    an_empty_page_and_the_window_behind_it_stay_the_color_of_the_pane,
    what_a_person_presses_in_a_small_page_is_said_as_text,
    a_press_on_a_small_page_counts_before_it_is_there_and_it_stays_as_it_was_left,
    the_person_presses_and_types_in_it_and_the_window_hears_that,
    novas_chords_never_reach_the_page,
    a_page_that_writes_bold_keeps_the_key_and_any_other_gives_it_back,
    a_sign_in_stays_in_its_folder,
    a_sign_in_that_a_site_ends_with_the_browser_lasts,
    a_sign_in_without_another_page_lasts_too,
    one_line_of_the_menu_gives_what_was_pressed_to_an_agent,
    what_the_menu_opens_is_a_tab_behind_and_what_it_keeps_comes_down,
    words_are_found_counted_and_gone_through,
    marked_words_are_looked_for_in_nova,
    what_a_page_asks_waits_for_the_person,
    a_page_that_is_left_with_words_in_it_asks_first,
    a_form_of_three_pages_keeps_what_i_wrote_when_i_go_back_and_forward,
    a_page_goes_into_another_window_as_it_is,
    a_page_that_an_agent_has_stays_in_its_window,
    a_tab_that_was_closed_by_mistake_has_its_way_back,
    a_page_that_hangs_says_so_and_ends_when_i_load_it_again,
    a_page_that_is_refused_the_microphone_says_so_to_nova,
    a_site_hears_that_there_are_no_passkeys_and_can_still_ask_for_one,
    a_site_asks_me_before_it_knows_where_i_am,
    a_file_comes_down_and_never_over_another,
    two_downloads_in_flight_get_their_own_names,
    afresh_it_loads_without_what_was_kept_and_saved_it_is_a_file,
    a_new_window_is_one_that_its_opener_can_talk_to,
    a_link_with_cmd_or_the_middle_button_leaves_the_page_where_it_is,
    modified_clicks_on_account_links_open_behind_unless_shift_is_held,
    a_page_that_dies_comes_back_and_one_that_keeps_dying_stays_down,
    an_agent_hears_that_what_it_typed_is_gone_with_the_program_of_the_page,
    with_memory_to_spare_every_tab_stays_as_it_is,
    a_page_says_what_it_weighs,
    many_sleeping_pages_are_put_away_and_come_back_as_they_were,
    a_page_whose_tab_went_by_itself_ends_its_program_and_keeps_its_way_back,
    a_file_on_the_way_back_of_a_page_that_was_put_away_keeps_to_its_folder,
    a_sleeping_page_does_what_it_is_told_and_may_be_closed,
    a_sleeping_page_wakes_for_what_cannot_wait_and_keeps_the_rest_for_later,
    a_film_that_nobody_hears_sleeps_and_is_gone_when_it_is_closed,
    a_silent_film_goes_on_when_somebody_comes_back_to_it,
    a_page_in_a_window_that_nobody_sees_sleeps_and_is_there_at_once,
    only_what_is_half_written_keeps_a_page_that_nobody_sees,
    a_page_that_never_ends_loading_sleeps_too,
    a_page_that_sleeps_lets_the_window_rest,
    a_page_that_was_given_a_file_goes_on_sending_it,
    a_film_over_the_whole_screen_is_seen_though_it_covers_the_window,
    a_film_in_the_small_picture_is_seen_though_its_page_is_not,
    of_large_pages_out_of_sight_only_the_last_one_stays,
    nova_goes_on_when_the_system_ends_a_tab_that_sleeps,
    nova_goes_on_when_the_system_ends_a_small_page_that_sleeps,
    a_tab_in_front_whose_program_went_under_other_windows_loads_when_one_comes_back,
    the_tabs_used_last_are_still_there_on_a_full_computer,
    when_the_system_runs_out_one_tab_goes_before_it_is_asked_again,
    a_tab_one_comes_back_to_goes_no_more,
    of_two_windows_covered_at_once_the_page_of_the_last_one_stays_told_first,
    of_two_windows_covered_at_once_the_page_of_the_last_one_stays_told_last,
    a_window_that_never_had_the_keyboard_is_not_the_last_one,
    tabs_that_share_a_program_weigh_as_much_as_that,
    a_page_that_is_kept_ready_is_made_before_its_program_begins,
    a_page_that_is_kept_ready_sleeps_and_rings_no_more,
    a_page_that_was_ready_is_like_any_other,
    that_it_loads_is_said_at_once,
    an_icon_comes_from_the_web_and_never_from_a_file,
    the_best_icon_is_taken_for_the_dots_that_are_needed,
    an_icon_that_changes_while_the_page_is_open_is_the_new_one,
    a_page_from_outside_gets_no_icon_from_this_computer,
    a_paper_and_a_film_show_as_they_are,
    only_a_press_of_the_person_starts_another_program,
    a_site_that_wants_a_name_gets_none_from_a_page_nobody_sees,
    an_agent_works_on_a_page_in_a_window_that_is_not_in_front,
    the_persons_hand_takes_the_page_from_an_agent_at_once,
    taking_back_a_page_cancels_a_delayed_second_press,
    the_persons_wheel_moves_an_agents_page_and_takes_nothing,
    what_one_reads_holds_its_place_while_one_scrolls_up_a_page,
    what_an_agent_opens_puts_nothing_on_the_screen,
    an_agent_goes_on_in_a_window_that_is_folded_away,
    a_page_draws_for_its_agent_also_when_the_screen_is_locked,
    a_page_hears_that_an_agent_comes_to_a_field_and_leaves_it,
}

pub fn world() -> (Data, World) {
    let data = Data::new();
    let world = World::new(data.path());
    (data, world)
}

fn title_address_icon_history_and_zoom() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/icon");
    w.hears(page, &News::Title("icon".into()));
    w.hears(page, &News::Address(w.site.at("/icon")));
    w.until("the icon", || w.heard(page, |n| matches!(n, News::Icon(Some(png)) if png.starts_with(b"\x89PNG"))));
    w.clear();
    w.pages.go(page, &w.site.at("/words"));
    w.hears(page, &News::Title("/words".into()));
    w.hears(page, &News::CanGo { back: true, forward: false });
    w.until("no icon", || w.heard(page, |n| *n == News::Icon(None)));
    w.pages.zoom(page, 1.25);
    w.hears(page, &News::Zoom(1.25));
    w.clear();
    w.pages.back(page);
    w.hears(page, &News::Title("icon".into()));
    w.hears(page, &News::Address(w.site.at("/icon")));
    w.hears(page, &News::CanGo { back: false, forward: true });
    w.pages.forward(page);
    w.hears(page, &News::Title("/words".into()));
    w.clear();
    w.pages.reload(page);
    w.hears(page, &News::Loading);
    w.hears(page, &News::Loaded { ok: true });
}

fn a_page_that_does_not_come_says_why_and_the_one_before_is_still_there() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/words");
    let shut = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
    let gone = format!("http://127.0.0.1:{shut}/");
    w.clear();
    w.pages.go(page, &gone);
    w.hears(page, &News::Failed("Couldn't load the page: the site isn't responding.".into()));
    w.hears(page, &News::Address(gone.clone()));
    w.hears(page, &News::CanGo { back: true, forward: false });
    // Again means the one that did not come.
    w.clear();
    w.pages.reload(page);
    w.until("the same words", || w.heard(page, |n| matches!(n, News::Failed(_))));
    w.wait(Duration::from_millis(200));
    w.clear();
    w.pages.back(page);
    w.hears(page, &News::Loaded { ok: true });
    w.hears(page, &News::Address(w.site.at("/words")));
}

/// The page before was still there and nobody said a word.
fn a_load_that_is_cancelled_on_the_way_says_that_it_did_not_come() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    let failed = |w: &World| w.heard(page, |n| matches!(n, News::Failed(_)));
    let begins = |w: &World, n: u8| {
        w.clear();
        let path = format!("/never?token={n}");
        w.pages.go(page, &w.site.at(&path));
        w.until("it to begin", || w.site.heard("", &path));
        w.wait(Duration::from_millis(300));
    };
    begins(&w, 1);
    w.js(&room, "stop()");
    w.hears(page, &News::Failed("This page couldn't load.".into()));
    w.hears(page, &News::Address(w.site.at("/never?token=1")));
    // The one of the page before can come late.
    let took = w.news.borrow().iter().find_map(|(_, n)| match n {
        News::Took(it) if it.cancelled => Some(it.site.clone()),
        _ => None,
    });
    assert_eq!(took, Some(format!("127.0.0.1:{}", w.site.port)), "it is written down, and no more of its address");
    // The person ended it themselves.
    begins(&w, 2);
    w.pages.stop(page);
    w.wait(Duration::from_millis(1_200));
    assert!(!failed(&w), "{:?}", w.news.borrow());
    // Another one came in its place.
    begins(&w, 3);
    w.start_js(&room, "stop(); setTimeout(() => location = '/count', 100)");
    w.hears(page, &News::Title("/count".into()));
    w.wait(Duration::from_millis(800));
    assert!(!failed(&w), "{:?}", w.news.borrow());
}

/// A site calls back what it began itself, and its page stays as it is. In a tab that has nothing yet somebody has to say it.
fn a_site_that_thinks_again_keeps_its_page_and_an_empty_tab_says_so() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/thinks-again");
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(400));
    w.clear();
    let press = |what: &str| {
        let at = w.js(&room, &format!("(r => (r.x + 10) + ' ' + (r.y + 10))({what}.getBoundingClientRect())"));
        let (x, y) = at.split_once(' ').expect("two numbers");
        let at = (x.parse().expect("a number"), y.parse().expect("a number"));
        w.mouse(&room, NSEventType::LeftMouseDown, at);
        w.mouse(&room, NSEventType::LeftMouseUp, at);
    };
    press("document.querySelector('a')");
    w.hears(page, &News::Title("called back".into()));
    let kept = |w: &World| w.heard(page, |n| matches!(n, News::Took(it) if it.cancelled));
    w.until("it is written down all the same", || kept(&w));
    w.wait(Duration::from_millis(800));
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_))), "{:?}", w.news.borrow());
    assert_eq!(w.js(&room, "document.querySelector('h1').textContent"), "Shop", "the page is as it was");
    let at = |w: &World| {
        w.news.borrow().iter().rev().find_map(|(id, n)| match n {
            News::Address(it) if *id == page => Some(it.clone()),
            _ => None,
        })
    };
    assert!(at(&w).is_none_or(|it| it == w.site.at("/thinks-again")), "{:?}", at(&w));
    press("document.querySelector('button')");
    let new = || {
        let news = w.news.borrow();
        news.iter().find_map(|(_, n)| if let News::Opened { page, .. } = n { Some(*page) } else { None })
    };
    w.until("a new tab", || new().is_some());
    w.hears(new().expect("a new tab"), &News::Failed("This page couldn't load.".into()));
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_))));
}

/// A tab behind the one in front, of a site that takes its time. It fell asleep over that, and nothing ever came.
fn a_page_behind_does_not_fall_asleep_before_its_first_word() {
    let (_data, w) = world();
    let page = w.pages.open(Profile::Mine, &w.site.at("/late-word"));
    w.until("its words", || w.heard(page, |n| *n == News::Loaded { ok: true }));
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_) | News::Asleep(true))), "{:?}", w.news.borrow());
}

/// It loads what it had and is sent somewhere in the same moment. Only the second one counts, also for a site that writes its
/// address anew all the time and answers by a program of its own.
fn a_tab_that_was_put_away_goes_where_it_is_sent() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let first = w.open_as(Profile::Mine, "/holds-on?worker");
    w.hears(first, &News::Title("has it".into()));
    let second = w.open_as(Profile::Mine, "/holds-on?store");
    let away = [first, second];
    away.iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    // They fall asleep after those, so those go first.
    let others: Vec<_> = (0..6).map(|_| w.open_as(Profile::Mine, "/me")).collect();
    others.iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    for (page, seen) in [(first, false), (second, true)] {
        w.clear();
        let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
        if seen {
            w.pages.place(page, room.place());
        }
        w.pages.go(page, &w.site.at("/count"));
        w.hears(page, &News::Title("/count".into()));
        w.hears(page, &News::Loaded { ok: true });
        w.wait(Duration::from_secs(2));
        let news = w.news.borrow();
        let last = news.iter().rev().find_map(|(id, n)| match n {
            News::Address(it) if *id == page => Some(it.clone()),
            _ => None,
        });
        assert_eq!(last, Some(w.site.at("/count")), "{news:?}");
        assert!(!news.iter().any(|(id, n)| *id == page && matches!(n, News::Failed(_))), "{news:?}");
    }
}

/// The engine makes its menu for what is below the pointer, and Nova's line is about the same.
fn one_line_of_the_menu_gives_what_was_pressed_to_an_agent() {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    let (_data, w) = world();
    // What is marked is known when it was drawn.
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    w.wait(Duration::from_secs(1));
    let red = "(c => (c.width = 60, c.height = 40, c.style.cssText = 'position:fixed;left:100px;top:80px', \
         c.getContext('2d').fillStyle = 'red', c.getContext('2d').fillRect(0, 0, 60, 40), document.body.append(c), 1))\
         (document.createElement('canvas'))";
    assert_eq!(w.js(&room, red), "1");
    let view = room.page().expect("a page");
    let opens = |names: &[&str]| {
        let menu = NSMenu::new(main_thread());
        for name in names {
            let item = NSMenuItem::new(main_thread());
            item.setIdentifier(Some(&NSString::from_str(name)));
            menu.addItem(&item);
        }
        let at = view.convertPoint_toView(CGPoint::new(120.0, 100.0), None);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::RightMouseDown, at, NSEventModifierFlags::empty(), 0.0, w.window.windowNumber(), None, 0, 1, 1.0,
        )
        .expect("an event");
        view.willOpenMenu_withEvent(&menu, &event);
        menu
    };
    let first = |menu: &NSMenu| menu.itemAtIndex(0).expect("a line").title().to_string();
    let gave = |what: &str, want: fn(&Given) -> bool| {
        w.until(what, || w.heard(page, |n| matches!(n, News::Gives(it) if want(it))));
        w.clear();
    };
    let menu = opens(&["WKMenuItemIdentifierReload"]);
    assert_eq!(first(&menu), "Give this page to an agent");
    menu.performActionForItemAtIndex(0);
    gave("the page", |it| *it == Given::Page);
    let menu = opens(&["WKMenuItemIdentifierCopyImage"]);
    assert_eq!(first(&menu), "Give this image to an agent");
    menu.performActionForItemAtIndex(0);
    gave("the picture", |it| {
        matches!(it, Given::Picture(png) if png.starts_with(b"\x89PNG") && {
            // As large as it stands there, on a screen of one or two dots a point.
            let wide = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
            wide == 60 || wide == 120
        })
    });
    w.js(&room, "document.body.insertAdjacentHTML('beforeend', '<p id=mark>two words</p>'), getSelection().selectAllChildren(document.querySelector('#mark')), 1");
    let menu = opens(&["WKMenuItemIdentifierSearchWeb"]);
    assert_eq!(first(&menu), "Give these words to an agent");
    let words = |it: &Given| matches!(it, Given::Words(words) if words.trim() == "two words");
    let gives = |what: &str, does: &dyn Fn(), want: &dyn Fn(&Given) -> bool| {
        w.until(what, || {
            does();
            w.heard(page, |n| matches!(n, News::Gives(it) if want(it)))
        });
        w.clear();
    };
    gives("the words", &|| menu.performActionForItemAtIndex(0), &words);
    // The key gives what is marked, and else the page.
    gives("the words by the key", &|| w.pages.gives(page), &words);
    w.js(&room, "getSelection().removeAllRanges(), 1");
    gives("the page by the key", &|| w.pages.gives(page), &|it| *it == Given::Page);
}

fn what_the_menu_opens_is_a_tab_behind_and_what_it_keeps_comes_down() {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/opens");
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(400));
    let view = room.page().expect("a page");
    let (menu, item) = (NSMenu::new(main_thread()), NSMenuItem::new(main_thread()));
    item.setIdentifier(Some(&NSString::from_str("WKMenuItemIdentifierOpenLinkInNewWindow")));
    // In the place of the engine's own answer to it: after that it asks for a window.
    // SAFETY: a view answers this, and an event of no meaning.
    unsafe {
        item.setTarget(Some(&view));
        item.setAction(Some(objc2::sel!(stopLoading:)));
        menu.addItem(&item);
        let _: () = msg_send![&*view, willOpenMenu: &*menu, withEvent: &*objc2_app_kit::NSEvent::new()];
    }
    assert_eq!(item.title().to_string(), "Open Link in New Tab");
    menu.performActionForItemAtIndex(menu.indexOfItem(&item));
    w.start_js(&room, "document.querySelector('a').click()");
    w.hears(page, &News::Link { address: w.site.at("/me"), front: false });
    // The next one is asked for by the page itself again.
    w.clear();
    w.start_js(&room, "document.querySelector('a').click()");
    w.until("a page in front", || w.heard(page, |n| matches!(n, News::Opened { behind: false, .. })));
    // The engine gives what the menu keeps to whoever has this name for it.
    // SAFETY: a live view on its own thread.
    let ear = unsafe { view.UIDelegate() }.expect("who hears of it");
    let to = view.clone();
    let kept = RcBlock::new(move |it: std::ptr::NonNull<objc2_web_kit::WKDownload>| {
        // SAFETY: live objects of the engine.
        let _: () = unsafe { msg_send![&*ear, _webView: &*to, contextMenuDidCreateDownload: it.as_ref()] };
    });
    let url = objc2_foundation::NSURL::URLWithString(&NSString::from_str(&w.site.at("/whole-file"))).expect("a url");
    // SAFETY: a live view on its own thread.
    unsafe {
        view.startDownloadUsingRequest_completionHandler(&objc2_foundation::NSURLRequest::requestWithURL(&url), &kept);
    }
    w.hears(page, &News::Download { file: folder.join("rows.bin"), state: Download::Done });
}

/// A site with a proof that it wrote itself, by the system's own program. It ends with this.
struct Unproven {
    child: std::process::Child,
    port: u16,
}

impl Drop for Unproven {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

impl Unproven {
    fn new(folder: &std::path::Path, port: Option<u16>) -> Self {
        use std::process::{Command, Stdio};
        let port = port.unwrap_or_else(|| {
            std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port()
        });
        let quiet = |it: &mut Command| {
            it.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        };
        let mut makes = Command::new("/usr/bin/openssl");
        makes.args(
            "req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out it.pem -days 2 -subj /CN=localhost".split(' '),
        );
        quiet(&mut makes);
        assert!(makes.status().expect("openssl").success());
        let mut serves = Command::new("/usr/bin/openssl");
        serves.args(["s_server", "-www", "-key", "key.pem", "-cert", "it.pem", "-accept", &port.to_string()]);
        quiet(&mut serves);
        let child = serves.spawn().expect("a site");
        let there = || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !there() {
            assert!(std::time::Instant::now() < end, "the site does not start");
            std::thread::sleep(Duration::from_millis(50));
        }
        Self { child, port }
    }
}

fn a_site_that_proves_nothing_opens_when_the_person_says_so_and_only_as_it_was() {
    let (data, w) = world();
    let folder = data.path().join("site");
    std::fs::create_dir_all(&folder).expect("a folder");
    let site = Unproven::new(&folder, None);
    let at = format!("https://localhost:{}/", site.port);
    let page = w.open_as(Profile::Mine, "/words");
    let unproven = || w.heard(page, |n| *n == News::Unproven);
    w.clear();
    w.pages.go(page, &at);
    w.until("that it proves nothing", unproven);
    w.hears(page, &News::Failed("Couldn't load the page: the site's identity couldn't be verified.".into()));
    w.clear();
    w.pages.anyway(page);
    w.hears(page, &News::Loaded { ok: true });
    // The same address with another proof is a stranger again.
    let port = site.port;
    drop(site);
    let _other = Unproven::new(&folder, Some(port));
    w.clear();
    w.pages.afresh(page);
    w.until("that it proves nothing", unproven);
    // An agent has no such word to say.
    let its = w.open_as(ACCOUNT, "/words");
    w.clear();
    w.pages.go(its, &at);
    w.until("that it did not come", || w.heard(its, |n| matches!(n, News::Failed(_))));
    w.wait(Duration::from_millis(200));
    assert!(!w.heard(its, |n| *n == News::Unproven));
}

/// The agent thinks for longer than a page of nobody would stay awake, and nobody has the page open.
fn a_page_in_the_background_runs_at_full_speed_as_long_as_an_agent_has_it() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    w.does(page, r#"type("Note", "half a thou")"#);
    w.js(&room, "(drawn = rang = 0, saw = [], run = () => { drawn++; requestAnimationFrame(run) }, run(), \
                 setInterval(() => { rang++; const now = [document.visibilityState, document.hasFocus(), innerWidth, innerHeight].join(' '); now === saw.at(-1) || saw.push(now) }, 20), 1)");
    w.clear();
    w.pages.place(page, None);
    w.wait(Duration::from_secs(1));
    w.does(page, r#"press("Add")"#);
    let from = std::time::Instant::now();
    w.wait(Duration::from_secs(17));
    assert!(!w.heard(page, |n| matches!(n, News::Asleep(_) | News::Loading)));
    assert_eq!(w.does(page, r#"return read("Note") + read("css=#n")"#), "half a thou1");
    let most = from.elapsed().as_secs_f64();
    w.pages.place(page, room.place());
    let counts: Vec<f64> = w.js(&room, "drawn + ' ' + rang").split(' ').map(|n| n.parse().expect("a number")).collect();
    assert!(counts[0] > most * 40.0, "pictures in {most} s: {counts:?}");
    assert!(counts[1] > most * 35.0, "timers in {most} s: {counts:?}");
    let saw = w.js(&room, "saw.join(', ')");
    assert!(saw.contains("visible true 1280 800") && !saw.contains("hidden"), "{saw}");

    // Nobody has it any more, so it sleeps as every other.
    w.pages.place(page, None);
    w.pages.leave(page, w.agent);
    w.hears(page, &News::Asleep(true));
}

/// Who rests on the line of a page over the box sees it at once, also when it rests, and then only what changes.
fn a_page_that_one_rests_on_is_seen_and_one_that_sleeps_is_not_woken() {
    let (_data, w) = world();
    let page = w.open("/ticks");
    w.does(page, "look()");
    let pictures = || {
        let of = |(id, n): &(PageId, News)| match n {
            News::Before { jpeg, .. } if *id == page => Some(nova_pages::bytes(jpeg)),
            _ => None,
        };
        w.news.borrow().iter().filter_map(of).collect::<Vec<_>>()
    };
    w.wait(Duration::from_millis(500));
    assert!(pictures().is_empty(), "nobody rests there");
    w.pages.rests_on(page, true);
    w.until("a picture", || !pictures().is_empty());
    let bytes = pictures().remove(0);
    let picture = objc2_app_kit::NSBitmapImageRep::imageRepWithData(&objc2_foundation::NSData::with_bytes(&bytes))
        .expect("one that can be read");
    let (wide, high) = (picture.pixelsWide(), picture.pixelsHigh());
    assert!(wide >= 1200 && high * 8 == wide * 5, "{wide} by {high}");
    assert!(bytes.len() < 400_000, "{}", bytes.len());
    w.clear();
    w.wait(Duration::from_millis(1500));
    assert!(pictures().is_empty(), "nothing changed");
    w.pages.rests_on(page, false);
    w.pages.leave(page, w.agent);
    w.hears(page, &News::Asleep(true));
    w.clear();
    w.pages.rests_on(page, true);
    w.wait(Duration::from_millis(1000));
    assert!(pictures().is_empty(), "it sleeps, and shows what it showed");
    assert!(!w.heard(page, |n| *n == News::Asleep(false)));
}

/// Which page is heard is told, one press silences it and it plays on, and once it is closed nobody hears it.
fn a_page_says_that_it_is_heard_can_be_silenced_and_is_still_once_it_is_closed() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/sounds");
    w.pages.place(page, room.place());
    w.until("the page in its room", || room.page().is_some());
    let last = || {
        w.news.borrow().iter().rev().find_map(|(id, n)| match n {
            News::Sound { plays, silent } if *id == page => Some((*plays, *silent)),
            _ => None,
        })
    };
    assert_eq!(last(), None, "a page without a sound says nothing of it");
    w.does(page, r#"press("Play")"#);
    w.until("the sound", || last() == Some((true, false)));
    w.pages.silence(page, true);
    w.until("the word that it is silent", || last().is_some_and(|it| it.1));
    w.pages.silence(page, false);
    w.until("the word that it is heard", || last() == Some((true, false)));
    // Whoever still holds the view, as the system does for a while.
    let view = room.page().expect("the page");
    // SAFETY: a live view that knows this call.
    let plays = || -> bool { unsafe { msg_send![&*view, _isPlayingAudio] } };
    assert!(plays());
    w.pages.close(page);
    w.until("the end of the sound", || !plays());
}

/// The engine throws at nearly every call for a page that it has put to sleep. Here it did so without Nova.
fn what_the_engine_throws_ends_nothing() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    w.until("the page in its room", || room.page().is_some());
    let view = room.page().expect("the page");
    let nothing = RcBlock::new(|_: objc2::runtime::Bool| {});
    // SAFETY: a live view that knows this call.
    let _: () = unsafe { msg_send![&*view, _suspendPage: &*nothing] };
    w.wait(Duration::from_millis(300));

    w.clear();
    w.pages.go(page, &w.site.at("/count"));
    w.until("that it says so", || w.heard(page, |n| matches!(n, News::Failed(_))));
    w.pages.back(page);
    w.pages.forward(page);
    w.pages.reload(page);
    w.pages.afresh(page);
    w.pages.stop(page);
    w.pages.zoom(page, 1.5);
    w.pages.find(page, "words");
    w.pages.find_next(page, false);
    w.pages.near(&w.site.at(""));
    w.pages.keyboard(Some(page));
    w.pages.keyboard(None);
    let told = Rc::new(RefCell::new(0));
    let (one, other) = (told.clone(), told.clone());
    w.pages.picture(page, move |it| *one.borrow_mut() += usize::from(it.is_none()));
    w.pages.still(page, move |it| *other.borrow_mut() += usize::from(it.is_none()));
    w.until("both pictures to say no", || *told.borrow() == 2);
    // An agent hears it at once and not when its time is over.
    let slot = w.start(page, Want::Run { program: "return read()".into(), folder: None }, Duration::from_secs(20));
    let began = std::time::Instant::now();
    w.until("an answer", || slot.borrow().is_some());
    assert!(began.elapsed() < Duration::from_secs(10), "{:?} {:?}", began.elapsed(), slot.borrow());
    // Its own sleep, by a timer.
    w.pages.place(page, None);
    w.wait(Duration::from_secs(16));

    // SAFETY: as above.
    let _: () = unsafe { msg_send![&*view, _resumePage: &*nothing] };
    w.wait(Duration::from_millis(300));
    w.clear();
    w.pages.go(page, &w.site.at("/count"));
    w.hears(page, &News::Loaded { ok: true });
    // SAFETY: as above.
    let _: () = unsafe { msg_send![&*view, _suspendPage: &*nothing] };
    w.wait(Duration::from_millis(300));
    w.pages.close(page);
    w.open_as(Profile::Mine, "/words");
}

fn a_line_ahead_of_the_person_asks_for_nothing_and_is_the_one_they_use() {
    use crate::site::{NOVA, first_asked};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    let (_data, w) = world();
    // The engine ends the program when it wants something of a page that sleeps.
    let slept = w.open_as(Profile::Mine, "/words");
    w.hears(slept, &News::Asleep(true));
    let page = w.open_as(Profile::Mine, "/count");
    let listens = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let site = format!("http://{}", listens.local_addr().expect("an address"));
    // Each line, with the first thing that was asked on it.
    let lines = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let all = lines.clone();
    std::thread::spawn(move || {
        for mut stream in listens.incoming().flatten() {
            let all = all.clone();
            let which = all.lock().map(|mut all| (all.push(None), all.len() - 1).1).expect("the list");
            std::thread::spawn(move || {
                let asked = first_asked(&stream)?;
                all.lock().ok()?[which] = Some(asked);
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").ok()
            });
        }
    });
    let lines = || lines.lock().expect("the connection list").clone();
    w.pages.near(&site);
    w.until("a line", || lines().iter().any(|it| it.as_deref() != Some(NOVA)));
    w.wait(Duration::from_millis(500));
    let before = lines().len();
    w.clear();
    w.pages.go(page, &format!("{site}/there"));
    w.hears(page, &News::Loaded { ok: true });
    // Whose line it is shows when something was asked on it, and that can be seen late.
    w.until("who is on each line", || lines()[..before].iter().all(Option::is_some));
    let ahead: Vec<_> = lines()[..before].iter().flatten().filter(|it| *it != NOVA).cloned().collect();
    assert_eq!(ahead, ["/there"], "one line, nothing was asked on it before, and the page came on it");
}

fn a_page_lies_in_the_room_it_is_given_and_grows_with_it() {
    let (_data, w) = world();
    let room = Room::new(&w, [100.0, 50.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    assert!(room.page().is_none());
    w.pages.place(page, room.place());
    let size = "innerWidth + ' ' + innerHeight";
    w.until("its size", || w.js(&room, size) == "700 500");
    room.0.setFrameSize(CGSize { width: 420.0, height: 640.0 });
    w.until("its new size", || w.js(&room, size) == "420 640");
    w.pages.place(page, None);
    assert!(room.page().is_none(), "out of sight it lies in no room");
    w.pages.place(page, room.place());
    assert_eq!(w.js(&room, "document.title"), "/count", "it was not loaded anew");
    w.pages.close(page);
    assert!(room.page().is_none());
}

fn middle(w: &World, room: &Room, what: &str) -> (f64, f64) {
    let at = w.js(room, &format!("(r => (r.x + r.width / 2) + ' ' + (r.y + r.height / 2))(document.querySelector('{what}').getBoundingClientRect())"));
    let (x, y) = at.split_once(' ').expect("the middle of a control");
    (x.parse().expect("x"), y.parse().expect("y"))
}

fn press(w: &World, room: &Room, at: (f64, f64)) {
    w.mouse(room, NSEventType::LeftMouseDown, at);
    w.mouse(room, NSEventType::LeftMouseUp, at);
}

fn pictures(w: &World, page: PageId, room: &Room) {
    use base64::Engine;
    use std::{cell::RefCell, rc::Rc};
    let Some(folder) = std::env::var_os("NOVA_PICTURES") else { return };
    for color in ["light", "dark"] {
        assert_eq!(w.js(room, &format!("document.documentElement.style.colorScheme='{color}'")), color);
        let answer = Rc::new(RefCell::new(None));
        let to = answer.clone();
        w.pages.picture(page, move |out| *to.borrow_mut() = Some(out));
        w.until("the page's own picture", || answer.borrow().is_some());
        let png = answer.take().flatten().expect("a picture of the page");
        let bytes = base64::engine::general_purpose::STANDARD.decode(png).expect("image bytes");
        std::fs::write(std::path::Path::new(&folder).join(format!("webkit-{color}.png")), bytes).expect("save");
    }
}

fn an_empty_page_and_the_window_behind_it_stay_the_color_of_the_pane() {
    use objc2_app_kit::{NSColor, NSView};
    use objc2_core_graphics::CGColor;
    let (data, w) = world();
    let root = w.window.contentView().expect("content");
    root.setWantsLayer(true);
    let canvas = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let dark = |view: &NSView| {
        let layer = view.layer().expect("a layer under the page");
        let level = f64::from(nova_pages::ground()) / 255.0;
        let expected = NSColor::colorWithSRGBRed_green_blue_alpha(level, level, level, 1.0);
        // SAFETY: the layer owns this colour. Nothing changes it while we read.
        let fill = unsafe {
            let color: *const CGColor = objc2::msg_send![&*layer, backgroundColor];
            color.as_ref()
        };
        CGColor::equal_to_color(fill, Some(&expected.CGColor()))
    };
    // WebKit cannot create this page's store, so there is no view to obscure the background.
    w.pages.prepare_under();
    assert!(dark(&root), "no wall before the first slot");
    std::fs::create_dir(data.path().join("pages.txt")).expect("a folder in the way");
    let page = w.pages.open(ACCOUNT, &w.site.at("/count"));
    assert!(w.heard(page, |n| matches!(n, News::Failed(_))));
    w.pages.place_under(page, [40, 60, 750, 555], |_, _| true);
    let room = Room(root.subviews().firstObject().expect("the lower room"));
    assert_ne!(room.0, canvas.0);
    assert!(room.page().is_none());
    assert!(dark(&room.0), "the room of an empty page has not the ground of the window");
    assert!(dark(&root), "no wall behind the page");
    w.window.setContentSize(CGSize { width: 1080.0, height: 867.0 });
    assert!(dark(&room.0) && dark(&root));
    for grey in [33, 4, 17] {
        nova_pages::ground_is(grey);
        assert!(!dark(&room.0), "{grey}: it finds one that did not go along");
        w.pages.has_ground();
        assert!(dark(&room.0) && dark(&root), "{grey}: another look, and it goes along");
    }
    w.pages.close(page);
    assert_eq!(root.subviews().count(), 1);
    assert!(dark(&root), "no wall between pages");
    std::fs::remove_dir(data.path().join("pages.txt")).expect("make room for the store");
    let page = w.pages.open(ACCOUNT, &w.site.at("/count"));
    w.pages.place_under(page, [40, 60, 750, 555], |_, _| true);
    let live = Room(root.subviews().firstObject().expect("new room"));
    assert!(dark(&live.page().expect("a new page")), "wrong colour before the page paints");
    w.pages.close(page);
    assert!(!w.window.isVisible());
}

fn a_covered_link_gets_no_movement_from_the_tracking_area() {
    use block2::RcBlock;
    use objc2::runtime::NSObjectProtocol;
    use objc2_app_kit::NSTrackingAreaOptions;
    use std::{cell::Cell, rc::Rc};
    let data = Data::new();
    let w = World::with_pointer(data.path());
    assert!(!w.window.isVisible());
    let canvas = Room::new(&w, [0., 0., 1000., 800.]);
    let root = w.window.contentView().expect("content");
    let scale = w.window.backingScaleFactor();
    let frame = [100, 50, 700, 500].map(|v| (f64::from(v) * scale).round() as i32);
    let id = w.open_as(Profile::Mine, "/count");
    w.pages.place_under(id, frame, |_, _| true);
    let room = Room(root.subviews().firstObject().expect("lower room"));
    w.until("the page has a size", || w.js(&room, "innerWidth") == "700");
    let view = room.page().expect("a live page");
    assert_eq!(
        w.js(
            &room,
            r##"(() => {
        document.body.innerHTML='<a href="#notes" style="display:block;width:160px;height:80px">Notes</a>';
        window.over = window.last = 0;
        document.onmousemove = e => window.last = e.clientX;
        document.querySelector('a').onmousemove = () => over++;
        return 'ready';
    })()"##
        ),
        "ready"
    );
    let at = middle(&w, &room, "a");
    // Do not let the next exposed move replace the one being checked.
    let settled = || {
        let done = Rc::new(Cell::new(false));
        let mark = done.clone();
        let after = RcBlock::new(move || mark.set(true));
        assert!(view.respondsToSelector(sel!(_doAfterProcessingAllPendingMouseEvents:)));
        // SAFETY: the live view takes one block here, as it does for an agent's pointer.
        let _: () = unsafe { objc2::msg_send![&*view, _doAfterProcessingAllPendingMouseEvents: &*after] };
        w.until("all mouse moves", || done.get());
    };
    let tracked = |at| {
        let event = w.pointer(&room, NSEventType::MouseMoved, at);
        let mut sent = 0;
        for area in view.trackingAreas().iter().filter(|a| a.options().contains(NSTrackingAreaOptions::MouseMoved)) {
            let owner = area.owner().expect("a live observer");
            // SAFETY: every object receiving a tracking area must implement this selector.
            let listens: bool = unsafe { objc2::msg_send![&*owner, respondsToSelector: sel!(mouseMoved:)] };
            assert!(listens);
            // SAFETY: AppKit sends this message to owners registered for MouseMoved.
            let _: () = unsafe { objc2::msg_send![&*owner, mouseMoved: &*event] };
            sent += 1;
        }
        assert!(sent > 0, "no tracking area saw a move");
        settled();
    };
    let hover = "document.querySelector('a').matches(':hover')";
    tracked(at);
    w.until("the exposed link", || w.js(&room, "over > 0") == "true");
    assert_eq!(w.js(&room, hover), "true");
    tracked((500., 300.));
    w.until("away from the link", || w.js(&room, hover) == "false");
    let before = w.js(&room, "over");
    let cover = ((at.0 + 100.0) * scale, (at.1 + 50.0) * scale);
    w.pages.place_under(id, frame, move |x, y| (x - cover.0).abs() > 8. || (y - cover.1).abs() > 8.);
    let event = w.pointer(&room, NSEventType::MouseMoved, at);
    assert_eq!(root.hitTest(event.locationInWindow()), Some(canvas.0.clone()));
    tracked(at);
    let first = w.js(&room, "over");
    tracked((505., 300.));
    w.pages.keyboard(Some(id));
    view.mouseMoved(&event);
    settled();
    tracked((509., 300.));
    w.until("the move after direct delivery", || w.js(&room, "last == 509") == "true");
    let direct = w.js(&room, "over");
    tracked(at);
    let second = w.js(&room, "over");
    eprintln!("Link moves before cover {before}, tracking {first}, direct {direct}, tracking with focus {second}");
    tracked((510., 300.));
    w.until("the next exposed move", || w.js(&room, "last == 510") == "true");
    assert_eq!(w.js(&room, "over"), before, "tracking reached a covered link");
    assert_eq!(first, before);
    assert_eq!(second, before);
    assert_eq!(direct, before, "a direct move reached a covered link");
    w.pages.place_under(id, frame, |_, _| true);
    tracked(at);
    w.until("the link after closing the menu", || w.js(&room, "over") != before);
    let visible = w.js(&room, "over");
    assert_eq!(w.js(&room, hover), "true");
    w.pages.place_under(id, frame, move |x, y| (x - cover.0).abs() > 8. || (y - cover.1).abs() > 8.);
    settled();
    assert_eq!(w.js(&room, hover), "false", "the menu opened over a lit link");
    tracked((at.0 + 1., at.1 + 1.));
    assert_eq!(w.js(&room, "over"), visible, "the link lit up behind the menu");
    w.pages.close(id);
    assert!(!w.window.isVisible());
}

fn glass_lies_between_the_pages_and_the_picture_and_moves_at_once() {
    let (_data, w) = world();
    let canvas = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let root = w.window.contentView().expect("content");
    let scale = w.window.backingScaleFactor();
    let all = || -> Vec<String> {
        let name = |it: Retained<NSView>| match &it {
            it if **it == *canvas.0 => "picture".into(),
            it => it.class().name().to_string_lossy().into_owned(),
        };
        root.subviews().iter().map(name).collect()
    };
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place_under(page, [40, 60, 750, 555], |_, _| true);
    let without = all();
    let glass = |x: f64, there| Glass { room: [x, 40.0, 300.5, 200.0].map(|v| v * scale), corner: 16.0 * scale, there };
    w.pages.glass(&[glass(10.0, 0.4), glass(500.0, 1.0)]);
    let blurs = || root.subviews().iter().filter_map(|it| it.downcast::<NSVisualEffectView>().ok()).collect::<Vec<_>>();
    // A page that comes later does not come over it.
    let second = w.open_as(Profile::Mine, "/count");
    w.pages.place_under(second, [800, 60, 150, 555], |_, _| true);
    assert_eq!(
        all(),
        [
            "NovaPageHit",
            "NovaPageHit",
            "NSVisualEffectView",
            "NSVisualEffectView",
            "picture",
            "NovaPageHit",
            "NovaPageHit"
        ]
    );
    let looks = |it: &NSVisualEffectView| {
        let layer = it.layer().expect("its layer");
        // SAFETY: what a layer always answers, read on its own thread.
        let (corner, draws): (f64, CGRect) = unsafe {
            let all: Retained<NSArray<AnyObject>> = msg_send![&*layer, sublayers];
            (msg_send![&*layer, cornerRadius], msg_send![&*all.firstObject().expect("what it draws with"), frame])
        };
        assert_eq!(draws.size, it.frame().size, "it draws at its new size");
        let top = root.bounds().size.height - it.frame().origin.y - it.frame().size.height;
        (it.frame().origin.x, top, corner, (it.alphaValue() * 10.0).round() / 10.0)
    };
    assert_eq!(
        blurs().iter().map(|it| looks(it)).collect::<Vec<_>>(),
        [(10.0, 40.0, 16.0, 0.4), (500.0, 40.0, 16.0, 1.0)]
    );
    assert!(blurs().iter().all(|it| it.blendingMode() == NSVisualEffectBlendingMode::WithinWindow));
    // In the very same turn, not one later.
    w.pages.glass(&[Glass { room: [20.0, 40.0, 500.0, 300.0].map(|v| v * scale), corner: 0.0, there: 1.0 }]);
    assert_eq!(blurs().iter().map(|it| looks(it)).collect::<Vec<_>>(), [(20.0, 40.0, 0.0, 1.0)]);
    w.pages.glass(&[]);
    w.pages.close(second);
    assert_eq!(all(), without, "nothing is left of it");
    w.pages.close(page);
}

fn two_pages_below_the_window_each_keep_their_own_controls() {
    let (_data, w) = world();
    let _canvas = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let root = w.window.contentView().expect("content");
    let scale = w.window.backingScaleFactor();
    let dots = |room: [i32; 4]| room.map(|n| (f64::from(n) * scale).round() as i32);
    let left = w.open_as(Profile::Mine, "/count");
    let right = w.open_as(Profile::Mine, "/count");
    let pane = |x| {
        root.subviews().iter().map(Room).find(|v| v.page().is_some() && v.0.frame().origin.x == x).expect("a live view")
    };
    w.pages.place_under(left, dots([20, 70, 460, 400]), |_, _| true);
    w.pages.place_under(right, dots([510, 70, 460, 400]), |_, _| true);
    let (a, b) = (pane(20.), pane(510.));
    w.until("both panes", || [&a, &b].iter().all(|room| w.js(room, "innerWidth") == "460"));
    let add = |room| press(&w, room, middle(&w, room, "button"));
    add(&a);
    w.until("the first page", || w.js(&a, "n.textContent") == "1");
    assert_eq!(w.js(&b, "n.textContent"), "0");
    add(&b);
    w.until("the other page", || w.js(&b, "n.textContent") == "1");
    w.pages.place(left, None);
    assert!(a.page().is_none());
    assert_eq!(root.subviews().count(), 3);
    add(&b);
    w.until("the other page still works", || w.js(&b, "n.textContent") == "2");
    w.pages.place_under(left, dots([20, 70, 460, 400]), |_, _| true);
    let again = pane(20.);
    assert_eq!(w.js(&again, "n.textContent"), "1");
    w.pages.close(right);
    assert!(b.page().is_none());
    add(&again);
    w.until("the first page again", || w.js(&again, "n.textContent") == "2");
    w.pages.close(left);
    assert_eq!(root.subviews().count(), 1);
    assert!(!w.window.isVisible());
}

fn a_live_page_below_the_window_takes_only_uncovered_presses() {
    let (_data, w) = world();
    assert!(!w.window.isVisible());
    let root = w.window.contentView().expect("content");
    root.setWantsLayer(true);
    let material = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let canvas = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let initial = root.subviews().count();
    assert_eq!(initial, 2);
    let page = w.open_as(Profile::Mine, "/count");
    let scale = w.window.backingScaleFactor();
    let dots = |room: [i32; 4]| room.map(|n| (f64::from(n) * scale).round() as i32);
    let frame = dots([100, 50, 700, 500]);
    w.pages.place_under(page, frame, |_, _| true);
    let room = root.subviews().iter().map(Room).find(|v| v.page().is_some()).expect("a live view");
    w.until("the size of the page", || w.js(&room, "innerWidth + ' ' + innerHeight") == "700 500");
    let layer = |room: &Room| root.subviews().iter().position(|item| item == room.0).expect("in the window");
    assert!(layer(&material) < layer(&room), "the window's background covers the page");
    assert!(layer(&room) < layer(&canvas), "WebKit covers the window and its menus");
    assert_eq!(room.0.frame(), rect([100.0, 250.0, 700.0, 500.0]));
    w.window.setContentSize(CGSize { width: 1000.0, height: 860.0 });
    assert_eq!(room.0.frame(), rect([100.0, 310.0, 700.0, 500.0]), "the top edge of the pane did not move");
    w.window.setContentSize(CGSize { width: 1000.0, height: 800.0 });
    let at = middle(&w, &room, "button");
    press(&w, &room, at);
    w.until("the uncovered button", || w.js(&room, "n.textContent") == "1");
    let cover = ((at.0 + 100.0) * scale, (at.1 + 50.0) * scale);
    w.pages.place_under(page, frame, move |x, y| (x - cover.0).abs() > 8.0 || (y - cover.1).abs() > 8.0);
    let point = room.0.convertPoint_toView(objc2_core_foundation::CGPoint { x: at.0, y: 500.0 - at.1 }, None);
    assert_eq!(root.hitTest(point), Some(canvas.0.clone()), "the menu owns this press");
    press(&w, &room, at);
    assert_eq!(w.js(&room, "n.textContent"), "1", "the menu press reached the page");
    press(&w, &room, middle(&w, &room, "input"));
    w.until("the uncovered field", || w.js(&room, "document.activeElement.localName") == "input");
    w.key("h", 4, NSEventModifierFlags::empty());
    let field = "document.querySelector('input').value";
    w.until("typing", || w.js(&room, field) == "h");
    assert_eq!(w.js(&room, "n.textContent"), "1", "a menu press reached the button after typing");
    pictures(&w, page, &room);
    assert_eq!(w.js(&room, "n.textContent"), "1", "a menu press arrived late");
    w.pages.place_under(page, dots([33, 75, 416, 300]), |_, _| true);
    w.until("the resized page", || w.js(&room, "innerWidth + ' ' + innerHeight") == "416 300");
    assert_eq!(room.0.frame(), rect([33.0, 425.0, 416.0, 300.0]));
    assert_eq!(w.js(&room, field), "h");
    w.pages.place(page, None);
    assert_eq!(root.subviews().count(), initial, "no view or pointer target stays behind");
    assert!(room.page().is_none());
    w.pages.place_under(page, frame, |_, _| true);
    let back = root.subviews().iter().map(Room).find(|v| v.page().is_some()).expect("a page again");
    assert_eq!(w.js(&back, field), "h");
    w.pages.close(page);
    assert_eq!(root.subviews().count(), initial);
    assert!(!w.window.isVisible());
}

fn the_person_presses_and_types_in_it_and_the_window_hears_that() {
    let (_data, w) = world();
    let room = Room::new(&w, [100.0, 50.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    w.clear();
    press(&w, &room, middle(&w, &room, "button"));
    w.hears(page, &News::Focus(true));
    w.until("the press", || w.js(&room, "n.textContent") == "1");
    assert_eq!(w.js(&room, "document.querySelector('input').value"), "");
    press(&w, &room, middle(&w, &room, "input"));
    w.until("the caret", || w.js(&room, "document.activeElement.localName") == "input");
    w.key("h", 4, NSEventModifierFlags::empty());
    w.key("i", 34, NSEventModifierFlags::empty());
    w.until("the letters", || w.js(&room, "document.querySelector('input').value") == "hi");
    // The window takes the keyboard back when something of its own is typed into.
    w.pages.keyboard(Some(page));
    w.clear();
    w.pages.keyboard(None);
    w.hears(page, &News::Focus(false));
}

fn cookie(w: &World, room: &Room, name: &'static str) -> Option<Retained<NSHTTPCookie>> {
    let there: Rc<RefCell<Option<Retained<NSHTTPCookie>>>> = Rc::default();
    let into = there.clone();
    let block = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
        // SAFETY: the engine hands over a live list.
        let all = unsafe { all.as_ref() };
        *into.borrow_mut() = all.iter().find(|it| it.name().to_string() == name);
    });
    let view = room.page().expect("a page");
    // SAFETY: on the main thread.
    unsafe { view.configuration().websiteDataStore().httpCookieStore().getAllCookies(&block) };
    w.wait(Duration::from_millis(200));
    there.take()
}

/// Many sites sign in on the page that is there already, and no other page comes after that.
fn a_sign_in_without_another_page_lasts_too() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/onsite");
    w.pages.place(page, room.place());
    w.wait(Duration::from_secs(2));
    press(&w, &room, middle(&w, &room, "button"));
    w.until("the cookie", || cookie(&w, &room, "room").is_some());
    // SAFETY: a live view on its own thread.
    let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
    w.pages.close(page);
    w.until("that it lasts", || keeps_cookie(&w, &store, "room").is_some_and(|it| !it.isSessionOnly()));
}

/// The person closes Nova and does not mean to sign out.
fn a_sign_in_that_a_site_ends_with_the_browser_lasts() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/session");
    w.pages.place(page, room.place());
    w.until("the word", || w.heard(page, |n| matches!(n, News::Signed { .. })));
    // SAFETY: a live view on its own thread.
    let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
    let looks = || keeps_cookie(&w, &store, "auth_token").expect("the cookie");
    w.pages.sites(vec![(format!("127.0.0.1:{}", w.site.port), false)]);
    w.pages.go(page, &w.site.at("/home"));
    w.wait(Duration::from_secs(1));
    // The site can renew it as long as its page is there, so nobody else writes it.
    assert!(looks().isSessionOnly());
    w.pages.close(page);
    w.until("that it lasts", || !looks().isSessionOnly());
    let it = looks();
    let days = it.expiresDate().map_or(0.0, |ends| ends.timeIntervalSinceNow() / 86400.0);
    assert!(!it.isSessionOnly() && (29.0..31.0).contains(&days), "{days} days");
    // Else it is all as the site gave it.
    assert!(it.isHTTPOnly() && !it.isSecure());
    assert_eq!(
        (&*it.value().to_string(), &*it.domain().to_string(), &*it.path().to_string()),
        ("8c1", "127.0.0.1", "/")
    );
    assert_eq!(it.sameSitePolicy().map(|how| how.to_string()).as_deref(), Some("lax"));
}

fn novas_chords_never_reach_the_page() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/keys");
    w.pages.place(page, room.place());
    w.pages.keyboard(Some(page));
    w.until("the box", || w.js(&room, "document.activeElement.localName") == "input");
    w.clear();
    // With the comma come the settings.
    for (letter, place, number) in [("t", 17, 0x54), (",", 43, 0xbc)] {
        assert!(w.key(letter, place, NSEventModifierFlags::Command), "the window's chord is taken: {letter}");
        let chord = |n: &News| matches!(n, News::Chord { key, ctrl: true, shift: false, alt: false } if *key == number);
        w.until("the chord", || w.heard(page, chord));
    }
    // With the Ctrl key it is a letter that moves the caret, and with a plain key a letter.
    w.key("k", 40, NSEventModifierFlags::empty());
    w.until("a key", || w.js(&room, "out.textContent").contains("k+"));
    assert!(!w.js(&room, "out.textContent").contains('t'), "{}", w.js(&room, "out.textContent"));
    assert_eq!(w.news.borrow().iter().filter(|(_, n)| matches!(n, News::Chord { .. })).count(), 2);
}

/// The window turns its list slim with it. Where one writes, a page that knows bold words keeps it.
fn a_page_that_writes_bold_keeps_the_key_and_any_other_gives_it_back() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/keys");
    w.pages.place(page, room.place());
    // What a page leaves goes the way of every key, and the menu of the program is on it: here that takes a line away.
    let line = NSTextField::initWithFrame(NSTextField::alloc(main_thread()), rect([0.0, 0.0, 90.0, 20.0]));
    let (menu, sub, item) = (NSMenu::new(main_thread()), NSMenu::new(main_thread()), NSMenuItem::new(main_thread()));
    menu.addItem(&item);
    menu.setSubmenu_forItem(Some(&sub), &item);
    // SAFETY: a line knows how to go, and needs nothing for it.
    unsafe {
        let slim = sub.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str("Slim"),
            Some(sel!(removeFromSuperview)),
            &NSString::from_str("b"),
        );
        slim.setTarget(Some(&line));
    }
    NSApplication::sharedApplication(main_thread()).setMainMenu(Some(&menu));
    w.js(&room, "document.querySelector('input').remove(), document.body.insertAdjacentHTML('beforeend', '<p id=own contenteditable>Own words</p>'), \
        own.onkeydown = e => { if (e.key == 'b' && e.metaKey) { e.preventDefault(); document.execCommand('bold') } }, 'x'");
    for (writes, comes) in [
        ("own.focus(), getSelection().selectAllChildren(own), 'x'", false),
        ("own.onkeydown = null, own.blur(), 'x'", true),
    ] {
        w.window.contentView().expect("its view").addSubview(&line);
        w.pages.keyboard(Some(page));
        w.js(&room, writes);
        w.wait(Duration::from_millis(200));
        w.key("b", 11, NSEventModifierFlags::Command);
        w.wait(Duration::from_millis(500));
        // SAFETY: a live view.
        let came = unsafe { line.superview() }.is_none();
        let bold = w.js(&room, "own.innerHTML").contains("<b>");
        assert_eq!(
            (came, bold),
            (comes, true),
            "{writes}: {}",
            w.js(&room, "own.outerHTML + document.activeElement.id + out.textContent")
        );
    }
}

/// Another folder is another Nova.
fn a_sign_in_stays_in_its_folder() {
    let (data, elsewhere) = (Data::new(), Data::new());
    let w = World::new(data.path());
    let page = w.open_as(Profile::Mine, "/login");
    let said = w.does(page, r#"type("User", "ada"); type("Password", "x"); press("Sign in"); return read("css=#who")"#);
    assert_eq!(said, "who=ada");
    let w = World::new(elsewhere.path());
    let page = w.open_as(Profile::Mine, "/me");
    assert_eq!(w.does(page, r#"return read("css=#who")"#), "nobody");
}

fn words_are_found_counted_and_gone_through() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    // A word that a site cuts in two is still one, and what nobody sees is not found.
    w.js(&room, "document.body.insertAdjacentHTML('beforeend', '<div style=height:2000px></div><p>Blue fi<b>sh</b></p><p style=display:none>fish</p>')");
    w.pages.find(page, "FISH");
    w.hears(page, &News::Found { at: 1, of: 4 });
    w.pages.find_next(page, false);
    w.hears(page, &News::Found { at: 2, of: 4 });
    w.pages.find_next(page, true);
    w.clear();
    w.pages.find_next(page, true);
    w.hears(page, &News::Found { at: 4, of: 4 });
    w.until("it is in sight", || w.js(&room, "scrollY > 500") == "true");
    w.pages.find(page, "whale");
    w.hears(page, &News::Found { at: 0, of: 0 });
    w.js(&room, "document.body.insertAdjacentHTML('beforeend', '<p>Send it by e-mail</p>')");
    w.pages.find(page, "e-mail");
    w.hears(page, &News::Found { at: 1, of: 1 });
    // A path of a pattern is only words here.
    w.pages.find(page, "f.sh");
    w.clear();
    w.pages.find(page, "");
    w.until("the marks are gone", || w.js(&room, "CSS.highlights.size") == "0");
}

/// The menu as the engine makes it, without one on the screen.
fn marked_words_are_looked_for_in_nova() {
    let (_data, w) = world();
    // What is marked is known when it was drawn.
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    let view = room.page().expect("the page");
    let looks = |marks: &str, words: &str| {
        w.clear();
        w.js(&room, marks);
        let (menu, item) = (NSMenu::new(main_thread()), NSMenuItem::new(main_thread()));
        item.setTitle(&NSString::from_str("Search with Google"));
        // SAFETY: a name, an event of no meaning, and the menu that the engine would open.
        unsafe {
            let _: () = msg_send![&*item, setIdentifier: &*NSString::from_str("WKMenuItemIdentifierSearchWeb")];
            menu.addItem(&item);
            let event = objc2_app_kit::NSEvent::new();
            let _: () = msg_send![&*view, willOpenMenu: &*menu, withEvent: &*event];
        }
        assert_eq!(item.title().to_string(), "Search the web for this");
        // The line that gives the words to an agent stands above it.
        let line = menu.indexOfItem(&item);
        w.until(words, || {
            menu.performActionForItemAtIndex(line);
            w.heard(page, |n| *n == News::Looks(words.into()))
        });
    };
    looks("n.textContent = 'sea & salt', getSelection().selectAllChildren(n)", "sea & salt");
    looks("i = document.querySelector('input'), i.value = 'in a field', i.focus(), i.select()", "in a field");
}

fn what_a_page_asks_waits_for_the_person() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/asks");
    w.pages.place(page, room.place());
    let press = |n: usize| w.start_js(&room, &format!("document.querySelectorAll('button')[{n}].click()"));
    let asks = |words: &str, choice, text: Option<&str>| {
        News::Asks(Some(Dialog { words: words.into(), choice, text: text.map(Into::into) }))
    };
    press(0);
    w.hears(page, &asks("Delete it?", true, None));
    w.pages.answer(page, true, None);
    w.hears(page, &News::Asks(None));
    assert_eq!(w.js(&room, "out.textContent"), "Deleted");
    w.clear();
    press(0);
    w.hears(page, &asks("Delete it?", true, None));
    w.pages.answer(page, false, None);
    assert_eq!(w.js(&room, "out.textContent"), "Kept");
    press(1);
    w.hears(page, &asks("Your name?", true, Some("Bob")));
    w.pages.answer(page, true, Some("Ada"));
    assert_eq!(w.js(&room, "out.textContent"), "Hello Ada");
    w.start_js(&room, "alert('Read this')");
    w.hears(page, &asks("Read this", false, None));
    // It closes with a question open, and nothing breaks.
    w.pages.close(page);
    w.wait(Duration::from_millis(200));
}

/// Only a no is given here: after a yes the engine would ask this Mac where it stands.
fn a_site_asks_me_before_it_knows_where_i_am() {
    // The engine asks for nobody who cannot see the page, and nobody sees a window while the screen is off.
    windows_are_seen(true);
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/wants");
    w.pages.place(page, room.place());
    let wish = News::Wishes(Some(Wish { origin: format!("http://127.0.0.1:{}", w.site.port), what: May::Place }));
    let asks = || w.start_js(&room, "document.querySelector('button').click()");
    w.clear();
    asks();
    w.hears(page, &wish);
    assert!(!w.heard(page, |n| matches!(n, News::Title(t) if t.starts_with("place"))), "it waits for me");
    w.pages.allow(page, false);
    w.hears(page, &News::Wishes(None));
    w.hears(page, &News::Title("place 1 1".into()));
    // Who leaves the page leaves no question behind.
    w.clear();
    w.pages.reload(page);
    w.hears(page, &News::Loaded { ok: true });
    asks();
    w.hears(page, &wish);
    w.pages.go(page, &w.site.at("/words"));
    w.hears(page, &News::Wishes(None));
    // A page that an agent has is told no, and nobody is asked.
    w.pages.close(page);
    let its = w.open("/wants");
    w.pages.place(its, room.place());
    w.clear();
    w.does(its, r#"press("Where")"#);
    w.hears(its, &News::Title("place 1 1".into()));
    assert!(!w.heard(its, |n| matches!(n, News::Wishes(Some(_)))));
}

/// The engine refuses a frame that its page does not let near the microphone, and nobody is asked, as when the Mac has it shut.
/// So no test here comes near the real one.
fn a_page_that_is_refused_the_microphone_says_so_to_nova() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    for (path, what, not) in [("/refused#audio", May::Hear, May::See), ("/refused#video", May::See, May::Hear)] {
        let page = w.open_as(Profile::Mine, "/words");
        w.pages.place(page, room.place());
        w.until("the page in its room", || room.page().is_some());
        let view = room.page().expect("the page");
        // In Nova a page has a microphone to ask for. In this bare program the engine may leave `navigator.mediaDevices` out,
        // and then no page asks at all.
        // SAFETY: a live view, and its preferences know this call.
        let _: () = unsafe { msg_send![&*view.configuration().preferences(), _setMediaDevicesEnabled: true] };
        w.pages.place(page, None);
        w.clear();
        w.pages.go(page, &w.site.at(path));
        w.until("the page to load", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
        // The engine answers only a page that is seen, and here that is one that an agent works on.
        w.does(page, r#"return read("css=#in")"#);
        w.until(path, || w.heard(page, |n| *n == News::Refused(what)));
        assert!(!w.heard(page, |n| *n == News::Refused(not)), "{path}");
        w.pages.close(page);
    }
}

/// What sites ask before they offer one, in the page and in a frame of another site, where some keep their sign-in.
fn a_site_hears_that_there_are_no_passkeys_and_can_still_ask_for_one() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/passkeys");
    let says = |who: &str| {
        w.until(who, || w.site.asked().iter().any(|it| it.contains(&format!("/passkeys-{who}"))));
        w.site.asked().into_iter().find(|it| it.contains(&format!("/passkeys-{who}"))).unwrap_or_default()
    };
    for who in ["page", "frame"] {
        let said = says(who);
        assert!(said.contains("asks=function,function"), "what asks for one is there: {said}");
        assert!(said.contains("here=false,false"), "{said}");
        // Of a system that has no such list nothing is said, and one that has it says the same.
        assert!(said.contains("yes=none"), "{said}");
    }
    w.pages.close(page);
}

fn a_page_that_is_left_with_words_in_it_asks_first() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    w.js(&room, "(onbeforeunload = (e) => e.preventDefault(), document.querySelector('input').focus())");
    // Only one that the person used may hold them back.
    w.mouse(&room, NSEventType::LeftMouseDown, (100.0, 20.0));
    w.mouse(&room, NSEventType::LeftMouseUp, (100.0, 20.0));
    w.pages.keyboard(Some(page));
    w.key("x", 7, NSEventModifierFlags::empty());
    w.wait(Duration::from_millis(300));
    let words = "Leave this page? What you typed may be lost.".to_owned();
    let asks = News::Asks(Some(Dialog { words, choice: true, text: None }));
    w.clear();
    w.pages.go(page, &w.site.at("/words"));
    w.hears(page, &asks);
    w.pages.answer(page, false, None);
    w.wait(Duration::from_millis(300));
    assert_eq!(w.js(&room, "document.title"), "/count", "it stays");
    w.hears(page, &News::Loaded { ok: false });
    w.wait(Duration::from_millis(800));
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_))), "I said so myself");
    let at =
        w.news.borrow().iter().rev().find_map(|(_, n)| if let News::Address(it) = n { Some(it.clone()) } else { None });
    assert_eq!(at, Some(w.site.at("/count")), "and that is where it is");
    w.clear();
    w.pages.go(page, &w.site.at("/words"));
    w.hears(page, &asks);
    w.pages.answer(page, true, None);
    w.hears(page, &News::Title("/words".into()));
}

fn a_form_of_three_pages_keeps_what_i_wrote_when_i_go_back_and_forward() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/step?1");
    w.pages.place(page, room.place());
    let writes = |n: u32| w.js(&room, &format!("(i.value = 'name {n}', t.value = 'note {n}', s.value = 'Two', 'x')"));
    let there = |n: u32| {
        let is = format!("?{n} name {n} note {n} Two");
        w.until(&is, || w.js(&room, "[location.search, i.value, t.value, s.value].join(' ')") == is);
    };
    let goes = |n: u32| {
        // As a link of the site does it.
        w.start_js(&room, &format!("location.href = '/step?{n}'"));
        w.until("the next page", || w.js(&room, "location.search + document.readyState") == format!("?{n}complete"));
    };
    writes(1);
    goes(2);
    writes(2);
    goes(3);
    writes(3);
    w.pages.back(page);
    there(2);
    w.pages.back(page);
    there(1);
    w.pages.forward(page);
    there(2);
    w.pages.forward(page);
    there(3);
}

/// A tab goes into a window of its own, and nothing of it begins again.
fn a_page_goes_into_another_window_as_it_is() {
    let (data, w) = world();
    let other = World::new(data.path());
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    // From the site of the other one, which is still there when this one is gone.
    let page = w.pages.open(Profile::Mine, &other.site.at("/words"));
    w.hears(page, &News::Loaded { ok: true });
    w.pages.place(page, room.place());
    w.clear();
    w.pages.go(page, &other.site.at("/step?1"));
    w.hears(page, &News::Loaded { ok: true });
    let set =
        "(i.value = 'half a name', document.body.style.height = '4000px', scrollTo(0, 900), window.stays = 'yes', 'x')";
    assert_eq!(w.js(&room, set), "x");
    w.until("where one reads", || w.js(&room, "scrollY") == "900");
    let is = "[i.value, scrollY, window.stays, document.cookie].join(' ')";
    let was = w.js(&room, is);
    let runs = program(&room);

    assert!(w.pages.hands(page, &other.pages));
    assert!(room.page().is_none(), "nothing of it stays");
    assert!(w.pages.at(page).is_none() && other.pages.at(page).is_some());
    let there = Room::new(&other, [0.0, 0.0, 500.0, 400.0]);
    other.pages.place(page, there.place());
    assert_eq!(other.js(&there, is), was);
    assert_eq!(program(&there), runs, "the same program draws it");
    // What it does now is heard there, and not in the window it came from.
    (w.clear(), other.clear());
    other.js(&there, "(document.title = 'There', 'x')");
    other.hears(page, &News::Title("There".into()));
    assert!(w.news.borrow().iter().all(|it| it.0 != page));
    // The first window closes, and the page works on.
    drop(room);
    drop(w);
    assert_eq!(other.js(&there, is), was);
    other.pages.back(page);
    other.hears(page, &News::Title("/words".into()));
}

fn a_page_that_an_agent_has_stays_in_its_window() {
    let (data, w) = world();
    let other = World::new(data.path());
    let page = w.open_as(ACCOUNT, "/words");
    // Whatever it does there, the page is its own from then on.
    w.look(page, false);
    assert!(!w.pages.hands(page, &other.pages));
    assert!(w.pages.at(page).is_some());
    w.pages.give_back(page);
    assert!(w.pages.hands(page, &other.pages));
}

/// Whether the engine's own words for the way back say that one stands so far down: across and down, as it writes both.
fn stands_at(room: &Room, down: i32) -> bool {
    let view = room.page().expect("it is there");
    // SAFETY: a live view, on its own thread.
    let state = unsafe { view.interactionState() }.and_then(|it| it.downcast::<NSData>().ok()).expect("its way back");
    let place = [0i32.to_le_bytes(), down.to_le_bytes()].concat();
    state.to_vec().windows(8).any(|it| it == place)
}

fn a_tab_that_was_closed_by_mistake_has_its_way_back() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    w.clear();
    w.pages.go(page, &w.site.at("/keeps"));
    w.hears(page, &News::Loaded { ok: true });
    w.js(&room, "scrollTo(0, 1200)");
    // The page says where it stands a moment later, and on a computer that is full that takes its time.
    w.until("the engine knows where one reads", || stands_at(&room, 1200));
    let was = w.pages.was(page).expect("it is there");
    w.pages.close(page);
    let page = w.pages.open_again(Profile::Mine, &w.site.at("/keeps"), was);
    w.pages.place(page, room.place());
    w.hears(page, &News::Loaded { ok: true });
    w.until("where it was", || w.js(&room, "scrollY") == "1200");
    w.hears(page, &News::CanGo { back: true, forward: false });
    w.pages.back(page);
    w.hears(page, &News::Title("/words".into()));
    // One that stands for what was sent would send it twice.
    w.pages.close(page);
    let page = w.open_as(Profile::Mine, "/form");
    w.pages.place(page, room.place());
    w.clear();
    let sent = "(document.querySelector('[name=mail]').value = 'a@example.org', document.forms[0].submit(), 'x')";
    assert_eq!(w.js(&room, sent), "x");
    w.hears(page, &News::Loaded { ok: true });
    assert!(w.pages.was(page).is_none());
}

fn a_page_that_hangs_says_so_and_ends_when_i_load_it_again() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    w.pages.keyboard(Some(page));
    let presses = || {
        w.wait(Duration::from_millis(300));
        w.key("x", 7, NSEventModifierFlags::empty());
    };
    w.start_js(&room, "const end = performance.now() + 6000; while (performance.now() < end);");
    presses();
    w.hears(page, &News::Hangs(true));
    w.hears(page, &News::Hangs(false));
    // And one that never ends.
    w.clear();
    w.start_js(&room, "for (;;);");
    presses();
    w.hears(page, &News::Hangs(true));
    w.clear();
    w.pages.reload(page);
    w.hears(page, &News::Hangs(false));
    w.hears(page, &News::Loaded { ok: true });
    assert_eq!(w.js(&room, "n.textContent"), "0");
    // Another address is a way out of it too.
    w.start_js(&room, "for (;;);");
    presses();
    w.hears(page, &News::Hangs(true));
    w.clear();
    w.pages.go(page, &w.site.at("/words"));
    w.hears(page, &News::Title("/words".into()));
}

fn two_downloads_in_flight_get_their_own_names() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let pages = [w.open_as(Profile::Mine, "/loads"), w.open_as(Profile::Mine, "/loads")];
    let files = [folder.join("big.bin"), folder.join("big (2).bin")];
    for (page, file) in pages.into_iter().zip(&files) {
        w.pages.go(page, &w.site.at("/big"));
        w.until("a download", || w.heard(page, |n| matches!(n, News::Download { .. })));
        assert!(w.heard(page, |n| *n == News::Download { file: file.clone(), state: Download::Started }));
    }
    for (page, file) in pages.into_iter().zip(files) {
        w.hears(page, &News::Download { file, state: Download::Done });
    }
}

fn afresh_it_loads_without_what_was_kept_and_saved_it_is_a_file() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/keeps-half");
    let halves = || w.site.asked().iter().filter(|it| it.contains("/half")).count();
    let loads = |does: &dyn Fn()| {
        w.clear();
        does();
        w.until("the page to load", || w.heard(page, |n| matches!(n, News::Loaded { ok: true })));
        halves()
    };
    assert_eq!(halves(), 1);
    assert_eq!(loads(&|| w.pages.reload(page)), 1, "what is kept is good for an hour");
    assert_eq!(loads(&|| w.pages.afresh(page)), 2);
    w.clear();
    w.pages.save(page);
    w.until("the file", || w.heard(page, |n| matches!(n, News::Download { state: Download::Done, .. })));
    let file = std::fs::read_dir(&folder).expect("a folder").next().expect("a file").expect("its name").path();
    assert!(std::fs::read_to_string(file).expect("its words").contains("<p>Whole</p>"));
}

fn a_file_comes_down_and_never_over_another() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/loads");
    let come = |page, file: std::path::PathBuf| {
        w.pages.go(page, &w.site.at("/file"));
        w.hears(page, &News::Download { file: file.clone(), state: Download::Started });
        w.hears(page, &News::Download { file: file.clone(), state: Download::Done });
        assert_eq!(std::fs::read_to_string(&file).expect("its words"), "a,b\n1,2\n");
        // The system warns before it opens what came from the web.
        let mark = std::process::Command::new("xattr").arg(&file).output().expect("xattr");
        assert!(String::from_utf8_lossy(&mark.stdout).contains("com.apple.quarantine"), "{file:?}");
    };
    come(page, folder.join("numbers.csv"));
    come(page, folder.join("numbers (2).csv"));
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_))), "the page itself is still there");
    let page = w.open_as(ACCOUNT, "/loads");
    come(page, data.path().join("downloads").join(Uuid::from_u128(1).to_string()).join("numbers.csv"));
}

fn a_link_with_cmd_or_the_middle_button_leaves_the_page_where_it_is() {
    use NSEventModifierFlags as Held;
    use NSEventType as Event;
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/links");
    w.pages.place(page, room.place());
    w.until("the links", || w.js(&room, "document.links.length.toString()") == "2");
    let presses = [
        (false, Held::Command, 50.0, "/one", true),
        (true, Held::empty(), 250.0, "/two", true),
        (false, Held::Command | Held::Shift, 250.0, "/two", false),
        (true, Held::Shift, 50.0, "/one", false),
    ];
    let opened = || {
        w.news
            .borrow()
            .iter()
            .filter_map(|(from, n)| match n {
                News::Link { address, front } if *from == page => Some((address.clone(), !*front)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (i, (middle, held, y, link, behind)) in presses.into_iter().enumerate() {
        let pair = if middle {
            [Event::OtherMouseDown, Event::OtherMouseUp]
        } else {
            [Event::LeftMouseDown, Event::LeftMouseUp]
        };
        for kind in pair {
            w.mouse_with(&room, kind, (50.0, y), held);
        }
        w.until("the page or a new tab", || {
            opened().len() > i
                || w.heard(page, |n| matches!(n, News::Opened { .. }))
                || w.js(&room, "location.pathname") != "/links"
        });
        assert!(!w.heard(page, |n| matches!(n, News::Opened { .. })), "press {i} created a separate window");
        assert_eq!(w.js(&room, "location.pathname"), "/links", "press {i}");
        assert_eq!(opened().len(), i + 1);
        assert_eq!(opened()[i], (w.site.at(link), behind), "press {i}");
    }
}

fn modified_clicks_on_account_links_open_behind_unless_shift_is_held() {
    use NSEventModifierFlags as Held;
    use NSEventType as Event;
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(ACCOUNT, "/links");
    w.pages.place(page, room.place());
    w.until("the links", || w.js(&room, "document.links.length.toString()") == "2");
    for (middle, held, behind) in [
        (false, Held::Command, true),
        (true, Held::empty(), true),
        (false, Held::Command | Held::Shift, false),
        (true, Held::Shift, false),
        (false, Held::empty(), false),
    ] {
        w.clear();
        let pair = if middle {
            [Event::OtherMouseDown, Event::OtherMouseUp]
        } else {
            [Event::LeftMouseDown, Event::LeftMouseUp]
        };
        for kind in pair {
            w.mouse_with(&room, kind, (50.0, 250.0), held);
        }
        w.until("the new page", || w.heard(page, |n| matches!(n, News::Opened { .. } | News::Link { .. })));
        assert!(
            w.heard(page, |n| matches!(n, News::Opened { address, behind: b, .. }
            if *address == w.site.at("/two") && *b == behind)),
            "middle {middle}, held {held:?}"
        );
        assert!(!w.heard(page, |n| matches!(n, News::Link { .. })));
    }
}

fn a_new_window_is_one_that_its_opener_can_talk_to() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/opens");
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(400));
    assert!(!w.heard(page, |n| matches!(n, News::Opened { .. })), "one that nobody asked for stays shut");
    let at =
        w.js(&room, "(r => (r.x + 10) + ' ' + (r.y + 10))(document.querySelector('button').getBoundingClientRect())");
    let (x, y) = at.split_once(' ').expect("two numbers");
    let at = (x.parse().expect("a number"), y.parse().expect("a number"));
    w.mouse(&room, NSEventType::LeftMouseDown, at);
    w.mouse(&room, NSEventType::LeftMouseUp, at);
    w.hears(page, &News::Title("signed in".into()));
    let news = w.news.borrow();
    let new = news
        .iter()
        .find_map(|(_, n)| if let News::Opened { page, address, .. } = n { Some((*page, address)) } else { None });
    let (new, address) = new.expect("a page");
    assert_eq!(*address, w.site.at("/child"));
    assert_ne!(new, page);
    assert_eq!(
        [page, new].map(|it| w.pages.weighs(it)),
        [None; 2],
        "one program draws both, and its number is of neither"
    );
}

fn a_page_says_what_it_weighs() {
    let (_data, w) = world();
    let [one, two] = ["/count", "/words"].map(|at| w.open_as(Profile::Mine, at));
    let megabyte = 1 << 20;
    for page in [one, two] {
        let it = w.pages.weighs(page).expect("each has a program of its own");
        assert!((megabyte..4096 * megabyte).contains(&it), "{it}");
    }
    w.pages.close(one);
    assert_eq!(w.pages.weighs(one), None);
}

fn a_page_that_dies_comes_back_and_one_that_keeps_dying_stays_down() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    for back in [true, true, false] {
        w.clear();
        w.kill(&room);
        w.hears(page, &News::Died { words: "This page stopped.".into(), back });
        if back {
            w.hears(page, &News::Loaded { ok: true });
            assert_eq!(w.js(&room, "document.title"), "/count");
        }
    }
    w.wait(Duration::from_millis(300));
    w.clear();
    w.pages.reload(page);
    w.hears(page, &News::Loaded { ok: true });
}

/// It typed there and thinks, or works elsewhere, when the program of the page ends.
fn an_agent_hears_that_what_it_typed_is_gone_with_the_program_of_the_page() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    w.does(page, r#"type("Note", "kept nowhere")"#);
    w.clear();
    w.kill(&room);
    w.hears(page, &News::Loaded { ok: true });
    assert!(w.does(page, r#"return read("Note")"#).contains("What you did on it is gone"));
    assert_eq!(w.does(page, r#"return read("Note")"#), "", "once is enough");
}

/// Where there is memory a tab that I go back to need not load, and when there is none any more the oldest go.
fn with_memory_to_spare_every_tab_stays_as_it_is() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let tabs: Vec<_> = (0..8).map(|_| w.open_as(Profile::Mine, "/me")).collect();
    tabs.iter().for_each(|id| w.hears(*id, &News::Asleep(true)));
    w.wait(Duration::from_millis(500));
    w.clear();
    w.pages.place(tabs[0], room.place());
    w.hears(tabs[0], &News::Asleep(false));
    w.wait(Duration::from_millis(500));
    assert!(!w.heard(tabs[0], |n| matches!(n, News::Loading)), "it was still there");
    w.pages.has_memory(crate::world::full);
    w.clear();
    w.pages.place(tabs[0], None);
    w.hears(tabs[0], &News::Asleep(true));
    // The ones used longest ago go first, one after the other.
    w.until("the agent closed", || w.pages.weighs(tabs[1]).is_none());
    w.pages.place(tabs[1], room.place());
    w.hears(tabs[1], &News::Loading);
}

fn a_file_on_the_way_back_of_a_page_that_was_put_away_keeps_to_its_folder() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let here = std::env::current_exe().expect("this program");
    let data = tempfile::tempdir_in(here.parent().expect("its folder")).expect("a folder");
    let work = data.path().join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    std::fs::write(data.path().join("secret.js"), "saw += ' script'").expect("a file");
    std::fs::write(work.join("in.js"), "saw += ' its script'").expect("a file");
    std::os::unix::fs::symlink("../secret.js", work.join("out.js")).expect("a link");
    let page = "<script>saw = 'saw'</script><script src=in.js></script><script src=out.js></script><script src=../secret.js></script>
                <script>document.title = saw</script>";
    std::fs::write(work.join("page.html"), page).expect("a file");
    let id = w.pages.open(Profile::Mine, &format!("file://{}/page.html", work.display()));
    let says = |it: &str| w.heard(id, |n| *n == News::Title(it.into()));
    w.until("the file", || says("saw its script"));
    w.pages.go(id, &w.site.at("/one"));
    w.until("a page of the web", || says("/one"));
    w.hears(id, &News::Asleep(true));
    let others: Vec<_> = (0..6).map(|_| w.open_as(Profile::Mine, "/me")).collect();
    others.iter().for_each(|id| w.hears(*id, &News::Asleep(true)));
    w.clear();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(id, room.place());
    w.hears(id, &News::Loaded { ok: true });
    assert!(w.heard(id, |n| matches!(n, News::Loading)), "it was put away");
    w.pages.back(id);
    w.until("the file again", || w.heard(id, |n| matches!(n, News::Title(it) if it.starts_with("saw"))));
    assert!(says("saw its script"));
}

fn many_sleeping_pages_are_put_away_and_come_back_as_they_were() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let seat = |page| w.pages.place(page, room.place());
    let kept = w.open_as(Profile::Mine, "/words");
    seat(kept);
    w.clear();
    w.pages.go(kept, &w.site.at("/keeps"));
    w.hears(kept, &News::Loaded { ok: true });
    let who = w.js(&room, "out.textContent");
    w.js(&room, "scrollTo(0, 1200)");
    w.wait(Duration::from_millis(300));
    w.pages.place(kept, None);
    // The others are used after it, and the last three stay.
    w.hears(kept, &News::Asleep(true));
    let typed = w.open_as(Profile::Mine, "/count");
    seat(typed);
    w.js(&room, "document.querySelector('input').focus()");
    w.pages.keyboard(Some(typed));
    w.key("x", 7, NSEventModifierFlags::empty());
    w.until("the letter", || w.js(&room, "document.querySelector('input').value") == "x");
    w.pages.keyboard(None);
    w.pages.place(typed, None);
    let others: Vec<_> = (0..5).map(|_| w.open_as(Profile::Mine, "/me")).collect();
    let asleep = |id| w.heard(id, |n| *n == News::Asleep(true));
    for id in [kept, typed].iter().chain(&others) {
        w.hears(*id, &News::Asleep(true));
    }
    assert!([kept, typed].iter().chain(&others).all(|id| asleep(*id)));
    assert!(w.pages.loses_nothing(kept) && others.iter().all(|id| w.pages.loses_nothing(*id)));
    assert!(!w.pages.loses_nothing(typed), "words that were not sent");
    w.clear();
    seat(typed);
    assert_eq!(w.js(&room, "document.querySelector('input').value"), "x");
    assert!(!w.heard(typed, |n| matches!(n, News::Loaded { .. })), "what was typed into is never put away");
    w.pages.place(typed, None);
    seat(kept);
    w.hears(kept, &News::Asleep(false));
    w.hears(kept, &News::Loaded { ok: true });
    assert_eq!(w.js(&room, "out.textContent"), who, "what the site keeps for this page");
    w.until("where it was", || w.js(&room, "scrollY") == "1200");
    w.pages.back(kept);
    w.hears(kept, &News::Title("/words".into()));
    w.pages.forward(kept);
    w.hears(kept, &News::Title("/keeps".into()));
}

/// With memory enough for all, so that nothing else ends its program.
fn a_page_whose_tab_went_by_itself_ends_its_program_and_keeps_its_way_back() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.go(page, &w.site.at("/keeps"));
    w.hears(page, &News::Title("/keeps".into()));
    w.pages.put_away(page);
    assert!(!w.pages.loses_nothing(page), "it is awake");
    w.hears(page, &News::Asleep(true));
    w.pages.put_away(page);
    w.until("the end of its program", || w.pages.weighs(page).is_none());
    w.clear();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(page, room.place());
    w.hears(page, &News::Loaded { ok: true });
    w.pages.back(page);
    w.hears(page, &News::Title("/words".into()));
}

fn a_sleeping_page_does_what_it_is_told_and_may_be_closed() {
    let (_data, w) = world();
    let pages: Vec<_> = (0..5).map(|_| w.open_as(Profile::Mine, "/words")).collect();
    let [goes, again, looks, shows, shut] = pages[..] else { unreachable!() };
    for &id in &pages {
        w.hears(id, &News::Asleep(true));
    }
    w.clear();
    w.pages.go(goes, &w.site.at("/count"));
    w.hears(goes, &News::Asleep(false));
    w.hears(goes, &News::Address(w.site.at("/count")));
    w.hears(goes, &News::Loaded { ok: true });
    w.pages.reload(again);
    w.hears(again, &News::Loaded { ok: true });
    w.pages.find(looks, "nowhere to be found");
    w.hears(looks, &News::Found { at: 0, of: 0 });
    let picture = std::rc::Rc::new(std::cell::Cell::new(false));
    let came = picture.clone();
    w.pages.picture(shows, move |png| came.set(png.is_some()));
    w.until("the picture", || picture.get());
    w.pages.close(shut);
    // Out of sight still, so they sleep again.
    w.until("their sleep", || [goes, again, looks].iter().all(|id| w.heard(*id, |n| *n == News::Asleep(true))));
}

/// The engine throws at each of these for a page that sleeps, and then nothing came of them.
fn a_sleeping_page_wakes_for_what_cannot_wait_and_keeps_the_rest_for_later() {
    let (data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    w.pages.downloads_into(&data.path().join("down"));
    let pages: Vec<_> = (0..5).map(|_| w.open_as(Profile::Mine, "/words")).collect();
    let [afresh, saves, gives, later, stops] = pages[..] else { unreachable!() };
    pages.iter().for_each(|id| w.hears(*id, &News::Asleep(true)));
    w.wait(Duration::from_millis(500));
    w.clear();
    // Neither its size nor its sound is worth a program that runs, and nothing loads that could be stopped.
    w.pages.zoom(later, 1.5);
    w.pages.silence(later, true);
    w.pages.stop(stops);
    w.hears(later, &News::Sound { plays: false, silent: true });
    w.wait(Duration::from_millis(500));
    assert!(![later, stops].iter().any(|id| w.heard(*id, |n| *n == News::Asleep(false))), "they sleep on");
    w.pages.afresh(afresh);
    w.hears(afresh, &News::Loaded { ok: true });
    w.pages.save(saves);
    w.until("the file", || w.heard(saves, |n| matches!(n, News::Download { state: Download::Done, .. })));
    w.pages.gives(gives);
    w.hears(gives, &News::Gives(Given::Page));
    for id in [afresh, saves, gives] {
        assert!(w.heard(id, |n| *n == News::Asleep(false)), "it woke for that");
    }
    // Whoever comes back to it finds it as they said.
    let room = Room::new(&w, [0.0, 0.0, 600.0, 450.0]);
    w.pages.place(later, room.place());
    w.until("its size", || w.js(&room, "innerWidth + ' ' + innerHeight") == "400 300");
}

/// The program that draws the page in this room.
fn program(room: &Room) -> i32 {
    let view = room.page().expect("a page in its room");
    // SAFETY: the engine's own way to say which program that is; only this test asks.
    unsafe { msg_send![&*view, _webProcessIdentifier] }
}

fn runs(program: i32) -> bool {
    // SAFETY: signal nought is none: it only asks whether there is such a program.
    unsafe { libc::kill(program, 0) == 0 }
}

/// What the system says of every window from now on, whatever the screen of this computer does and whoever sits there.
fn windows_are_seen(yes: bool) {
    static STATE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    extern "C-unwind" fn says(_: &NSWindow, _: Sel) -> NSUInteger {
        STATE.load(std::sync::atomic::Ordering::Relaxed)
    }
    STATE.store(if yes { NSWindowOcclusionState::Visible.0 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
    let asked = class!(NSWindow).instance_method(sel!(occlusionState)).expect("what the engine asks");
    type Says = extern "C-unwind" fn(&NSWindow, Sel) -> NSUInteger;
    // SAFETY: the same shape as the method that it stands for, in this process alone.
    unsafe { asked.set_implementation(std::mem::transmute::<Says, Imp>(says)) };
}

/// Every second site has one, without sound. It kept its page awake for as long as Nova ran.
fn a_film_that_nobody_hears_sleeps_and_is_gone_when_it_is_closed() {
    windows_are_seen(false);
    a_silent_film();
}

/// The engine stops it itself when it goes out of sight, which it does not where nobody can see the window anyway.
fn a_silent_film_goes_on_when_somebody_comes_back_to_it() {
    windows_are_seen(true);
    a_silent_film();
}

fn a_silent_film() {
    let (data, w) = world();
    w.draws();
    std::fs::write(data.path().join("red.mp4"), include_bytes!("red.mp4")).expect("a file");
    let film = "<!doctype html><title>film</title><video src=red.mp4 muted autoplay loop playsinline></video>";
    std::fs::write(data.path().join("film.html"), film).expect("a file");
    // What the engine hands out lives until the pool ends, and a page with it.
    let draws = autoreleasepool(|_| {
        let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
        let page = w.pages.open(Profile::Mine, &format!("file://{}/film.html", data.path().display()));
        w.pages.place(page, room.place());
        w.hears(page, &News::Loaded { ok: true });
        let at = || w.js(&room, "document.querySelector('video').currentTime").parse::<f64>().unwrap_or_default();
        w.until("the film to play", || at() > 0.1);
        let draws = program(&room);
        w.pages.place(page, None);
        w.hears(page, &News::Asleep(true));
        w.pages.place(page, room.place());
        w.hears(page, &News::Asleep(false));
        let was = at();
        w.until("the film to go on", || at() != was);
        assert!(runs(draws));
        w.pages.close(page);
        draws
    });
    w.until("the end of its program", || !runs(draws));
}

fn a_page_in_a_window_that_nobody_sees_sleeps_and_is_there_at_once() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    w.js(&room, "document.querySelector('button').click()");
    w.pages.covered(true);
    w.hears(page, &News::Asleep(true));
    w.clear();
    w.pages.covered(false);
    w.hears(page, &News::Asleep(false));
    assert_eq!(w.js(&room, "n.textContent"), "1");
    assert!(!w.heard(page, |n| matches!(n, News::Loading)), "it was still there");
}

/// What a site writes into its own fields, what was sent, and what the person took away again is no reason.
fn only_what_is_half_written_keeps_a_page_that_nobody_sees() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let none = NSEventModifierFlags::empty();
    let opens = |path: &str| {
        let page = w.open_as(Profile::Mine, path);
        w.pages.place(page, room.place());
        w.pages.keyboard(Some(page));
        page
    };
    let leaves = |page| {
        w.pages.keyboard(None);
        w.pages.place(page, None);
    };
    let says = |what: &str| w.js(&room, &format!("document.querySelector('{what}').value"));
    let own = opens("/mail");
    assert_eq!(says("textarea"), "from before");
    leaves(own);
    let sent = opens("/mail");
    w.js(&room, "document.querySelector('input').focus()");
    w.key("x", 7, none);
    w.until("the letter", || says("input") == "x");
    w.clear();
    w.key("\r", 36, none);
    w.hears(sent, &News::Title("/me".into()));
    w.hears(sent, &News::Loaded { ok: true });
    leaves(sent);
    let emptied = opens("/mail");
    w.js(&room, "document.querySelector('input').focus()");
    w.key("x", 7, none);
    w.until("the letter", || says("input") == "x");
    w.key("\u{7f}", 51, none);
    w.until("nothing", || says("input").is_empty());
    leaves(emptied);
    let half = opens("/mail");
    w.js(&room, "document.querySelector('textarea').focus()");
    w.key("x", 7, none);
    w.until("the letter", || says("textarea").contains('x'));
    leaves(half);
    let pages = [own, sent, emptied, half];
    pages.iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    // With no room only the three that were used last stay.
    let others: Vec<_> = (0..6).map(|_| w.open_as(Profile::Mine, "/me")).collect();
    others.iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    w.wait(Duration::from_millis(500));
    let loads = |page| {
        w.clear();
        w.pages.place(page, room.place());
        w.hears(page, &News::Asleep(false));
        w.wait(Duration::from_millis(700));
        let loads = w.heard(page, |n| matches!(n, News::Loading | News::Loaded { .. }));
        w.pages.place(page, None);
        loads
    };
    assert_eq!(pages.map(loads), [true, true, true, false], "which of them were put away");
}

/// A site that keeps one answer open for ever was awake for ever.
fn a_page_that_never_ends_loading_sleeps_too() {
    let (_data, w) = world();
    let page = w.pages.open(Profile::Mine, &w.site.at("/hangs"));
    w.until("its words", || w.heard(page, |n| *n == News::Title("/hangs".into())));
    w.hears(page, &News::Asleep(true));
    // Its sleep breaks the rest off, and the engine may say so at once.
    let news = w.news.borrow();
    let before = news.iter().take_while(|(_, n)| *n != News::Asleep(true));
    assert!(!before.into_iter().any(|(_, n)| matches!(n, News::Loaded { .. })), "it loads still: {news:?}");
}

/// The engine had the clock of the screen run for a page that slept, for good, and woke the window with each of its ticks.
fn a_page_that_sleeps_lets_the_window_rest() {
    let (_data, w) = world();
    // An agent has the last two at hand, so only its first one sleeps, and that draws as long as it counts as seen.
    let agents = ["/blinks", "/me", "/me"].map(|at| w.open(at));
    agents.iter().for_each(|page| _ = w.does(*page, "look()"));
    let mine = w.open_as(Profile::Mine, "/me");
    [mine, agents[0]].iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    // Where the computer has much to do it takes more than one try.
    let woken = (0..30).map(|_| w.woken(Duration::from_secs(1))).take_while(|woken| *woken > 30).collect::<Vec<_>>();
    assert!(woken.len() < 30, "so often in each second: {woken:?}");
}

/// A large film is on its way for an hour, in parts that the page itself sends.
fn a_page_that_was_given_a_file_goes_on_sending_it() {
    let (data, w) = world();
    std::fs::write(data.path().join("note.txt"), "good news").expect("a file");
    let [given, without] = [(); 2].map(|()| w.open("/takes"));
    let program = r#"upload("css=input", "note.txt"); waitFor("says", 2)"#.into();
    let said = w.ask(given, Want::Run { program, folder: Some(data.path().into()) });
    assert_eq!(said.end, End::Done, "{}", said.text);
    w.does(without, "return read()");
    w.clear();
    [given, without].iter().for_each(|page| w.pages.leave(*page, w.agent));
    w.hears(without, &News::Asleep(true));
    w.wait(Duration::from_secs(5));
    assert!(!w.heard(given, |n| *n == News::Asleep(true)), "it stopped in the middle");
    // What it sent went with it.
    w.pages.go(given, &w.site.at("/me"));
    w.hears(given, &News::Asleep(true));
}

static OUTSIDE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// What the engine says when somebody sees a page outside of the window. Nothing opens over the person's screen.
fn outside(what: Sel) {
    extern "C-unwind" fn says(_: &AnyObject, _: Sel) -> isize {
        OUTSIDE.load(std::sync::atomic::Ordering::Relaxed)
    }
    let asked = class!(WKWebView).instance_method(what).expect("what Nova asks");
    type Says = extern "C-unwind" fn(&AnyObject, Sel) -> isize;
    // SAFETY: a number in the same place as the smaller one or the yes that it stands for, in this process alone.
    unsafe { asked.set_implementation(std::mem::transmute::<Says, Imp>(says)) };
}

fn is_seen_outside(what: Sel, state: isize, hides: impl Fn(&World, PageId), rest: u64) {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(500));
    outside(what);
    OUTSIDE.store(state, std::sync::atomic::Ordering::Relaxed);
    hides(&w, page);
    w.wait(Duration::from_secs(rest));
    assert!(!w.heard(page, |n| *n == News::Asleep(true)), "somebody looks at it");
    // Nobody tells that this ends.
    OUTSIDE.store(0, std::sync::atomic::Ordering::Relaxed);
    w.hears(page, &News::Asleep(true));
}

fn a_film_over_the_whole_screen_is_seen_though_it_covers_the_window() {
    is_seen_outside(sel!(fullscreenState), 2, |w, _| w.pages.covered(true), 34);
}

fn a_film_in_the_small_picture_is_seen_though_its_page_is_not() {
    is_seen_outside(sel!(_isPictureInPictureActive), 1, |w, page| w.pages.place(page, None), 19);
}

/// With little memory left the system ends the programs of tabs that sleep. Nova went down with the first one.
fn nova_goes_on_when_the_system_ends_a_tab_that_sleeps() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let tab = w.open_as(Profile::Mine, "/count");
    w.pages.place(tab, room.place());
    w.wait(Duration::from_millis(500));
    let program = program(&room);
    w.pages.place(tab, None);
    w.hears(tab, &News::Asleep(true));
    w.clear();
    World::end(program);
    w.wait(Duration::from_secs(2));
    w.pages.place(tab, room.place());
    w.hears(tab, &News::Loaded { ok: true });
    assert!(!w.heard(tab, |n| matches!(n, News::Died { .. })));
}

/// It has no address that could be loaded again, so whoever shows it hears that it is gone and shows its picture.
fn nova_goes_on_when_the_system_ends_a_small_page_that_sleeps() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.pages.open(ACCOUNT, &shut_in(STEPS, "", &[], 640).expect("it is short"));
    w.hears(page, &News::Loaded { ok: true });
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(500));
    let program = program(&room);
    w.pages.place(page, None);
    w.hears(page, &News::Asleep(true));
    w.clear();
    World::end(program);
    w.hears(page, &News::Died { words: "This page stopped.".into(), back: false });
    w.pages.reload(page);
    w.hears(page, &News::Loaded { ok: true });
    w.pages.close(page);
}

/// With memory to spare a tab in front stays while the window is covered. Its program can go all the same.
fn a_tab_in_front_whose_program_went_under_other_windows_loads_when_one_comes_back() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let tab = w.open_as(Profile::Mine, "/count");
    w.pages.place(tab, room.place());
    w.wait(Duration::from_millis(500));
    let program = program(&room);
    w.pages.covered(true);
    w.hears(tab, &News::Asleep(true));
    w.clear();
    World::end(program);
    w.wait(Duration::from_secs(2));
    w.pages.covered(false);
    w.hears(tab, &News::Loaded { ok: true });
    assert_eq!(w.js(&room, "document.title"), "/count");
}

/// Somebody leaves a tab for a moment and comes back to it. With little memory free it was thrown out as soon as it slept.
fn the_tabs_used_last_are_still_there_on_a_full_computer() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::full);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let tabs = [(); 3].map(|()| {
        let tab = w.open_as(Profile::Mine, "/large");
        w.pages.place(tab, room.place());
        w.wait(Duration::from_millis(300));
        w.pages.place(tab, None);
        tab
    });
    tabs.iter().for_each(|tab| w.hears(*tab, &News::Asleep(true)));
    w.wait(Duration::from_secs(1));
    w.clear();
    let loads = tabs.map(|tab| {
        w.pages.place(tab, room.place());
        w.hears(tab, &News::Asleep(false));
        w.wait(Duration::from_millis(700));
        w.pages.place(tab, None);
        w.heard(tab, |n| matches!(n, News::Loading | News::Loaded { .. }))
    });
    assert_eq!(loads, [false; 3], "which of them had to load again");
}

/// Four tabs of the person that are left in one moment, so that they fall asleep together and each looks at the memory at the
/// same time. Opened one after the other on a slow computer they do that seconds apart.
fn left_together(w: &World, room: &Room) -> [PageId; 4] {
    w.pages.has_memory(crate::world::roomy);
    let tabs = [(); 4].map(|()| w.open_as(Profile::Mine, "/me"));
    tabs.iter().for_each(|tab| w.pages.place(*tab, room.place()));
    w.wait(Duration::from_millis(500));
    w.clear();
    tabs.iter().for_each(|tab| w.pages.place(*tab, None));
    tabs.iter().for_each(|tab| w.hears(*tab, &News::Asleep(true)));
    tabs
}

/// The system needs a moment to say that it has enough again. All but one went within that.
fn when_the_system_runs_out_one_tab_goes_before_it_is_asked_again() {
    let (_data, w) = world();
    let tabs = left_together(&w, &Room::new(&w, [0.0, 0.0, 700.0, 500.0]));
    w.pages.has_memory(crate::world::runs_out_for_a_moment);
    w.until("a look at the memory", || crate::world::ran_out().is_some());
    w.wait(Duration::from_secs(8));
    let left = tabs.map(|tab| w.pages.weighs(tab).is_some());
    assert_eq!(left.iter().filter(|it| !**it).count(), 1, "which of them are left: {left:?}");
}

/// It was the next one to go, and is the one used last now.
fn a_tab_one_comes_back_to_goes_no_more() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let tabs = left_together(&w, &room);
    w.pages.has_memory(crate::world::runs_out);
    w.until("a look at the memory", || crate::world::ran_out().is_some());
    w.wait(Duration::from_secs(1));
    let next = tabs[1];
    w.clear();
    w.pages.place(next, room.place());
    w.wait(Duration::from_millis(500));
    w.pages.place(next, None);
    w.hears(next, &News::Asleep(true));
    w.wait(Duration::from_secs(12));
    assert!(w.pages.weighs(next).is_some(), "its program was ended");
    assert!(!w.heard(next, |n| matches!(n, News::Loading)), "it had to load again");
}

fn of_two_windows_covered_at_once_the_page_of_the_last_one_stays_told_first() {
    covered_at_once(true, true);
}

fn of_two_windows_covered_at_once_the_page_of_the_last_one_stays_told_last() {
    covered_at_once(false, true);
}

fn a_window_that_never_had_the_keyboard_is_not_the_last_one() {
    covered_at_once(true, false);
}

/// The person went from one window to the other and back, and then something lies over both. Which of them hears that first
/// says nothing. `first`: the one they were in last.
/// `both`: they were in the other one too.
fn covered_at_once(first: bool, both: bool) {
    let (data, w) = world();
    let other = World::new(data.path());
    let (here, there) = (Room::new(&w, [0.0, 0.0, 700.0, 500.0]), Room::new(&other, [0.0, 0.0, 700.0, 500.0]));
    let (last, left) = (w.open_as(Profile::Mine, "/me"), other.open_as(Profile::Mine, "/me"));
    for (w, page, room) in [(&w, last, &here), (&other, left, &there)] {
        w.pages.has_memory(crate::world::roomy);
        w.pages.place(page, room.place());
    }
    w.wait(Duration::from_millis(500));
    for it in [&other, &w].into_iter().skip(usize::from(!both)) {
        it.pages.in_front(true);
        it.pages.in_front(false);
    }
    let mut both = [&w, &other];
    if !first {
        both.reverse();
    }
    both.iter().for_each(|it| it.pages.covered(true));
    other.hears(left, &News::Asleep(true));
    w.hears(last, &News::Asleep(true));
    both.iter().for_each(|it| it.pages.has_memory(crate::world::runs_out));
    // One that was put away has no view any more.
    w.until("one of them to go", || here.page().is_none() || there.page().is_none());
    w.wait(Duration::from_secs(6));
    let loads = |w: &World, page| {
        w.clear();
        w.pages.covered(false);
        w.hears(page, &News::Asleep(false));
        w.wait(Duration::from_millis(700));
        w.heard(page, |n| matches!(n, News::Loading))
    };
    assert_eq!([loads(&w, last), loads(&other, left)], [false, true], "which of them had to load again");
}

/// A page and the windows it opened have one program. Its memory counted once for each of them.
fn tabs_that_share_a_program_weigh_as_much_as_that() {
    thread_local! { static ALL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/opens");
    w.pages.place(page, room.place());
    w.wait(Duration::from_millis(500));
    w.pages.has_memory(crate::world::roomy);
    let at =
        w.js(&room, "(r => (r.x + 10) + ' ' + (r.y + 10))(document.querySelector('button').getBoundingClientRect())");
    let (x, y) = at.split_once(' ').expect("two numbers");
    let at = (x.parse().expect("a number"), y.parse().expect("a number"));
    let opened = || {
        let news = w.news.borrow();
        news.iter().filter_map(|(_, n)| if let News::Opened { page, .. } = n { Some(*page) } else { None }).collect()
    };
    for n in 1..4 {
        w.mouse(&room, NSEventType::LeftMouseDown, at);
        w.mouse(&room, NSEventType::LeftMouseUp, at);
        w.until("one more window", || {
            let all: Vec<PageId> = opened();
            all.len() == n
        });
        w.wait(Duration::from_millis(600));
    }
    let tabs: Vec<PageId> = std::iter::once(page).chain(opened()).collect();
    // A quarter of it is two and a half times what the program has with all four in it.
    let program = program(&room);
    let before = crate::speed::weighs(program).expect("the program of all four");
    ALL.set((before << 20) * 10);
    w.pages.has_memory(|| Memory { all: ALL.get(), free: Free::Little });
    w.pages.place(page, None);
    tabs.iter().for_each(|tab| w.hears(*tab, &News::Asleep(true)));
    w.wait(Duration::from_secs(2));
    let after = crate::speed::weighs(program);
    assert!(tabs.iter().all(|tab| w.pages.weighs(*tab).is_none()), "they do not share one");
    w.clear();
    for tab in &tabs {
        w.pages.place(*tab, room.place());
        w.hears(*tab, &News::Asleep(false));
        w.wait(Duration::from_millis(700));
        w.pages.place(*tab, None);
    }
    let loads: Vec<_> = tabs.iter().map(|tab| w.heard(*tab, |n| matches!(n, News::Loading))).collect();
    assert_eq!(loads, [false; 4], "which of them had to load again; {before} MB awake, {after:?} MB asleep");
}

/// The tabs of the person stay, see below. Agents open more pages than anybody goes back to.
fn of_large_pages_out_of_sight_only_the_last_one_stays() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    let pages: Vec<_> = (0..3).map(|_| w.open_as(ACCOUNT, "/large")).collect();
    pages.iter().for_each(|page| w.hears(*page, &News::Asleep(true)));
    let left = || pages.iter().filter(|page| w.pages.weighs(**page).is_some()).count();
    w.until("only one of them", || left() == 1);
}

thread_local! { static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Both in one go held the window for a tenth of a second, right when the pointer came to what opens a page.
fn a_page_that_is_kept_ready_is_made_before_its_program_begins() {
    type Asks = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut AnyObject, *mut AnyObject);
    extern "C-unwind" fn asks(
        _: &AnyObject,
        _: Sel,
        _: *mut AnyObject,
        _: *mut AnyObject,
        _: *mut AnyObject,
        _: *mut AnyObject,
    ) {
        ASKED.set(ASKED.get() + 1);
    }
    let (_data, w) = world();
    ASKED.set(0);
    // The engine starts its program with the first question.
    let question = sel!(evaluateJavaScript:inFrame:inContentWorld:completionHandler:);
    let method = class!(WKWebView).instance_method(question).expect("what starts it");
    // SAFETY: the same shape as the method that it stands for, until the end of this test.
    let own = unsafe { method.set_implementation(std::mem::transmute::<Asks, Imp>(asks)) };
    w.pages.warm();
    let at_once = ASKED.get();
    w.until("its program", || ASKED.get() > 0);
    // SAFETY: what it was.
    unsafe { method.set_implementation(own) };
    assert_eq!(at_once, 0, "the window could not draw between the two");
}

/// It has nothing that it could load again, so there is nothing to put away.
fn a_page_that_is_kept_ready_sleeps_and_rings_no_more() {
    let (_data, w) = world();
    w.pages.has_memory(|| {
        ASKED.set(ASKED.get() + 1);
        crate::world::roomy()
    });
    w.pages.warm();
    w.until("its sleep", || w.news.borrow().iter().any(|(_, n)| *n == News::Asleep(true)));
    let asked = ASKED.get();
    w.wait(Duration::from_secs(32));
    assert_eq!(ASKED.get(), asked, "it looked again whether there is memory for it");
}

fn a_page_that_was_ready_is_like_any_other() {
    let (_data, w) = world();
    w.pages.warm();
    w.wait(Duration::from_millis(500));
    w.clear();
    let signs_in = w.pages.open(Profile::Mine, &w.site.at("/login"));
    assert!(w.heard(signs_in, |n| *n == News::Ready), "there at once");
    w.hears(signs_in, &News::Loaded { ok: true });
    w.hears(signs_in, &News::Address(w.site.at("/login")));
    assert!(!w.heard(signs_in, |n| matches!(n, News::CanGo { back: true, .. })), "nothing was there before it");
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(signs_in, room.place());
    w.clear();
    w.js(&room, "(document.querySelector('[name=user]').value = 'ada', document.forms[0].submit())");
    w.hears(signs_in, &News::Loaded { ok: true });
    w.pages.place(signs_in, None);
    // Many come one after the other, and the next one is made ready only once.
    w.pages.warm();
    w.wait(Duration::from_millis(500));
    let many: Vec<_> = (0..4).map(|_| w.pages.open(Profile::Mine, &w.site.at("/me"))).collect();
    let agents = w.pages.open(ACCOUNT, &w.site.at("/me"));
    for (page, who) in many.iter().map(|page| (*page, "who=ada")).chain([(agents, "nobody")]) {
        w.hears(page, &News::Loaded { ok: true });
        w.pages.place(page, room.place());
        assert_eq!(w.js(&room, "document.querySelector('#who').textContent"), who);
        w.pages.close(page);
    }
}

fn that_it_loads_is_said_at_once() {
    let (_data, w) = world();
    let page = w.pages.open(Profile::Mine, &w.site.at("/words"));
    assert!(w.heard(page, |n| *n == News::Loading), "before its program runs");
    w.hears(page, &News::Loaded { ok: true });
    w.clear();
    w.pages.go(page, &w.site.at("/count"));
    assert!(w.heard(page, |n| *n == News::Loading));
}

fn an_icon_comes_from_the_web_and_never_from_a_file() {
    use base64::Engine as _;
    let (data, w) = world();
    let dot = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let file = data.path().join("dot.png");
    std::fs::write(&file, base64::engine::general_purpose::STANDARD.decode(dot).expect("a dot")).expect("a file");
    let page = w.open_as(Profile::Mine, "/words");
    w.hears(page, &News::Icon(None));
    let with = |icon: &str| {
        w.clear();
        let words = base64::engine::general_purpose::STANDARD.encode(format!("<link rel=icon href='{icon}'>"));
        w.pages.go(page, &format!("data:text/html;base64,{words}"));
        w.until("word of the icon", || w.heard(page, |n| matches!(n, News::Icon(_))));
        assert!(w.heard(page, |n| *n == News::Loaded { ok: true }), "{:?}", w.news.borrow());
        w.heard(page, |n| matches!(n, News::Icon(Some(_))))
    };
    assert!(with(&format!("data:image/png;base64,{dot}")));
    assert!(!with(&format!("file://{}", file.display())));
}

fn letters(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// So many dots wide, all in one colour.
fn square(side: isize, [r, g, b]: [u8; 3]) -> Vec<u8> {
    use objc2::AnyThread;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace};
    // SAFETY: the system makes the room, and it is written within it.
    unsafe {
        let dots = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false, NSDeviceRGBColorSpace, side * 4, 32,
        ).expect("room");
        let all = std::slice::from_raw_parts_mut(dots.bitmapData(), (side * side * 4) as usize);
        all.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| *dot = [r, g, b, 255]);
        dots.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
            .expect("a file")
            .to_vec()
    }
}

/// Several in one file, as Windows has it.
fn many(all: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let (mut file, mut at) = (vec![0, 0, 1, 0, all.len() as u8, 0], 6 + 16 * all.len() as u32);
    for (side, png) in all {
        file.extend([*side, *side, 0, 0, 1, 0, 32, 0]);
        file.extend((png.len() as u32).to_le_bytes());
        file.extend(at.to_le_bytes());
        at += png.len() as u32;
    }
    all.iter().for_each(|(_, png)| file.extend(png));
    file
}

/// How wide the icon is that came last, and the colour in its middle.
fn came(w: &World, page: PageId) -> Option<(isize, [u8; 3])> {
    use objc2::AnyThread;
    use objc2_app_kit::NSBitmapImageRep;
    let news = w.news.borrow();
    let png = news.iter().rev().find_map(|(of, it)| match it {
        News::Icon(png) if *of == page => Some(png.clone()),
        _ => None,
    })??;
    let dots = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(&png)).expect("a picture");
    let side = dots.pixelsWide();
    let colour = dots.colorAtX_y(side / 2, side / 2).expect("its middle");
    let part = |it: f64| (it * 255.0).round() as u8;
    Some((side, [part(colour.redComponent()), part(colour.greenComponent()), part(colour.blueComponent())]))
}

const RED: [u8; 3] = [200, 0, 0];
const BLUE: [u8; 3] = [0, 0, 200];
const GOLD: [u8; 3] = [200, 160, 0];

/// A link to one of these.
fn link(more: &str, file: &[u8]) -> String {
    let more = if more.contains("rel=") { more.into() } else { format!("rel=icon {more}") };
    format!("<link {more} href='data:image/png;base64,{}'>", letters(file))
}

fn the_best_icon_is_taken_for_the_dots_that_are_needed() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/words");
    w.until("none", || w.heard(page, |n| *n == News::Icon(None)));
    let (small, right, large) = (square(16, RED), square(32, BLUE), square(180, GOLD));
    let three = many(&[(16, small.clone()), (32, right.clone()), (48, square(48, GOLD))]);
    let ring = format!("<link rel=icon type='image/svg+xml' href='{}'>", w.site.at("/ring.svg"));
    let touch = link("rel=apple-touch-icon", &large);
    let green = [0, 192, 0];
    for (what, side, links, is) in [
        (
            "the one that fits",
            32,
            [link("sizes=16x16", &small), link("sizes=32x32", &right), touch.clone()],
            (32, BLUE),
        ),
        (
            "the smallest that is not smaller",
            32,
            [link("sizes=192x192", &small), link("sizes=48x48", &square(48, BLUE)), link("sizes=16x16", &small)],
            (32, BLUE),
        ),
        ("one of lines", 32, [link("sizes=32x32", &right), ring.clone(), touch.clone()], (32, green)),
        ("one of lines, larger", 64, [link("sizes=32x32", &right), ring, touch.clone()], (64, green)),
        ("the one for phones", 64, [link("sizes=16x16", &small), link("sizes=32x32", &right), touch], (64, GOLD)),
        (
            "the largest there is",
            32,
            [link("sizes=16x16", &small), link("sizes=24x24", &square(24, BLUE)), String::new()],
            (24, BLUE),
        ),
        ("several in a file", 32, [link("", &three), String::new(), String::new()], (32, BLUE)),
        (
            "it says a wrong size",
            32,
            [link("sizes=32x32", &small), link("sizes=64x64", &square(64, BLUE)), String::new()],
            (32, BLUE),
        ),
        (
            "it is for paper",
            32,
            [
                link("media=print", &square(32, RED)),
                link("media=screen", &right),
                link("media=print", &square(32, RED)),
            ],
            (32, BLUE),
        ),
    ] {
        w.pages.icons(side);
        w.clear();
        w.pages.go(page, &w.site.at(&format!("/written?{}", letters(links.concat().as_bytes()))));
        // One of the page before can still be on its way. The last one counts, and it stays.
        let began = std::time::Instant::now();
        while came(&w, page) != Some(is) && began.elapsed() < Duration::from_secs(5) {
            w.wait(Duration::from_millis(50));
        }
        w.wait(Duration::from_millis(300));
        assert_eq!(came(&w, page), Some(is), "{what}");
    }
    // Nova is made larger while it is open.
    let links = [link("sizes=32x32", &right), link("sizes=64x64", &square(64, GOLD))].concat();
    w.pages.go(page, &w.site.at(&format!("/written?{}", letters(links.as_bytes()))));
    w.until("the small one", || came(&w, page) == Some((32, BLUE)));
    w.pages.icons(64);
    w.until("the large one", || came(&w, page) == Some((64, GOLD)));
}

/// A count, or that something waits there.
fn an_icon_that_changes_while_the_page_is_open_is_the_new_one() {
    let (_data, w) = world();
    let next = letters(&square(32, GOLD));
    let words = format!(
        "{}<button onclick=\"document.querySelector('link').href='data:image/png;base64,{next}'\">Next</button>\
         <script>setTimeout(()=>document.querySelector('button').click(),1500)</script>",
        link("", &square(32, BLUE))
    );
    let page = w.open_as(Profile::Mine, &format!("/written?{}", letters(words.as_bytes())));
    w.until("the first", || came(&w, page) == Some((32, BLUE)));
    w.until("the next", || came(&w, page) == Some((32, GOLD)));
    let told = w.news.borrow().iter().filter(|(_, n)| matches!(n, News::Icon(_))).count();
    assert_eq!(told, 2, "each is fetched once");
}

fn a_page_from_outside_gets_no_icon_from_this_computer() {
    let (_data, w) = world();
    let words = letters(format!("<link rel=icon href='{}'>", w.site.at("/ring.svg")).as_bytes());
    let page = w.open_as(Profile::Mine, &format!("/written?{words}"));
    w.until("its own", || came(&w, page).is_some());
    let asked = || w.site.asked().iter().filter(|it| it.contains("/ring.svg")).count();
    let was = asked();
    assert_eq!(was, 1);
    w.clear();
    // It has no site, and so none on this computer.
    w.pages.go(page, &format!("data:text/html;base64,{words}"));
    w.until("word of it", || w.heard(page, |n| matches!(n, News::Icon(_))));
    assert_eq!((came(&w, page), asked()), (None, was));
}

fn a_paper_and_a_film_show_as_they_are() {
    use base64::Engine;
    use objc2::AnyThread;
    use objc2_app_kit::NSBitmapImageRep;
    use std::{cell::RefCell, rc::Rc};
    let (data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let all = "1 0 0 rg 0 0 400 400 re f";
    let paper = format!(
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 400]/Contents 4 0 R/Resources<<>>>>endobj\n\
        4 0 obj<</Length {}>>stream\n{all}\nendstream endobj\ntrailer<</Root 1 0 R/Size 5>>\n%%EOF\n",
        all.len()
    );
    std::fs::write(data.path().join("red.pdf"), paper).expect("a file");
    std::fs::write(data.path().join("red.mp4"), include_bytes!("red.mp4")).expect("a file");
    let open = |name: &str| {
        w.clear();
        let page = w.pages.open(Profile::Mine, &format!("file://{}/{name}", data.path().display()));
        w.pages.place(page, room.place());
        w.hears(page, &News::Loaded { ok: true });
        page
    };
    let page = open("red.pdf");
    // Its middle is as red as the paper is.
    w.until("the paper", || {
        let answer = Rc::new(RefCell::new(None));
        let to = answer.clone();
        w.pages.picture(page, move |out| *to.borrow_mut() = Some(out));
        w.until("its picture", || answer.borrow().is_some());
        let Some(png) = answer.take().flatten() else { return false };
        let bytes = base64::engine::general_purpose::STANDARD.decode(png).expect("image bytes");
        let picture =
            NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &objc2_foundation::NSData::with_bytes(&bytes))
                .expect("a picture");
        let color = picture.colorAtX_y(picture.pixelsWide() / 2, picture.pixelsHigh() / 2).expect("a color");
        color.redComponent() > 0.7 && color.greenComponent() < 0.3
    });
    w.pages.close(page);
    // Pictures of a page leave out what plays in it. It says itself that it has something to show.
    let page = open("red.mp4");
    w.until("the film", || w.js(&room, "(it => it && it.readyState > 1 ? it.videoWidth + ' ' + it.videoHeight : '')(document.querySelector('video'))") == "64 48");
    w.pages.close(page);
}

fn only_a_press_of_the_person_starts_another_program() {
    let left = nothing_leaves();
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.place(page, room.place());
    let link = "<a id=out href=nova-nobody:hello style='position:fixed;left:0;top:0;width:200px;height:100px'>Out</a>";
    w.js(&room, &format!("document.body.insertAdjacentHTML('beforeend', \"{link}\")"));
    let asked = || {
        let all = w.news.borrow();
        let its =
            all.iter().filter_map(|(id, n)| if let News::Starts(it) = n { Some((*id, it.clone())) } else { None });
        its.map(|(id, it)| (id == page, it.origin, it.address, it.program)).collect::<Vec<_>>()
    };
    let press = || {
        w.mouse(&room, NSEventType::LeftMouseDown, (50.0, 50.0));
        w.mouse(&room, NSEventType::LeftMouseUp, (50.0, 50.0));
    };
    w.js(&room, "document.querySelector('#out').click()");
    w.js(&room, "location.href = 'nova-nobody:hello'");
    w.wait(Duration::from_millis(500));
    assert_eq!((left().len(), asked().len()), (0, 0), "the page pressed it by itself");
    // A program is asked about, with who wants it, and starts by the person's yes.
    press();
    let site = origin_of(&w.site.at("/")).expect("a site");
    w.until("the question", || !asked().is_empty());
    assert_eq!(asked(), [(true, site.clone(), "nova-nobody:hello".into(), None)]);
    assert_eq!(left(), [""; 0], "it started before anybody said yes");
    w.pages.starts("nova-nobody:hello");
    assert_eq!(left(), ["nova-nobody:hello"]);
    // Also when a script of the page goes there after the press, and one press is good for one.
    w.clear();
    let twice = "it => { it.preventDefault(); location.href = 'x-apple.systempreferences:one'; \
                 setTimeout(() => location.href = 'x-apple.systempreferences:two', 200) }";
    w.js(&room, &format!("document.querySelector('#out').addEventListener('click', {twice}, {{ once: true }})"));
    press();
    w.wait(Duration::from_millis(700));
    let settings = Some("System Settings".to_owned());
    assert_eq!(asked(), [(true, site, "x-apple.systempreferences:one".into(), settings)]);
    // Other computers and files are never reached like that, and a letter needs no question.
    w.clear();
    for never in ["smb://127.0.0.1/all", "afp://127.0.0.1", "nfs://127.0.0.1", "ftp://127.0.0.1", "file:///etc/hosts"] {
        w.js(&room, &format!("document.querySelector('#out').href = '{never}'"));
        press();
        w.wait(Duration::from_millis(300));
        w.pages.starts(never);
    }
    assert_eq!((left().len(), asked().len()), (1, 0), "{:?}", left());
    w.js(&room, "document.querySelector('#out').href = 'mailto:ada@example.org'");
    press();
    w.until("the letter", || left().len() == 2);
    assert_eq!((left()[1].as_str(), asked().len()), ("mailto:ada@example.org", 0));
}

fn a_site_that_wants_a_name_gets_none_from_a_page_nobody_sees() {
    let (_data, w) = world();
    // Every page with https goes through the same question.
    let page = w.open_as(Profile::Mine, "/walled");
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(page, room.place());
    assert_eq!(w.js(&room, "document.body.textContent"), "no");
}

fn an_agent_works_on_a_page_in_a_window_that_is_not_in_front() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [100.0, 50.0, 700.0, 500.0]);
    let page = w.open("/form");
    w.pages.place(page, room.place());
    let said =
        w.does(page, r#"type("Name", "Ada"); type("Mail", "a@example.org"); press("Send"); return read("css=h1")"#);
    assert_eq!(said, "Thank you, Ada");
    let who = |w: &World| {
        w.window.firstResponder().is_some_and(|who| who.downcast_ref::<objc2_web_kit::WKWebView>().is_some())
    };
    assert!(!who(&w), "the agent took the keyboard from the window");
    // Keys that a page has no use for.
    let line = NSTextField::initWithFrame(NSTextField::alloc(main_thread()), rect([0.0, 0.0, 90.0, 20.0]));
    w.window.contentView().expect("its view").addSubview(&line);
    assert!(w.window.makeFirstResponder(Some(&line)));
    w.does(page, r#"key("x"); key("Escape"); key("F5"); pause(0.3)"#);
    assert_eq!(line.stringValue().to_string(), "", "the agent wrote into the person's line");
    // The menu of the program has a key of its own, which here takes the line away.
    let (menu, sub, item) = (NSMenu::new(main_thread()), NSMenu::new(main_thread()), NSMenuItem::new(main_thread()));
    let (word, key) = (NSString::from_str("Quit"), NSString::from_str("k"));
    menu.addItem(&item);
    menu.setSubmenu_forItem(Some(&sub), &item);
    // SAFETY: a line knows how to go, and needs nothing for it.
    unsafe {
        let quit = sub.addItemWithTitle_action_keyEquivalent(&word, Some(sel!(removeFromSuperview)), &key);
        quit.setTarget(Some(&line));
    }
    NSApplication::sharedApplication(main_thread()).setMainMenu(Some(&menu));
    w.does(page, r#"key("Meta+K"); pause(0.3)"#);
    // SAFETY: a live view.
    assert!(unsafe { line.superview() }.is_some(), "the agent pressed a key of Nova's menu");
    let menu = w.site.at("/menu");
    assert!(
        w.does(page, &format!(r#"goto("{menu}"); hover("Products"); press("Boats"); return look()"#))
            .contains("chose it")
    );
}

fn taking_back_a_page_cancels_a_delayed_second_press() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    let count = || w.js(&room, "document.querySelector('#n').textContent");
    let program = r#"press("Add"); pause(1); press("Add")"#;
    w.does(page, program);
    assert_eq!(count(), "2", "both presses reach the site without takeover");
    let answer = w.start(page, Want::Run { program: program.into(), folder: None }, Duration::from_secs(10));
    w.until("the first press", || count() == "3");
    w.pages.take(page);
    w.until("the agent to stop", || answer.borrow().is_some());
    w.wait(Duration::from_millis(1500));
    assert_eq!(count(), "3", "the delayed press reached the site after takeover");
    assert_eq!(answer.take().expect("the agent heard it").1.end, End::Taken);
    assert_eq!(w.pages.holder(page), Holder::Person);
}

fn the_persons_hand_takes_the_page_from_an_agent_at_once() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    let agent = Holder::Agent(w.agent);
    for by_key in [false, true] {
        let answer = w.start(page, crate::agent::slow_program(), Duration::from_secs(15));
        w.wait(Duration::from_millis(500));
        assert_eq!(w.pages.holder(page), agent, "its own presses take nothing");
        let at = std::time::Instant::now();
        if by_key {
            w.pages.keyboard(Some(page));
            w.key("x", 7, NSEventModifierFlags::empty());
        } else {
            w.mouse(&room, NSEventType::LeftMouseDown, (300.0, 300.0));
            w.mouse(&room, NSEventType::LeftMouseUp, (300.0, 300.0));
        }
        let (ended, answer) = answer.take().expect("an answer in the same breath");
        assert!(ended - at < Duration::from_millis(50));
        assert_eq!((answer.end, w.pages.holder(page)), (End::Taken, Holder::Person));
        w.pages.give_back(page);
        let count = w.does(page, "return read('css=#n')");
        assert!(count.parse::<u32>().expect("a count") > 0);
        w.wait(Duration::from_millis(200));
        assert_eq!(w.does(page, "return read('css=#n')"), count, "the old program still presses");
    }
}

/// As on Windows, where the wheel has the same test.
fn the_persons_wheel_moves_an_agents_page_and_takes_nothing() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/rolls");
    w.pages.place(page, room.place());
    let stands = || -> Vec<i32> {
        let all = w.news.borrow();
        let titles =
            all.iter().filter_map(|(_, n)| if let News::Title(it) = n { it.strip_prefix("at ") } else { None });
        titles.filter_map(|it| it.parse().ok()).collect()
    };
    let program = r#"for (let n = 0; n < 10; n++) press("Add"); return read("css=#n")"#;
    let answer = w.start(page, Want::Run { program: program.into(), folder: None }, Duration::from_secs(40));
    w.wait(Duration::from_millis(500));
    let before = stands().len();
    for _ in 0..12 {
        w.wheel(&room, (300.0, 300.0), -100);
        w.wait(Duration::from_millis(100));
    }
    w.until("the page to move", || stands().len() > before && stands().last().is_some_and(|at| *at > 600));
    assert_eq!((w.pages.holder(page), answer.borrow().is_some()), (Holder::Agent(w.agent), false));
    let went = stands().split_off(before);
    assert!(went.is_sorted(), "{went:?}");
    w.until("the agent goes on", || answer.borrow().is_some());
    let (_, answer) = answer.take().expect("an answer");
    assert_eq!((answer.end, answer.text.ends_with("10")), (End::Done, true), "each press once: {}", answer.text);
    let back = stands().split_off(before + went.len()).into_iter().min();
    assert!(back.is_some_and(|at| at < 200), "what it presses stands at the top, so it goes back there: {back:?}");
}

/// Up through a long talk in which heights are guessed until they are seen. From Safari 27 on the engine holds the place, and a
/// site that does it itself is not pushed twice. An older one leaves that off, for good reason: switched on in WebKit 20621 it
/// moved such a site by 280 points too few, threw the other by 793 points there and back, and did nothing under two fingers.
/// `how_a_long_page_scrolls` has the numbers.
fn what_one_reads_holds_its_place_while_one_scrolls_up_a_page() {
    let (_data, w) = world();
    w.draws();
    let n = |it: &serde_json::Value| it.as_f64().expect("a number");
    let measured = |path: &str| {
        let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
        let page = w.open(path);
        w.pages.place(page, room.place());
        w.wait(Duration::from_millis(1500));
        let knows = w.js(&room, "CSS.supports('overflow-anchor', 'auto')") == "true";
        w.js(&room, "(begins(), 1)");
        for _ in 0..50 {
            w.wheel(&room, (500.0, 400.0), 100);
            w.wait(Duration::from_millis(60));
        }
        w.wait(Duration::from_millis(600));
        let told = w.js(&room, "ends()");
        println!("{path}, knows {knows}: {told}");
        w.pages.close(page);
        room.0.removeFromSuperview();
        let is: serde_json::Value = serde_json::from_str(&told).expect("numbers");
        (knows, is)
    };
    let mut faults = vec![];
    for (path, most) in [("/chat?alone", 201.0), ("/chat?alone&itself", f64::MAX)] {
        // A computer that stands still for a moment gives several turns of the wheel at once, and a site that holds its place
        // by itself loses it then.
        let stood_still = |(_, is): &(bool, serde_json::Value)| n(&is["gaps"][2]) > 250.0;
        let mut it = measured(path);
        for _ in 0..2 {
            if stood_still(&it) {
                it = measured(path);
            }
        }
        let (knows, is) = it;
        // On a slow computer two turns come in one picture.
        let (asked, went, step) = (n(&is["asked"]), n(&is["went"]), n(&is["step"][2]));
        let holds = knows || path.contains("itself");
        if asked != 5000.0 || holds && ((went - asked).abs() > 60.0 || step > most) {
            faults.push(format!("{path}: asked {asked:.0}, went {went:.0}, {step:.0} in one picture"));
        }
    }
    assert!(faults.is_empty(), "{faults:?}");
}

fn what_an_agent_opens_puts_nothing_on_the_screen() {
    let left = nothing_leaves();
    let (_data, w) = world();
    let page = w.open("/windows");
    assert_eq!(w.does(page, r#"press("Right", { button: "right" }); return read("css=#out")"#), "menu");
    assert!(w.fails(page, r#"press("Pick")"#).contains("choose("));
    assert!(w.fails(page, r#"press("Paint")"#).contains("type("));
    let said =
        w.does(page, r##"type("Paint", "#ff8800"); choose("Pick", "Two"); return read("Paint") + read("Pick")"##);
    assert_eq!(said, "#ff8800Two");
    w.does(page, r#"press("Write"); pause(0.5)"#);
    assert_eq!(left(), [""; 0], "the mail program");
    let app = objc2_app_kit::NSApplication::sharedApplication(crate::world::main_thread());
    let far = |window: &objc2_app_kit::NSWindow| window.frame().origin.x < -20000.0;
    let seen = app.windows().iter().filter(|window| window.isVisible() && !far(window)).count();
    assert_eq!(seen, 0, "a window that somebody could see");
}

fn an_agent_goes_on_in_a_window_that_is_folded_away() {
    let (_data, w) = world();
    // It draws nothing, as one in the Dock.
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    assert_eq!(w.does(page, r#"press("Add"); return read("css=#n")"#), "1");
}

/// The window is there and has the keyboard, and nobody can see it. An engine that draws nothing answers a pointer late
/// or never.
fn a_page_draws_for_its_agent_also_when_the_screen_is_locked() {
    // As behind a locked screen: the window is there, and the system says that nobody can see it.
    windows_are_seen(false);
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    w.js(&room, "addEventListener('mousemove', () => { felt = document.visibilityState })");
    assert_eq!(w.js(&room, "document.visibilityState"), "hidden", "as long as nobody works on it");
    for _ in 0..2 {
        w.does(page, r#"hover("Add")"#);
        assert_eq!(w.js(&room, "felt"), "visible");
        w.js(&room, "felt = ''");
        w.pages.leave(page, w.agent);
        w.wait(Duration::from_millis(200));
        assert_eq!(w.js(&room, "document.visibilityState"), "hidden", "it rests again");
    }
}

fn a_page_hears_that_an_agent_comes_to_a_field_and_leaves_it() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/form");
    let listen = "window.heard = '', ['focus', 'blur'].forEach((what) => document.addEventListener(what, (e) => \
                  { heard += what + ' ' + e.target.name + ', ' }, true)), \
                  document.addEventListener('mousemove', (e) => { moved = [e.target.tagName, e.target.textContent, e.buttons, document.hasFocus()] })";
    for seen in [true, false] {
        w.pages.place(page, room.place());
        w.does(page, "look()");
        w.js(&room, listen);
        w.pages.place(page, if seen { room.place() } else { None });
        w.does(page, r#"type("Name", "Ada"); type("Mail", "a@example.org"); hover("Send"); pause(0.2)"#);
        w.pages.place(page, room.place());
        assert_eq!(w.js(&room, "heard"), "focus name, blur name, focus mail, ", "seen: {seen}");
        // Hover reaches Send without a button down. The visible page does not take focus.
        assert_eq!(w.js(&room, "moved"), if seen { "BUTTON,Send,0,false" } else { "BUTTON,Send,0,true" });
        w.pages.reload(page);
        w.wait(Duration::from_millis(500));
    }
}

fn in_a_light_system_the_glass_stays_dark_and_a_page_hears_light() {
    use objc2_app_kit::*;
    let (_data, w) = world();
    let main = crate::world::main_thread();
    // SAFETY: a name that AppKit gives.
    let light = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    w.window.setAppearance(light.as_deref());
    let glass = NSVisualEffectView::new(main);
    w.window.contentView().expect("the test window has a content view").addSubview(&glass);
    let is = |of: &NSView| of.effectiveAppearance().name().to_string();
    assert!(!is(&glass).contains("Dark"), "as the kit makes it: {}", is(&glass));
    stays_dark();
    assert!(is(&glass).contains("Dark"), "{}", is(&glass));
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open("/count");
    w.pages.place(page, room.place());
    assert_eq!(w.js(&room, "String(matchMedia('(prefers-color-scheme: dark)').matches)"), "false");
}

/// A press of the person's says it, once for each press. What is in their clipboard stays as it is.
fn what_a_person_presses_in_a_small_page_is_said_as_text() {
    let (_data, w) = world();
    let html = "<body><button style='width:300px;height:100px' onclick='nova.say(`Two <b>rooms</b>\n& ${document.execCommand(`copy`)} ${typeof navigator.clipboard}`)'>Take</button>";
    let id = w.pages.open(ACCOUNT, &shut_in(html, "", &[], 640).expect("it is short"));
    w.until("the small page", || w.heard(id, |n| matches!(n, News::Loaded { .. })));
    let room = Room::new(&w, [0.0, 0.0, 600.0, 300.0]);
    w.draws();
    w.pages.place(id, room.place());
    w.wait(Duration::from_millis(400));
    w.mouse(&room, NSEventType::LeftMouseDown, (60.0, 40.0));
    w.mouse(&room, NSEventType::LeftMouseUp, (60.0, 40.0));
    let said = |n: &News| matches!(n, News::Title(t) if Shut::read(t).is_some_and(|it| it.said == (1, "Two <b>rooms</b>\n& false undefined".into())));
    w.until("it was said", || w.heard(id, said));
}

/// Steps, as an agent writes them: a press goes on by one, and the other one says at which it stands.
const STEPS: &str = "<style>button{width:200px;height:60px;display:block;margin:0}</style><body>\
    <button id=x>Next</button><button id=a>Ask about this step</button><p id=n style='font-size:30px'></p>\
    <script>let i=1,t=0;const d=()=>n.textContent='Step '+i+' of 11';x.onclick=()=>{i++;d()};\
    a.onclick=()=>nova.say('Step '+i+' after '+t);setInterval(()=>t++,50);d()</script>";

/// The press comes at once when the page has its place, and counts. Out of sight it sleeps with all it has: no time goes by
/// in it, its program does not work, and it is never loaded anew. `NOVA_NUMBERS` shows what one costs.
fn a_press_on_a_small_page_counts_before_it_is_there_and_it_stays_as_it_was_left() {
    let (_data, w) = world();
    let began = std::time::Instant::now();
    let id = w.pages.open(ACCOUNT, &shut_in(STEPS, "", &[], 640).expect("it is short"));
    w.pages.silence(id, true);
    w.until("the small page", || w.heard(id, |n| matches!(n, News::Loaded { ok: true })));
    let there = began.elapsed();
    let room = Room::new(&w, [0.0, 0.0, 600.0, 300.0]);
    w.draws();
    w.pages.place(id, room.place());
    let pressed = std::time::Instant::now();
    (0..6).for_each(|_| w.pages.press(id, (60.0, 30.0)));
    w.pages.press(id, (60.0, 90.0));
    let said = || crate::shut::last(&w, id).map(|it| it.said).unwrap_or_default();
    w.until("the first word", || said().0 == 1);
    let counts = pressed.elapsed();
    assert!(w.heard(id, |n| *n == News::Focus(true)), "the window knows that the person is there");
    assert!(said().1.starts_with("Step 7 after "), "{:?}", said());
    // Nobody looks at it for long, and there is no memory to spare.
    w.pages.has_memory(crate::world::full);
    w.pages.place(id, None);
    w.clear();
    w.until("it sleeps", || w.heard(id, |n| *n == News::Asleep(true)));
    let (work, weigh) = (w.pages.worked(id), w.pages.weighs(id).unwrap_or_default());
    w.wait(Duration::from_secs(4));
    let worked = w.pages.worked(id).zip(work).map(|(now, was)| now.saturating_sub(was)).unwrap_or_default();
    if std::env::var_os("NOVA_NUMBERS").is_some() {
        println!(
            "there in {there:?}, a press counts in {counts:?}, asleep {} MB and {worked:?} of work in 4 s",
            weigh / 1_000_000
        );
    }
    assert!(worked < Duration::from_millis(40), "it works in its sleep: {worked:?}");
    // Others that sleep are put away, and come back by their address. These would begin anew, also the one that was only
    // looked at.
    let looked = w.pages.open(ACCOUNT, &shut_in(STEPS, "", &[], 500).expect("it is short"));
    w.until("the other small page", || w.heard(looked, |n| matches!(n, News::Loaded { ok: true })));
    w.until("it sleeps too", || w.heard(looked, |n| *n == News::Asleep(true)));
    let others: Vec<_> = (0..6).map(|_| w.open_as(ACCOUNT, "/me")).collect();
    others.iter().for_each(|it| w.hears(*it, &News::Asleep(true)));
    w.wait(Duration::from_millis(300));
    assert!(w.pages.weighs(looked).is_some_and(|it| it > 0), "its program goes on, with all it has");
    w.pages.place(id, room.place());
    w.pages.press(id, (60.0, 30.0));
    w.pages.press(id, (60.0, 90.0));
    w.until("the next word", || said().0 == 2);
    assert!(said().1.starts_with("Step 8 after "), "{:?}", said());
    assert!(!w.heard(id, |n| matches!(n, News::Loading)), "it was not loaded anew");
}

fn keeps_cookie(
    w: &World,
    store: &objc2_web_kit::WKWebsiteDataStore,
    name: &'static str,
) -> Option<Retained<NSHTTPCookie>> {
    let there: Rc<RefCell<Option<Retained<NSHTTPCookie>>>> = Rc::default();
    let into = there.clone();
    let block = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
        // SAFETY: the engine hands over a live list.
        let all = unsafe { all.as_ref() };
        *into.borrow_mut() = all.iter().find(|it| it.name().to_string() == name);
    });
    // SAFETY: on the main thread.
    unsafe { store.httpCookieStore().getAllCookies(&block) };
    w.wait(Duration::from_millis(500));
    there.take()
}

/// The site renews its session by itself, as every page that asks for news does, and then the person closes Nova.
fn a_session_that_a_site_renews_lasts_when_nova_closes() {
    let (data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/quiet");
    w.pages.place(page, room.place());
    // SAFETY: a live view on its own thread.
    let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
    w.until("the cookie", || keeps_cookie(&w, &store, "room").is_some());
    w.wait(Duration::from_secs(1));
    w.js(&room, "(fetch('/quiet').then(() => document.title = 'renewed'), 1)");
    w.until("the new one", || w.heard(page, |n| *n == News::Title("renewed".into())));
    w.wait(Duration::from_secs(8));
    let before = keeps_cookie(&w, &store, "room").expect("the cookie").isSessionOnly();
    drop(w);
    let w = World::new(data.path());
    w.wait(Duration::from_secs(2));
    let after = keeps_cookie(&w, &store, "room").expect("the cookie").isSessionOnly();
    assert_eq!((before, after), (true, false), "(while its page is there, after Nova closed): goes with the engine");
}

/// The same where the person closes the tab right after it, and nobody is there any more to say so.
fn a_session_that_a_site_renews_lasts_when_its_tab_closes() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/quiet");
    w.pages.place(page, room.place());
    // SAFETY: a live view on its own thread.
    let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
    w.until("the cookie", || keeps_cookie(&w, &store, "room").is_some());
    // All that came of its first load is over.
    w.wait(Duration::from_secs(6));
    w.js(&room, "(fetch('/quiet').then(() => document.title = 'renewed'), 1)");
    w.until("the new one", || w.heard(page, |n| *n == News::Title("renewed".into())));
    w.wait(Duration::from_millis(300));
    w.pages.close(page);
    w.wait(Duration::from_secs(3));
    assert!(!keeps_cookie(&w, &store, "room").expect("the cookie").isSessionOnly(), "it goes with the engine");
}

const RENEWS: &str = "NOVA_TEST_RENEWS";

/// Each time another program, and the site gives a new key at every visit. Nova closes the moment it is there, and the site
/// signs out whoever comes with an older one.
fn the_newest_key_comes_back_after_a_restart() {
    if let Some(data) = std::env::var_os(RENEWS) {
        let w = World::new(std::path::Path::new(&data));
        let last = std::env::var("NOVA_TEST_DOES").expect("which one it gave");
        w.site.log().lock().expect("the list").push(format!("gave key {last}"));
        let page = w.open_as(Profile::Mine, "/key-once");
        w.until("an answer", || {
            w.heard(page, |n| matches!(n, News::Title(it) if it == "has it" || it == "signed out"))
        });
        let out = w.site.asked().iter().any(|it| it.starts_with("signed out"));
        return println!("out {out} gave {}", crate::site::keys(&w.site.log().lock().expect("the list")));
    }
    let data = Data::new();
    for last in 0..4 {
        let next = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "the_newest_key_comes_back_after_a_restart"])
            .envs([(RENEWS, data.path().as_os_str()), ("NOVA_TEST_DOES", last.to_string().as_ref())])
            .output();
        let next = next.expect("its words");
        let said = String::from_utf8_lossy(&[next.stdout, next.stderr].concat()).into_owned();
        assert!(said.contains(&format!("out false gave {}", last + 1)), "{last}: {said}");
    }
}

/// Each time another program, as after a restart: one that closes right after the site renewed its session, one that ends
/// without a word some seconds after the person closed the last page, and each time the next one. What a site renewed while its
/// page was there goes with such an end: it could only be kept by writing it while the site renews it.
fn a_session_that_a_site_renews_is_there_after_a_restart() {
    if let Some(data) = std::env::var_os(RENEWS) {
        let does = std::env::var("NOVA_TEST_DOES").expect("what");
        let w = World::new(std::path::Path::new(&data));
        let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
        let page = w.open_as(Profile::Mine, if does == "looks" { "/count" } else { "/quiet" });
        w.pages.place(page, room.place());
        // SAFETY: a live view on its own thread.
        let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
        if does == "looks" {
            return println!("there {}", keeps_cookie(&w, &store, "room").is_some());
        }
        w.until("the cookie", || keeps_cookie(&w, &store, "room").is_some());
        w.js(&room, "(fetch('/quiet').then(() => document.title = 'renewed'), 1)");
        w.until("the new one", || w.heard(page, |n| *n == News::Title("renewed".into())));
        if does == "ends" {
            w.pages.close(page);
            w.wait(Duration::from_secs(8));
            std::process::abort();
        }
        return;
    }
    for does in ["closes", "ends"] {
        let data = Data::new();
        let run = |does: &str| {
            let next = std::process::Command::new(std::env::current_exe().expect("this program"))
                .args(["--exact", "a_session_that_a_site_renews_is_there_after_a_restart"])
                .envs([(RENEWS, data.path().as_os_str()), ("NOVA_TEST_DOES", does.as_ref())])
                .output();
            let next = next.expect("its words");
            String::from_utf8_lossy(&[next.stdout, next.stderr].concat()).into_owned()
        };
        let first = run(does);
        let then = run("looks");
        assert!(then.contains("there true"), "{does}: {first} {then}");
    }
}

fn cookie_of(host: &str, name: &str, value: &str) -> signins::Cookie {
    signins::Cookie {
        host: host.into(),
        path: "/".into(),
        name: name.into(),
        value: Secret::new(value.into()),
        ends: Some(4_102_444_800),
        secure: false,
        http_only: true,
        same_site: Some(signins::SameSite::Lax),
    }
}

fn takes_in(w: &World, new: Vec<signins::Cookie>) -> signins::Took {
    let there: Rc<RefCell<Option<Result<signins::Took, String>>>> = Rc::default();
    let into = there.clone();
    w.pages.takes_in(new, move |took| *into.borrow_mut() = Some(took));
    w.until("the engine to have them", || there.borrow().is_some());
    there.take().expect("an answer").expect("a store")
}

/// All cookies of the person's store, each in one line.
fn all_cookies(w: &World, store: &objc2_web_kit::WKWebsiteDataStore) -> Vec<String> {
    let there: Rc<RefCell<Option<Vec<String>>>> = Rc::default();
    let into = there.clone();
    let block = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
        // SAFETY: the engine hands over a live list.
        let all = unsafe { all.as_ref() };
        let line = |it: Retained<NSHTTPCookie>| {
            let (ends, how) = (it.expiresDate().map(|it| it.timeIntervalSince1970() as i64), it.sameSitePolicy());
            let flags = [it.isSecure(), it.isHTTPOnly()];
            format!("{} {} {}={} {ends:?} {flags:?} {how:?}", it.domain(), it.path(), it.name(), it.value())
        };
        *into.borrow_mut() = Some(all.iter().map(line).collect());
    });
    // SAFETY: on the main thread.
    unsafe { store.httpCookieStore().getAllCookies(&block) };
    w.until("the cookies", || there.borrow().is_some());
    let mut all = there.take().expect("a list");
    all.sort();
    all
}

/// Two thousand of them, as in a browser that was used for years, and then Nova ends without a word.
fn sign_ins_of_another_browser_are_there_after_a_restart() {
    const MANY: usize = 2000;
    if let Some(data) = std::env::var_os(RENEWS) {
        let w = World::new(std::path::Path::new(&data));
        let takes = std::env::var("NOVA_TEST_DOES").expect("what") == "takes";
        let ends = std::env::var("NOVA_TEST_ENDS").expect("when").parse().ok();
        if takes {
            let mut new: Vec<_> = (1..MANY)
                .map(|n| signins::Cookie {
                    ends,
                    secure: n % 2 == 0,
                    http_only: n % 3 == 0,
                    same_site: [None, Some(signins::SameSite::None), Some(signins::SameSite::Strict)][n % 3],
                    // Below its name too, or for this one host.
                    ..cookie_of(
                        &format!("{}s{}.example", ["", "."][n % 2], n % 400),
                        &format!("c{n}"),
                        &format!("v {n}=\"\u{e4}"),
                    )
                })
                .collect();
            new.push(cookie_of("127.0.0.1", "auth_token", "ada"));
            let took = takes_in(&w, new);
            println!("took {} missing {} kept {}", took.sites.len(), took.missing, took.kept.len());
            let own = took.sites.iter().find(|it| it.site == "127.0.0.1");
            println!("marks {:?}", own.map(|it| &it.marks));
        }
        let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
        let page = w.open_as(Profile::Mine, "/me");
        w.pages.place(page, room.place());
        w.hears(page, &News::Loaded { ok: true });
        println!("who {}", w.js(&room, "who.textContent"));
        // SAFETY: a live view on its own thread.
        let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
        let all = all_cookies(&w, &store);
        println!("there {}", all.len());
        all.iter().filter(|it| ["c1=", "c2=", "c3="].iter().any(|n| it.contains(n))).for_each(|it| println!("{it}"));
        if takes {
            w.wait(Duration::from_secs(8));
            std::process::abort();
        }
        return;
    }
    let data = Data::new();
    // The engine keeps none for longer than 400 days, and neither does Chrome.
    let ends = (std::time::UNIX_EPOCH.elapsed().expect("a clock") + Duration::from_secs(300 * 86400)).as_secs();
    let run = |does: &str| {
        let next = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "sign_ins_of_another_browser_are_there_after_a_restart"])
            .envs([(RENEWS, data.path().as_os_str()), ("NOVA_TEST_DOES", does.as_ref())])
            .env("NOVA_TEST_ENDS", ends.to_string())
            .output();
        let next = next.expect("its words");
        String::from_utf8_lossy(&[next.stdout, next.stderr].concat()).into_owned()
    };
    let first = run("takes");
    // The sites of the numbers, and the one on this computer.
    assert!(first.contains("took 401 missing 0 kept 0") && first.contains("marks Some([\"auth_token\"])"), "{first}");
    let then = run("looks");
    for said in [&first, &then] {
        assert!(said.contains("who auth_token=ada") && said.contains(&format!("there {MANY}")), "{first} {then}");
        for line in [
            format!(".s1.example / c1=v 1=\"\u{e4} Some({ends}) [false, false] None"),
            format!("s2.example / c2=v 2=\"\u{e4} Some({ends}) [true, false] Some(\"strict\")"),
            format!(".s3.example / c3=v 3=\"\u{e4} Some({ends}) [false, true] None"),
        ] {
            assert!(said.contains(&line), "{line}: {first} {then}");
        }
    }
}

/// What the person has here wins over the other browser. A visit without a sign-in is none, so one from there comes in over
/// it. What would take the place of something that is here, and says of itself no more than that does, stays out.
fn where_the_person_is_signed_in_already_nothing_comes_in() {
    let (_data, w) = world();
    let own = [(".bread.example", "auth_token"), ("park.example", "seen"), ("shop.example", "seen")];
    let own = takes_in(&w, own.map(|(host, name)| cookie_of(host, name, "here")).to_vec());
    assert_eq!(own.missing, 0);
    w.pages.sites(vec![("mail.example".into(), true)]);
    let new = [
        ("www.bread.example", "auth_token"),
        ("bread.example", "more"),
        ("mail.example", "sid"),
        ("park.example", "seen"),
        ("shop.example", "seen"),
        ("shop.example", "auth_token"),
    ];
    let second = takes_in(&w, new.map(|(host, name)| cookie_of(host, name, "there")).to_vec());
    let kept = ["bread.example", "mail.example", "park.example"].map(String::from);
    assert_eq!((&*second.kept, second.missing), (&kept[..], 0));
    let of = |it: &signins::Came| (it.site.clone(), it.marks.len());
    assert_eq!(second.sites.iter().map(of).collect::<Vec<_>>(), [("shop.example".to_owned(), 1)]);
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    w.pages.place(w.open_as(Profile::Mine, "/me"), room.place());
    // SAFETY: a live view on its own thread.
    let store = unsafe { room.page().expect("a page").configuration().websiteDataStore() };
    let all = all_cookies(&w, &store);
    let names: Vec<_> = all.iter().map(|it| it.split(' ').step_by(2).take(2).collect::<Vec<_>>().join(" ")).collect();
    let there = [
        ".bread.example auth_token=here",
        "park.example seen=here",
        "shop.example auth_token=there",
        "shop.example seen=there",
    ];
    assert_eq!(names, there);
    // A sign-in can count at one of its hosts alone, and it can be taken out again.
    let new =
        [("app.plan.example", "auth_token"), (".plan.example", "remember_me"), ("other.plan.example", "auth_other")];
    let took = takes_in(&w, new.map(|(host, name)| cookie_of(host, name, "there")).to_vec());
    let plan = &took.sites[0];
    assert_eq!((&*plan.site, &*plan.address), ("plan.example", "https://app.plan.example"));
    assert_eq!(plan.marks, ["auth_token", "remember_me"]);
    assert_eq!(all_cookies(&w, &store).len(), 7);
    let takes_out = |took: signins::Took| {
        let left: Rc<RefCell<Option<Vec<signins::Named>>>> = Rc::default();
        let into = left.clone();
        w.pages.takes_out(took.cookies, took.before, move |it| *into.borrow_mut() = Some(it));
        w.until("they are out", || left.borrow().is_some());
        assert!(left.take().expect("an answer").is_empty(), "nothing of it is left");
    };
    takes_out(took);
    assert_eq!(all_cookies(&w, &store), all);
    // And what one of them took the place of is back.
    takes_out(second);
    let all = all_cookies(&w, &store);
    assert!(all.len() == 3 && all.iter().all(|it| it.contains("=here ")), "{all:?}");
}

/// A page sends the window to a site that never answers, and stays what one sees.
fn the_address_is_that_of_the_page_one_sees() {
    let (_data, w) = world();
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let bank = format!("http://localhost:{}/sign-in", silent.local_addr().expect("an address").port());
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let page = w.open_as(Profile::Mine, "/door");
    w.pages.place(page, room.place());
    w.wait(Duration::from_secs(1));
    w.start_js(&room, &format!("location.href = '{bank}'"));
    w.wait(Duration::from_secs(3));
    let says =
        w.news.borrow().iter().rev().find_map(|(_, n)| if let News::Address(a) = n { Some(a.clone()) } else { None });
    let there = w.js(&room, "location.href + ' ' + document.querySelectorAll('input[type=password]').length");
    assert!(there.starts_with(&w.site.at("/door")) && there.ends_with(" 1"), "{there}");
    assert_eq!(says, Some(w.site.at("/door")), "the form of {there} is what one sees");
    // What the person types is shown at once, and stays when the page sends itself on meanwhile.
    let typed = format!("http://localhost:{}/typed", silent.local_addr().expect("an address").port());
    w.clear();
    w.pages.go(page, &typed);
    w.until("what was typed", || w.heard(page, |n| *n == News::Address(typed.clone())));
    assert_eq!(
        w.pages.at(page),
        Some(w.site.at("/door")),
        "what is decided by the address goes by the page that is there"
    );
    w.start_js(&room, &format!("location.href = '{bank}'"));
    w.wait(Duration::from_secs(2));
    assert!(!w.heard(page, |n| *n == News::Address(bank.clone())), "nobody asked for it");
    // The page took the place of what was typed and is still the one that one sees.
    let says =
        w.news.borrow().iter().rev().find_map(|(_, n)| if let News::Address(a) = n { Some(a.clone()) } else { None });
    // SAFETY: a live view on its own thread.
    let goes = unsafe { room.page().expect("a page").URL() }.and_then(|url| url.absoluteString());
    assert_eq!(says, Some(w.site.at("/door")), "the engine goes to {goes:?}");
    assert_eq!(w.pages.at(page), Some(w.site.at("/door")));
}
