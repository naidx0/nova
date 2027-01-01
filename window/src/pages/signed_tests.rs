//! Where the person is signed in stands in one list for all of their computers, and a word from any of them is done by the
//! browser here. Real engines, and a browser that only pretends.

use std::time::Duration;

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::signed::{How, What, signs};
use nova_model::{Ms, SignedSite};
use nova_pages::Agents;

use super::{seen, signed};
use crate::devices::tests::{joined, screen_and_engine};
use crate::nova::now;
use crate::over::tests::two_large;
use crate::tests::Screen;

const SHOP: &str = "shop.example";
const BANK: &str = "bank.example";

fn what(site: &str) -> What {
    What::Site(site.into())
}

fn signs_in(s: &mut Screen, sites: &[&str]) {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for site in sites {
        signed::came(&mut s.window.nova, &format!("https://www.{site}/home?me=ada"), None, vec!["sid".into()]);
    }
}

/// How it stands on each computer. Nothing: nobody is in there.
fn how(s: &Screen, site: &str) -> Vec<How> {
    signs(&s.window.nova.desk).lines.into_iter().find(|it| it.what == what(site)).map_or(vec![], |it| it.how)
}

/// The person presses it for this computer, in this window.
fn out_of(s: &mut Screen, all: &What) {
    let here = signs(&s.window.nova.desk).on[0];
    s.window.nova.act(|d| d.sign_out(all, &[here]));
}

/// What the browser signed one out of.
fn left(s: &Screen) -> Vec<String> {
    let mut all = seen(&s.window.nova).signed.left.clone();
    all.sort();
    all
}

/// What the engine here keeps of it.
fn known(s: &Screen, site: &str) -> Option<SignedSite> {
    s.window.nova.desk.signed_here()?.2.sites.iter().find(|it| it.site == site).cloned()
}

/// Somebody has still something to do for this computer.
fn waits(s: &Screen) -> bool {
    s.window.nova.desk.signed_here().is_some_and(|it| it.2.outs.iter().any(|it| it.waits()))
}

fn until(all: &mut [&mut Screen], what: &str, is: impl Fn(&[&mut Screen]) -> bool) {
    for _ in 0..1_500 {
        if is(all) {
            return;
        }
        all.iter_mut().for_each(|it| it.run(32.0));
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

/// So long that whatever was on its way is there.
fn rests(s: &mut Screen) {
    for _ in 0..30 {
        s.run(32.0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn where_one_signs_in_stands_in_the_list_and_who_signs_out_stands_there_no_more() {
    let (mut s, before) = (Screen::new(), now());
    signs_in(&mut s, &[SHOP, BANK]);
    s.until("both are in the list", |s| [SHOP, BANK].iter().all(|it| how(s, it) == [How::In]));
    let it = known(&s, SHOP).unwrap();
    assert_eq!(it.address, "https://www.shop.example");
    let moment: Ms = it.at;
    assert!((before..=now()).contains(&moment), "{moment}");
    signed::signs_out(&mut s.window.nova, SHOP);
    s.until("it is not in the list", |s| how(s, SHOP).is_empty() && !waits(s));
    assert!(!known(&s, SHOP).unwrap().on && known(&s, SHOP).unwrap().at > moment);
    // The site itself threw them out, and there they sign in again.
    signed::stands(&mut s.window.nova, BANK, false);
    s.until("nor is the other", |s| how(s, BANK).is_empty());
    signs_in(&mut s, &[BANK]);
    s.until("it is there again", |s| how(s, BANK) == [How::In]);
    assert_eq!(left(&s), [SHOP], "the browser did it once");
    // All of it is so after Nova was closed.
    let mut s = s.again();
    rests(&mut s);
    assert_eq!((how(&s, SHOP), how(&s, BANK), left(&s).len()), (vec![], vec![How::In], 0));
}

#[test]
fn a_word_from_any_computer_is_done_by_the_browser_here_and_once() {
    let mut s = Screen::new();
    signs_in(&mut s, &[SHOP, BANK]);
    s.until("both are in the list", |s| [SHOP, BANK].iter().all(|it| how(s, it) == [How::In]));
    out_of(&mut s, &what(SHOP));
    assert_eq!(how(&s, SHOP), [How::Leaves]);
    s.until("one is out", |s| how(s, SHOP).is_empty() && !waits(s));
    assert_eq!(signed::open_to(&s.window.nova), [(BANK.to_owned(), Agents::Ask)]);
    assert_eq!(signed::out(&s.window.nova), 0, "the person wanted it, so nobody asks for a new sign-in");
    rests(&mut s);
    assert_eq!((left(&s), how(&s, BANK)), (vec![SHOP.to_owned()], vec![How::In]));
    // In again, one stays in. And out of one where one never was nothing waits.
    signs_in(&mut s, &[SHOP]);
    out_of(&mut s, &what("wiki.example"));
    s.until("it is there again", |s| how(s, SHOP) == [How::In] && !waits(s));
    rests(&mut s);
    assert_eq!((left(&s).len(), how(&s, SHOP), waits(&s)), (1, vec![How::In], false));
}

/// The word was on its way, and one signed in meanwhile.
#[test]
fn who_signed_in_after_the_word_stays() {
    let mut s = Screen::new();
    signs_in(&mut s, &[SHOP]);
    s.until("it is in the list", |s| how(s, SHOP) == [How::In]);
    out_of(&mut s, &what(SHOP));
    std::thread::sleep(Duration::from_millis(5));
    signs_in(&mut s, &[SHOP]);
    s.until("nothing waits", |s| how(s, SHOP) == [How::In] && !waits(s));
    assert!(left(&s).is_empty());
}

/// Also where only a password is kept, for one can be in there without having seen Nova ask, and where the site threw one out.
#[test]
fn out_of_everything_is_out_of_every_site() {
    let mut s = Screen::new();
    signs_in(&mut s, &[SHOP, BANK, "news.example"]);
    signed::stands(&mut s.window.nova, "news.example", false);
    signed::doors(&mut s.window.nova, &[("https://wiki.example".into(), "ada".into())]);
    s.until("both are in the list", |s| [SHOP, BANK].iter().all(|it| how(s, it) == [How::In]));
    out_of(&mut s, &What::All);
    s.until("one is out", |s| how(s, SHOP).is_empty() && how(s, BANK).is_empty() && !waits(s));
    rests(&mut s);
    assert_eq!(left(&s), [BANK, "news.example", SHOP, "wiki.example"]);
    assert_eq!((signed::out(&s.window.nova), signed::open_to(&s.window.nova)), (0, vec![]));
    signs_in(&mut s, &[SHOP]);
    s.until("it is there again", |s| how(s, SHOP) == [How::In]);
    rests(&mut s);
    assert_eq!(left(&s).len(), 4);
}

/// Each window has its own list, and the one in front did not see the sign-in.
#[test]
fn of_two_windows_one_does_it_and_both_know_it() {
    let [mut a, mut b] = two_large();
    signs_in(&mut a, &[SHOP]);
    signs_in(&mut b, &[]);
    let both = |all: &[&mut Screen], is: &[(String, Agents)]| all.iter().all(|s| signed::open_to(&s.window.nova) == is);
    until(&mut [&mut a, &mut b], "both know it", |all| both(all, &[(SHOP.into(), Agents::Ask)]));
    out_of(&mut a, &what(SHOP));
    until(&mut [&mut a, &mut b], "both are out", |all| both(all, &[]) && !waits(all[0]));
    assert_eq!((left(&a), left(&b)), (vec![], vec![SHOP.to_owned()]), "the one that was in front last");
    assert_eq!([&a, &b].map(|it| signed::out(&it.window.nova)), [0, 0]);
    // The same where the person pressed it in the other one.
    signs_in(&mut b, &[BANK]);
    until(&mut [&mut a, &mut b], "both know that one", |all| both(all, &[(BANK.into(), Agents::Ask)]));
    signed::signs_out(&mut a.window.nova, BANK);
    until(&mut [&mut a, &mut b], "both are out again", |all| both(all, &[]) && !waits(all[0]));
    assert_eq!([&a, &b].map(|it| signed::out(&it.window.nova)), [0, 0]);
}

/// The small window has no browser. The word waits, and the next large one does it.
#[test]
fn with_only_the_small_window_a_word_waits_for_a_large_one() {
    let mut large = Screen::new();
    signs_in(&mut large, &[SHOP]);
    large.until("it is in the list", |s| how(s, SHOP) == [How::In]);
    let mut small = large.small();
    small.until("the small one knows it", |s| how(s, SHOP) == [How::In]);
    drop(large);
    out_of(&mut small, &what(SHOP));
    rests(&mut small);
    assert_eq!((how(&small, SHOP), left(&small).len()), (vec![How::Leaves], 0));
    let mut large = small.beside();
    large.until("one is out", |s| how(s, SHOP).is_empty() && !waits(s));
    assert_eq!(left(&large), [SHOP]);
}

/// Two computers with their own engines. One of them is off when the person presses it at the other.
#[test]
fn one_press_signs_out_on_a_computer_that_is_off_as_soon_as_it_is_on() {
    let book = MemoryLookup::new();
    let (mut desk, engine) = screen_and_engine("Desk", &book, |_| ());
    let (mut laptop, _) = joined(&mut desk, &book);
    signs_in(&mut desk, &[SHOP, BANK]);
    signs_in(&mut laptop, &[SHOP]);
    until(&mut [&mut desk, &mut laptop], "each says it at the laptop", |all| {
        (how(all[1], SHOP), how(all[1], BANK)) == (vec![How::In, How::In], vec![How::Out, How::In])
    });
    engine.off();
    let there = signs(&laptop.window.nova.desk).on;
    let is_there = |s: &Screen| {
        let all = s.window.nova.desk.own_computers();
        all.iter().any(|(at, it)| *at == there[1] && it.reach == nova_desk::Reach::Here)
    };
    until(&mut [&mut desk, &mut laptop], "the desk is off", |all| !is_there(all[1]));
    laptop.window.nova.act(|d| d.sign_out(&what(SHOP), &there));
    until(&mut [&mut desk, &mut laptop], "one is out here", |all| how(all[1], SHOP) == [How::Out, How::Leaves]);
    assert_eq!((left(&laptop), left(&desk)), (vec![SHOP.to_owned()], vec![]));
    engine.on();
    until(&mut [&mut desk, &mut laptop], "and there", |all| how(all[1], SHOP).is_empty() && !waits(all[1]));
    assert_eq!((left(&desk), how(&laptop, BANK)), (vec![SHOP.to_owned()], vec![How::Out, How::In]));
}
