//! Two computers, once all the way round by what a person sees and presses, and then the other way round: a no, let in, at
//! work over there, removed on both. What each of these does alone stands in its own tests.

use iroh::address_lookup::memory::MemoryLookup;

use super::tests::{joins_with, screen, shown};
use crate::tests::Screen;

struct Computer {
    name: &'static str,
    screen: Screen,
}

impl Computer {
    fn new(name: &'static str, book: &MemoryLookup) -> Self {
        Self { name, screen: screen(name, book) }
    }

    fn sees(&self) -> usize {
        self.screen.window.nova.desk.own_computers().len()
    }

    /// To the other one on the page Connections, and there to "Remove", which asks once more.
    fn removes(&mut self) {
        let s = &mut self.screen;
        if s.all(".shop").is_empty() {
            s.press("#settings");
            s.press("#to-connections");
        }
        s.until("the other one", |s| !s.all(".shop-yours [id^=\"computer-\"]").is_empty());
        s.opens("[id^=\"computer-\"]");
        (0..2).for_each(|_| s.press("[id^=\"open-computer-\"] [data-does=\"remove\"]"));
    }
}

/// `a` shows the link, and `b` works there.
fn once(a: &mut Computer, b: &mut Computer) {
    let (link, digits) = shown(&mut a.screen);
    let wrong = format!("{}{}", &digits[..5], (digits.as_bytes()[5] - b'0' + 1) % 10);
    joins_with(&mut b.screen, &link, &wrong);
    b.screen.until("a no", |s| s.says(".device-trouble") == "Wrong code");
    assert_eq!(b.sees(), 1);
    b.screen.types(&digits);
    b.screen.until("whether the other one may, too", |s| !s.all("#yes").is_empty());
    assert_eq!(b.screen.says(".yes-title"), format!("Let {} use this computer?", a.name));
    b.screen.press("#yes");
    b.screen.until("the question is over", |s| s.says(".yes-done") == "Done");
    b.screen.run(1_500.0);
    a.screen.until("both see each other", |s| s.window.nova.desk.own_computers().len() == 2);
    assert_eq!(b.sees(), 2);

    b.screen.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let thing = b.screen.window.nova.desk.front().thing().unwrap();
    let there = b.screen.window.nova.desk.own_computers().into_iter().map(|it| it.0).find(|it| *it != 0).unwrap();
    b.screen.window.nova.act(|d| d.choose_computer(thing, there));
    b.screen.run(400.0);
    b.screen.window.nova.focus_box();
    b.screen.run(64.0);
    let words = format!("Written on the {}", a.name);
    b.screen.say(&format!("say {words}"));
    b.screen.until("its answer", |s| s.each(".answer") == [&*words]);
    assert!(a.screen.log().contains(&words) && !b.screen.log().contains(&words));

    b.removes();
    b.screen.until("it is gone here", |s| s.window.nova.desk.own_computers().len() == 1);
    a.screen.home();
    a.screen.until("and says so there", |s| {
        s.says(".shop-yours [id^=\"computer-\"]")
            .contains("The other computer refused the connection. Ask for a new code.")
    });
    a.removes();
    a.screen.until("and is gone there", |s| s.window.nova.desk.own_computers().len() == 1);
    // What went by itself has come to rest, and the next one begins from the talk.
    for it in [&mut *a, b] {
        it.screen.run(1_000.0);
        if !it.screen.all("#shop-shut").is_empty() {
            it.screen.press("#shop-shut");
            it.screen.run(600.0);
        }
    }
    assert!(a.screen.all("#yes").is_empty() && b.screen.all("#yes").is_empty(), "nothing asks for it any more");
}

#[test]
fn two_computers_go_all_the_way_round_and_then_the_other_way_round() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = (Computer::new("Desk", &book), Computer::new("Laptop", &book));
    once(&mut a, &mut b);
    once(&mut b, &mut a);
}
