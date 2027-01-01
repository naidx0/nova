//! A plan that the person put away is put away for all of their windows and computers, and stays easy to find.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::View;
use nova_model::{ThingId, plans::Plan};
use serde_json::{Value, json};

use crate::devices::tests::{joins_with, screen, shown};
use crate::tests::Screen;

const CARD: &str = ".question:not(.question-goes) .plan-names";

fn bench() -> Value {
    json!({"title": "Live bench", "steps": [{"words": "say Measured"}, {"words": "say Compared"}]})
}

/// Two windows of one person that show the same session.
struct Both {
    a: Screen,
    b: Screen,
    home: ThingId,
}

impl Both {
    /// Two windows on one engine.
    fn windows() -> Self {
        let mut a = Screen::new();
        let home = Self::writes(&mut a);
        let b = a.beside();
        Self { a, b, home }.shown()
    }

    /// Two computers. The session is on the first one.
    fn computers() -> Self {
        let book = MemoryLookup::new();
        let (mut a, mut b) = (screen("Desk", &book), screen("Laptop", &book));
        let home = Self::writes(&mut a);
        let (link, digits) = shown(&mut a);
        joins_with(&mut b, &link, &digits);
        Self { a, b, home }.shown()
    }

    fn writes(s: &mut Screen) -> ThingId {
        s.say(&format!("tool plan {}", bench()));
        let home = s.window.nova.here().unwrap();
        s.until("the plan", |s| s.window.nova.desk.plan(home).is_some());
        s.until("the agent is done", |s| s.window.nova.desk.running().is_empty());
        home
    }

    fn shown(mut self) -> Self {
        let home = self.home;
        self.go("the session is in both", |it| it.each(|s| s.window.nova.desk.thing(home).is_some()));
        for s in [&mut self.a, &mut self.b] {
            s.window.nova.shut();
            s.window.nova.act(|d| d.go(View::Thing(home)));
            s.window.nova.focus_box();
        }
        self.go("both offer it", |it| it.each(Self::offers));
        self
    }

    fn each(&self, so: impl Fn(&Screen) -> bool) -> bool {
        so(&self.a) && so(&self.b)
    }

    fn go(&mut self, what: &str, so: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) {
            assert!(Instant::now() < end, "never: {what}\n{}\nThere:\n{}", self.a.text(), self.b.text());
            self.a.frame();
            self.b.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.rest();
    }

    fn rest(&mut self) {
        self.a.run(300.0);
        self.b.run(300.0);
    }

    fn offers(s: &Screen) -> bool {
        !s.all(CARD).is_empty() && s.says(".plan-comes .plan-starts").contains("Start")
    }

    /// Neither the card nor the line over the box asks whether it shall start.
    fn is_quiet(s: &Screen) -> bool {
        s.all(".plan-comes, .plan-starts").is_empty()
    }

    /// In what this window keeps of the lists of its computers.
    fn has_on_disk(s: &Screen, words: &str) -> bool {
        let all = std::fs::read_dir(s.folder().join("window")).unwrap().flatten();
        all.filter(|it| it.file_name().to_string_lossy().starts_with("host-"))
            .any(|it| std::fs::read_to_string(it.path()).is_ok_and(|it| it.contains(words)))
    }

    fn plan(&self) -> &Plan {
        self.a.window.nova.desk.plan(self.home).unwrap()
    }

    fn dismiss(&self) -> String {
        format!("#dismiss-{}", self.home)
    }
}

fn away_everywhere_and_a_newer_one_comes_everywhere(mut two: Both) {
    let home = two.home;
    two.a.press(&two.dismiss());
    two.go("it is put away in both", |it| it.each(Both::is_quiet));
    assert!(two.plan().waits(), "it is only put away");
    // One that opens later has it so, too, also before the computer of the session answered it.
    two.go("the second one wrote it down", |it| Both::has_on_disk(&it.b, "plan_off"));
    let mut third = two.b.beside();
    third.window.nova.act(|d| d.go(View::Thing(home)));
    third.until("the plan", |s| s.window.nova.desk.plan(home).is_some_and(Plan::waits));
    for _ in 0..30 {
        third.frame();
        assert!(Both::is_quiet(&third), "{}", third.text());
    }

    let newer = json!({"title": "Live bench on both", "steps": [{"words": "say Measured twice"}]});
    two.b.say(&format!("tool plan {newer}"));
    two.go("a newer one is offered in both", |it| {
        it.each(|s| Both::offers(s) && s.says(".plan-comes").contains("Live bench on both"))
    });
}

#[test]
fn a_plan_put_away_in_one_window_is_put_away_in_the_other_and_a_newer_one_comes_in_both() {
    away_everywhere_and_a_newer_one_comes_everywhere(Both::windows());
}

#[test]
fn a_plan_put_away_on_one_computer_is_put_away_on_the_other_and_a_newer_one_comes_on_both() {
    away_everywhere_and_a_newer_one_comes_everywhere(Both::computers());
}

/// "I see a plan. I don't see it on the Mac." Whoever put it away has to find it again, wherever they are.
#[test]
fn a_plan_that_was_put_away_says_where_it_is_and_comes_back() {
    let mut two = Both::windows();
    let home = two.home;
    two.a.press(&two.dismiss());
    // In the moment of the press, and not once its computer has answered.
    assert_eq!(two.a.window.nova.note(), Some("The plan stays over the box"));
    let (says, undo) = two.a.window.nova.way().expect("Undo");
    assert_eq!(says, nova_desk::words::UNDO);
    two.go("it is put away in both", |it| it.each(Both::is_quiet));
    assert!(two.each(|s| s.says(".step-now") == "Plan"), "{:?}", two.a.says(".talk-now"));
    undo(&mut two.a.window.nova);
    two.go("both offer it again", |it| it.each(Both::offers));

    // The other window finds it as well, and starts it from there.
    two.a.press(&two.dismiss());
    two.go("it is put away in both", |it| it.each(Both::is_quiet));
    two.b.press(".step-now");
    two.rest();
    assert!(!two.b.all("#start-plan").is_empty(), "its page is there: {}", two.b.text());
    two.b.press("#start-plan");
    two.go("it is done", |it| it.plan().over());
    assert_eq!(two.a.window.nova.desk.plan(home).unwrap().starts, 1);
}

/// One presses Start and the other Dismiss, and neither has heard of the other.
#[test]
fn start_wins_over_dismiss_and_nothing_runs_twice() {
    for start_first in [true, false] {
        let mut two = Both::windows();
        let (start, dismiss) = (format!("#start-{}", two.home), two.dismiss());
        // No picture between them, as with one the other window would have heard of it.
        if start_first {
            two.a.tap(&start);
            two.b.tap(&dismiss);
        } else {
            two.b.tap(&dismiss);
            two.a.tap(&start);
        }
        two.go("it is done", |it| it.each(|s| s.window.nova.desk.plan(it.home).is_some_and(Plan::over)));
        assert_eq!(two.plan().starts, 1);
        assert!(two.each(|s| Both::is_quiet(s) && s.all(".plan-off").is_empty()), "{:?}", two.b.says(".talk-now"));
    }
}

/// Until 0.0.10 each window kept for itself what was put away there.
#[test]
fn what_a_window_kept_for_itself_counts_everywhere_from_now_on() {
    let mut two = Both::windows();
    let (home, rev) = (two.home, two.plan().rev);
    let kept = serde_json::to_vec(&HashMap::from([(home, rev)])).unwrap();
    two.b.window.nova.keep("dismissed-plans", Some(kept));
    two.b.window.nova.leave();
    two.b = two.b.again();
    two.b.window.nova.act(|d| d.go(View::Thing(home)));
    two.go("it is put away in both", |it| it.each(|s| s.window.nova.desk.plan(home).is_some() && Both::is_quiet(s)));
    assert_eq!(two.plan().rev, rev, "a window of 0.0.10 knows by this number what was put away in it");
}

/// `NOVA_PICTURES=<folder>`: a plan is offered, put away, and what is left of it, also while its agent works.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_plan_that_is_put_away() {
    let mut two = Both::windows();
    let home = two.home;
    let sizes = [(480.0, 800.0), (1440.0, 900.0)];
    let shot = |s: &mut Screen, name: &str| {
        for (wide, high) in sizes {
            s.still_at(&format!("{name}-{wide}"), wide, high);
        }
    };
    shot(&mut two.a, "1-offered");
    two.a.press(&two.dismiss());
    two.rest();
    shot(&mut two.a, "2-put-away");
    shot(&mut two.b, "3-the-other-window");
    if !two.a.all(".step-now").is_empty() {
        let way = two.a.one(".step-now");
        two.a.over(way);
        two.a.run(300.0);
        two.a.shot("4-under-the-pointer-1440");
    }
    two.a.window.nova.act(|d| d.go(View::Thing(home)));
    two.a.say("run npm run build\nwait");
    two.a.until("it works", |s| s.says(".told-now:not(.bye)").contains("Building it"));
    shot(&mut two.a, "5-while-it-works");
}

/// The same as a film, sixty pictures a second by a clock of its own:
/// `ffmpeg -framerate 60 -i film-%04d.png -pix_fmt yuv420p film.mp4`
#[test]
#[ignore = "a film"]
fn film_of_a_plan_that_is_put_away_and_comes_back() {
    let mut s = Screen::new();
    let home = Both::writes(&mut s);
    s.window.ui.set_viewport(900.0, 640.0, 2.0);
    s.over_nothing();
    s.run(800.0);
    let mut n = 0;
    let mut rolls = |s: &mut Screen, ms: f64| {
        for _ in 0..(ms * 0.06).round() as usize {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 60.0);
            s.shot(&format!("film-{n:04}"));
            n += 1;
        }
    };
    rolls(&mut s, 500.0);
    s.press(&format!("#dismiss-{home}"));
    rolls(&mut s, 1500.0);
    if s.window.nova.way().is_some() {
        s.press("#note-undo");
        rolls(&mut s, 1200.0);
    }
}
