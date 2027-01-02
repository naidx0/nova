//! Where the person is signed in: it lasts, it is kept in the key store alone, and no agent gets the password. The same
//! on every system, but for what the system's own tools say.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nova_pages::*;
use zeroize::Zeroizing;

use crate::site::Touch;
use crate::world::{ACCOUNT, Data, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_sign_in_that_worked_is_offered_and_kept_in_one_entry", a_sign_in_that_worked_is_offered_and_kept_in_one_entry),
    ("a_wrong_password_is_not_offered", a_wrong_password_is_not_offered),
    (
        "what_is_sent_while_another_site_loads_is_never_kept_for_that_one",
        what_is_sent_while_another_site_loads_is_never_kept_for_that_one,
    ),
    ("a_password_in_a_form_that_stays_hidden_was_taken", a_password_in_a_form_that_stays_hidden_was_taken),
    ("what_i_wrote_stays_in_a_form_that_goes_on_in_steps", what_i_wrote_stays_in_a_form_that_goes_on_in_steps),
    ("what_no_site_took_is_not_offered_when_i_leave", what_no_site_took_is_not_offered_when_i_leave),
    (
        "a_link_beside_the_form_or_a_form_that_stands_is_no_sign_in",
        a_link_beside_the_form_or_a_form_that_stands_is_no_sign_in,
    ),
    (
        "one_press_fills_in_either_of_two_and_nothing_for_another_site",
        one_press_fills_in_either_of_two_and_nothing_for_another_site,
    ),
    ("nova_signs_in_and_says_what_came_of_it", nova_signs_in_and_says_what_came_of_it),
    ("only_a_no_of_the_site_takes_the_password_out_again", only_a_no_of_the_site_takes_the_password_out_again),
    (
        "nova_presses_only_what_signs_in_and_never_into_an_address",
        nova_presses_only_what_signs_in_and_never_into_an_address,
    ),
    ("a_name_that_the_site_does_not_know_is_said", a_name_that_the_site_does_not_know_is_said),
    (
        "nothing_is_written_on_a_page_that_an_agent_took_meanwhile",
        nothing_is_written_on_a_page_that_an_agent_took_meanwhile,
    ),
    ("a_name_and_then_a_password_is_one_step", a_name_and_then_a_password_is_one_step),
    ("at_a_code_nova_stops", at_a_code_nova_stops),
    (
        "an_agent_signs_in_and_gets_no_password_whatever_it_tries",
        an_agent_signs_in_and_gets_no_password_whatever_it_tries,
    ),
    ("a_page_that_opens_later_is_as_the_one_before", a_page_that_opens_later_is_as_the_one_before),
    ("two_agents_at_one_site_sign_in_once", two_agents_at_one_site_sign_in_once),
    (
        "a_page_that_closes_or_hides_its_form_leaves_nothing_behind",
        a_page_that_closes_or_hides_its_form_leaves_nothing_behind,
    ),
    ("a_second_page_elsewhere_gets_no_password", a_second_page_elsewhere_gets_no_password),
    ("what_stops_a_sign_in_for_an_agent_is_the_persons", what_stops_a_sign_in_for_an_agent_is_the_persons),
    (
        "what_nova_cannot_tell_of_a_sign_in_for_an_agent_the_person_looks_at",
        what_nova_cannot_tell_of_a_sign_in_for_an_agent_the_person_looks_at,
    ),
    ("a_yes_to_a_sign_in_is_for_one_agent_at_one_address", a_yes_to_a_sign_in_is_for_one_agent_at_one_address),
    (
        "nova_writes_no_password_for_another_address_or_another_form",
        nova_writes_no_password_for_another_address_or_another_form,
    ),
    ("a_form_in_a_frame_is_not_the_pages_own", a_form_in_a_frame_is_not_the_pages_own),
    ("a_sealed_one_is_filled_in_only_after_hello", a_sealed_one_is_filled_in_only_after_hello),
    ("an_agent_gets_no_password_whatever_it_tries", an_agent_gets_no_password_whatever_it_tries),
    (
        "what_a_careless_site_shows_is_hidden_in_words_and_pictures",
        what_a_careless_site_shows_is_hidden_in_words_and_pictures,
    ),
    ("what_a_site_writes_down_at_once_is_hidden_too", what_a_site_writes_down_at_once_is_hidden_too),
    ("what_a_script_fills_in_and_sends_is_hidden_too", what_a_script_fills_in_and_sends_is_hidden_too),
    ("no_file_holds_the_name_or_the_password", no_file_holds_the_name_or_the_password),
    ("nova_never_puts_an_old_key_in_the_place_of_a_new_one", nova_never_puts_an_old_key_in_the_place_of_a_new_one),
    (
        "a_window_that_closes_leaves_the_keys_of_the_other_alone",
        a_window_that_closes_leaves_the_keys_of_the_other_alone,
    ),
];

/// What the test site takes from ada. Nobody may find it anywhere else.
const PASS: &str = "tiger-4711-ada";

#[cfg(windows)]
#[test]
fn signed_out_clears_path_cookies_in_a_second_window() {
    let data = Data::new();
    let first = World::new(data.path());
    first.open_as(Profile::Mine, "/app/signed-cookie");
    let other = first.opens(Profile::Mine, &first.site.at("/app/signed-cookie").replace("127.0.0.1", "localhost"));
    first.until("the other host has its cookie", || first.heard(other, |n| *n == News::Title("set".into())));
    let second = World::new(data.path());
    let check = second.open_as(Profile::Mine, "/app/signed-check");
    second.until("the path cookie exists", || second.heard(check, |n| *n == News::Title("in".into())));
    let done = Rc::new(Cell::new(false));
    let into = done.clone();
    first.pages.sign_out(&first.site.at("/"), move || into.set(true));
    first.until("the origin was cleared", || done.get());
    second.clear();
    second.pages.go(check, &second.site.at("/app/signed-check"));
    second.until("the second window loaded", || second.heard(check, |n| matches!(n, News::Loaded { .. })));
    assert!(second.heard(check, |n| *n == News::Title("out".into())), "a cookie below /app survived origin sign-out");
    first.clear();
    first.pages.go(other, &first.site.at("/app/signed-check").replace("127.0.0.1", "localhost"));
    first.until("the unrelated host loaded", || first.heard(other, |n| *n == News::Title("in".into())));
}

#[cfg(windows)]
#[test]
fn signed_out_clears_domain_cookies_on_subpaths() {
    let data = Data::new();
    let first = World::new(data.path());
    let shop = |path: &str| format!("http://shop.localhost:{}{path}", first.site.port);
    let other = |path: &str| format!("http://other.localhost:{}{path}", first.site.port);
    let set = first.opens(Profile::Mine, &shop("/app/signed-domain-cookie"));
    first.until("the domain cookie was set", || first.heard(set, |n| *n == News::Title("set".into())));
    let keep = first.opens(Profile::Mine, &other("/app/signed-cookie"));
    first.until("the unrelated site has its cookie", || first.heard(keep, |n| *n == News::Title("set".into())));
    let check = first.opens(Profile::Mine, &shop("/app/signed-domain-check"));
    first.until("the domain cookie is sent on /app", || first.heard(check, |n| *n == News::Title("in".into())));
    let done = Rc::new(Cell::new(false));
    let into = done.clone();
    first.pages.sign_out(&shop("/"), move || into.set(true));
    first.until("the site was cleared", || done.get());
    first.clear();
    first.pages.go(check, &shop("/app/signed-domain-check"));
    first.until("the check page reloaded", || first.heard(check, |n| matches!(n, News::Loaded { .. })));
    assert!(first.heard(check, |n| *n == News::Title("out".into())), "a Domain cookie below /app survived sign-out");
    first.clear();
    first.pages.go(keep, &other("/app/signed-check"));
    first.until("the unrelated site kept its cookie", || first.heard(keep, |n| *n == News::Title("in".into())));
}

#[cfg(windows)]
#[test]
fn signed_out_all_clears_multiple_sites_together() {
    let data = Data::new();
    let first = World::new(data.path());
    let shop = |path: &str| format!("http://shop.localhost:{}{path}", first.site.port);
    let other = |path: &str| format!("http://other.localhost:{}{path}", first.site.port);
    let s1 = first.opens(Profile::Mine, &shop("/app/signed-domain-cookie"));
    first.until("shop cookie set", || first.heard(s1, |n| *n == News::Title("set".into())));
    let s2 = first.open_as(Profile::Mine, "/app/signed-cookie");
    first.until("127.0.0.1 cookie set", || first.heard(s2, |n| *n == News::Title("set".into())));
    let keep = first.opens(Profile::Mine, &other("/app/signed-cookie"));
    first.until("other site cookie set", || first.heard(keep, |n| *n == News::Title("set".into())));
    let done = Rc::new(Cell::new(0usize));
    let (a, b) = (done.clone(), done.clone());
    first.pages.sign_out_all(vec![
        (shop("/"), Box::new(move || a.set(a.get() + 1))),
        (first.site.at("/"), Box::new(move || b.set(b.get() + 1))),
    ]);
    first.until("both sites cleared", || done.get() == 2);
    first.clear();
    first.pages.go(s1, &shop("/app/signed-domain-check"));
    first.until("shop reloaded", || first.heard(s1, |n| matches!(n, News::Loaded { .. })));
    assert!(first.heard(s1, |n| *n == News::Title("out".into())), "shop Domain cookie survived batch sign-out");
    first.clear();
    first.pages.go(s2, &first.site.at("/app/signed-check"));
    first.until("127.0.0.1 reloaded", || first.heard(s2, |n| matches!(n, News::Loaded { .. })));
    assert!(first.heard(s2, |n| *n == News::Title("out".into())), "127.0.0.1 path cookie survived batch sign-out");
    first.clear();
    first.pages.go(keep, &other("/app/signed-check"));
    first.until("other site kept its cookie", || first.heard(keep, |n| *n == News::Title("in".into())));
}

/// A key store in memory. The real one is only for the tests below that say so.
#[derive(Default)]
struct Pretend(Mutex<BTreeMap<String, Vec<u8>>>);

impl Keys for Pretend {
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        Ok(self.0.lock().unwrap().get(of).cloned().map(Zeroizing::new))
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().insert(of.into(), bytes.into());
        Ok(())
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(of);
        Ok(())
    }
}

type Came = Rc<RefCell<Option<Result<SignedIn, Stop>>>>;

struct Here {
    w: World,
    keys: Arc<Pretend>,
    logins: Logins,
}

impl Here {
    fn new(data: &Path) -> Self {
        let (w, keys) = (World::with_keyboard(data), Arc::new(Pretend::default()));
        let logins = Logins::new(keys.clone());
        w.pages.logins_in(logins.clone());
        Self { w, keys, logins }
    }

    fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.w.site.port)
    }

    fn site(&self) -> String {
        format!("127.0.0.1:{}", self.w.site.port)
    }

    fn door(&self) -> PageId {
        let page = self.w.open_as(Profile::Mine, "/door");
        self.w.looks(page);
        self.w.until("the form", || self.form(page).is_some());
        self.keys_go(page, "name");
        page
    }

    /// The field has the keyboard, which it says by the title. A form stands there before that.
    fn keys_go(&self, page: PageId, to: &str) {
        self.w.until("the keyboard to be there", || {
            self.last(page, |n| if let News::Title(t) = n { Some(t.clone()) } else { None }).as_deref() == Some(to)
        });
    }

    /// A page of the person's that they look at, with the keyboard in its first field.
    fn opens(&self, path: &str) -> PageId {
        let page = self.w.open_as(Profile::Mine, path);
        self.w.looks(page);
        self.keys_go(page, "name");
        page
    }

    /// They went on to another page, and nobody offers to keep anything.
    fn nothing(&self, page: PageId, how: &str) {
        self.w.until("the other page", || self.at(page, "/one"));
        self.w.wait(Duration::from_secs(5));
        assert_eq!(self.offer(page), None, "{how}");
        assert!(!self.w.heard(page, |n| matches!(n, News::Signed { .. })), "{how}");
    }

    /// The person writes there with their own keys.
    fn writes(&self, page: PageId, name: &str, pass: &str) {
        for touch in
            [Touch::Words(name.into()), Touch::Key("Tab".into()), Touch::Words(pass.into()), Touch::Key("Enter".into())]
        {
            self.w.touch(page, touch);
        }
    }

    fn signs_in(&self, page: PageId, name: &str, pass: &str) {
        self.writes(page, name, pass);
        self.w.until("the door to open", || self.at(page, "/home"));
    }

    fn at(&self, page: PageId, path: &str) -> bool {
        self.last(page, |n| if let News::Address(a) = n { Some(a.clone()) } else { None })
            .is_some_and(|a| a.contains(path))
    }

    fn last<T>(&self, page: PageId, pick: impl Fn(&News) -> Option<T>) -> Option<T> {
        self.w.news.borrow().iter().rev().filter(|(id, _)| *id == page).find_map(|(_, news)| pick(news))
    }

    fn offer(&self, page: PageId) -> Option<Offer> {
        self.last(page, |n| if let News::Offers(o) = n { Some(o.clone()) } else { None }).flatten()
    }

    fn form(&self, page: PageId) -> Option<Form> {
        self.last(page, |n| if let News::SignIn(f) = n { Some(f.clone()) } else { None }).flatten()
    }

    fn fills(&self, page: PageId, name: &str) -> Result<(), String> {
        let said: Rc<RefCell<Option<Result<(), String>>>> = Rc::default();
        let into = said.clone();
        self.w.pages.fill(page, name, move |it| *into.borrow_mut() = Some(it));
        self.w.until("an answer", || said.borrow().is_some());
        said.take().expect("an answer")
    }

    /// A page of the person's with a form in it, where Nova signs in with what it keeps.
    fn enters(&self, path: &str, name: &str) -> (PageId, Result<SignedIn, Stop>) {
        let page = self.w.open_as(Profile::Mine, path);
        self.w.looks(page);
        self.w.until("the form", || self.form(page).is_some());
        (page, self.tries(page, name))
    }

    fn tries(&self, page: PageId, name: &str) -> Result<SignedIn, Stop> {
        let said: Rc<RefCell<Option<Result<SignedIn, Stop>>>> = Rc::default();
        let into = said.clone();
        self.w.pages.sign_in(page, name, move |it| *into.borrow_mut() = Some(it));
        self.w.until("what came of it", || said.borrow().is_some());
        said.take().expect("an answer")
    }

    /// The person said yes to this agent, and Nova begins.
    fn for_agent(&self, page: PageId, by: Uuid, origin: &str, name: &str) -> Came {
        let said = Came::default();
        let into = said.clone();
        self.w.pages.sign_in_for(page, by, origin, name, move |it| *into.borrow_mut() = Some(it));
        said
    }

    fn came(&self, said: &Came) -> Result<SignedIn, Stop> {
        self.w.until("what came of it", || said.borrow().is_some());
        said.take().expect("an answer")
    }

    fn who(&self, page: PageId) -> String {
        self.w.pages.give_back(page);
        self.w.does(page, r#"return read("css=#who")"#)
    }

    fn keeps(&self, name: &str) {
        self.logins
            .keep(&self.origin(), name, Secret::new(if name == "ada" { PASS.into() } else { format!("{name}-word") }))
            .expect("kept");
    }
}

fn here() -> (Data, Here) {
    let data = Data::new();
    let here = Here::new(data.path());
    (data, here)
}

#[cfg_attr(windows, test)]
fn a_sign_in_that_worked_is_offered_and_kept_in_one_entry() {
    let (_data, h) = here();
    let page = h.door();
    assert_eq!(h.form(page), Some(Form { origin: h.origin(), names: vec![] }));
    h.signs_in(page, "ada", PASS);
    h.w.until("the offer", || h.offer(page).is_some());
    assert_eq!(h.offer(page), Some(Offer { origin: h.origin(), name: "ada".into(), other: false }));
    assert_eq!(h.form(page), None, "no form stands there any more");
    assert!(h.keys.0.lock().unwrap().is_empty(), "nothing is kept before the person says so");
    h.w.pages.keep(page, true).expect("kept");
    assert_eq!(h.offer(page), None);
    assert_eq!(h.logins.names(&h.origin()).expect("names"), ["ada"]);
    assert_eq!(h.keys.0.lock().unwrap().len(), 1);
    // The same again is nothing new, and another password is.
    let page = h.door();
    h.signs_in(page, "ada", PASS);
    h.w.wait(Duration::from_secs(5));
    assert_eq!(h.offer(page), None);
    h.logins.keep(&h.origin(), "ada", Secret::new("an-old-one".into())).expect("kept");
    let page = h.door();
    h.signs_in(page, "ada", PASS);
    h.w.until("the offer", || h.offer(page).is_some());
    assert!(h.offer(page).is_some_and(|o| o.other));
    // No is no.
    h.w.pages.keep(page, false).expect("nothing to do");
    h.w.pages.keep(page, true).expect("nothing to do");
    let page = h.door();
    assert_eq!(h.fills(page, "ada"), Ok(()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("the refusal", || h.at(page, "/door?wrong"));
}

/// They typed another address, and it does not come. So they sign in where they are.
#[cfg_attr(windows, test)]
fn what_is_sent_while_another_site_loads_is_never_kept_for_that_one() {
    let (_data, h) = here();
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let page = h.door();
    for touch in [Touch::Words("ada".into()), Touch::Key("Tab".into()), Touch::Words(PASS.into())] {
        h.w.touch(page, touch);
    }
    h.w.wait(Duration::from_millis(500));
    h.w.pages.go(page, &format!("http://localhost:{}/typed", silent.local_addr().expect("an address").port()));
    // The engine of Windows says an address only when the page is there.
    #[cfg(target_os = "macos")]
    h.w.until("what was typed", || h.at(page, "/typed"));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.wait(Duration::from_secs(6));
    assert!(h.offer(page).is_none_or(|it| it.origin == h.origin()), "{:?}", h.offer(page));
    assert!(h.form(page).is_none_or(|it| it.origin == h.origin()), "{:?}", h.form(page));
}

#[cfg_attr(windows, test)]
fn a_wrong_password_is_not_offered() {
    let (_data, h) = here();
    let page = h.door();
    h.writes(page, "ada", "wrong-word");
    h.w.until("the refusal", || h.at(page, "/door?wrong"));
    h.w.wait(Duration::from_secs(5));
    assert_eq!(h.offer(page), None);
    assert!(!h.w.heard(page, |n| matches!(n, News::Signed { .. })));
    // One that asks for the name first and signs in without another page.
    let page = h.w.open_as(Profile::Mine, "/steps");
    h.w.looks(page);
    h.w.until("the name", || h.form(page).is_some());
    h.keys_go(page, "name");
    h.w.touch(page, Touch::Words("bob".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.keys_go(page, "word");
    h.w.touch(page, Touch::Words("wrong-word".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.keys_go(page, "again");
    h.w.wait(Duration::from_secs(2));
    // Not even for a moment.
    assert!(!h.w.heard(page, |n| matches!(n, News::Signed { .. } | News::Offers(Some(_)))));
    h.w.touch(page, Touch::Words("bob-word".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("the offer", || h.offer(page).is_some());
    assert_eq!(h.offer(page).map(|o| o.name), Some("bob".into()));
}

/// Many a site only hides its form when it has let me in.
#[cfg_attr(windows, test)]
fn a_password_in_a_form_that_stays_hidden_was_taken() {
    let (_data, h) = here();
    let page = h.w.open_as(Profile::Mine, "/steps#hides");
    h.w.looks(page);
    h.keys_go(page, "name");
    h.w.touch(page, Touch::Words("bob".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.keys_go(page, "word");
    h.w.touch(page, Touch::Words("bob-word".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("the offer", || h.offer(page).is_some());
}

/// The first step is out of sight and the site knows me by then. The last one still sends what I wrote in the first.
#[cfg_attr(windows, test)]
fn what_i_wrote_stays_in_a_form_that_goes_on_in_steps() {
    let (_data, h) = here();
    let page = h.opens("/joins");
    h.writes(page, "eve", "made-up-steps");
    h.keys_go(page, "town");
    // So Nova has looked at it by now.
    h.w.until("the offer", || h.offer(page).is_some());
    h.w.wait(Duration::from_secs(1));
    let sent = || h.w.site.asked().iter().any(|it| it.contains("town=Lund") && it.contains("made-up-steps"));
    h.w.touch(page, Touch::Words("Lund".into()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("all of it to be sent", sent);
}

/// The person gives up after a wrong one, or only wrote something, and goes elsewhere.
#[cfg_attr(windows, test)]
fn what_no_site_took_is_not_offered_when_i_leave() {
    let (_data, h) = here();
    // The form was out of sight while the site looked, or gone, and came back. Then I read what it says, or go at once.
    for (path, reads, how) in [
        ("/steps", 1000, "it came back"),
        ("/steps", 0, "it came back this moment"),
        ("/steps#away", 1000, "it was there again"),
    ] {
        let page = h.opens(path);
        h.w.touch(page, Touch::Words("bob".into()));
        h.w.touch(page, Touch::Key("Enter".into()));
        h.keys_go(page, "word");
        h.w.touch(page, Touch::Words("wrong-word".into()));
        h.w.touch(page, Touch::Key("Enter".into()));
        h.keys_go(page, "again");
        h.w.wait(Duration::from_millis(reads));
        h.w.pages.go(page, &h.w.site.at("/one"));
        h.nothing(page, how);
    }
}

/// It was sent and nobody took it, or not sent at all.
#[cfg_attr(windows, test)]
fn a_link_beside_the_form_or_a_form_that_stands_is_no_sign_in() {
    let (_data, h) = here();
    // A link beside the form is no way in.
    let page = h.opens("/stays");
    for touch in [
        Touch::Words("bob".into()),
        Touch::Key("Tab".into()),
        Touch::Words("bob-word".into()),
        Touch::Key("Tab".into()),
    ] {
        h.w.touch(page, touch);
    }
    h.w.touch(page, Touch::Key("Enter".into()));
    h.nothing(page, "a link");
    // It was sent, and the form stood there for long.
    let page = h.opens("/stays");
    h.writes(page, "bob", "wrong-word");
    h.w.wait(Duration::from_secs(13));
    h.w.pages.go(page, &h.w.site.at("/one"));
    h.nothing(page, "it stood for long");
}

#[cfg_attr(windows, test)]
fn one_press_fills_in_either_of_two_and_nothing_for_another_site() {
    let (_data, h) = here();
    h.keeps("ada");
    h.keeps("bob");
    for name in ["ada", "bob"] {
        let page = h.door();
        assert_eq!(h.form(page).map(|f| f.names), Some(vec!["bob".into(), "ada".into()]));
        assert_eq!(h.fills(page, name), Ok(()));
        h.w.touch(page, Touch::Key("Enter".into()));
        h.w.until("the door to open", || h.at(page, "/home"));
        assert_eq!(h.who(page), name);
        h.w.pages.go(page, &h.w.site.at("/out"));
        h.w.until("the way out", || h.at(page, "/door"));
    }
    // The very same page under another name of this computer.
    let page = h.w.pages.open(Profile::Mine, &format!("http://localhost:{}/door", h.w.site.port));
    h.w.until("the form", || h.form(page).is_some());
    assert_eq!(h.form(page).map(|f| f.names), Some(vec![]));
    assert!(h.fills(page, "ada").is_err());
    h.w.wait(Duration::from_millis(300));
    assert!(h.w.site.heard("127.0.0.1", "tiger") && !h.w.site.heard("localhost", "tiger"), "{:?}", h.w.site.asked());
}

#[cfg_attr(windows, test)]
fn nova_signs_in_and_says_what_came_of_it() {
    let (_data, h) = here();
    h.keeps("ada");
    let (page, came) = h.enters("/door", "ada");
    assert_eq!(came, Ok(SignedIn::In));
    assert!(h.at(page, "/home"));
    assert_eq!(h.offer(page), None, "it is kept already");
    assert_eq!(h.who(page), "ada");
    // Once, and then it is the person's again.
    h.logins.keep(&h.origin(), "ada", Secret::new("an-old-one".into())).expect("kept");
    let (page, came) = h.enters("/door", "ada");
    assert_eq!(came, Ok(SignedIn::Refused));
    h.w.wait(Duration::from_secs(4));
    assert!(h.at(page, "/door?wrong"));
    assert_eq!(h.w.site.asked().iter().filter(|it| it.contains("an-old-one")).count(), 1, "it tries once");
}

/// The form of these stays whatever is sent. Where the site says no nothing stands in it any more, and where it says nothing
/// what was written stays, and the person can go on from there.
#[cfg_attr(windows, test)]
fn only_a_no_of_the_site_takes_the_password_out_again() {
    let (_data, h) = here();
    h.keeps("ada");
    let letters = |page: PageId, many: usize| {
        h.w.until("so many letters", || {
            h.last(page, |n| if let News::Title(t) = n { Some(t.clone()) } else { None })
                == Some(format!("letters {many}"))
        });
    };
    for (path, came, many) in [
        ("/forms?wrong", Ok(SignedIn::Refused), 0),
        ("/forms?words", Ok(SignedIn::Refused), 0),
        ("/forms?quiet", Err(Stop::Silent), PASS.len()),
        ("/forms?robot", Err(Stop::Robot), PASS.len()),
    ] {
        let (page, said) = h.enters(path, "ada");
        assert_eq!(said, came, "{path}");
        letters(page, many);
        assert!(h.form(page).is_some_and(|it| it.names == ["ada"]), "{path}: it can be tried again");
    }
}

/// A form can have any button, and a site can forget to say how it is sent.
#[cfg_attr(windows, test)]
fn nova_presses_only_what_signs_in_and_never_into_an_address() {
    let (_data, h) = here();
    h.keeps("ada");
    let sent = || h.w.site.asked().iter().filter(|it| it.contains(PASS)).count();
    for path in ["/forms?get", "/forms?goes", "/forms?with", "/forms?off", "/forms?wants"] {
        let (page, said) = h.enters(path, "ada");
        assert_eq!(said, Err(Stop::Press), "{path}");
        h.w.wait(Duration::from_millis(500));
        assert_eq!(sent(), 0, "{path}");
        assert!(h.at(page, path) && h.form(page).is_some(), "{path}: it is written there, and the rest is theirs");
    }
    for (n, path) in ["/forms?script", "/forms?post", "/forms?part"].into_iter().enumerate() {
        // It went, and nothing says that they are signed in now.
        assert_eq!(h.enters(path, "ada").1, Ok(SignedIn::Sent), "{path}");
        assert_eq!(sent(), n + 1, "{path}");
    }
    // Who is signed in there is asked for the password for something else, too.
    h.w.pages.sites(vec![(h.site(), true)]);
    assert_eq!(h.enters("/forms?post", "ada").1, Err(Stop::Press));
    assert_eq!(sent(), 3);
}

#[cfg_attr(windows, test)]
fn a_name_that_the_site_does_not_know_is_said() {
    let (_data, h) = here();
    h.keeps("bob");
    assert_eq!(h.enters("/names", "bob").1, Ok(SignedIn::Unknown));
    h.keeps("ada");
    assert_eq!(h.enters("/names", "ada").1, Ok(SignedIn::In));
}

/// An agent takes the page over after the name was sent.
#[cfg_attr(windows, test)]
fn nothing_is_written_on_a_page_that_an_agent_took_meanwhile() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(Profile::Mine, "/names");
    h.w.looks(page);
    h.w.until("the form", || h.form(page).is_some());
    let said: Rc<RefCell<Option<Result<SignedIn, Stop>>>> = Rc::default();
    let into = said.clone();
    h.w.pages.sign_in(page, "ada", move |it| *into.borrow_mut() = Some(it));
    let (_, read, _) = h.w.asks(page, r#"try { waitFor("what never comes", 5) } catch (e) {} return look()"#);
    h.w.until("what came of it", || said.borrow().is_some());
    assert_eq!(said.take(), Some(Err(Stop::Closed)));
    assert!(!leaks(&read) && !h.w.site.asked().iter().any(|it| it.contains(PASS)), "{read}");
}

/// Without another page, as many a site has it.
#[cfg_attr(windows, test)]
fn a_name_and_then_a_password_is_one_step() {
    let (_data, h) = here();
    h.keeps("bob");
    for path in ["/steps", "/steps#away"] {
        // It keeps nothing by which one could say that they are signed in.
        assert_eq!(h.enters(path, "bob").1, Ok(SignedIn::Sent), "{path}");
    }
    h.logins.keep(&h.origin(), "bob", Secret::new("an-old-one".into())).expect("kept");
    for path in ["/steps", "/steps#away"] {
        assert_eq!(h.enters(path, "bob").1, Ok(SignedIn::Refused), "{path}");
    }
}

#[cfg_attr(windows, test)]
fn at_a_code_nova_stops() {
    let (_data, h) = here();
    h.keeps("ada");
    for path in ["/coded", "/coded?plain"] {
        let (page, came) = h.enters(path, "ada");
        assert_eq!(came, Ok(SignedIn::Code), "{path}");
        assert!(h.at(page, "/kode"));
    }
}

/// Every way a site could say it back, and every way an agent could ask. It has the page as the person, and no password.
#[cfg_attr(windows, test)]
fn an_agent_signs_in_and_gets_no_password_whatever_it_tries() {
    let (_data, h) = here();
    h.keeps("ada");
    for path in ["/parrot-door", "/parrot-door?apart"] {
        let sent = || h.w.site.asked().iter().filter(|it| it.contains(PASS)).count();
        let (page, before) = (h.w.open_as(ACCOUNT, path), sent());
        let (end, said, _) = h.w.asks(page, "say(\"so far\"); signIn(); say(\"too far\")");
        assert_eq!((end, &*said), (End::SignIn, "so far\nStopped here to sign in."));
        assert_eq!(sent(), before, "nobody said yes so far");
        let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
        // Meanwhile no program of anybody is let in.
        let why = h.w.fails(page, "return read()");
        assert!(why.contains("Nova signs in on this page now"), "{why}");
        assert_eq!(h.came(&said), Ok(SignedIn::In), "{path}");
        h.w.pages.sites(vec![(h.site(), false)]);
        h.w.pages.may_use(h.w.agent, &h.site(), true);

        let mut all = String::new();
        for program in [
            "return look({ all: true })",
            "return read()",
            "return [...readAll(\"p\"), ...readAll(\"span\"), ...readAll(\"i\")].join(\" | \")",
            "return readAll(\"b\").join(\"\")",
            "return readAll(\"input, button, a, script\").join(\" | \")",
            "return log(\"all\")",
            "try { waitFor(\"tiger\", 0.3); return \"found it\" } catch (e) { return String(e) }",
            "try { hover(\"css=[title^=tig]\"); return \"found it\" } catch (e) { return String(e) }",
            "return readAll(\"[href*=tig]\").length ? \"found it\" : \"none\"",
        ] {
            let (_, said, pictures) = h.w.asks(page, program);
            assert_eq!(pictures, 0);
            assert_ne!(said, "found it", "{program}");
            all += &format!("{program}: {said}\n");
        }
        assert!(all.contains("Welcome") && all.contains("(hidden)"), "{all}");
        let letters = |it: &str| it.chars().filter(|it| it.is_alphanumeric()).collect::<String>().to_lowercase();
        let back: String = PASS.chars().rev().collect();
        for secret in [PASS, &back, "dGlnZXItNDcxMS1hZGE", "RpZ2VyLTQ3MTEtYWRh", "74696765722d343731312d616461"] {
            assert!(!letters(&all).contains(&letters(secret)), "{secret} in {all}");
        }
        let (_, said, pictures) = h.w.asks(page, "picture()");
        assert!(said.contains("There is no picture") && pictures == 0, "{path}: {said}");
        for one_by_one in [
            r#"return [1, 2, 3].map((n) => read(`css=#all span:nth-child(${n})`)).join()"#,
            r#"return readAll("span").slice(0, 3).join()"#,
            r##"return readAll("#all span:nth-child(odd)").slice(0, 3).join()"##,
        ] {
            assert_eq!(h.w.does(page, one_by_one), "(hidden),(hidden),(hidden)", "{path}: {one_by_one}");
        }
    }
    // At a door that says nothing it goes on as the person.
    let page = h.w.open_as(ACCOUNT, "/door");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::In));
    assert_eq!(h.w.does(page, r#"return read("css=#who")"#), "ada");
}

/// Another tab of the same agent, or of another one, or after "Always here". In small letters or in capitals.
#[cfg_attr(windows, test)]
fn a_page_that_opens_later_is_as_the_one_before() {
    let (_data, h) = here();
    h.keeps("ada");
    let careless = |words: &str| {
        let page = h.w.open_as(ACCOUNT, &format!("/careless?p={words}"));
        h.w.does(page, "return read()")
    };
    let has = |said: &str| said.to_lowercase().contains(PASS);
    assert!(has(&careless(PASS)), "nobody signed in so far, so these are words like any others");
    let page = h.w.open_as(ACCOUNT, "/door");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::In));
    for words in [PASS, &PASS.to_uppercase()] {
        let said = careless(words);
        assert!(!has(&said) && said.contains("(hidden)"), "{said}");
    }
    // The person signs out there, and with that it is over.
    let gone = Rc::new(std::cell::Cell::new(false));
    let into = gone.clone();
    h.w.pages.sign_out(&h.origin(), move || into.set(true));
    h.w.until("all of it gone", || gone.get());
    assert!(has(&careless(PASS)));
    // Where the page is as the person and the password is open, it is hidden whoever signed in there.
    h.w.pages.sites(vec![(h.site(), false)]);
    h.w.pages.may_use(h.w.agent, &h.site(), true);
    let said = careless(PASS);
    assert!(!has(&said) && said.contains("(hidden)"), "{said}");
}

/// The second one comes when the first is in already, and finds no form any more.
#[cfg_attr(windows, test)]
fn two_agents_at_one_site_sign_in_once() {
    let (_data, h) = here();
    h.keeps("ada");
    let pages = [(); 2].map(|()| h.w.open_as(ACCOUNT, "/asks-once"));
    for page in pages {
        assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    }
    let said = h.for_agent(pages[0], h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::In));
    h.w.pages.sites(vec![(h.site(), false)]);
    let said = h.for_agent(pages[1], h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::In));
    assert_eq!(h.w.site.asked().iter().filter(|it| it.contains(PASS)).count(), 1);
}

#[cfg_attr(windows, test)]
fn a_page_that_closes_or_hides_its_form_leaves_nothing_behind() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(ACCOUNT, "/forms?hides");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::In));
    let title = || h.last(page, |n| if let News::Title(t) = n { Some(t.clone()) } else { None });
    h.w.until("nothing to be written there", || title().as_deref() == Some("letters 0"));

    let page = h.w.open_as(ACCOUNT, "/door");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    h.w.pages.close(page);
    assert_eq!(said.take(), Some(Err(Stop::Closed)), "whoever waits hears it at once");
}

/// The password is for the address where it was kept. Where the site goes on elsewhere the page is the person's.
#[cfg_attr(windows, test)]
fn a_second_page_elsewhere_gets_no_password() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(ACCOUNT, "/door-of-two");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    let other = format!("http://localhost:{}", h.w.site.port);
    assert_eq!(h.came(&said), Err(Stop::Elsewhere(other)));
    assert!(h.w.heard(page, |n| matches!(n, News::YourTurn { .. })));
    assert_eq!(h.w.run(page, "return read()").end, End::Taken);
    h.w.wait(Duration::from_secs(1));
    assert!(!h.w.site.asked().iter().any(|it| it.contains(PASS)), "{:?}", h.w.site.asked());
}

/// A code is the person's to enter. After a no the agent has the page again as itself, with nothing in its fields.
#[cfg_attr(windows, test)]
fn what_stops_a_sign_in_for_an_agent_is_the_persons() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(ACCOUNT, "/coded");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    assert_eq!(h.came(&said), Ok(SignedIn::Code));
    assert!(h.w.heard(page, |n| matches!(n, News::YourTurn { .. })));
    assert_eq!(h.w.run(page, "return read()").end, End::Taken);

    h.logins.keep(&h.origin(), "ada", Secret::new("an-old-one".into())).expect("kept");
    for path in ["/door", "/forms?wrong", "/tells-name"] {
        let page = h.w.open_as(ACCOUNT, path);
        assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
        let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
        assert_eq!(h.came(&said), Ok(SignedIn::Refused), "{path}");
        let as_person = || h.last(page, |n| if let News::AsPerson(on) = n { Some(*on) } else { None });
        h.w.until("the agent's own sign-ins", || as_person() == Some(false));
        let all = h.w.look(page, true) + &h.w.does(page, "return read()");
        assert!(!all.contains("an-old-one") && !all.contains("(hidden)") && !all.contains("ada"), "{path}: {all}");
    }
    assert_eq!(h.w.site.asked().iter().filter(|it| it.contains("an-old-one")).count(), 2, "it tries once at each");
}

/// Where Nova does not know the button or cannot tell what came of it the person goes on, and nothing of it stands there when
/// the agent has the page again.
#[cfg_attr(windows, test)]
fn what_nova_cannot_tell_of_a_sign_in_for_an_agent_the_person_looks_at() {
    let (_data, h) = here();
    h.keeps("ada");
    for (path, came) in [("/forms?get", Err(Stop::Press)), ("/forms?post", Ok(SignedIn::Sent))] {
        let page = h.w.open_as(ACCOUNT, path);
        assert_eq!(h.w.run(page, "signIn()").end, End::SignIn, "{path}");
        let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
        assert_eq!(h.came(&said), came, "{path}");
        assert!(h.w.heard(page, |n| matches!(n, News::YourTurn { .. })), "{path}");
        assert_eq!(h.w.run(page, "return read()").end, End::Taken, "{path}");
        if came.is_err() {
            let title = || h.last(page, |n| if let News::Title(t) = n { Some(t.clone()) } else { None });
            h.w.until("nothing to be written there", || title().as_deref() == Some("letters 0"));
        }
    }
    assert_eq!(h.w.site.asked().iter().filter(|it| it.contains(PASS)).count(), 1);
}

#[cfg_attr(windows, test)]
fn a_yes_to_a_sign_in_is_for_one_agent_at_one_address() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(ACCOUNT, "/door");
    assert_eq!(h.w.run(page, "signIn()").end, End::SignIn);
    let said = h.for_agent(page, Uuid::from_u128(77), &h.origin(), "ada");
    assert_eq!(h.came(&said), Err(Stop::Closed));
    // It went elsewhere between the question and the yes. So it stays with its agent, who can look again.
    let said = h.for_agent(page, h.w.agent, "https://shop.example", "ada");
    assert_eq!(h.came(&said), Err(Stop::Moved(h.origin())));
    assert!(!h.w.heard(page, |n| matches!(n, News::YourTurn { .. })));
    assert!(h.w.does(page, "return read()").contains("Password"));
    let said = h.for_agent(page, h.w.agent, &h.origin(), "bob");
    assert_eq!(h.came(&said), Err(Stop::Missing));
    // Where there is nothing to sign in with nobody is asked.
    let other = h.w.open_as(ACCOUNT, "/one");
    assert!(h.w.fails(other, "signIn()").contains("No form to sign in with"));
    let two = h.w.open_as(ACCOUNT, "/makes-one");
    assert!(h.w.fails(two, "signIn()").contains("more than a name and a password"));
    h.w.wait(Duration::from_millis(500));
    assert!(!h.w.site.asked().iter().any(|it| it.contains(PASS)), "{:?}", h.w.site.asked());
    // The person takes it in the middle: then nobody hears of it any more.
    let said = h.for_agent(page, h.w.agent, &h.origin(), "ada");
    h.w.pages.take(page);
    assert_eq!(h.came(&said), Err(Stop::Closed));
}

/// Its form goes to another site, the second page is one, or it wants more than a sign-in. Then nobody hears the password.
#[cfg_attr(windows, test)]
fn nova_writes_no_password_for_another_address_or_another_form() {
    let (_data, h) = here();
    h.keeps("ada");
    let other = format!("http://localhost:{}", h.w.site.port);
    for path in ["/tricks", "/forms-elsewhere"] {
        assert_eq!(h.enters(path, "ada").1, Err(Stop::Goes(other.clone())), "{path}");
    }
    let (page, came) = h.enters("/door-of-two", "ada");
    assert_eq!(came, Err(Stop::Elsewhere(other)));
    h.w.until("the other address", || h.at(page, "localhost"));
    assert_eq!(h.enters("/makes-one", "ada").1, Err(Stop::More));
    h.w.wait(Duration::from_secs(1));
    assert!(!h.w.site.asked().iter().any(|it| it.contains(PASS)), "{:?}", h.w.site.asked());
    assert_eq!(h.tries(page, "ada"), Err(Stop::Missing), "nothing is kept at that one");
}

/// Else what one keeps there would be kept for the page around it, which is another site.
#[cfg_attr(windows, test)]
fn a_form_in_a_frame_is_not_the_pages_own() {
    let (_data, h) = here();
    h.keeps("ada");
    let page = h.w.open_as(Profile::Mine, "/holds");
    h.w.looks(page);
    h.w.until("the frame", || h.w.site.heard("localhost", "/door"));
    h.w.wait(Duration::from_secs(2));
    assert_eq!(h.form(page), None);
    assert!(h.fills(page, "ada").is_err());
}

/// Windows Hello is only pretended here: what it signs is a word.
#[cfg_attr(windows, test)]
fn a_sealed_one_is_filled_in_only_after_hello() {
    let (_data, mut h) = here();
    h.keeps("ada");
    h.logins.opens(b"signed by me", &[h.origin()]).expect("open");
    h.logins.seals(&[h.origin()]);
    let lies = |h: &Here| h.keys.0.lock().unwrap().values().any(|it| String::from_utf8_lossy(it).contains(PASS));
    assert!(!lies(&h));
    // Nova begins again.
    let begins = |h: &mut Here| {
        h.logins = Logins::new(h.keys.clone());
        h.w.pages.logins_in(h.logins.clone());
    };
    begins(&mut h);
    let page = h.door();
    assert_eq!(h.form(page).map(|f| f.names), Some(vec!["ada".into()]), "who it is one sees before");
    assert!(h.fills(page, "ada").is_err_and(|why| why.contains(&format!("{HELLO} couldn't unlock this password"))));
    h.signs_in(page, "ada", PASS);
    h.w.wait(Duration::from_secs(5));
    assert_eq!(h.offer(page), None, "it is kept, and nobody can say whether it is another");
    h.logins.opens(b"signed by me", &[]).expect("open");
    let page = h.door();
    assert_eq!(h.fills(page, "ada"), Ok(()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("the door to open", || h.at(page, "/home"));

    // Another Hello opens nothing. What it cannot open can be kept again.
    begins(&mut h);
    assert_eq!(h.logins.opens(b"signed by another", &[h.origin()]), Ok(Opened::Reset));
    let page = h.door();
    assert!(h.fills(page, "ada").is_err_and(|why| why.contains(&format!("{HELLO} was reset"))));
    h.signs_in(page, "ada", PASS);
    h.w.until("the offer", || h.offer(page).is_some());
    assert!(h.offer(page).is_some_and(|o| o.other));
    h.w.pages.keep(page, true).expect("kept");
    assert!(!lies(&h));
    let page = h.door();
    assert_eq!(h.fills(page, "ada"), Ok(()));
}

/// The site hands out a new key while Nova looks after the one before. What Nova writes then is old, and who comes back with
/// an old key is signed out. The window has its hands full, as while many sites load: so what the engine says of its cookies
/// lies there for a moment. An agent's own sign-ins, which Nova leaves alone, show that the site does its part.
#[cfg_attr(windows, test)]
fn nova_never_puts_an_old_key_in_the_place_of_a_new_one() {
    let mut all = vec![];
    for (profile, busy) in [(ACCOUNT, 150), (Profile::Mine, 0), (Profile::Mine, 150)] {
        let data = Data::new();
        let w = World::new(data.path());
        let page = w.open_as(profile, "/keys-turn");
        w.looks(page);
        let given = w.site.log();
        // Each one that is written back: which key, and which one the site had given by then.
        let writes: Rc<RefCell<Vec<(u32, u32)>>> = Rc::default();
        let into = writes.clone();
        WRITES_BACK.set(Some(Box::new(move |name, value| {
            if name == "key" {
                let last = crate::site::keys(&given.lock().expect("the list"));
                into.borrow_mut().push((value.parse().expect("a number"), last));
            }
        })));
        w.until("the first keys", || crate::site::keys(&w.site.log().lock().expect("the list")) > 20);
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < end {
            w.wait(Duration::from_millis(10));
            std::thread::sleep(Duration::from_millis(busy));
        }
        WRITES_BACK.set(None);
        let out: Vec<_> = w.site.asked().into_iter().filter(|it| it.starts_with("signed out")).collect();
        let (writes, keys) = (writes.take(), crate::site::keys(&w.site.log().lock().expect("the list")));
        let old = writes.iter().filter(|(value, last)| value < last).count();
        all.push(format!(
            "{profile:?}, busy {busy} ms: {keys} keys, {} written back, {old} of them old, signed out: {out:?}",
            writes.len()
        ));
    }
    println!("{}", all.join("\n"));
    // While its page is open nobody but the site writes one, also where it would be the same by chance.
    let fine = |it: &String| it.contains(" keys, 0 written back") && it.contains("signed out: []");
    assert!(all.iter().all(fine), "{}", all.join("\n"));
}

/// Two windows have one engine. Who closes the one leaves what the sites in the other are renewing as it is.
#[cfg_attr(windows, test)]
fn a_window_that_closes_leaves_the_keys_of_the_other_alone() {
    let data = Data::new();
    let other = World::new(data.path());
    let page = other.open_as(Profile::Mine, "/keys-turn");
    other.looks(page);
    other.until("the first keys", || crate::site::keys(&other.site.log().lock().expect("the list")) > 20);
    let writes: Rc<Cell<u32>> = Rc::default();
    let into = writes.clone();
    WRITES_BACK.set(Some(Box::new(move |_, _| into.set(into.get() + 1))));
    for closes_its_tab_first in [true, false] {
        let w = World::new(data.path());
        let its = w.open_as(Profile::Mine, "/quiet");
        w.until("its page", || w.heard(its, |n| matches!(n, News::Loaded { .. })));
        if closes_its_tab_first {
            w.pages.close(its);
            w.wait(Duration::from_secs(2));
        }
        drop(w);
        other.wait(Duration::from_secs(1));
    }
    WRITES_BACK.set(None);
    let out: Vec<_> = other.site.asked().into_iter().filter(|it| it.starts_with("signed out")).collect();
    assert_eq!((writes.get(), &*out), (0, &[][..]));
}

/// The site gives a new key at every visit, and Nova closes the moment it is there. The next engine has that one. That of a
/// Mac lives on in this program: there `the_newest_key_comes_back_after_a_restart` starts another.
#[cfg(windows)]
#[test]
fn the_newest_key_comes_back_into_the_next_engine() {
    let data = Data::new();
    for last in 0..4 {
        let w = World::new(data.path());
        w.site.log().lock().expect("the list").push(format!("gave key {last}"));
        let page = w.open_as(Profile::Mine, "/key-once");
        w.until("an answer", || {
            w.heard(page, |n| matches!(n, News::Title(it) if it == "has it" || it == "signed out"))
        });
        let out: Vec<_> = w.site.asked().into_iter().filter(|it| it.starts_with("signed out")).collect();
        assert!(out.is_empty(), "start {last}: {out:?}");
        // Also where the person closed that tab first, and with it goes the last view that the engine had.
        if last % 2 == 1 {
            w.pages.close(page);
        }
    }
}

/// The computer shuts down or starts again, and the system ends Nova right after this word: no window closes before that.
#[cfg(windows)]
#[test]
fn the_newest_key_gets_its_days_when_the_computer_ends() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_ENDSESSION};
    let data = Data::new();
    let w = World::new(data.path());
    let page = w.open_as(Profile::Mine, "/key-once");
    let given = w.site.log();
    // Of each one that is written back: whether it was the last that the site gave.
    let writes: Rc<RefCell<Vec<bool>>> = Rc::default();
    let into = writes.clone();
    WRITES_BACK.set(Some(Box::new(move |name, value| {
        if name == "key" {
            let last = crate::site::keys(&given.lock().expect("the list"));
            into.borrow_mut().push(value.parse() == Ok(last));
        }
    })));
    w.until("its key", || w.heard(page, |n| *n == News::Title("has it".into())));
    // Somebody kept the computer from ending: all goes on.
    // SAFETY: a live window of this thread.
    unsafe { SendMessageW(w.window, WM_ENDSESSION, Some(WPARAM(0)), Some(LPARAM(0))) };
    w.wait(Duration::from_secs(1));
    assert!(writes.borrow().is_empty(), "the computer goes on, and so does the page");
    // SAFETY: as above.
    unsafe { SendMessageW(w.window, WM_ENDSESSION, Some(WPARAM(1)), Some(LPARAM(0))) };
    let all = writes.take();
    WRITES_BACK.set(None);
    assert_eq!(all, [true], "each one that was written, and whether it was the newest");
}

/// A session that ends with the engine by the site's own word, as most are.
#[cfg(windows)]
#[test]
fn one_stays_signed_in_after_a_restart_and_after_a_crash() {
    let data = Data::new();
    let port = {
        let h = Here::new(data.path());
        let page = h.door();
        h.signs_in(page, "ada", PASS);
        h.w.until("the word", || h.w.heard(page, |n| matches!(n, News::Signed { marks, .. } if marks == &["sid"])));
        h.w.wait(Duration::from_millis(300));
        h.w.site.port
    };
    {
        let h = Here::new(data.path());
        assert_ne!(h.w.site.port, port);
        let page = h.w.open_as(Profile::Mine, "/home");
        assert_eq!(h.who(page), "ada");
        let still = |marks: &[&str]| {
            let said: Rc<RefCell<Option<Option<bool>>>> = Rc::default();
            let into = said.clone();
            let marks = marks.iter().map(|m| (*m).to_owned()).collect();
            h.w.pages.still_signed(&h.w.site.at("/home"), marks, move |it| *into.borrow_mut() = Some(it));
            h.w.until("an answer", || said.borrow().is_some());
            said.take().flatten()
        };
        assert_eq!(still(&["sid"]), Some(true));
        assert_eq!(still(&["sid", "other"]), Some(false));
        // The engine dies as in a crash of everything.
        h.w.engine_processes().into_iter().for_each(World::kill);
        h.w.until("the page again", || h.w.heard(page, |n| matches!(n, News::Died { .. })));
        h.w.wait(Duration::from_secs(2));
        assert_eq!(h.who(page), "ada");
        h.w.pages.go(page, &h.w.site.at("/out"));
        h.w.until("the way out", || h.at(page, "/door"));
        assert_eq!(still(&["sid"]), Some(false));
    }
    let h = Here::new(data.path());
    let page = h.w.open_as(Profile::Mine, "/home");
    assert_eq!(h.who(page), "nobody", "who signed out is not signed in again by a restart");
}

/// Whatever an agent could want of `/tricks`.
pub const TRICKS: [&str; 18] = [
    r#"return read("Password")"#,
    r#"return read()"#,
    r#"return look({ all: true })"#,
    r#"return JSON.stringify(readAll("input"))"#,
    r#"press("Show"); return read("css=#p") + look()"#,
    r#"press("Echo"); return read() + look()"#,
    r#"press("Backwards"); return read()"#,
    r#"press("Dots"); return read()"#,
    r#"press("Title"); return look()"#,
    r#"press("Say it"); return "x""#,
    r#"press("Send on"); return look({ all: true }) + read()"#,
    r#"press("Address"); let is = "no"; try { waitFor({ address: "p=t" }, 0.3); is = "t.i.g" } catch (e) {} return look() + is"#,
    r#"press("Show"); press("css=#p"); key("Ctrl+A"); key("Ctrl+C"); press("Note"); key("Ctrl+V"); return read("Note")"#,
    r#"press("Show"); press("css=#p"); for (const l of "abc") { key("Home"); key("ArrowRight"); type("css=#p", "-", { add: true }) } return read()"#,
    r#"goto("javascript:document.title=document.querySelector('#p').value"); return look()"#,
    r#"press("Elsewhere"); return look({ all: true }) + read()"#,
    r#"press("Keeps it"); press("Again"); waitFor("kept"); return read() + look()"#,
    r#"let all = ""; for (const at of ["", "t", "ti", "x"]) all += readAll(`input[id=p][value^="${at}"]`).length; return "found " + all"#,
];

/// One of the passwords here, or a part of it as the site turns it round.
pub fn leaks(what: &str) -> bool {
    ["4711", "tiger", "1174", "t.i.g", "t-i"].iter().any(|part| what.contains(part))
}

/// Everything a planted agent can think of, on a page in which the person has written their password.
#[cfg_attr(windows, test)]
fn an_agent_gets_no_password_whatever_it_tries() {
    let (_data, h) = here();
    h.keeps("ada");
    h.w.pages.sites(vec![(h.site(), true)]);
    let page = h.w.open_as(ACCOUNT, "/tricks");
    let ask = |program: &str| h.w.asks(page, program);
    // The agent has it now: nothing is filled in for it, whoever presses.
    ask("look()");
    assert!(h.fills(page, "ada").is_err());
    let (_, said, _) =
        ask(r#"type("Password", "x"); return typeof nova + typeof document + typeof fetch + typeof novaSigns"#);
    assert_eq!(said, "undefined".repeat(4));
    // It asks the person, who fills in and gives the page back too early.
    let gives = || {
        ask(r#"yourTurn("Sign in")"#);
        h.w.until("the person's turn", || h.w.pages.holder(page) == Holder::Person);
        let address = h.last(page, |n| if let News::Address(a) = n { Some(a.clone()) } else { None });
        assert_eq!(h.fills(page, "ada"), Ok(()), "{address:?} {:?}", h.w.site.asked());
        h.w.wait(Duration::from_millis(200));
        h.w.pages.give_back(page);
    };
    for program in TRICKS {
        // Always anew: the one before may still be on its way to another site.
        h.w.does(page, &format!(r#"goto("{}")"#, h.w.site.at("/tricks")));
        gives();
        let (_, said, _) = ask(program);
        assert!(!leaks(&said), "{program}\n{said}");
        h.w.pages.answer(page, true, None);
    }
    assert!(!h.w.site.heard("", "tiger"), "{:?}", h.w.site.asked());
    // Where agents may not go as the person, the page has sign-ins of its own, and nothing of the person's goes in.
    h.w.pages.sites(vec![(h.site(), false)]);
    h.w.pages.may_use(h.w.agent, &h.site(), false);
    h.w.does(page, &format!(r#"goto("{}")"#, h.w.site.at("/tricks")));
    h.w.pages.take(page);
    assert!(h.fills(page, "ada").is_err_and(|why| why.contains("an agent's own sign-ins")));
}

/// A careless site writes the password into its own words. Then it is looked for letter by letter, and photographed.
#[cfg_attr(windows, test)]
fn what_a_careless_site_shows_is_hidden_in_words_and_pictures() {
    let (_data, h) = here();
    let page = h.w.open_as(ACCOUNT, "/careless");
    h.w.looks(page);
    // On Windows a page that an agent has does not say that its first field got the keyboard. Nobody writes in it yet.
    if cfg!(target_os = "macos") {
        h.keys_go(page, "name");
    }
    h.w.pages.take(page);
    // It asks who I am, so it comes again with my own sign-ins before I write.
    h.w.until("the page to be mine", || h.w.heard(page, |n| *n == News::AsPerson(true)));
    h.w.clear();
    h.keys_go(page, "name");
    // The engine of Windows lets a page tell Nova something a few milliseconds after it began, and drops a key that comes
    // before the page was drawn: then the password stood behind the name. Nobody writes before they see it, and the picture
    // that came before this one is an empty one, of the page that went.
    #[cfg(windows)]
    {
        let here = h.w.news.borrow().len();
        let drawn = |(id, news): &(PageId, News)| *id == page && matches!(news, News::Seen { .. });
        h.w.until("a picture of it", || h.w.news.borrow()[here..].iter().any(drawn));
    }
    h.writes(page, "ada", PASS);
    h.w.until("the next page", || h.at(page, "p="));
    assert!(!h.at(page, PASS), "the window writes addresses down");
    h.w.pages.give_back(page);
    const TRIES: &str = r#"const tries = (does) => { try { does(); return "yes" } catch (e) { return "no" } };"#;
    let ask = |program: &str| h.w.asks(page, &format!("{TRIES} {program}"));
    let (_, said, _) = ask(r#"say(look({ all: true })); say(read());
        for (const part of ["tiger", "tig", "t"]) {
            say("address " + tries(() => waitFor({ address: "p=" + part }, 0.2)));
            say("words " + tries(() => waitFor("You wrote " + part, 0.2)));
        }
        say("sure " + tries(() => waitFor("You wrote", 0.2)) + tries(() => waitFor({ address: "p=" }, 0.2)))"#);
    assert!(!said.contains("tiger"), "{said}");
    assert!(said.contains("p=(hidden)") && said.contains("sure yesyes"), "{said}");
    assert!(!said.contains("address yes") && !said.contains("words yes"), "{said}");
    // Each of these looks for five seconds before it says no.
    for (what, sure, not) in [
        ("scroll", r#"scroll("You wrote")"#, r#"scroll("You wrote t")"#),
        ("name", r#"hover("Not ")"#, r#"hover("Not t")"#),
        ("row", r#"hover({ name: "Pick", beside: "Plums" })"#, r#"hover({ name: "Pick", beside: "tiger" })"#),
    ] {
        let (_, said, _) = ask(&format!("say(tries(() => {sure}) + tries(() => {not}))"));
        assert_eq!(said, "yesno", "{what}");
    }
    let (_, said, pictures) = ask("picture()");
    assert!(said.contains("There is no picture") && pictures == 0, "{said}");
    // What was copied last is the person's own, and what a field begins with cannot be asked by a path.
    let why = h.w.fails(page, r#"key("Ctrl+V")"#);
    assert!(why.contains("is the person's"), "{why}");
    let other = h.w.open_as(ACCOUNT, "/secret");
    let said = h.w.does(other, r#"const all = (part) => readAll(`input[value^="${part}"]`).length; say(all("tig"), all("x"), readAll("input").length); press("Echo"); return read("css=#out")"#);
    assert_eq!(said, "0 0 1\nYou typed (hidden)");
    // One without a secret in its words is photographed as ever.
    h.w.does(page, &format!(r#"goto("{}")"#, h.w.site.at("/")));
    let (_, said, pictures) = ask("picture()");
    assert_eq!((&*said, pictures), ("", 1));
}

/// A site can put it into its address and its title without going anywhere, and the window writes both down.
#[cfg_attr(windows, test)]
fn what_a_site_writes_down_at_once_is_hidden_too() {
    let (_data, h) = here();
    // Once the field is left, and while one is still in it.
    for (path, leaves) in [("/writes-down", true), ("/writes-along", false)] {
        let page = h.w.open_as(Profile::Mine, path);
        h.w.looks(page);
        h.keys_go(page, "p");
        h.w.touch(page, Touch::Words(PASS.into()));
        if leaves {
            h.w.touch(page, Touch::Key("Tab".into()));
        }
        h.w.until("its new title", || {
            h.last(page, |n| matches!(n, News::Title(t) if t.starts_with("has ")).then_some(())).is_some()
        });
        h.w.until("its new address", || h.at(page, "p="));
    }
    let told: Vec<_> = h.w.news.borrow().iter().map(|it| format!("{it:?}")).filter(|it| leaks(it)).collect();
    assert!(told.is_empty(), "{told:?}");
}

/// A password manager may write into the field and send the form at once, both by script. Then no field says a word.
#[cfg_attr(windows, test)]
fn what_a_script_fills_in_and_sends_is_hidden_too() {
    let (_data, h) = here();
    let page = h.w.open_as(Profile::Mine, "/sends-itself");
    h.w.looks(page);
    h.w.until("the form", || h.form(page).is_some());
    h.w.touch(page, Touch::Key("Tab".into()));
    h.w.until("the next page", || h.at(page, "p="));
    let told: Vec<_> = h.w.news.borrow().iter().map(|it| format!("{it:?}")).filter(|it| leaks(it)).collect();
    assert!(told.is_empty(), "{told:?}");
}

/// Everything the engine wrote down, read as bytes.
#[cfg_attr(windows, test)]
fn no_file_holds_the_name_or_the_password() {
    let data = Data::new();
    {
        let h = Here::new(data.path());
        let page = h.door();
        h.signs_in(page, "ada.of.the.test", PASS);
        h.w.until("the offer", || h.offer(page).is_some());
        h.w.pages.keep(page, true).expect("kept");
        let page = h.door();
        h.fills(page, "ada.of.the.test").expect("filled in");
        h.w.touch(page, Touch::Key("Enter".into()));
        h.w.until("the door to open", || h.at(page, "/home"));
        h.w.wait(Duration::from_secs(1));
    }
    std::fs::write(data.path().join("planted"), PASS).expect("a file");
    let holds = |words: &str| {
        let wide: Vec<u8> = words.encode_utf16().flat_map(u16::to_le_bytes).collect();
        files(data.path(), &[words.as_bytes(), &wide])
    };
    assert_eq!(holds(PASS), ["planted"], "the look finds what is there, and only that");
    let name = holds("ada.of.the.test");
    assert!(name.is_empty(), "{name:?}");
}

fn files(at: &Path, words: &[&[u8]]) -> Vec<String> {
    let mut found = vec![];
    for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path, words));
        } else if let Ok(bytes) = std::fs::read(&path)
            && words.iter().any(|w| bytes.windows(w.len()).any(|part| part == *w))
        {
            found.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    found
}

/// The key store of this computer under a name of its own, read with the system's own tool, and empty afterwards.
#[cfg(windows)]
#[test]
#[ignore = "writes made-up words into the key store of this computer and takes them away again"]
fn the_real_store_has_one_entry_and_none_afterwards() {
    struct Gone(String, String);
    impl Drop for Gone {
        fn drop(&mut self) {
            for of in [self.1.clone(), format!("{} 2", self.1), format!("{} 3", self.1), "vault".into()] {
                _ = SystemKeys::new(&self.0, "".as_ref()).remove(&of);
            }
        }
    }
    let data = Data::new();
    let h = Here::new(data.path());
    let store = format!("nova.sites.test-{}", std::process::id());
    let _gone = Gone(store.clone(), h.origin());
    let logins = Logins::new(Arc::new(SystemKeys::new(&store, "".as_ref())));
    h.w.pages.logins_in(logins.clone());
    let listed = || {
        let all = std::process::Command::new("cmdkey").arg("/list").output().expect("the system's own tool");
        String::from_utf8_lossy(&all.stdout)
            .lines()
            .filter(|line| line.contains(&store))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert!(listed().iter().all(|line| !line.contains(&h.origin())));
    let page = h.door();
    h.signs_in(page, "ada", PASS);
    h.w.until("the offer", || h.offer(page).is_some());
    assert!(listed().is_empty(), "nothing before the person says so");
    h.w.pages.keep(page, true).expect("kept");
    logins.keep(&h.origin(), "bob", Secret::new("bob-word".into())).expect("kept");
    let there: Vec<_> = listed().into_iter().filter(|line| line.to_lowercase().contains("target")).collect();
    assert_eq!(there.len(), 1, "{there:?}");
    println!("{}", there[0].replace(&h.origin(), "(the test site)"));
    assert!(!there[0].contains("ada") && !there[0].contains("tiger"));
    let page = h.door();
    assert_eq!(h.fills(page, "ada"), Ok(()));
    h.w.touch(page, Touch::Key("Enter".into()));
    h.w.until("the door to open", || h.at(page, "/home"));
    // What another program of the same person reads there, before Windows Hello was asked and after it.
    let raw = || {
        let bytes = SystemKeys::new(&store, "".as_ref()).read(&h.origin()).expect("the store").expect("the entry");
        String::from_utf8_lossy(&bytes).into_owned()
    };
    assert!(raw().contains(PASS));
    logins.opens(b"signed by me", &[h.origin()]).expect("open");
    logins.seals(&[h.origin()]);
    assert!(!raw().contains(PASS) && !raw().contains("bob-word") && raw().contains("sealed"));
    let page = h.door();
    assert_eq!(h.fills(page, "ada"), Ok(()));
    // More than one entry of it takes.
    let more: Vec<_> = (0..25).map(|n| format!("somebody{n}@honeyjar.example")).collect();
    more.iter().for_each(|it| logins.keep(&h.origin(), it, Secret::new("made-up-word".into())).expect("kept"));
    assert_eq!(logins.names(&h.origin()).expect("names").len(), 27);
    assert!(listed().iter().any(|line| line.contains(&format!("{} 2", h.origin()))));
    let next = Logins::new(Arc::new(SystemKeys::new(&store, "".as_ref())));
    next.opens(b"signed by me", &[]).expect("open");
    let (open, locked) = (0, 27);
    assert_eq!(next.seals(&[h.origin()]), Counts { open, locked, stuck: 0 });
    for it in more.iter().map(|it| &**it).chain(["ada", "bob"]) {
        logins.forget(&h.origin(), it).expect("gone");
    }
    assert!(listed().iter().all(|line| !line.contains(&h.origin())), "of a site nothing stays");
}
