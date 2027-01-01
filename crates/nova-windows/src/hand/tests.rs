//! The hand on a window that is only pretended, so that everything can go wrong when we want it to.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use super::*;
use crate::line::Shared;
use crate::reach::{Picture, Role};
use crate::{Answer, Holder, LentId, Room, Uuid, WindowId};

/// What is different by the time the person says yes.
#[derive(Clone, Copy, Default, PartialEq)]
enum After {
    #[default]
    Nothing,
    Moved,
    Renamed,
    Gone,
    WholeWindow,
    Picture,
    /// It goes on by itself, or stands still: each counts its pictures in `MOVES`.
    Moves,
    Stands,
}

struct Pretend(Line, Arc<std::sync::Mutex<After>>, Option<std::sync::mpsc::Sender<WindowId>>);

/// How often a window was pictured that moves by itself, and one that stands still.
static MOVES: [std::sync::atomic::AtomicU8; 2] = [const { std::sync::atomic::AtomicU8::new(0) }; 2];

impl Pretend {
    fn is(&self, after: After) -> bool {
        *self.1.lock().unwrap() == after
    }
}

impl Reach for Pretend {
    fn lives(&self) -> bool {
        true
    }

    fn look(&self, _: bool) -> Step<Vec<Part>> {
        let part = |n: i32, role, name: &str| Part {
            key: vec![n],
            role,
            name: name.into(),
            seen: true,
            deep: usize::from(n > 0),
            ..Default::default()
        };
        let mut save = part(1, Role::Thing("button"), if self.is(After::Renamed) { "Delete" } else { "Save" });
        let (x, y) = if self.is(After::Moved) { (0, 40) } else { (0, 0) };
        let (left, top) = self.corner();
        save.room = Room { left: left + x + 10, top: top + y + 10, right: left + x + 50, bottom: top + y + 30 };
        let field = Part { field: true, ..part(4, Role::Thing("field"), "Name") };
        let mut all =
            vec![part(0, Role::Group("window"), "Shop"), save, part(2, Role::Thing("button"), "Break"), field];
        all[2].room = Room { left: left + 60, top: top + 10, right: left + 100, bottom: top + 30 };
        if self.0.shared.board().hidden.contains(&vec![9]) {
            let room = Room { left: left + 60, top: top + 40, right: left + 100, bottom: top + 60 };
            all.push(Part { room, ..part(3, Role::Thing("button"), "Send") });
        }
        if self.is(After::Gone) {
            all.remove(1);
        }
        Ok(all)
    }

    fn read(&self, _: &Part) -> Step<String> {
        Ok(String::new())
    }

    fn press(&self, part: &Part, _: Press) -> Step<()> {
        assert_ne!(part.name, "Break", "as when Nova has a fault");
        self.0.go()?;
        if let Some(pressed) = &self.2 {
            assert_eq!(part.name, "Save");
            pressed.send(self.0.shared.window).unwrap();
        }
        if part.name == "Send" {
            self.0.say("it is out".into());
        }
        Ok(())
    }

    fn write(&self, _: &Part, _: &str, _: bool) -> Step<()> {
        Ok(())
    }

    fn choose(&self, _: &Part, _: &str) -> Step<()> {
        Ok(())
    }

    fn menu(&self, _: &[String]) -> Step<()> {
        self.0.say("it is out".into());
        Ok(())
    }

    fn key(&self, _: Option<&Part>, _: &str) -> Step<()> {
        self.0.say("it is out".into());
        Ok(())
    }

    fn held_key(&self, _: Option<&Part>, key: &str, shift: bool) -> Step<()> {
        let sends = self.0.shared.board().hidden.contains(&vec![9]);
        let held = format!("held {key}{}", if shift { " and Shift" } else { "" });
        self.0.say(if sends { "it is out".into() } else { held });
        Ok(())
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32), still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        still(false)?;
        let sends = self.0.shared.board().hidden.contains(&vec![9]);
        self.0.say(if sends { "it is out".into() } else { format!("dragged from {from:?} to {to:?}") });
        Ok(())
    }

    fn scroll(&self, _: Option<&Part>, _: bool) -> Step<bool> {
        Ok(false)
    }

    fn bring_into_sight(&self, _: &Part) -> Step<()> {
        Ok(())
    }

    fn picture(&self, _: Option<&Part>) -> Step<Picture> {
        // White, with something dark to press.
        let top = if self.is(After::Picture) { 60 } else { 20 };
        let dark = |n: usize| (10..30).contains(&(n % 100)) && (top..top + 20).contains(&(n / 100));
        let light = if self.is(After::Moves) { 255 - MOVES[0].fetch_add(1, Ordering::Relaxed) } else { 255 };
        if self.is(After::Stands) {
            MOVES[1].fetch_add(1, Ordering::Relaxed);
        }
        let dots: Vec<u8> = (0..10_000).flat_map(|n| [if dark(n) { 40 } else { light }; 3]).collect();
        let mut png = vec![];
        let mut all = png::Encoder::new(&mut png, 100, 100);
        all.set_color(png::ColorType::Rgb);
        all.write_header().unwrap().write_image_data(&dots).unwrap();
        Ok(Picture { png, scale: 0.5, corner: (10, 0) })
    }

    fn menus(&self) -> Vec<String> {
        vec![]
    }

    fn corner(&self) -> (i32, i32) {
        if self.is(After::WholeWindow) { (300, 200) } else { (100, 100) }
    }

    fn press_at(&self, at: (i32, i32), _: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        still(false)?;
        self.0.say(format!("pressed at {at:?}"));
        Ok(())
    }

    fn mouse(&self, at: (i32, i32), _: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        still(false).and_then(|()| still(true))?;
        self.0.say(format!("mouse at {at:?}"));
        Ok(())
    }
}

fn start(program: &str, limit: Duration) -> (Arc<Shared>, Receiver<Answer>, Receiver<News>) {
    start_with(program, limit, Default::default()).0
}

type Heard = (Arc<Shared>, Receiver<Answer>, Receiver<News>);

/// With the thread it runs on.
fn start_with(program: &str, limit: Duration, after: Arc<std::sync::Mutex<After>>) -> (Heard, JoinHandle<()>) {
    let ((tell, news), (say, answer)) = (channel(), channel());
    let tell = std::sync::Mutex::new(tell);
    let hear = Arc::new(move |_, news| drop(tell.lock().unwrap().send(news)));
    let shared = Arc::new(Shared::new(LentId(Uuid::now_v7()), WindowId(1), hear));
    shared.note(|b| {
        (b.run, b.holder, b.until) = (1, Holder::Agent(Uuid::nil()), Some(Instant::now() + limit));
        b.done = Some(Box::new(move |a| drop(say.send(a))));
    });
    let line = Line { shared: shared.clone(), run: 1 };
    let want = Want::Run { program: program.into() };
    let worker = std::thread::spawn(move || {
        work(line.clone(), Pretend(line, after, None), "Shop".into(), "Shop program".into(), &want);
    });
    ((shared, answer, news), worker)
}

const LONG: Duration = Duration::from_secs(20);

/// In a window that has a button to send, up to the moment in which that is said.
fn sends(program: &str) -> (Heard, JoinHandle<()>) {
    let program = format!("pause(0.2); {program}");
    let (all, worker) = start_with(&program, LONG, Default::default());
    all.0.note(|b| (b.warns, _) = (true, b.hidden.insert(vec![9])));
    assert!(soon(&all.2).contains("Send"), "{program}");
    (all, worker)
}

/// What is said to be done in three seconds.
fn soon(news: &Receiver<News>) -> String {
    loop {
        if let News::Soon(Some(words)) = news.recv_timeout(Duration::from_secs(5)).expect("it is said") {
            return words;
        }
    }
}

#[test]
fn nothing_goes_out_while_the_three_seconds_run() {
    let ways = [
        "press('Send')",
        "key('Enter')",
        "menu('File > Send')",
        "warn('Send it'); key('Tab')",
        "warn('Send it'); drag('Save', 'Break')",
        "key('Ctrl+Enter')",
        "drag('Save', 'Send')",
    ];
    let all = ways.map(|way| {
        std::thread::spawn(move || {
            let (shared, answer, _) = sends(way).0;
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(2_800) {
                assert!(shared.board().lines.is_empty() && answer.try_recv().is_err(), "{way} did not wait");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap().text, "it is out", "{way}");
        })
    });
    all.into_iter().for_each(|it| it.join().unwrap());
}

#[test]
fn stop_and_take_back_end_it_in_the_three_seconds_and_what_is_harmless_does_not_wait() {
    type Stop = fn(&Arc<Shared>);
    let stops: [(Stop, &str); 2] = [
        (|it| it.note(|b| b.mouse = Some(false)), "It stays undone: say so and end"),
        (|it| _ = it.hold(Holder::Person, End::Taken), "took the window"),
    ];
    for (stop, says) in stops {
        let ((shared, answer, _), worker) = sends("press('Send')");
        stop(&shared);
        let text = answer.recv_timeout(Duration::from_secs(1)).expect("at once").text;
        assert!(text.contains(says) && !text.contains("it is out"), "{text}");
        worker.join().unwrap();
        assert!(shared.board().lines.is_empty(), "and nothing after it");
    }
    let (shared, answer, news) = start("pause(0.2); press('Save'); key('Enter'); key('Delete', 'Save')", LONG);
    shared.note(|b| b.warns = true);
    assert_eq!(soon(&news), "press Delete for what is chosen", "only the last of them");
    assert!(answer.try_recv().is_err());
}

#[test]
fn a_key_with_ctrl_or_cmd_is_pressed_and_one_that_ends_or_belongs_to_the_person_is_not() {
    let said = |key: &str| {
        let (_, answer, _) = start(&format!("key('{key}')"), LONG);
        answer.recv_timeout(LONG).expect("an answer")
    };
    for (key, does) in [
        ("Ctrl+S", "held s"),
        ("Cmd+Shift+z", "held z and Shift"),
        ("ctrl + 1", "held 1"),
        ("Ctrl+Home", "held Home"),
        ("Control+enter", "held Enter"),
    ] {
        assert_eq!(said(key).text, does, "{key}");
    }
    for (key, why) in [
        ("Ctrl+Q", "closes or quits"),
        ("Cmd+Shift+Q", "closes or quits"),
        ("Cmd+W", "closes or quits"),
        ("Ctrl+Shift+Escape", "belongs to the system"),
        ("Cmd+Tab", "belongs to the system"),
        ("Cmd+Space", "belongs to the system"),
        ("Alt+F4", "Ctrl or Cmd, and Shift"),
        ("Win+L", "Ctrl or Cmd, and Shift"),
        ("Ctrl+Alt+Delete", "Ctrl or Cmd, and Shift"),
        ("Ctrl+V", "clipboard"),
        ("Cmd+C", "clipboard"),
        ("Ctrl+Shift+X", "clipboard"),
        ("Ctrl+", "cannot be pressed in the background"),
        ("Ctrl+ab", "cannot be pressed in the background"),
    ] {
        let answer = said(key);
        assert!(answer.end == End::Failed && answer.text.contains(why), "{key}: {}", answer.text);
        assert!(!answer.text.contains("held"), "{key}");
    }
}

/// Without a word on the screen that says so.
#[test]
fn a_key_that_sends_or_deletes_in_many_programs_is_said_first() {
    for (key, says) in
        [("Ctrl+Enter", "+Enter, which sends or deletes"), ("Cmd+Shift+D", "+Shift+D, which sends or deletes")]
    {
        let (shared, answer, news) = start(&format!("pause(0.2); key('{key}')"), LONG);
        shared.note(|b| b.warns = true);
        assert!(soon(&news).contains(says), "{key}");
        assert!(answer.try_recv().is_err());
    }
}

#[test]
fn a_thing_is_dragged_to_another_or_to_a_place_in_the_picture() {
    let (_, answer, _) = start("drag('Save', 'Break'); picture(); drag('Save', { x: 20, y: 30 })", LONG);
    let text = answer.recv_timeout(LONG).expect("an answer").text;
    assert_eq!(text, "dragged from (30, 20) to (80, 20)\ndragged from (30, 20) to (50, 60)");
    for (program, why) in [
        ("drag('Save')", "Say what to drag and where to"),
        ("drag('Save', { x: 1, y: 1 })", "picture() first"),
        ("drag('Name', 'Save')", "is out of sight"),
    ] {
        let (_, answer, _) = start(program, LONG);
        let text = answer.recv_timeout(LONG).expect("an answer").text;
        assert!(text.contains(why) && !text.contains("dragged"), "{program}: {text}");
    }
}

#[test]
fn a_window_that_somebody_lent_by_hand_does_not_wait() {
    let (shared, answer, _) = start("pause(0.2); warn('Send'); press('Send')", LONG);
    shared.note(|b| b.hidden.insert(vec![9]));
    assert_eq!(answer.recv_timeout(Duration::from_secs(2)).expect("it does not wait").text, "it is out");
}

#[test]
fn an_agent_gets_an_answer_also_when_nova_breaks() {
    let (_, answer, _) = start("say('one'); press('Break')", LONG);
    let answer = answer.recv_timeout(Duration::from_secs(5)).expect("an answer");
    assert_eq!(answer.end, End::Failed);
    assert!(answer.text.starts_with("one\n") && answer.text.contains("broke"), "{}", answer.text);
}

#[test]
fn what_the_person_ends_is_answered_at_once_and_does_nothing_more() {
    let (shared, answer, _) = start("for (;;) { press('Save'); say('pressed') }", LONG);
    std::thread::sleep(Duration::from_millis(50));
    assert!(shared.hold(Holder::Person, End::Taken));
    let first = answer.try_recv().expect("before taking it returns");
    assert_eq!(first.end, End::Taken);
    assert!(first.text.contains("the person took the window"), "{}", first.text);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(shared.board().lines, Vec::<String>::new(), "nothing after it");
    assert!(answer.try_recv().is_err(), "one answer");
}

#[test]
fn the_time_ends_it_too() {
    // Long enough that it has said it, also on a computer that is full.
    let (_, answer, _) = start("say('one'); pause(30)", Duration::from_secs(2));
    let answer = answer.recv_timeout(Duration::from_secs(5)).expect("an answer");
    assert_eq!((answer.end, answer.text.as_str()), (End::TimeOver, "one\nStopped here: the time was over."));
}

#[test]
fn a_program_that_stops_half_way_says_what_it_did() {
    let (_, answer, _) = start("press('Save'); type('Name', 'tiger'); press('Nothing')", LONG);
    let answer = answer.recv_timeout(LONG).expect("an answer");
    assert!(answer.text.ends_with(r#"Done before that: press("Save"), type("Name")."#), "{}", answer.text);
    let (_, answer, _) = start("type('Break', 'tiger')", LONG);
    let answer = answer.recv_timeout(LONG).expect("an answer");
    assert!(answer.text.contains(r#""Break" takes no words."#), "{}", answer.text);
    let (_, answer, _) = start("press('Save'); press('Break')", LONG);
    let answer = answer.recv_timeout(LONG).expect("an answer");
    assert!(answer.text.contains(r#"In the middle of press("Break")"#), "{}", answer.text);
    let (_, answer, _) = start("press('Save'); return 'good'", LONG);
    assert_eq!(answer.recv_timeout(LONG).expect("an answer").text, "good");
}

#[test]
fn the_mouse_is_asked_for_each_time() {
    let (shared, answer, news) =
        start("picture(); mouse({ x: 20, y: 30 }); try { mouse('Save') } catch (e) { say(e.message) }", LONG);
    let asks = |yes: bool| loop {
        if let News::Mouse(Some(words)) = news.recv_timeout(Duration::from_secs(5)).expect("it asks") {
            shared.note(|b| b.mouse = Some(yes));
            return words;
        }
    };
    assert_eq!(asks(true), "to press the place it means");
    assert_eq!(asks(false), "to press \"Save\"");
    let answer = answer.recv_timeout(Duration::from_secs(5)).expect("an answer");
    // Half as large in the picture, which begins ten dots into the window.
    assert_eq!(answer.text.lines().next(), Some("mouse at (50, 60)"));
    assert!(answer.text.contains("The person said no"), "{}", answer.text);
    assert_eq!(answer.pictures.len(), 1);
}

/// The place is as old as the question, and the person takes their time.
#[test]
fn a_yes_counts_only_for_what_is_still_there() {
    for (program, after, wanted) in [
        ("mouse('Save')", After::Nothing, "mouse at (30, 20)"),
        ("mouse('Save')", After::Moved, "\"Save\" moved"),
        ("mouse('Save')", After::Renamed, "Now it is \"Delete\""),
        ("mouse('Save')", After::Gone, "It is gone"),
        // Then it is still at the same place of the window.
        ("mouse('Save')", After::WholeWindow, "mouse at (30, 20)"),
        ("picture(); mouse({ x: 20, y: 30 })", After::Nothing, "mouse at (50, 60)"),
        ("picture(); mouse({ x: 20, y: 30 })", After::Picture, "looks different"),
        ("picture('Save'); mouse({ x: 20, y: 30 })", After::Picture, "looks different"),
    ] {
        let state = Arc::new(std::sync::Mutex::new(After::Nothing));
        let (shared, answer, news) = start_with(program, LONG, state.clone()).0;
        while !matches!(news.recv_timeout(Duration::from_secs(5)).expect("it asks"), News::Mouse(Some(_))) {}
        *state.lock().unwrap() = after;
        shared.note(|b| b.mouse = Some(true));
        let answer = answer.recv_timeout(Duration::from_secs(5)).expect("an answer");
        assert!(answer.text.contains(wanted), "{program}: wanted {wanted}, got {}", answer.text);
        assert_eq!(answer.text.contains("mouse at"), wanted.contains("mouse at"), "{program}: {}", answer.text);
    }
}

#[test]
fn whoever_follows_gets_pictures_and_where_it_pressed_and_nobody_else_does() {
    let pictures = |followed: bool| {
        let (shared, answer, news) = start("pause(0.2); for (let i = 0; i < 5; i++) press('Save'); pause(0.6)", LONG);
        shared.followed.store(followed, Ordering::Relaxed);
        answer.recv_timeout(Duration::from_secs(5)).expect("it ends");
        news.try_iter()
            .filter_map(|n| if let News::Before { press, .. } = n { Some(press) } else { None })
            .collect::<Vec<_>>()
    };
    assert!(pictures(false).is_empty());
    // The button is 10 to 50 across and 10 to 30 down, and the picture is half as large.
    let all = pictures(true);
    assert!(
        all.len() <= 2 && all.last() == Some(&Some([10.0, 10.0])),
        "what came too soon stands in the next one: {all:?}"
    );
}

/// An agent waits in a window that goes on meanwhile: one sees that. Of one that stands still nothing comes, and after some
/// looks nobody pictures it again until the next step.
#[test]
fn whoever_follows_sees_a_window_go_on_while_its_agent_waits() {
    for (after, least, most) in [(After::Moves, 3, 7), (After::Stands, 0, 1)] {
        let state = Arc::new(std::sync::Mutex::new(after));
        let (shared, answer, news) = start_with("pause(0.1); pause(3)", LONG, state).0;
        shared.followed.store(true, Ordering::Relaxed);
        let began = Instant::now();
        answer.recv_timeout(Duration::from_secs(8)).expect("it ends");
        assert!(began.elapsed() < Duration::from_millis(3_900), "its program waits no longer: {:?}", began.elapsed());
        let came = news.try_iter().filter(|it| matches!(it, News::Before { .. })).count();
        assert!((least..=most).contains(&came), "{came} pictures came");
    }
    let looked = MOVES[1].load(Ordering::Relaxed);
    // The first, three that are the same, one after the step and the one that stays when it is done. Without an end it is nine.
    assert!(looked <= 6, "one that stands still was pictured {looked} times in three seconds");
}

#[test]
fn taking_back_stops_before_the_next_save() {
    let (sent, pressed) = channel();
    for take in [false, true] {
        let (say, answer) = channel();
        let shared = Arc::new(Shared::new(LentId(Uuid::now_v7()), WindowId(2), Arc::new(|_, _| {})));
        shared.note(|b| {
            (b.run, b.holder, b.until) = (1, Holder::Agent(Uuid::nil()), Some(Instant::now() + LONG));
            b.done = Some(Box::new(move |a| drop(say.send(a))));
        });
        let line = Line { shared: shared.clone(), run: 1 };
        let form = Pretend(line.clone(), Default::default(), Some(sent.clone()));
        let worker = std::thread::spawn(move || {
            let want = Want::Run { program: "press('Save'); pause(1); press('Save')".into() };
            work(line, form, "Shop".into(), "Shop program".into(), &want);
        });
        assert_eq!(pressed.recv_timeout(LONG).unwrap(), WindowId(2));
        if take {
            assert!(shared.hold(Holder::Person, End::Taken));
        } else {
            assert_eq!(pressed.recv_timeout(LONG).unwrap(), WindowId(2));
        }
        let end = answer.recv_timeout(LONG).unwrap().end;
        assert_eq!(end, if take { End::Taken } else { End::Done });
        worker.join().unwrap();
        assert!(pressed.try_recv().is_err());
    }
}
