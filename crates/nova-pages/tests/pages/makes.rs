//! A password for a program, made on the page of the one who keeps the mail. It opens the whole mailbox: the person takes it
//! over with one press in Nova's window, and nobody and nothing else gets it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_pages::*;

use crate::site::Touch;
use crate::world;
use crate::world::{ACCOUNT, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("what_i_made_goes_over_by_my_press", what_i_made_goes_over_by_my_press),
    ("without_a_second_step_there_is_none_to_make", without_a_second_step_there_is_none_to_make),
    ("an_agent_sees_nothing_where_passwords_are_made", an_agent_sees_nothing_where_passwords_are_made),
    ("a_look_alike_a_frame_and_an_agents_page_give_nothing", a_look_alike_a_frame_and_an_agents_page_give_nothing),
    ("of_my_app_at_slack_only_its_number_leaves_the_page", of_my_app_at_slack_only_its_number_leaves_the_page),
];

const MADE: &str = "abcdefghijklmnop";

fn maker(w: &World) {
    w.pages.maker_is(&format!("http://127.0.0.1:{}", w.site.port));
}

fn title(w: &World, page: PageId, to: &str) {
    w.until(to, || {
        let news = w.news.borrow();
        let mut titles = news.iter().rev().filter(|(id, _)| *id == page);
        titles.find_map(|(_, n)| if let News::Title(t) = n { Some(t == to) } else { None }) == Some(true)
    });
}

fn far(w: &World, page: PageId) -> Option<Making> {
    let news = w.news.borrow();
    let mut all = news.iter().rev().filter(|(id, _)| *id == page);
    all.find_map(|(_, n)| if let News::Makes(it) = n { Some(*it) } else { None }).flatten()
}

/// Name, password and the second step, with the person's own keys.
fn signs_in(w: &World, page: PageId, code: &str) {
    w.looks(page);
    for (at, words) in [("name", "ada@gmail.com"), ("word", "tiger-4711-ada"), ("code", code)] {
        title(w, page, at);
        // The engine of Windows takes no key before a page has painted, and nobody writes before they see it.
        #[cfg(windows)]
        {
            let here = w.news.borrow().len();
            w.until("a picture of it", || {
                w.news.borrow()[here..].iter().any(|(id, n)| *id == page && matches!(n, News::Seen { .. }))
            });
        }
        w.touch(page, Touch::Words(words.into()));
        w.touch(page, Touch::Key("Enter".into()));
    }
}

fn makes_one(w: &World, page: PageId) {
    title(w, page, "name");
    w.touch(page, Touch::Words("Nova".into()));
    w.touch(page, Touch::Key("Enter".into()));
    title(w, page, "made");
    // Longer than the page's own look at itself takes.
    w.wait(Duration::from_millis(800));
}

fn takes(w: &World, page: PageId) -> Option<String> {
    let said: Rc<RefCell<Option<Option<Secret>>>> = Rc::default();
    let into = said.clone();
    w.pages.takes_made(page, move |it| *into.borrow_mut() = Some(it));
    w.until("an answer", || said.borrow().is_some());
    said.take().flatten().map(|it| it.into_words().to_string())
}

#[cfg_attr(windows, test)]
fn what_i_made_goes_over_by_my_press() {
    let (_data, w) = world();
    maker(&w);
    let page = w.open_as(Profile::Mine, "/apppasswords");
    signs_in(&w, page, "123456");
    w.until("the form", || far(&w, page) == Some(Making::Form));
    assert_eq!(takes(&w, page), None, "none is made yet");
    makes_one(&w, page);
    assert_eq!(far(&w, page), Some(Making::Made));
    // Nothing that the page tells the window has it.
    assert!(!format!("{:?}", w.news.borrow()).replace(' ', "").contains(MADE));
    assert_eq!(takes(&w, page).as_deref(), Some(MADE));
    // One that is signed in with several accounts has a number before the path.
    w.pages.go(page, &w.site.at("/u/1/apppasswords?open"));
    w.until("the form", || far(&w, page) == Some(Making::Form));
    w.pages.go(page, &w.site.at("/words"));
    w.until("nothing more", || far(&w, page).is_none());
}

#[cfg_attr(windows, test)]
fn without_a_second_step_there_is_none_to_make() {
    let (_data, w) = world();
    maker(&w);
    let page = w.open_as(Profile::Mine, "/apppasswords");
    signs_in(&w, page, "000000");
    w.until("the word", || far(&w, page) == Some(Making::Nothing));
    assert_eq!(takes(&w, page), None);
}

#[cfg_attr(windows, test)]
fn an_agent_sees_nothing_where_passwords_are_made() {
    let (_data, w) = world();
    maker(&w);
    let shut = |answer: Answer| {
        assert_eq!(answer.end, End::Maker, "{answer:?}");
        assert!(answer.pictures.is_empty() && answer.seen.is_none() && !answer.text.contains("Create"), "{answer:?}");
        assert!(answer.text.contains("Connect a mailbox"), "{answer:?}");
    };
    let its = w.open_as(ACCOUNT, "/apppasswords?open");
    // Only a page in front gives its field the keyboard on Windows, and its title says that.
    w.looks(its);
    title(&w, its, "name");
    shut(w.run(its, "press('Create'); return look()"));
    // On its way there in the middle of a program, by an address and by where another one leads.
    let onward = [format!("goto('{}')", w.site.at("/apppasswords?open")), "press('Goes')".into()];
    for to in onward {
        let its = w.open_as(ACCOUNT, &format!("/leads?{}", w.site.at("/apppasswords?open")));
        shut(w.run(its, &format!("{to}; pause(2); press('Create'); say(read()); picture(); return look()")));
    }
    // Elsewhere it goes on as ever.
    let its = w.open_as(ACCOUNT, "/words");
    assert!(w.does(its, "return read()").contains("One fish"));
    // Nor on the person's own, which they gave it to read.
    let mine = w.open_as(Profile::Mine, "/apppasswords?open");
    w.looks(mine);
    makes_one(&w, mine);
    shut(w.run(mine, "return read()"));
    assert_eq!(takes(&w, mine).as_deref(), Some(MADE), "and it is still the person's");
}

#[cfg_attr(windows, test)]
fn a_look_alike_a_frame_and_an_agents_page_give_nothing() {
    let (_data, w) = world();
    maker(&w);
    let real = "/apppasswords?open";
    let other = format!("http://localhost:{}{real}", w.site.port);
    for (address, how) in [(other, "another site"), (w.site.at("/alike/apppasswords"), "another page of the same site")]
    {
        let page = w.pages.open(Profile::Mine, &address);
        // `localhost` answers later than its number, and who looks before a page is there gives it no keyboard on Windows.
        w.until("the page", || w.news.borrow().iter().any(|(id, n)| *id == page && matches!(n, News::Loaded { .. })));
        w.looks(page);
        makes_one(&w, page);
        assert_eq!((takes(&w, page), far(&w, page)), (None, None), "{how}");
    }
    let page = w.open_as(Profile::Mine, &format!("/leads?{}", w.site.at(real)));
    w.until("the frame", || w.site.heard("127.0.0.1", "/apppasswords"));
    w.wait(Duration::from_secs(1));
    assert_eq!((takes(&w, page), far(&w, page)), (None, None), "a frame");
    let its = w.open_as(ACCOUNT, real);
    w.looks(its);
    makes_one(&w, its);
    assert_eq!((takes(&w, its), far(&w, its)), (None, None), "a page of an agent");
}

/// Its secrets stand beside it, one of them as text and one that looks the same.
#[cfg_attr(windows, test)]
fn of_my_app_at_slack_only_its_number_leaves_the_page() {
    let (_data, w) = world();
    maker(&w);
    let apps = |page: PageId| {
        let news = w.news.borrow();
        let all = news.iter().filter(|(id, _)| *id == page);
        all.filter_map(|(_, n)| if let News::App(it) = n { Some(it.clone()) } else { None }).collect::<Vec<_>>()
    };
    let page = w.open_as(Profile::Mine, "/apps/A0123NOVA");
    w.until("its number", || !apps(page).is_empty());
    w.wait(Duration::from_millis(1500));
    assert_eq!(apps(page), ["4711001122.9922003344"], "once");
    let said = format!("{:?}", w.news.borrow());
    for secret in ["0123456789.9876543210", "the-word-that"] {
        assert!(!said.contains(secret), "{secret}");
    }
    let others = [
        (w.open_as(Profile::Mine, "/apps/A0123OTHER"), "another app of mine"),
        (w.open_as(Profile::Mine, "/alike/apps/A0123NOVA"), "another page of the same site"),
        (w.pages.open(Profile::Mine, &format!("http://localhost:{}/apps/A0123NOVA", w.site.port)), "another site"),
        (w.open_as(ACCOUNT, "/apps/A0123NOVA"), "a page of an agent"),
    ];
    w.wait(Duration::from_secs(3));
    for (page, how) in others {
        assert_eq!(apps(page), Vec::<String>::new(), "{how}");
    }
}
