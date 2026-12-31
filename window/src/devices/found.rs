//! Two computers that may use each other. One is ended and started, and what somebody wrote for it meanwhile is said there.

use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;

use super::tests::{joins_with, screen, screen_and_engine, shown};

#[test]
fn a_computer_that_was_off_is_found_again_and_hears_what_waited_for_it() {
    let book = MemoryLookup::new();
    let (mut a, engine) = screen_and_engine("Desk", &book, |_| ());
    let mut b = screen("Laptop", &book);
    let (link, digits) = shown(&mut a);
    joins_with(&mut b, &link, &digits);
    b.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    b.press("#yes");
    b.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.run(1_500.0);
    a.until("both see each other", |s| s.window.nova.desk.own_computers().len() == 2);

    b.press("#settings-close");
    b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let thing = b.window.nova.desk.front().thing().unwrap();
    let there = b.window.nova.desk.own_computers().into_iter().map(|it| it.0).find(|it| *it != 0).unwrap();
    b.window.nova.act(|d| d.choose_computer(thing, there));
    b.run(400.0);
    b.window.nova.focus_box();
    b.run(64.0);
    b.say("say Before it was off");
    b.until("its answer", |s| s.each(".answer") == ["Before it was off"]);

    for (n, words) in ["After it was off", "And once more"].into_iter().enumerate() {
        engine.off();
        b.until("that it is away", |s| s.text().contains("Desk is away"));
        b.say(&format!("say {words}"));
        b.run(300.0);
        assert!(!a.log().contains(words));
        engine.on();
        let on = Instant::now();
        b.until("what waited is said", |s| s.each(".answer").last().is_some_and(|it| it == words));
        // It is less than half a second. On a busy machine starting an engine alone can take longer.
        assert!(on.elapsed() < Duration::from_secs(5), "found after {:?}", on.elapsed());
        assert_eq!(b.each(".answer").len(), n + 2, "nothing is lost, and nothing came twice");
    }
}
