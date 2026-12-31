//! What an agent presses by itself on a page of the person while nobody sits there.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_pages::*;

use crate::world::{ACCOUNT, World};

pub fn runs(w: &World, id: PageId, program: &str, alone: Alone) -> Answer {
    let slot: Rc<RefCell<Option<Answer>>> = Rc::default();
    let into = slot.clone();
    let want = Want::Run { program: program.into(), folder: None };
    let ask = Ask { by: w.agent, want, limit: Duration::from_secs(18), alone: Some(alone) };
    w.pages.ask(id, ask, move |answer| *into.borrow_mut() = Some(answer));
    w.until("an answer", || slot.borrow().is_some());
    slot.take().expect("an answer")
}

#[test]
fn a_run_reads_and_fills_in_and_stops_before_it_sends() {
    let data = tempfile::tempdir().expect("a folder");
    let w = World::new(data.path());
    w.pages.rest(Agents::May, vec![]);
    let its = w.pages.open_for(w.agent, true, ACCOUNT, &w.site.at("/alone"));
    let site = site_of(&w.site.at("/alone")).expect("a site");
    let press = |what: &str| PagePress { site: site.clone(), what: what.into() };
    let out = |w: &World| runs(w, its, r##"return read("css=#out")"##, Alone::default()).text;

    // All of this is free: nobody is asked.
    let free = r#"type("Words", "Hello"); choose("Size", "Large"); press("Show more"); press("Ada Lovelace"); key("Tab");
        type("Search", "plums"); key("Enter"); scroll("down"); return "well""#;
    let answer = runs(&w, its, free, Alone::default());
    assert_eq!((answer.end, &*answer.text, answer.stopped), (End::Done, "well", None));
    assert_eq!(out(&w), "more ada searched");

    // Each of these ends it, though the program catches what it can, and nothing of it was done.
    let there = format!("goto({:?})", w.site.at("/alone?do=unsubscribe"));
    let opens = format!("Open \"{}\"", w.site.at("/alone?do=unsubscribe"));
    for (program, what) in [
        (r#"press("Send")"#, "Press \"Send\""),
        (r##"press("css=#send")"##, "Press \"Send\""),
        (r#"press("Senden")"#, "Press \"Senden\""),
        (r##"press("css=#bare")"##, "Press a button without a name"),
        (r#"press("Pay now")"#, "Press \"Pay now\""),
        (r#"choose("Send", "x")"#, "Press \"Send\""),
        (r#"type("Words", "Hello"); key("Enter")"#, "Press the key \"Enter\""),
        (&there, &opens),
    ] {
        let program = format!("try {{ {program} }} catch (e) {{}} press(\"Send\"); return 1");
        let answer = runs(&w, its, &program, Alone::default());
        assert_eq!((answer.end, answer.stopped), (End::Asks, Some(press(what))), "{program}: {}", answer.text);
        assert!(answer.seen.is_some(), "{program}: one sees what it would press");
        assert_eq!(answer.sign_in, Some(false), "{program}: and whether one signs in on that picture");
        assert!(!answer.pressed && !answer.text.contains("In the middle of"), "{}", answer.text);
    }
    assert_eq!(out(&w), "more ada searched", "nothing was pressed");

    // Once is this press at this site, one time.
    let once = |what: &str| Alone { once: Some(press(what)), ..Alone::default() };
    let answer = runs(&w, its, r#"press("Send"); press("Send")"#, once("Press \"Send\""));
    assert_eq!((answer.end, answer.pressed, answer.stopped), (End::Asks, true, Some(press("Press \"Send\""))));
    assert_eq!(out(&w), "more ada searched sent");
    let answer = runs(&w, its, r#"press("Pay now")"#, once("Press \"Send\""));
    assert_eq!((answer.end, answer.pressed), (End::Asks, false));
    let bank = PagePress { site: "bank.example".into(), what: "Press \"Send\"".into() };
    let elsewhere = Alone { always: vec![bank.site.clone()], once: Some(bank) };
    assert_eq!(runs(&w, its, r#"press("Send")"#, elsewhere).end, End::Asks);

    let always = Alone { always: vec![site.clone()], once: None };
    assert_eq!(runs(&w, its, r#"press("Send"); press("Pay now")"#, always).end, End::Done);
    assert_eq!(out(&w), "more ada searched sent sent paid");
    // Who has a person beside them is asked nothing here.
    assert_eq!(w.run(its, r#"press("Send")"#).end, End::Done);
}
