use nova_desk::Is;
use nova_model::Body;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton, TextPos};
use stencil_window::perf::thread_cpu_ms;

use super::tests::{answer, says};
use crate::talk::tests::{hears, thing};
use crate::tests::{Screen, worked};

pub const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
pub const WITH: Modifiers = Modifiers { primary: true, ..PLAIN };
const BACK: Modifiers = Modifiers { shift: true, ..PLAIN };

pub const EASTER: &str = "```ask\ntitle Before I begin\nWhich boxes? | any of *Small (€18), *Family (€32), Office (€58) | Nine of ten orders were for these two\nOrder until | a day, *2027-03-20 | The post needs four days before Easter\nHow many at most? | 20 to 130, *120 | You packed 104 last year\nHow do they get them? | Pick up, By post, *Both | Last year four of ten were picked up\nA picture for the top | a file | Without one I take last year's\n```\n";
/// What Send gives when nothing was touched.
pub const AGREES: &str = "Before I begin\nWhich boxes? | Small, Family | as you guessed\nOrder until | 2027-03-20 | as you guessed\nHow many at most? | 120 | as you guessed\nHow do they get them? | Both | as you guessed\nA picture for the top | | left open";

/// And what "Not now" gave. Nobody sends that any more, and old sessions have it.
pub const AWAY: &str = "Before I begin\nNot now. Go on with what you guessed, where you can.";

pub const SEND: &str = "[data-does=send-card]";
pub const MINIMIZE: &str = "[data-does=minimize]";
pub const SKIP: &str = "[data-does=skip]";
pub const NEXT: &str = "[data-does=next]";

/// The question that is open.
pub fn open(s: &Screen) -> String {
    s.each(".ask-body.is-open .ask-asks").join(" and ")
}

/// The others, each with what is filled in now.
pub fn lines(s: &Screen) -> Vec<String> {
    let all = s.all(".ask-line").into_iter();
    all.map(|it| ["b", ".ask-is"].map(|what| s.window.ui.text_content(s.part(it, what))).join(": ")).collect()
}

pub fn on(s: &Screen) -> Vec<String> {
    s.each(".ask-body.is-open .ask-one.on b")
}

/// All that the person said, as its agent reads it.
pub fn told(s: &Screen) -> Vec<String> {
    let (desk, thing) = (&s.window.nova.desk, thing(s));
    let all = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    all.filter_map(|it| if let Is::Said(it) = it.is { Some(it.text.to_owned()) } else { None }).collect()
}

/// This press says something: what.
pub fn said(s: &mut Screen, press: &str) -> String {
    let had = told(s);
    s.press(press);
    s.until("it was said", |s| told(s).last() != had.last());
    let says = told(s).pop().unwrap();
    s.run(400.0);
    says
}

/// What one reads in the bubble of that.
pub fn bubble(s: &Screen) -> String {
    s.each(".row-mine .bubble").pop().unwrap()
}

pub fn says_it(text: &str) -> Body {
    Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

pub fn wrote(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

/// An answer on its way, as the engine tells of it.
struct Comes(nova_model::ItemId, u64);

impl Comes {
    /// So much of it is here, and so many others behind it.
    fn to(&mut self, s: &mut Screen, text: &str, done: bool, more: usize) {
        self.1 += 1;
        let (thing, rev) = (thing(s), self.1);
        let first = (self.0, Body::Words { text: text.into(), done });
        let rest = (0..more).map(|n| (nova_model::ItemId::new(), wrote(&format!("Line {n}\n\nand more."))));
        let items = std::iter::once(first).chain(rest).zip(1..).map(|((id, body), n)| nova_model::Item {
            id,
            thing,
            n,
            rev,
            at: n as i64,
            run: None,
            stands: None,
            body,
        });
        let down = nova_model::Down::Items { thing, rev, items: items.collect(), older: Some(false), anew: true };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    }
}

pub fn hit(s: &mut Screen, what: &str, n: usize) {
    let node = s.all(what)[n];
    s.press_with(node, PointerButton::Primary);
    s.run(200.0);
}

fn asks() -> Screen {
    asked(EASTER)
}

/// An agent says this, so what is sent goes to it.
fn asked(text: &str) -> Screen {
    let mut s = Screen::new();
    s.say(&format!("say {}", text.replace('\n', "\\n")));
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    s
}

/// All of them stand there with what the agent guessed, and one has its control.
#[test]
fn one_question_is_open_and_the_others_say_what_is_filled_in() {
    let s = asks();
    assert_eq!(s.says(".ask-title"), "Before I begin");
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into(), "Family".into()]));
    assert_eq!(
        lines(&s),
        [
            "Order until: Sat 20 March",
            "How many at most?: 120",
            "How do they get them?: Both",
            "A picture for the top: Not answered"
        ]
    );
    assert!(s.text().contains("Nine of ten orders were for these two"), "one sees why it asks");
    assert!(s.all(".row-answer pre").is_empty(), "and none of it as it was written");
}

/// Who agrees presses once, and its agent hears what was meant and how it came to that.
#[test]
fn who_agrees_presses_once() {
    let mut s = asks();
    assert_eq!(said(&mut s, SEND), AGREES);
    // What stands there now is what was said, and nothing of it is pressed.
    assert!(s.all(".ask-card :is(button, input, textarea)").is_empty(), "{:?}", s.each(".ask-card button"));
    assert_eq!(lines(&s)[..2], ["Which boxes?: Small and Family", "Order until: Sat 20 March"]);
    assert_eq!(lines(&s)[4], "A picture for the top: Skipped");
    assert_eq!(bubble(&s), "Used the agent's guesses");
}

/// A second press comes before the next picture, as with a quick hand.
#[test]
fn two_quick_presses_say_it_once() {
    for (what, says) in [(SEND, Some(AGREES)), (MINIMIZE, None)] {
        let mut s = asks();
        let had = told(&s).len();
        let (x, y) = {
            let node = s.one(what);
            s.middle(node)
        };
        let (pointer, button) = (stencil_ui::Pointer::default(), PointerButton::Primary);
        for nth in 1..=2 {
            // What folds it is gone after the first one, and the system says of the next that it is the second of two.
            let clicks = if says.is_some() { 1 } else { nth };
            s.does(stencil_ui::InputEvent::PointerDown { x, y, button, clicks, pointer, mods: PLAIN });
            s.does(stencil_ui::InputEvent::PointerUp { x, y, button, pointer, mods: PLAIN });
        }
        if says.is_some() {
            s.until("it was said", |s| told(s).len() > had);
        }
        s.run(600.0);
        assert!(told(&s)[had..].iter().eq(says.iter()), "once: {:?}", told(&s));
        assert_eq!(s.all(SEND).len(), 0, "and the second one opens nothing");
    }
}

/// The bubble says only what is not as it was guessed.
#[test]
fn what_was_changed_stands_in_the_bubble_and_the_rest_in_the_card() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 0);
    assert_eq!(open(&s), "Order until");
    hit(&mut s, ".ask-body.is-open .ask-day", 3);
    assert_eq!(said(&mut s, SEND), AGREES.replace("2027-03-20 | as you guessed", "2027-03-18 | changed"));
    assert_eq!(bubble(&s), "Order untilThu 18 MarchThe rest as guessed");
}

/// What was given stands in one column beside what was asked, also when both are long and there is little room.
#[test]
fn in_the_bubble_question_and_answer_stand_in_two_columns() {
    let mut s = asks();
    let back = "Before I begin\nWhich boxes do you want in the shop? | Small, Family, Office and one for the neighbours | changed\nHow many at most? | 90 | changed\nOrder until | 2027-03-27 | changed\nA picture for the top | | left open";
    hears(&mut s, [wrote(EASTER), says_it(back)]);
    for wide in [860.0, 400.0] {
        s.window.ui.set_viewport(wide, 760.0, 1.0);
        s.run(400.0);
        let mut places = |what| s.all(what).into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let (asks, gives) = (places(".ask-back span"), places(".ask-back b"));
        assert_eq!((asks.len(), gives.len()), (3, 3), "{wide}");
        let mut under = 0.0;
        for (ask, give) in asks.iter().zip(&gives) {
            assert!((give[0] - gives[0][0]).abs() < 0.6 && ask[0] + ask[2] <= give[0], "{wide}: {asks:?} {gives:?}");
            assert!((ask[1] - give[1]).abs() < 0.6 && ask[1] >= under, "{wide}: {asks:?} {gives:?}");
            under = (ask[1] + ask[3]).max(give[1] + give[3]);
        }
        let [left, top, width, _] = places(".ask-rest")[0];
        assert!(left == asks[0][0] && top >= under && width > 60.0, "{wide}: {left}, {top}, {width} under {under}");
    }
}

/// One press answers a question of which one takes one, and "Next" the others. The card stays as high as it is, nothing beside
/// it moves, and what moves in it is laid out once.
#[test]
fn answered_it_closes_and_the_next_one_opens_and_nothing_else_moves() {
    let mut s = answer(&format!("{EASTER}\nThen I begin with the page.\n"));
    s.run(400.0);
    let stands = |s: &mut Screen| {
        [".ask-card", ".ask-foot", ".ask-head", ".row-answer p:last-child", ".dock"].map(|it| {
            let node = *s.all(it).last().unwrap();
            s.rect(node)
        })
    };
    let was = stands(&mut s);
    let goes = |s: &mut Screen, what: &str, to: &str| {
        let node = s.all(what)[0];
        let mut stood = lines(s);
        s.press_with(node, PointerButton::Primary);
        s.pictures.invalidate();
        assert_eq!(open(s), to, "it is open with the press itself");
        let first = s.moment();
        for n in 0..24 {
            assert_eq!(stands(s), was, "{to}, picture {n}");
            let laid = s.moment().laid;
            assert_eq!(laid, 0, "{to}, picture {n}: laid out again on its way, after {}", first.laid);
        }
        stood.retain(|it| !it.starts_with(to));
        let now = lines(s);
        assert!(stood.iter().all(|it| now.contains(it)), "the others say what they said: {stood:?} {now:?}");
        assert_eq!(now.len(), 4);
    };
    goes(&mut s, NEXT, "Order until");
    goes(&mut s, ".ask-body.is-open .ask-day", "How many at most?");
    goes(&mut s, NEXT, "How do they get them?");
    goes(&mut s, ".ask-body.is-open .ask-one", "A picture for the top");
    assert_eq!(s.each(".ask-line.is-done").len(), 4, "all of them were answered");
    assert!(s.all(NEXT).is_empty(), "behind the last one is only Send");
    // Any line opens again, also from the last one back to the first.
    goes(&mut s, ".ask-line", "Which boxes?");
    assert_eq!(on(&s), ["Small", "Family"]);
}

/// What moves comes from where it stood and goes one way to where it stands, the open one and the lines between.
#[test]
fn the_open_one_goes_down_and_the_lines_between_go_up() {
    let mut s = asks();
    let at = |s: &mut Screen| {
        let slot = s.one(".ask-slot");
        let mut all: Vec<_> = s.all(".ask-line").into_iter().collect();
        all.push(slot);
        all.into_iter().map(|it| s.window.ui.rect_now(it).raw().y).collect::<Vec<_>>()
    };
    let was = at(&mut s);
    let line = s.all(".ask-line")[2];
    s.press_with(line, PointerButton::Primary);
    s.pictures.invalidate();
    let mut ways = vec![];
    for _ in 0..30 {
        s.moment();
        ways.push(at(&mut s));
    }
    let end = ways.last().unwrap().clone();
    assert!(end[4] > was[4] + 60.0, "the open one stands three lines further down: {was:?} {end:?}");
    // The second and the third line are over it now.
    for (n, from, to) in [(1, was[0], end[1]), (2, was[1], end[2])] {
        let way: Vec<_> = ways.iter().map(|it| it[n]).collect();
        assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.1), "line {n} goes one way: {way:?}");
        assert!(way[0] > to + 8.0 && way[0] <= from + 0.5, "line {n} sets out where it stood: {from} {way:?} {to}");
    }
    let way: Vec<_> = ways.iter().map(|it| it[4]).collect();
    assert!(way.windows(2).all(|it| it[1] >= it[0] - 0.1), "{way:?}");
    assert!(way[0] < end[4] - 8.0, "{way:?}");
}

/// Tab goes from the empty box to the open question. A number or an arrow chooses, Enter takes it and goes on, and "Skip" is a
/// button. Escape did that once, and now it puts the whole card aside.
#[test]
fn it_is_answered_by_key_alone() {
    let mut s = asks();
    s.window.nova.focus_box();
    s.run(100.0);
    let key = |s: &mut Screen, key: Key| {
        s.key(key, PLAIN);
        s.run(48.0);
    };
    key(&mut s, Key::Tab);
    let here = s.window.ui.focused().unwrap();
    assert!(s.window.ui.closest(here, ".ask-body.is-open").is_some());
    key(&mut s, Key::Char('2'));
    assert_eq!(on(&s), ["Small"], "a number takes it away where one may take several");
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "Order until");
    key(&mut s, Key::Left);
    key(&mut s, Key::Left);
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "How many at most?");
    key(&mut s, Key::Down);
    key(&mut s, Key::Enter);
    assert_eq!(open(&s), "How do they get them?");
    key(&mut s, Key::Char('2'));
    assert_eq!((open(&s), on(&s)), ("How do they get them?".into(), vec!["By post".into()]), "a number only chooses");
    key(&mut s, Key::Left);
    assert_eq!(on(&s), ["Pick up"]);
    let skips = |s: &mut Screen| {
        s.window.ui.focus(s.one(SKIP));
        key(s, Key::Enter);
    };
    skips(&mut s);
    assert_eq!(open(&s), "A picture for the top");
    assert_eq!(
        lines(&s),
        [
            "Which boxes?: Small",
            "Order until: Thu 18 March",
            "How many at most?: 119",
            "How do they get them?: Skipped"
        ]
    );
    skips(&mut s);
    assert_eq!(s.window.ui.focused(), Some(s.one(SEND)), "behind the last one comes Send");
    let had = told(&s).len();
    key(&mut s, Key::Enter);
    s.until("it was said", |s| told(s).len() > had);
    assert_eq!(
        told(&s)[had],
        "Before I begin\nWhich boxes? | Small | changed\nOrder until | 2027-03-18 | changed\nHow many at most? | 119 | changed\nHow do they get them? | | left open\nA picture for the top | | left open"
    );
    s.run(200.0);
    s.types("And the ribbon");
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "And the ribbon", "and one goes on in the box");
}

#[test]
fn ctrl_and_enter_send_from_anywhere_in_it_and_the_box_keeps_its_words() {
    let mut s = asks();
    s.types("half a thought");
    s.run(100.0);
    hit(&mut s, ".ask-line", 1);
    let had = told(&s).len();
    s.key(Key::Enter, WITH);
    s.until("it was said", |s| told(s).len() > had);
    assert_eq!(told(&s)[had], AGREES);
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "half a thought");
}

/// One line is left of it, its agent hears nothing, and that line is the card again.
#[test]
fn minimized_it_is_one_line_that_opens_again_and_nothing_is_said() {
    let mut s = asks();
    s.press(MINIMIZE);
    s.run(400.0);
    assert_eq!(told(&s).len(), 1);
    let card = s.one(".ask-card");
    assert!(s.rect(card)[3] <= 52.0 && s.all(SEND).is_empty(), "{:?}", s.rect(card));
    assert!(s.says(".ask-card").contains("Before I begin") && s.says(".ask-card").contains("5 questions"));
    s.press(".ask-away");
    s.run(400.0);
    assert_eq!((open(&s), lines(&s).len()), ("Which boxes?".into(), 4));
    assert_eq!(said(&mut s, SEND), AGREES);
    assert!(s.all(SEND).is_empty());
}

/// A session from before says "Not now" to its agent. It is read as it was, and its card can still be answered.
#[test]
fn an_old_one_that_said_not_now_is_read_as_before() {
    let mut s = asks();
    let it = thing(&s);
    s.window.nova.act(|d| d.say_back(it, AWAY, vec![]));
    s.until("it was said", |s| told(s).len() == 2);
    s.run(400.0);
    assert_eq!(bubble(&s), "Not now");
    assert_eq!(s.says(".ask-away"), "Before I begin5 questions");
    s.press(".ask-away");
    s.run(400.0);
    assert_eq!(said(&mut s, SEND), AGREES);
}

/// With an agent that says so and takes its time then, in a window of this size.
fn asks_in([wide, high]: [f32; 2]) -> Screen {
    let text = format!("I looked at last year's orders. I filled in what I would take.\n\n{EASTER}");
    let plays = serde_json::json!({
        "Easter": format!("say {}", text.replace('\n', "\\n")),
        AGREES: "sleep 20000",
    });
    let mut s = Screen::with(|it| std::fs::write(it.join("plays.json"), plays.to_string()).unwrap());
    s.window.ui.set_viewport(wide, high, 1.0);
    s.say("Easter");
    s.until("it asks", |s| !s.all(SEND).is_empty() && s.window.nova.desk.running().is_empty());
    s.run(900.0);
    s
}

/// Where these are painted from this press on, picture by picture.
fn ways<const N: usize>(s: &mut Screen, press: &str, all: [NodeId; N]) -> Vec<[f32; N]> {
    let painted = |s: &Screen| all.map(|it| s.window.ui.rect_now(it).raw().y);
    let mut way = vec![painted(s)];
    // In a low window its foot is under the box, and its head over the page. The keys do the same.
    let node = s.one(press);
    let ([_, y, _, h], under, over) = (s.rect(node), s.rect(s.one(".dock"))[1], s.rect(s.one(".talk-scroll"))[1]);
    if press == MINIMIZE && y < over {
        s.window.ui.focus(s.one(NEXT));
        let (key, mods) = (Key::Escape, PLAIN);
        s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
    } else if y + h > under {
        let (key, mods) = (Key::Enter, WITH);
        s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
    } else {
        let ((x, y), button) = (s.middle(node), PointerButton::Primary);
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer: Default::default(), mods: PLAIN });
        s.does(InputEvent::PointerUp { x, y, button, pointer: Default::default(), mods: PLAIN });
    }
    for _ in 0..48 {
        s.moment();
        way.push(painted(s));
    }
    way
}

/// Each goes to its new place in one movement, and is not there with one jump. Nobody sees one of four pixels.
pub fn no_jump<const N: usize>(way: &[[f32; N]], about: &str) {
    for n in 0..N {
        let all: Vec<_> = way.iter().map(|it| it[n]).collect();
        let far = all.iter().copied().fold(f32::MIN, f32::max) - all.iter().copied().fold(f32::MAX, f32::min);
        let most = all.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
        assert!(most <= 4.0_f32.max(far * 0.4), "{about}: {n} jumps {most}: {all:?}");
    }
}

const SIZES: [[f32; 2]; 3] = [[860.0, 720.0], [400.0, 760.0], [860.0, 460.0]];

/// Put aside, nothing over it moves: what comes next takes the room. Only the line that is left comes into sight when
/// the card began over the edge. Opened again, its head and all of it that has room is in sight.
#[test]
fn put_away_and_opened_again_nothing_jumps_and_its_head_stays_in_sight() {
    for size in SIZES {
        let mut s = asks_in(size);
        let all = [".row-answer p", ".ask-card"].map(|it| s.all(it)[0]);
        let from = s.rect(s.one(".talk-scroll"))[1];
        let way = ways(&mut s, MINIMIZE, all);
        no_jump(&way, &format!("{size:?}, put away"));
        assert!(way[48][1] >= from, "{size:?}: its line is out of sight: {way:?}");
        if way[0][1] >= from {
            s.run(600.0);
            let now = all.map(|it| s.rect(it)[1]);
            assert!((0..2).all(|n| (now[n] - way[0][n]).abs() < 1.5), "{size:?}: {:?} went to {now:?}", way[0]);
        }
        let way = ways(&mut s, ".ask-away", all);
        no_jump(&way, &format!("{size:?}, opened again"));
        let ([_, top, _, tall], to) = (s.rect(all[1]), s.rect(s.one(".dock"))[1]);
        assert!(top >= from, "{size:?}: its head is at {top}, over {from}");
        // Where it has no room its head is right under the part over which the talk goes out of sight. That was 12 once.
        let highest = from + crate::talk::GONE;
        assert!(top + tall <= to || top < highest + 1.0, "{size:?}: {top} and {tall} go under {to}, from {highest} on");
    }
}

/// Opened again it stands over the box as a whole wherever it has the room, with some air between the two, also when it would
/// end only a few points under it.
#[test]
fn opened_again_all_of_it_stands_over_the_box() {
    for high in [790.0, 770.0, 760.0] {
        let mut s = asks_in([400.0, high]);
        let all = [".row-answer p", ".ask-card"].map(|it| s.all(it)[0]);
        ways(&mut s, MINIMIZE, all);
        s.run(600.0);
        let way = ways(&mut s, ".ask-away", all);
        no_jump(&way, &format!("{high}"));
        let ([_, top, _, tall], from) = (s.rect(all[1]), s.rect(s.one(".talk-scroll"))[1]);
        let to = s.rect(s.one(".dock"))[1];
        assert!(from + 12.0 + tall + 8.0 <= to, "{high}: it has room: {from}, {tall}, {to}");
        assert!(top >= from + 11.0 && top + tall <= to - 7.0, "{high}: {top} and {tall} in {from} to {to}");
    }
}

/// Sent, the open one closes into its line and those under it come up, with all that stands under the card.
#[test]
fn sent_its_lines_come_together_and_nothing_jumps() {
    for size in SIZES {
        let mut s = asks_in(size);
        let rows = s.all(".ask-row:not(.is-slot)");
        let all = [s.all(".row-answer p")[0], s.one(".ask-card"), rows[0], rows[3]];
        let way = ways(&mut s, SEND, all);
        no_jump(&way, &format!("{size:?}"));
        assert_eq!(told(&s), ["Easter", AGREES]);
        let below = |at: [f32; 4]| [at[2] - at[1], at[3] - at[1]];
        let (was, now) = (below(way[0]), below(way[48]));
        assert!(was[0] - now[0] > 90.0 && was[1] - now[1] > 90.0, "{size:?}: they come up: {was:?} {now:?}");
    }
}

/// Sent or put away, its lower edge goes up with its lines and with what stands under it, and uncovers what the person said by
/// that, which stands at its place already. So nothing is painted over another, by hand and by key.
#[test]
fn its_edge_goes_up_with_its_lines_and_with_what_stands_under_it() {
    for (press, by_key) in [(SEND, false), (SEND, true), (MINIMIZE, false)] {
        let mut s = asks_in(SIZES[0]);
        let ([x, y, _, tall], foot) = (s.rect(s.one(".ask-card")), s.one(".row-answer .told"));
        let rows: Vec<_> = if press == SEND { s.all(".ask-row:not(.is-slot)") } else { vec![] };
        let at = |s: &mut Screen, x: f32, y: f32| s.image().pixel(x as u32, y as u32).rgb().0[0];
        let tone = |s: &mut Screen, y: f32| at(s, x + 9.0, y);
        let (card, page) = (tone(&mut s, y + 20.0), tone(&mut s, y - 4.0));
        // Where no graphics card paints, the same colour comes out one shade beside itself.
        let is = |tone: u8, of: u8| tone.abs_diff(of) <= 1;
        assert!(card > page + 4 && is(tone(&mut s, y + tall - 10.0), card), "{card} on {page}");
        let (mut way, mut foots) = (vec![], vec![s.window.ui.rect_now(foot).raw().y]);
        if by_key {
            s.window.ui.focus(s.one(NEXT));
            let (key, mods) = (Key::Enter, WITH);
            s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
        } else {
            let ((x, y), button) = (s.middle(s.one(press)), PointerButton::Primary);
            s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer: Default::default(), mods: PLAIN });
            s.does(InputEvent::PointerUp { x, y, button, pointer: Default::default(), mods: PLAIN });
        }
        for n in 0..30 {
            s.moment();
            let middle = |s: &Screen, it| {
                let it = s.window.ui.rect_now(it).raw();
                it.y + it.h / 2.0
            };
            for row in &rows {
                let y = middle(&s, *row);
                let on = tone(&mut s, y);
                assert!(
                    is(on, card),
                    "{press}, {by_key}: a line is not on the card at {y}, picture {n}: {on} of {card}"
                );
            }
            let y = middle(&s, foot);
            let on = tone(&mut s, y);
            assert!(
                is(on, page),
                "{press}, {by_key}: the card lies under its foot at {y}, picture {n}: {on} of {page}"
            );
            let said = s.window.ui.rect_now(*s.all(".row-mine .bubble").last().unwrap()).raw();
            let seen = at(&mut s, said.x + said.w / 2.0, y);
            assert!(
                is(seen, page),
                "{press}, {by_key}: what was said is seen beside the foot at {y}, picture {n}: {seen}"
            );
            way.push(said.y);
            foots.push(s.window.ui.rect_now(foot).raw().y);
        }
        let jumps = foots.windows(2).map(|it| it[0] - it[1]).fold(0.0, f32::max);
        assert!(jumps < (foots[0] - foots[30]) * 0.4, "{press}, {by_key}: the edge goes there: {foots:?}");
        let stands = way.iter().all(|it| (it - way[29]).abs() < 24.0);
        assert!(stands, "{press}, {by_key}: what was said has its place and keeps it: {way:?}");
    }
}

/// Whoever sends something looks at the end of the talk, also when the card stands further up.
#[test]
fn who_sends_one_from_further_up_comes_to_the_end() {
    let mut s = asks();
    for n in 0..8 {
        s.window.nova.focus_box();
        s.run(48.0);
        s.say(&format!("say It goes on.\\n\\nPart {n} of it."));
        s.until("it said it", |s| s.window.nova.desk.running().is_empty() && s.text().contains(&format!("Part {n}")));
    }
    s.run(600.0);
    for _ in 0..12 {
        s.wheel(".talk-scroll", -400.0);
    }
    s.run(300.0);
    let left = |s: &Screen| {
        let scroll = s.one(".talk-scroll");
        s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y
    };
    assert!(left(&s) > 300.0, "{}", left(&s));
    said(&mut s, SEND);
    s.until("it was heard", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    assert!(left(&s) < 1.0, "{}", left(&s));
}

/// Its agent still works and hears it later. It is answered all the same, and when those words are taken back it asks again,
/// with what was chosen.
#[test]
fn what_still_waits_for_its_agent_was_answered_too() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say(&format!("say {}\nhold", EASTER.replace('\n', "\\n")));
    s.until("it asks and works", |s| !s.all(SEND).is_empty());
    s.run(300.0);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(SEND);
    s.until("it waits over the box", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    assert!(s.all(SEND).is_empty() && s.all(".ask-card button").is_empty(), "nobody sends it twice");
    assert_eq!(lines(&s)[0], "Which boxes?: Small");
    let given = "Which boxes?SmallThe rest as guessed";
    assert_eq!(s.each(".waits-says"), [given], "it looks as it will once it is sent");
    let waits = s.one(".waits-says");
    s.window.ui.focus(waits);
    s.key(Key::Backspace, PLAIN);
    s.until("it asks again", |s| !s.all(SEND).is_empty());
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));

    // To change it is the same: the card has the questions, and no field with its lines.
    s.press(SEND);
    s.until("it waits again", |s| s.each(".waits-says") == [given]);
    s.run(400.0);
    s.press(".waits-says");
    s.until("it asks a third time", |s| !s.all(SEND).is_empty());
    assert!(s.all(".waits-edit").is_empty() && s.all(".waits-line").is_empty());
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
}

/// Taken back in a window that was opened later, or on another computer: the card has all that was given, and one goes on from
/// there. It had what the agent guessed, and after the seconds of the Undo the rest was gone.
#[test]
fn an_answer_that_is_taken_back_elsewhere_is_in_the_card_again() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say(&format!("say {}", EASTER.replace('\n', "\\n")));
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    // Behind it so much more was said that it is out of sight, and its agent is at work now.
    let lines_of: String = (0..60).map(|n| format!("Line {n}.\\n\\n")).collect();
    s.say(&format!("say {lines_of}\nhold"));
    s.until("it works", |s| s.each(".answer").iter().any(|it| it.contains("Line 59.")));
    let talk = thing(&s);
    (0..60).for_each(|_| s.wheel(".talk-scroll", -900.0));
    s.until("the card", |s| !s.all(SEND).is_empty());
    s.run(300.0);
    let hare = s.window.nova.data.join("hare.png");
    std::fs::write(&hare, "a picture").unwrap();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(NEXT);
    s.press(SKIP);
    s.run(100.0);
    s.instead("95");
    s.key(Key::Enter, PLAIN);
    s.run(100.0);
    s.press(".ask-body.is-open .ask-own");
    s.types("A courier");
    s.key(Key::Enter, PLAIN);
    s.run(100.0);
    hit(&mut s, "[data-does=choose-file]", 0);
    let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
    then(&mut s.window.nova, vec![hare.clone()]);
    s.run(200.0);
    s.press(SEND);
    // Another window hears of it from its engine, and from that moment on one can say "Send now".
    let has_it = |s: &Screen| s.window.nova.desk.said_waiting(talk).first().is_some_and(|it| it.now);
    s.until("it waits", |s| !s.all(".waits-line").is_empty() && has_it(s));
    let given = s.window.nova.desk.said_waiting(talk)[0].text.to_owned();
    let was = [
        "Order until: Skipped",
        "How many at most?: 95",
        "How do they get them?: A courier",
        "A picture for the top: hare.png",
    ];
    for changes in [true, false] {
        let mut b = s.beside();
        b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
        b.until("it waits here too", |b| !b.all(".waits-line").is_empty());
        b.run(400.0);
        // What one can do with it is there under the pointer.
        b.over(b.one(".waits-line"));
        b.run(200.0);
        b.press(if changes { ".waits-says" } else { ".waits-away" });
        b.until("it asks again", |b| !b.all(SEND).is_empty());
        for wait in [400.0, 9_000.0] {
            b.run(wait);
            assert_eq!((open(&b), on(&b)), ("Which boxes?".into(), vec!["Small".into()]), "{wait}");
            assert_eq!(lines(&b), was, "{wait}");
        }
        let ([_, top, _, high], [_, y, _, _]) = (b.rect(b.one(".talk-scroll")), b.rect(b.one(".ask-body.is-open")));
        assert!(y >= top && y < top + high * 0.8, "it is in sight: {y} in {top} {high}");
        assert_eq!(b.window.ui.focused().is_some_and(|it| b.window.ui.closest(it, ".ask-card").is_some()), changes);
        b.press(SEND);
        b.until("it waits again", |b| !b.all(".waits-line").is_empty() && has_it(b));
        let waits = &b.window.nova.desk.said_waiting(talk)[0];
        assert_eq!((waits.text, waits.files), (&*given, &[hare.to_string_lossy().into_owned()][..]));
        b.run(400.0);
    }
}

/// Wanted back, all of a card comes into sight over the box, wherever in its answer it stands. One that is in sight already is
/// looked for nowhere.
#[test]
fn a_card_whose_answer_is_taken_back_comes_into_sight_as_a_whole() {
    for (above, under) in [(90, 90), (0, 90), (0, 0)] {
        let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
        let (card, before, more) =
            (EASTER.replace('\n', "\\n"), "Before.\\n\\n".repeat(above), "More.\\n\\n".repeat(under));
        s.say(&format!("say {before}{card}\nhold\nsay {more}The end.\nhold later"));
        s.until("it asks and works", |s| !s.all(SEND).is_empty());
        s.run(300.0);
        hit(&mut s, ".ask-body.is-open .ask-one", 1);
        s.press(SEND);
        s.until("it waits over the box", |s| !s.all(".waits-line").is_empty());
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("it wrote on", |s| s.each(".answer").iter().any(|it| it.ends_with("The end.")));
        s.run(600.0);
        // How far it is under the upper edge, and over the box.
        let stands = |s: &mut Screen| {
            let ([_, y, _, high], [_, top, ..]) = (s.rect(s.one(".ask-card")), s.rect(s.one(".talk-scroll")));
            [y - top, s.rect(s.one(".dock"))[1] - y - high]
        };
        s.press(".waits-says");
        s.until("it asks again", |s| !s.all(SEND).is_empty());
        s.run(200.0);
        assert_eq!(s.all(".is-meant").is_empty(), under == 0);
        s.run(600.0);
        let now = stands(&mut s);
        assert!(now[0] >= 0.0 && now[1] >= 0.0, "{above} before it, {under} after it: {now:?}");
        assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
    }
}

/// Its engine can be quicker than the next picture, and then its row is drawn for the first time with a card that asks already.
/// It comes into sight all the same, and is written in at once.
#[test]
fn a_card_that_asks_again_before_it_is_drawn_comes_into_sight_as_well() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    let (card, more) = (EASTER.replace('\n', "\\n"), "More.\\n\\n".repeat(90));
    s.say(&format!("say {more}{card}\nhold\nsay {more}The end.\nhold later"));
    s.until("it asks and works", |s| !s.all(SEND).is_empty());
    s.run(300.0);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(SEND);
    s.until("it waits over the box", |s| !s.all(".waits-line").is_empty());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it wrote on", |s| s.each(".answer").iter().any(|it| it.ends_with("The end.")));
    s.run(600.0);
    assert!(s.all(".ask-card").is_empty(), "it is far away");
    let of = thing(&s);
    let (item, text) = s.window.nova.desk.said_waiting(of).first().map(|it| (it.item, it.text.to_owned())).unwrap();
    s.window.nova.act(|d| d.remove(of, item));
    s.until("its engine knows it", |s| {
        s.all(".waits-line").is_empty() && s.window.nova.desk.said_waiting(of).is_empty()
    });
    assert!(super::card::comes_back(&mut s.window.nova, of, item, (&text, &[]), true));
    s.until("it asks again", |s| !s.all(SEND).is_empty());
    s.run(800.0);
    let ([_, y, _, high], [_, top, ..]) = (s.rect(s.one(".ask-card")), s.rect(s.one(".talk-scroll")));
    let end = s.rect(s.one(".dock"))[1];
    assert!(y >= top && y + high <= end, "{y} and {high} high, between {top} and {end}");
    assert!(
        s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, ".ask-card").is_some()),
        "one goes on in it"
    );
}

/// Its agent asks the very same again while the answer still waits. That is one question: neither card asks it again, and taken
/// back the answer is in both. The first one stood there open, as if nothing had been said, and the answer was in the other.
#[test]
fn asked_the_very_same_twice_one_answer_is_in_both() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    let form = "```ask\nWhich boxes? | any of Small, Family, Office\n```\n".replace('\n', "\\n");
    s.say(&format!("say {form}"));
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    s.say(&format!("hold\nsay {form}\nhold later"));
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    s.run(300.0);
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    s.press(SEND);
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it asks the same again", |s| s.all(".ask-card").len() == 2);
    s.run(400.0);
    assert!(s.all(SEND).is_empty(), "nobody is asked what they answered already");
    s.press(".waits-says");
    s.until("both ask", |s| s.all(SEND).len() == 2);
    s.run(400.0);
    assert_eq!(on(&s), ["Family", "Family"]);
    // One goes on in the upper one as well as in the other, and both have what is sent.
    hit(&mut s, ".ask-one", 2);
    hit(&mut s, SEND, 0);
    s.until("it waits again", |s| s.each(".waits-says") == ["Which boxes?Family, Office"]);
    s.run(400.0);
    assert!(s.all(SEND).is_empty());
    s.press(".waits-says");
    s.until("both ask again", |s| s.all(SEND).len() == 2);
    s.run(400.0);
    assert_eq!(on(&s), ["Family", "Office", "Family", "Office"]);
    // Its agent reads it, and both stay answered. What it asks after that is a new question.
    hit(&mut s, SEND, 1);
    s.until("it waits a third time", |s| !s.all(".waits-line").is_empty());
    std::fs::write(s.folder().join("later"), "").unwrap();
    s.until("it was read", |s| s.all(".waits-line").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    assert!(s.all(SEND).is_empty(), "and nobody is asked again");
    s.say(&format!("say {form}"));
    s.until("it asks anew", |s| !s.all(SEND).is_empty() && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    assert_eq!(s.all(SEND).len(), 1);
}

/// In two windows a file of the same name was chosen, and one of them was sent. That one comes back, also where the other was
/// chosen: only their names were compared, and the other went to the agent.
#[test]
fn the_very_file_that_was_sent_comes_back() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say ```ask\\nA picture for the top | a file\\n```\\n");
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    let talk = thing(&s);
    let mut b = s.beside();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    b.until("it asks here too", |b| !b.all(SEND).is_empty());
    let chooses = |s: &mut Screen, folder: &str| {
        let file = s.window.nova.data.join(folder).join("hare.png");
        std::fs::create_dir(file.parent().unwrap()).unwrap();
        std::fs::write(&file, folder).unwrap();
        s.run(300.0);
        hit(s, "[data-does=choose-file]", 0);
        let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
        then(&mut s.window.nova, vec![file.clone()]);
        s.run(200.0);
        file.to_string_lossy().into_owned()
    };
    chooses(&mut s, "old");
    let new = chooses(&mut b, "new");
    b.press(SEND);
    b.until("its computer has it", |b| {
        !b.all(".waits-line").is_empty() && b.window.nova.desk.said_waiting(talk)[0].now
    });
    s.until("it waits here too", |s| !s.all(".waits-line").is_empty() && s.all(SEND).is_empty());
    s.run(400.0);
    s.press(".waits-says");
    s.until("it asks again", |s| !s.all(SEND).is_empty() && s.all(".waits-line").is_empty());
    s.run(400.0);
    s.press(SEND);
    s.until("it waits again", |s| !s.all(".waits-line").is_empty());
    assert_eq!(s.window.nova.desk.said_waiting(talk)[0].files, [new]);
}

/// Two questions of one card can have a file of the same name each. Taken back where the card was never filled in, each has its
/// own again: both had the first one, and the second was gone from what is sent.
#[test]
fn two_files_of_one_name_go_back_to_their_own_questions() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say ```ask\\nThe front | a file\\nThe back | a file\\n```\\n");
    s.until("it asks", |s| !s.all(".ask-card").is_empty() && s.window.nova.desk.running().is_empty());
    s.say("hold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let talk = thing(&s);
    let files = ["front", "back"].map(|folder| {
        let file = s.window.nova.data.join(folder).join("hare.png");
        std::fs::create_dir(file.parent().unwrap()).unwrap();
        std::fs::write(&file, folder).unwrap();
        let choose = s.all("[data-does=choose-file]");
        let open = choose.into_iter().find(|it| s.window.ui.closest(*it, ".ask-body.is-open").is_some()).unwrap();
        s.press_with(open, PointerButton::Primary);
        s.run(200.0);
        let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
        then(&mut s.window.nova, vec![file.clone()]);
        s.run(200.0);
        if !s.all(NEXT).is_empty() {
            s.press(NEXT);
            s.run(200.0);
        }
        file.to_string_lossy().into_owned()
    });
    s.press(SEND);
    s.until("its computer has it", |s| {
        !s.all(".waits-line").is_empty() && s.window.nova.desk.said_waiting(talk)[0].now
    });
    assert_eq!(s.window.nova.desk.said_waiting(talk)[0].files, files);
    let mut b = s.beside();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    b.until("it waits here too", |b| !b.all(".waits-line").is_empty());
    b.run(400.0);
    b.press(".waits-says");
    b.until("it asks again", |b| !b.all(SEND).is_empty() && b.all(".waits-line").is_empty());
    b.run(400.0);
    b.press(SEND);
    b.until("it waits again", |b| !b.all(".waits-line").is_empty());
    assert_eq!(b.window.nova.desk.said_waiting(talk)[0].files, files);
}

/// A stop takes back all that waits, also the answer of a card that stands out of sight in a window that never drew it. The card
/// has it again, on the disk too: what was typed there was in no card and in no box.
#[test]
fn a_stop_brings_an_answer_back_into_its_card_wherever_that_stands() {
    for (starts_again, drawn) in [(false, false), (true, false), (false, true)] {
        let about = format!("starts again: {starts_again}, drawn: {drawn}");
        let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
        let more = "More.\\n\\n".repeat(if drawn { 0 } else { 90 });
        s.say(&format!("say {}\nhold\nsay {more}The end.\nhold later", EASTER.replace('\n', "\\n")));
        s.until("it asks and works", |s| !s.all(SEND).is_empty());
        s.run(300.0);
        hit(&mut s, ".ask-body.is-open .ask-one", 1);
        hit(&mut s, ".ask-line", 2);
        s.press(".ask-body.is-open .ask-own");
        s.types("A courier");
        s.run(100.0);
        let talk = thing(&s);
        s.press(SEND);
        s.until("it waits", |s| !s.all(".waits-line").is_empty());
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("it wrote on", |s| s.each(".answer").iter().any(|it| it.ends_with("The end.")));
        s.until("its computer has it", |s| s.window.nova.desk.said_waiting(talk)[0].now);
        let given = s.window.nova.desk.said_waiting(talk)[0].text.to_owned();

        let mut b = s.beside();
        // In a test both have one folder, and this one still wrote into it a second later: it took away what the other had kept.
        drop(s);
        b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
        b.until("it waits here too", |b| !b.all(".waits-line").is_empty());
        b.run(600.0);
        assert_eq!(b.all(".ask-card").is_empty(), !drawn, "{about}");
        b.window.nova.act(|d| d.stop(talk));
        b.until("it is over", |b| b.all(".waits-line").is_empty() && b.window.nova.desk.running().is_empty());
        b.run(600.0);
        let typed = b.window.nova.desk.unsent(talk).map(|it| it.0.to_owned()).unwrap_or_default();
        assert_eq!(typed, "", "{about}: it is in the card and not in the box as well");
        if starts_again {
            b = b.again();
            b.until("the talk is there", |b| !b.all(".answer").is_empty());
            b.run(600.0);
        }
        (0..60).for_each(|_| b.wheel(".talk-scroll", -900.0));
        b.until("the card", |b| !b.all(SEND).is_empty());
        b.run(300.0);
        assert!(lines(&b).contains(&"How do they get them?: A courier".into()), "{about}: {:?}", lines(&b));
        assert_eq!((open(&b), on(&b)), ("Which boxes?".into(), vec!["Small".into()]), "{about}");
        // With the head of the talk on top the foot of the card can lie behind the box.
        b.wheel(".talk-scroll", 120.0);
        b.run(300.0);
        assert_eq!(said(&mut b, SEND), given, "{about}");
    }
}

/// Its card stands on a page of the talk that is not here, or somebody wrote such a line by hand. It is changed as any other
/// words then: with the press it was gone, and nothing had what it said.
#[test]
fn an_answer_whose_card_is_not_here_is_changed_as_words() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say Good\nhold");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    let given = "Which one? | Rye | answered";
    s.say(given);
    s.until("it waits", |s| !s.all(".waits-line").is_empty());
    s.run(400.0);
    s.press(".waits-says");
    s.run(400.0);
    assert_eq!(s.window.nova.desk.said_waiting(thing(&s)).len(), 1, "it is not gone");
    assert_eq!(s.typed(".waits-edit textarea"), given);
}

/// Words in the box go as always, and the card stays as it is, with what was chosen so far.
#[test]
fn who_writes_in_the_box_instead_leaves_the_card_as_it_is() {
    let mut s = asks();
    hit(&mut s, ".ask-body.is-open .ask-one", 1);
    assert_eq!(on(&s), ["Small"]);
    s.window.nova.focus_box();
    s.run(48.0);
    s.say("say It was 54 euros.");
    s.until("it says that", |s| s.text().contains("It was 54 euros.") && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into()]));
    assert_eq!(said(&mut s, SEND), AGREES.replace("Small, Family | as you guessed", "Small | changed"));
}

/// Another window, another computer and one who comes back tomorrow see the same: it is in what was said.
#[test]
fn what_was_answered_is_there_on_every_window() {
    let mut s = answer("Good");
    let back = AGREES.replace("120 | as you guessed", "95 | changed");
    hears(&mut s, [wrote(EASTER), says_it("Wait."), says_it(&back), wrote("I begin.")]);
    s.run(300.0);
    assert!(s.all(SEND).is_empty() && s.all(".ask-card button").is_empty());
    assert_eq!(lines(&s)[2], "How many at most?: 95");
    assert_eq!(s.each(".row-mine .bubble"), ["Wait.", "How many at most?95The rest as guessed"]);
    // It asks the very same once more: that one is open, and the first one stays answered.
    hears(&mut s, [wrote(EASTER), says_it(&back), wrote(EASTER)]);
    s.run(300.0);
    assert_eq!((s.all(".ask-card").len(), s.all(SEND).len()), (2, 1));
    // Asked twice before anybody answered, that is one question: the first one stood there open after it was answered.
    hears(&mut s, [wrote(EASTER), says_it("Wait."), wrote(EASTER), says_it(&back)]);
    s.run(300.0);
    assert_eq!((s.all(".ask-card").len(), s.all(SEND).len()), (2, 0));
}

/// Only the person answers. The same words of another agent are what it said, and what the person took back again was never
/// an answer: the card still waits.
#[test]
fn only_what_the_person_says_and_leaves_there_is_an_answer() {
    use nova_model::{Said, Sent, ThingId, Who};
    let mut s = answer("Good");
    let mut waits = |by: Who, sent: Sent| {
        let Body::Said(said) = says_it(AGREES) else { panic!() };
        hears(&mut s, [wrote(EASTER), Body::Said(Said { by, sent, ..said })]);
        s.run(300.0);
        s.all(SEND).len()
    };
    assert_eq!(waits(Who::Agent(ThingId::new()), Sent::Taken), 1);
    assert_eq!(waits(Who::Me, Sent::TakenBack), 1);
    assert_eq!(waits(Who::Me, Sent::Taken), 0);
}

/// Scrolled away and back, narrower, and while more of the answer comes: which question is open and what was given stays, also
/// what is half written in a field, and one goes on writing there.
#[test]
fn what_was_given_and_not_sent_stays() {
    let text = "```ask\nWhat do you call it? | words\nWhat for? | words, *The shop | One line is enough\n```\n";
    let mut s = answer("Good");
    let mut it = Comes(nova_model::ItemId::new(), 60);
    let mut comes = |s: &mut Screen, text: &str, done: bool, more: usize| {
        it.to(s, text, done, more);
        s.run(400.0);
    };
    comes(&mut s, text, false, 0);
    s.press(".ask-body.is-open .ask-words");
    s.types("The Easter");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), false, 0);
    s.types(" page");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), true, 0);
    s.types("s");
    let field = ".ask-body.is-open .ask-words";
    assert_eq!(s.typed(field), "The Easter pages", "nobody has to press into it again");
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(s.typed(field), "The Easter pages", "narrower");
    comes(&mut s, &format!("{text}\nOne more thing.\n"), true, 60);
    let far = |s: &mut Screen, dy: f32| (0..60).for_each(|_| s.wheel(".talk-scroll", dy));
    far(&mut s, 900.0);
    assert!(s.all(".ask-card").is_empty(), "its row is gone");
    far(&mut s, -900.0);
    s.run(300.0);
    assert_eq!(s.typed(field), "The Easter pages", "and it is back");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!((open(&s), lines(&s)), ("What for?".into(), vec!["What do you call it?: The Easter pages".into()]));
}

/// A line of it stands as soon as it is whole, where it will stand, and what is not whole yet is not shown as something else.
#[test]
fn while_it_comes_nothing_that_stands_moves() {
    let mut s = answer("Good");
    let mut comes = Comes(nova_model::ItemId::new(), 60);
    let (mut stood, mut most) = (std::collections::BTreeMap::new(), 0);
    for end in 1..=EASTER.len() {
        if !EASTER.is_char_boundary(end) {
            continue;
        }
        comes.to(&mut s, &EASTER[..end], false, 0);
        s.run(16.0);
        assert!(s.all(".row-answer pre").is_empty(), "never as code: {:?}", &EASTER[..end]);
        let cards = s.all(".ask-card");
        assert!(s.all(".ask-title").len() <= 1 && cards.len() <= 1);
        let mut now = s.all(".ask-line, .ask-body.is-open");
        now.retain(|it| !s.window.ui.text_content(*it).is_empty());
        assert!(now.len() >= most, "none goes again: {:?}", &EASTER[..end]);
        most = now.len();
        for node in now {
            let (name, [x, y, ..]) = (s.window.ui.text_content(s.part(node, "b")), s.rect(node));
            let was = *stood.entry(name.clone()).or_insert([x, y]);
            assert_eq!([x, y], was, "{name} moved with {:?}", &EASTER[..end]);
        }
        assert_eq!(s.all(SEND).is_empty(), end < EASTER.len() - 1, "one sends what is whole: {:?}", &EASTER[..end]);
    }
    assert_eq!(most, 5);
}

/// What the agent did not write as a question stands there as its words, and what is no card at all as all of them.
#[test]
fn nothing_that_was_written_is_lost() {
    let mut s = answer("```ask\ntitle Two things\nI could not find these:\nWho pays? | You, We\n```\n");
    s.run(300.0);
    assert_eq!((open(&s), s.each(".ask-says")), ("Who pays?".into(), vec!["I could not find these:".into()]));
    says(&mut s, "```ask\ntitle Nothing\n```\n");
    s.run(300.0);
    assert!(s.all(".row-answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains("title Nothing")));
}

/// Whatever reads the answer finds the same card in it, however it was fenced and whatever stands before it.
#[test]
fn however_it_is_fenced_it_can_be_answered() {
    let inside = EASTER.trim().trim_matches('`').trim();
    for text in [
        format!("~~~{inside}\n~~~\n"),
        format!("````{inside}\n````\n"),
        format!("With ```ask``` I ask you.\n\n```{inside}\n```\n"),
        format!("````md\n```ask\nWho? | words\n```\n````\n\n```{inside}\n```\n"),
        format!("1. First this:\n\n   ```{}\n   ```\n", inside.replace('\n', "\n   ")),
    ] {
        let mut s = asked(&text);
        assert_eq!((s.all(".ask-card").len(), s.all(SEND).len()), (1, 1), "{text}");
        assert_eq!(said(&mut s, SEND), AGREES, "{text}");
        assert!(s.all(SEND).is_empty(), "{text}");
    }
}

/// Nova has no field for a password, a card or a key, whoever asks.
#[test]
fn nobody_types_a_password_into_it() {
    let mut s = asked("```ask\nPassword of the shop | words | I sign in for you\nWhich shop? | North, *South\n```\n");
    assert!(s.all(".ask-card :is(input, textarea):not(.ask-own)").is_empty());
    assert!(s.says(".ask-body.is-open").contains("Nova never asks for passwords, cards or keys here."));
    assert_eq!(
        said(&mut s, SEND),
        "Password of the shop | | Nova has no field for this\nWhich shop? | South | as you guessed"
    );
    // A list that speaks of one stays a list, with nothing to type into beside it.
    let text = "```ask\nHow do I sign in? | *With a link, With your password\nWhat do I need? | words | The password of the shop\n```\n";
    let mut s = asked(text);
    assert!(s.all(".ask-card :is(input, textarea)").is_empty());
    assert_eq!(s.each(".ask-body.is-open .ask-one b"), ["With a link", "With your password"]);
    assert_eq!(
        said(&mut s, SEND),
        "How do I sign in? | With a link | as you guessed\nWhat do I need? | | Nova has no field for this"
    );
}

/// Besides what it offers one can always say something else.
#[test]
fn something_else_is_an_answer_too() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 2);
    assert_eq!(open(&s), "How do they get them?");
    s.press(".ask-body.is-open .ask-own");
    s.types("A courier, in the evening");
    s.run(48.0);
    assert!(on(&s).is_empty(), "one of them, and it is this one");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(open(&s), "A picture for the top");
    assert_eq!(lines(&s)[3], "How do they get them?: A courier, in the evening");
    let says = said(&mut s, SEND);
    assert!(says.contains("How do they get them? | A courier, in the evening | changed"), "{says}");
}

/// A little more than one is no thousand, also where there could be more than a thousand.
#[test]
fn a_number_with_three_digits_behind_its_point_is_taken_as_it_is() {
    let mut s = asked("```ask\nFlour, in kg | 0 to 5000 by 0.125, *2.5\nWhich one? | *Rye, Wheat\n```\n");
    let field = s.one(".ask-number");
    s.window.ui.focus(field);
    s.frame();
    s.instead("1.125");
    let says = said(&mut s, SEND);
    assert!(says.contains("Flour, in kg | 1.125 | changed"), "{says}");
}

/// By hand and by key it goes in steps and not past its ends, and a number that is typed is taken as it is.
#[test]
fn a_number_is_pulled_stepped_or_typed() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 1);
    assert_eq!(open(&s), "How many at most?");
    let is = |s: &Screen| s.typed(".ask-body.is-open .ask-number").to_owned();
    assert_eq!(is(&s), "120");
    for (key, to) in [(Key::Up, "121"), (Key::Down, "120"), (Key::PageDown, "109"), (Key::PageUp, "120")] {
        s.key(key, PLAIN);
        s.run(48.0);
        assert_eq!(is(&s), to, "{key:?}");
    }
    s.instead("95");
    s.run(48.0);
    let rail = s.one(".ask-body.is-open .ask-run");
    let ([x, y, w, h], (knob, _)) = (s.rect(rail), s.middle(s.one(".ask-body.is-open .ask-knob")));
    assert!((knob - x - w * 75.0 / 110.0).abs() < 2.0, "the knob goes along: {knob} in {x} {w}");
    s.pulls((knob, y + h / 2.0), (x + w + 80.0, y + h / 2.0));
    s.run(200.0);
    assert_eq!(is(&s), "130", "it ends where it ends");
    let (x, y, pointer) = (x + w / 2.0, y + h / 2.0, stencil_ui::Pointer::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods: PLAIN });
    s.run(48.0);
    assert_eq!(is(&s), "130", "let go it stays, wherever the pointer goes then");
    s.instead("7000");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(lines(&s)[2], "How many at most?: 130", "and what is typed past it, too");
    // No number at all is an answer all the same.
    hit(&mut s, ".ask-line", 2);
    s.instead("as many as last year");
    let says = said(&mut s, SEND);
    assert!(says.contains("\nHow many at most? | as many as last year | changed\n"), "{says}");
}

/// Any day, a week at a time: the arrows beside it turn the week, and by key it goes on over its end.
#[test]
fn any_day_can_be_taken() {
    let mut s = asks();
    hit(&mut s, ".ask-line", 0);
    let days = |s: &Screen| s.each(".ask-body.is-open .ask-day");
    assert_eq!(days(&s), ["Mon15", "Tue16", "Wed17", "Thu18", "Fri19", "Sat20", "Sun21"]);
    assert_eq!(s.says(".ask-body.is-open .ask-when"), "March 2027");
    s.press("[data-does=later]");
    s.run(200.0);
    assert_eq!(days(&s)[0], "Mon22");
    assert!(s.each(".ask-day.on").is_empty(), "the one that is chosen is in the week before");
    s.press("[data-does=earlier]");
    s.run(200.0);
    assert_eq!(s.each(".ask-day.on"), ["Sat20"]);
    s.window.ui.focus(s.one(".ask-day.on"));
    s.key(Key::Right, PLAIN);
    s.key(Key::Right, PLAIN);
    s.run(200.0);
    assert_eq!((days(&s)[0].as_str(), s.each(".ask-day.on")), ("Mon22", vec!["Mon22".into()]));
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(lines(&s)[1], "Order until: Mon 29 March");
}

/// A file comes out of the system's own window: its name is the answer, and it goes along. What a browser saved with passwords
/// in it does not.
#[test]
fn a_file_is_chosen_and_goes_along() {
    let mut s = asks();
    let (hare, secret) = (s.window.nova.data.join("hare.png"), s.window.nova.data.join("saved.csv"));
    std::fs::write(&hare, "a picture").unwrap();
    std::fs::write(&secret, "name,url,username,password\nshop,https://a.example/,ada,made-up,").unwrap();
    hit(&mut s, ".ask-line", 3);
    assert_eq!(open(&s), "A picture for the top");
    let chooses = |s: &mut Screen, all: &[&std::path::Path]| {
        hit(s, "[data-does=choose-file]", 0);
        let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
        then(&mut s.window.nova, all.iter().map(|it| it.to_path_buf()).collect());
        s.run(200.0);
        s.says("[data-does=choose-file]")
    };
    assert_eq!(chooses(&mut s, &[]), "Choose a file", "closed without one nothing happens");
    assert_eq!(chooses(&mut s, &[&secret]), "Choose a file");
    s.until("Nova asks whether to keep them itself", |s| !s.all(".sheet:not(.bye) .yes-in").is_empty());
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert_eq!(chooses(&mut s, &[&hare]), "hare.png");
    assert_eq!(s.window.ui.focused(), Some(s.one(SEND)));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(d.front().thing().unwrap())));
    let says = said(&mut s, SEND);
    assert!(says.ends_with("A picture for the top | hare.png | answered"), "{says}");
    let (desk, thing) = (&s.window.nova.desk, thing(&s));
    let all = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    let files = all.filter_map(|it| if let Is::Said(it) = it.is { Some(it.files.to_vec()) } else { None }).last();
    assert_eq!(files.unwrap(), [hare.to_string_lossy()]);
}

/// With less motion everything stands where it ends with the press itself.
#[test]
fn with_less_motion_nothing_slides() {
    let mut s = asks();
    s.window.ui.reduced_motion = true;
    let at = |s: &Screen| {
        s.all(".ask-line, .ask-slot").into_iter().map(|it| s.window.ui.rect_now(it).raw().y).collect::<Vec<_>>()
    };
    let line = s.all(".ask-line")[2];
    s.press_with(line, PointerButton::Primary);
    s.pictures.invalidate();
    s.moment();
    let first = at(&s);
    s.run(400.0);
    assert_eq!(first, at(&s));
}

/// Fifty of them in one talk: the first stands with the next picture and takes under 100 ms of work, the others hold up no
/// picture, and one that stands there costs nothing.
#[test]
fn fifty_cards_stand_quickly_and_cost_nothing_while_they_stand() {
    let mut s = answer("Good");
    let begun = worked();
    says(&mut s, EASTER);
    s.frame();
    let first = worked() - begun;
    assert!(!s.all(".ask-card").is_empty() && first < 0.1, "the first took {first} s of work");
    s.run(600.0);
    // The first one draws what stands there, and what its engine says late is drawn as well. A card that draws by itself never
    // lets ten in a row be.
    let mut late = vec![];
    while let Some(it) = (0..10).map(|n| (n, s.moment())).find(|it| it.1.drawn || it.1.laid > 0) {
        late.push((it.0, it.1.laid));
        assert!(late.len() < 5, "it never stands still: {late:?}");
    }
    // Only what this thread worked: the clock on the wall counts the tests beside this one, too. And a busy computer holds up any
    // picture, but not the same one in three new windows.
    let many: String =
        (0..50).map(|n| EASTER.replace("Before I begin", &format!("Card {n}")) + "\nAnd then.\n\n").collect();
    let mut all = [f64::INFINITY; 100];
    for _ in 0..3 {
        let mut s = answer(&many);
        assert_eq!(s.all(".ask-card").len(), 50);
        let scroll = s.one(".talk-scroll");
        for (n, frame) in all.iter_mut().enumerate() {
            let begun = thread_cpu_ms();
            s.window.ui.set_scroll(scroll, 0.0, n as f32 * 40.0);
            s.frame();
            *frame = (thread_cpu_ms() - begun).min(*frame);
        }
    }
    all.sort_by(f64::total_cmp);
    let words = format!(
        "the first card {first} s; a picture of 100 while scrolling, middle and worst: {:.1} and {:.1} ms",
        all[50], all[99]
    );
    crate::tests::notes("fifty-cards", &words);
    assert!(all[99] < 50.0, "{words}");
}

/// The round arrow of an empty box is not white beside the button of a card, and a card that one went past is not either.
#[test]
fn one_button_is_white_at_a_time_with_a_card_too() {
    let mut s = asks();
    let quiet = |s: &Screen| !s.all(".send.send-below").is_empty();
    assert!(quiet(&s) && !s.all(&format!("{SEND}.main")).is_empty());
    hears(&mut s, [wrote(EASTER), says_it("Something else first."), wrote("Good.")]);
    s.run(100.0);
    assert!(!quiet(&s) && s.all(&format!("{SEND}.main")).is_empty() && !s.all(SEND).is_empty());
}

/// Words in the box are what Enter sends, so nothing beside them looks as if it were given.
#[test]
fn words_in_the_box_are_the_only_ones_that_look_as_if_they_go() {
    let choice = "```choice\nLoft\nCellar\n```\n";
    for (text, send) in [(EASTER, SEND), (choice, "[data-does=send-picks]")] {
        let mut s = Screen::new();
        s.say(&format!("say {}", text.replace('\n', "\\n")));
        s.until("it asks", |s| !s.all(".ask-card, .part-pick").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(300.0);
        if text == choice {
            hit(&mut s, ".part-pick", 0);
        }
        let ground = |s: &mut Screen| {
            let node = s.one(send);
            let [x, y, _, h] = s.rect(node);
            s.over_nothing();
            s.run(300.0);
            let scale = s.window.ui.scale;
            s.image().pixel(((x + 9.0) * scale) as u32, ((y + h / 2.0) * scale) as u32).rgb().0[0]
        };
        assert!(ground(&mut s) > 200, "it is the white one");
        s.window.nova.focus_box();
        s.run(48.0);
        s.types("And the big one?");
        assert!(ground(&mut s) < 100, "the words in the box go now, and not this");
        s.takes_all();
        s.backspace();
        assert!(ground(&mut s) > 200, "and now it is again: {:?}", s.typed(".field"));
    }
}

/// Who only shows an answer elsewhere, as in a room before it is shared, has nobody who could send it: nothing there does as
/// if it could be pressed.
#[test]
fn a_card_outside_of_its_talk_is_only_looked_at() {
    let mut s = answer("Good");
    let row = s.one(".row-answer");
    let at = s.window.ui.create(stencil_ui::Tag::Div);
    s.window.ui.append(row, at);
    crate::talk::rows::say(&mut s.window.ui, at, EASTER, None);
    s.run(300.0);
    assert_eq!((open(&s), lines(&s).len()), ("Which boxes?".into(), 4));
    assert!(s.all(".ask-foot").is_empty());
    hit(&mut s, ".ask-line", 2);
    hit(&mut s, ".ask-body.is-open .ask-one", 0);
    assert_eq!((open(&s), on(&s)), ("Which boxes?".into(), vec!["Small".into(), "Family".into()]));
}

/// Wide and at 400: nothing is cut, nothing stands over another, and what is pressed is large enough.
#[test]
fn it_fits_into_a_narrow_window() {
    for (wide, high) in [(400.0, 860.0), (860.0, 800.0), (1440.0, 900.0)] {
        let mut s = answer(EASTER);
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        for n in 0..5 {
            let card = s.rect(s.one(".ask-card"));
            let mut all =
                s.all(".ask-body.is-open :is(button, input, textarea), .ask-line, .ask-foot button, .ask-ways button");
            all.retain(|it| s.window.ui.box_size(*it).w > 0.0);
            assert!(all.len() > 5);
            let rects: Vec<_> = all.iter().map(|it| s.rect(*it)).collect();
            for (node, [x, y, w, h]) in all.iter().zip(&rects) {
                let is = s.window.ui.text_content(*node);
                assert!(*x >= card[0] && x + w <= card[0] + card[2] + 0.5, "{wide}, {n}, {is}: outside of the card");
                assert!(*h >= 27.0 && y + h <= card[1] + card[3] + 0.5, "{wide}, {n}, {is}: {h}");
            }
            for (a, one) in rects.iter().enumerate() {
                for (b, two) in rects.iter().enumerate().skip(a + 1) {
                    let apart = one[0] + one[2] <= two[0] + 0.5
                        || two[0] + two[2] <= one[0] + 0.5
                        || one[1] + one[3] <= two[1] + 0.5
                        || two[1] + two[3] <= one[1] + 0.5;
                    let says = [a, b].map(|n| s.window.ui.text_content(all[n]));
                    assert!(apart, "{wide}, {n}: {says:?} lie on each other: {one:?} {two:?}");
                }
            }
            if n < 4 {
                hit(&mut s, NEXT, 0);
            }
        }
    }
}

/// The unit of a number stands beside its digits, and at the same place while there are none.
#[test]
fn a_unit_stands_still_when_the_first_digit_comes() {
    let mut s = answer("```ask\ntitle Before I begin\nHow much? | €1,000 to €5,000\nHow far? | 1 to 90 km\n```\n");
    let unit = |s: &mut Screen| s.all(".ask-of span").iter().map(|it| s.rect(*it)[1]).collect::<Vec<_>>();
    let empty = unit(&mut s);
    s.window.ui.focus(s.one(".is-open .ask-number"));
    s.types("2500");
    s.run(200.0);
    assert_eq!(unit(&mut s), empty);
    let ([_, y, _, h], [_, top, _, high]) = (s.rect(s.all(".ask-of span")[0]), s.rect(s.all(".ask-of")[0]));
    assert!(y >= top + 6.0 && y + h <= top + high - 6.0, "{y} and {h} in {top} and {high}");
}

/// Whatever is asked, what is filled in ends at the same place in each line.
#[test]
fn what_is_filled_in_ends_at_one_edge() {
    let long = "How much may all of it cost at most, with the post and the paper around it";
    let mut s = answer(&format!(
        "```ask\ntitle Before I begin\nWho pays? | *We, You\nBy when? | a day\n{long}? | €1,000 to €5,000\nAnd {long}? | €1,000 to €5,000, *€2,500\n```\n"
    ));
    for wide in [400.0, 860.0] {
        s.window.ui.set_viewport(wide, 860.0, 1.0);
        s.run(400.0);
        let ends: Vec<_> =
            s.all(".ask-line .ask-is").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
        assert_eq!(s.each(".ask-line .ask-is"), ["Not answered", "Not answered", "€2,500"]);
        assert!(ends.iter().all(|it| (it - ends[0]).abs() < 0.6), "{wide}: {ends:?}");
        // Its words end before they fade out.
        for it in s.all(".ask-line .ask-is") {
            let (text, [x, _, w, _]) = (s.window.ui.children(it)[0], s.rect(it));
            let long = s.window.ui.text_content(text).len();
            let [from, to] = [0, long].map(|at| TextPos::new(&s.window.ui, text, at));
            let end = s.window.ui.text_rects(from, to).iter().map(|it| it.x + it.w).fold(0.0, f32::max);
            assert!(end <= x + w - 13.5, "{wide}: {end} in {x} and {w}");
        }
    }
}

/// Beside a long name what it costs stays whole, and a longer note breaks between its words.
#[test]
fn a_price_stays_whole_beside_a_long_name() {
    let list = "any of *Small boxes with six eggs and a hare made of dark chocolate (€18), Office with a card that everybody signs (€58 for each)";
    let mut s = answer(&format!("```ask\ntitle Before I begin\nWhich boxes? | {list}\nWhen? | a day\n```\n"));
    s.window.ui.set_viewport(400.0, 860.0, 1.0);
    s.run(400.0);
    let rects: Vec<_> = [".ask-one b", ".ask-note"].map(|it| s.all(it)).concat().iter().map(|it| s.rect(*it)).collect();
    assert_eq!(s.each(".ask-note"), ["€18", "€58 for each"]);
    assert!(rects[0][3] > 30.0, "the name has two lines here: {rects:?}");
    assert!(rects[2][3] < 24.0 && rects[2][2] > 18.0, "and the price one: {rects:?}");
    assert!(rects[3][2] > 40.0 && rects[3][3] < 45.0, "a longer one two at most: {rects:?}");
}

/// The first shift with Tab goes back into the box, and Escape behind the last question does, too.
#[test]
fn one_gets_out_of_it_by_key() {
    let mut s = asks();
    s.window.nova.focus_box();
    s.run(100.0);
    let in_box = |s: &Screen| s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, ".field"));
    s.key(Key::Tab, PLAIN);
    s.run(48.0);
    assert!(!in_box(&s));
    s.key(Key::Tab, BACK);
    s.run(48.0);
    s.window.ui.focus(s.one(SEND));
    s.key(Key::Escape, PLAIN);
    s.run(48.0);
    assert!(in_box(&s), "{:?}", s.window.ui.focused());
    assert_eq!(told(&s).len(), 1, "and nothing was sent");
}

/// Escape throws nothing away that was typed. Wherever one is in the card it becomes its line, and opened again it is as it was.
/// On a choice alone it counted as "Skip", and now one leaves no question open with it.
#[test]
fn escape_keeps_what_was_typed() {
    let mut s = asks();
    let leaves = |s: &mut Screen| {
        s.key(Key::Escape, PLAIN);
        s.run(200.0);
        assert!(s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, ".field")), "in the box");
        s.press(".ask-away");
        s.run(400.0);
        (open(s), lines(s))
    };
    hit(&mut s, ".ask-line", 2);
    s.press(".ask-body.is-open .ask-own");
    s.types("A courier");
    s.run(48.0);
    let was = (open(&s), lines(&s));
    assert_eq!(was.0, "How do they get them?");
    assert_eq!(leaves(&mut s), was);
    assert_eq!(s.typed(".ask-body.is-open .ask-own"), "A courier");
    // Also from the choice beside those words, and from the button under them.
    for what in [".ask-body.is-open .ask-one", SKIP, NEXT] {
        s.window.ui.focus(s.all(what)[0]);
        assert_eq!(leaves(&mut s), was, "{what}");
        assert_eq!(s.typed(".ask-body.is-open .ask-own"), "A courier", "{what}");
    }
    hit(&mut s, ".ask-line", 2);
    s.instead("95");
    s.run(48.0);
    let was = (open(&s), lines(&s));
    assert_eq!((&*was.0, s.typed(".ask-body.is-open .ask-number")), ("How many at most?", "95"));
    assert_eq!(leaves(&mut s), was);
    assert_eq!(s.typed(".ask-body.is-open .ask-number"), "95");
    s.window.ui.focus(s.all(".ask-line")[0]);
    assert_eq!(leaves(&mut s), was, "from a closed line");
    // On a choice alone too.
    hit(&mut s, ".ask-line", 0);
    assert_eq!(open(&s), "Which boxes?");
    let was = (open(&s), lines(&s));
    s.window.ui.focus(s.all(".ask-body.is-open .ask-one")[0]);
    assert_eq!(leaves(&mut s), was);
}

pub const TWO: &str = "```ask\ntitle Two things\nA greeting? | words\nHow many? | 1 to 20, *8\n```\n";

/// Skipped means that it is not sent. What was typed there was thrown away with it, and who opened that line again had to type
/// it once more.
#[test]
fn what_was_typed_is_there_for_who_opens_a_skipped_one_again() {
    let mut s = asked(TWO);
    let (words, number) = (".ask-body.is-open .ask-words", ".ask-body.is-open .ask-number");
    s.press(words);
    s.types("Happy Easter");
    hit(&mut s, SKIP, 0);
    assert_eq!((open(&s), lines(&s)), ("How many?".into(), vec!["A greeting?: Skipped".into()]));
    hit(&mut s, ".ask-line", 0);
    assert_eq!(s.typed(words), "Happy Easter");
    hit(&mut s, SKIP, 0);
    assert_eq!(
        (open(&s), lines(&s)),
        ("How many?".into(), vec!["A greeting?: Skipped".into()]),
        "as often as one likes"
    );
    // Behind the last one no other opens. It stays as it is, only quiet, until one goes into it again.
    s.press(number);
    s.instead("12");
    let quiet = |s: &Screen| !s.all(".ask-body.is-open.is-skipped").is_empty();
    assert!(!quiet(&s));
    hit(&mut s, SKIP, 0);
    assert_eq!((s.typed(number), quiet(&s)), ("12", true));
    s.press(number);
    assert_eq!((s.typed(number), quiet(&s)), ("12", false), "it counts again");
    hit(&mut s, SKIP, 0);
    let says = "Two things\nA greeting? | | left open\nHow many? | | left open";
    assert_eq!(said(&mut s, SEND), says, "and nothing of it is sent");
}

/// Nova closes, or takes an update: the words in the box are there again, and those in a card were gone.
#[test]
fn what_was_typed_in_it_is_there_when_nova_starts_again() {
    let mut s = asked(TWO);
    let words = ".ask-body.is-open .ask-words";
    s.press(".ask-line");
    s.press(".ask-body.is-open .ask-number");
    s.instead("12");
    hit(&mut s, SKIP, 0);
    hit(&mut s, ".ask-line", 0);
    s.press(words);
    s.types("Happy Easter");
    let again = |s: Screen| {
        let mut s = s.again();
        s.until("the talk is there", |s| !s.all(".ask-card").is_empty());
        s.run(300.0);
        s
    };
    let mut s = again(s);
    assert_eq!(s.typed(words), "Happy Easter");
    assert_eq!(lines(&s), ["How many?: Skipped"]);
    hit(&mut s, ".ask-line", 0);
    assert_eq!(s.typed(".ask-body.is-open .ask-number"), "12", "also what was skipped");
    assert_eq!(said(&mut s, SEND), "Two things\nA greeting? | Happy Easter | answered\nHow many? | 12 | changed");
    s.until("its agent has read it", |s| s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let (thing, mut s) = (thing(&s), again(s));
    assert_eq!(s.all(".ask-card.is-over").len(), 1);
    // What is kept is written within a second, and a window that is only let go of does not wait for that.
    let slip = s.folder().join(format!("window/slip-{thing}"));
    let kept = || std::fs::read_to_string(&slip).unwrap_or_default();
    s.until("answered, nothing of it stays beside the talk", |_| !kept().contains("Happy Easter"));
}

/// Two quick clicks are one answer. The question that opened with the first one came under the pointer, and the second one
/// answered that as well.
#[test]
fn a_double_click_answers_one_question() {
    let text = "```ask\nFirst? | Red, Green, *Blue\nSecond? | Red, Green, *Blue\nThird? | Red, Green, *Blue\nFourth? | Red, Green, *Blue\nMany? | any of Red, *Green\n```\n";
    let mut s = asked(text);
    // Pressed so quickly the second one is at the same place, wherever what it presses has gone meanwhile.
    let twice = |s: &mut Screen, what: &str, nth: usize| {
        let ((x, y), button) = (s.middle(s.all(what)[nth]), PointerButton::Primary);
        let (pointer, mods) = (stencil_ui::Pointer::default(), PLAIN);
        for clicks in 1..=2 {
            // In the middle of the button that is there now, so that it is sure to be one of the same kind.
            let (x, y) = if clicks == 1 { (x, y) } else { s.middle(s.all(what)[nth]) };
            s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
            s.frame();
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
            s.run(120.0);
        }
        s.run(400.0);
    };
    twice(&mut s, ".ask-body.is-open .ask-one", 1);
    assert_eq!((open(&s), on(&s)), ("Second?".into(), vec!["Blue".into()]));
    twice(&mut s, NEXT, 0);
    assert_eq!(open(&s), "Third?");
    twice(&mut s, SKIP, 0);
    assert_eq!(open(&s), "Fourth?");
    assert_eq!(lines(&s)[..3], ["First?: Green", "Second?: Blue", "Third?: Skipped"]);
    // Two that are not quick are two.
    hit(&mut s, ".ask-body.is-open .ask-one", 0);
    assert_eq!(open(&s), "Many?");
    // Where nothing opens each of them counts.
    twice(&mut s, ".ask-body.is-open .ask-one", 0);
    assert_eq!(on(&s), ["Green"]);

    // The rail of a number takes one with the press itself.
    let mut s =
        asked("```ask\nWhich? | *Blue, Green, Yellow, Red, White, Black, Orange\nHow many? | 1 to 9, *3\n```\n");
    s.window.ui.set_viewport(400.0, 860.0, 1.0);
    s.run(400.0);
    hit(&mut s, ".ask-line", 0);
    let [left, top, wide, high] = s.rect(s.one(".ask-body.is-open .ask-pull"));
    hit(&mut s, ".ask-line", 0);
    let there = |s: &mut Screen| {
        let all: Vec<_> = s.all(".ask-body.is-open .ask-one").into_iter().map(|it| s.middle(it)).collect();
        all.into_iter().find(|(x, y)| *x > left && *x < left + wide && *y > top && *y < top + high)
    };
    let (x, y) = there(&mut s).expect("a choice lies where the rail will be");
    let (pointer, mods, button) = (stencil_ui::Pointer::default(), PLAIN, PointerButton::Primary);
    for clicks in 1..=2 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.frame();
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(120.0);
    }
    assert_eq!((open(&s), s.typed(".ask-body.is-open .ask-number")), ("How many?".into(), "3"));
}

/// Held, a key comes thirty times a second. It is for the question that was open when it went down: Enter went through all of
/// them and sent the card, with what nobody had read. Held, Escape puts it aside once and is for nobody in the box behind it.
#[test]
fn a_key_that_is_held_is_for_one_question() {
    let text = "```ask\nFirst? | Red, *Blue\nSecond? | Red, *Blue\nThird? | Red, *Blue\nFourth? | Red, *Blue\n```\n";
    let mut s = asked(text);
    let first = s.all(".ask-body.is-open .ask-one")[1];
    s.window.ui.focus(first);
    let holds = |s: &mut Screen, key: Key| {
        (0..12).for_each(|n| s.holds(key, PLAIN, n > 0));
        s.lets_go(key, PLAIN);
        s.run(400.0);
    };
    holds(&mut s, Key::Enter);
    assert_eq!((open(&s), &*lines(&s)[0]), ("Second?".into(), "First?: Blue"));
    holds(&mut s, Key::Escape);
    assert!(s.all(SEND).is_empty() && told(&s).len() == 1);
    s.press(".ask-away");
    s.run(400.0);
    assert_eq!((open(&s), &*lines(&s)[0]), ("Second?".into(), "First?: Blue"));
    s.press(SKIP);
    s.run(400.0);
    assert_eq!((open(&s), &*lines(&s)[1]), ("Third?".into(), "Second?: Skipped"));
    // Behind the last one stands "Send", and that is a press of its own.
    s.key(Key::Enter, PLAIN);
    s.lets_go(Key::Enter, PLAIN);
    holds(&mut s, Key::Enter);
    assert_eq!(s.window.ui.focused(), Some(s.one(SEND)), "it was not sent");
    s.key(Key::Enter, PLAIN);
    s.until("now it is", |s| s.all(SEND).is_empty());
}

/// What a screen reader hears: which question, what is filled in, and how it stands.
#[test]
fn it_can_be_heard() {
    let s = asks();
    let name = |node: NodeId, what: &str| s.window.ui.attr(node, what).and_then(|it| Some(it.text()?.into_owned()));
    let lines: Vec<_> = s.all(".ask-line").into_iter().filter_map(|it| name(it, "aria-label")).collect();
    assert_eq!(lines[0], "Order until: Sat 20 March");
    assert_eq!(lines[3], "A picture for the top: Not answered");
    let group = s.one(".ask-body.is-open [role=group]");
    assert_eq!(name(group, "aria-label").as_deref(), Some("Which boxes?, Nine of ten orders were for these two"));
    let ticks: Vec<_> =
        s.all(".ask-body.is-open .ask-one").into_iter().filter_map(|it| name(it, "aria-checked")).collect();
    assert_eq!(ticks, ["true", "true", "false"]);
    assert_eq!(name(s.one(".ask-card"), "aria-label").as_deref(), Some("Before I begin"));
}

/// `NOVA_PICTURES=<folder>`: each question open, sent, put away, wide and at 400, in Ultra black and in Night.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_card() {
    let wants = "Make a page where people can order our Easter boxes.";
    let asks = format!(
        "I looked at last year's orders and at the price sheet. Five things only you can say, so I filled in what I would take.\n\n{EASTER}"
    );
    for (frame, look) in [("black", "ultra-black"), ("night", "night")] {
        for (size, wide, high) in [("wide", 860.0, 760.0), ("400", 400.0, 760.0)] {
            let mut s = answer("Good");
            s.window.nova.act(|d| d.set("frame", frame));
            s.window.ui.set_viewport(wide, high, 2.0);
            let takes = |s: &mut Screen, name: &str| {
                s.over_nothing();
                s.shots(&format!("card-{look}-{size}-{name}"), &[(wide, high)], 500.0);
            };
            hears(&mut s, [says_it(wants), wrote(&asks)]);
            takes(&mut s, "1");
            for (n, what) in [(2, NEXT), (3, ".ask-body.is-open .ask-day"), (4, NEXT), (5, SKIP)] {
                hit(&mut s, what, 0);
                takes(&mut s, &n.to_string());
            }
            for (name, back) in
                [("sent", AGREES.replace("2027-03-20 | as you guessed", "2027-03-18 | changed")), ("away", AWAY.into())]
            {
                hears(&mut s, [says_it(wants), wrote(&asks), says_it(&back), wrote("I begin with the page.")]);
                takes(&mut s, name);
            }
        }
    }
}

/// The window at work, picture by picture. Beside them stands where the hand was and which key went down, for whoever makes a
/// film of them.
pub struct Film {
    pub s: Screen,
    pub folder: std::path::PathBuf,
    pub hand: (f32, f32),
    pub down: bool,
    pub key: &'static str,
    pub out: String,
}

impl Film {
    /// 60 in a second, so many of them.
    pub fn runs(&mut self, pictures: usize) {
        for _ in 0..pictures {
            let (n, (x, y)) = (self.out.lines().count(), self.hand);
            self.s.pictures.invalidate();
            self.s.frame_at(self.s.now + 1000.0 / 60.0);
            self.s.picture(&self.folder.join(format!("{n:04}.png")));
            self.out += &format!("{n}\t{x:.1}\t{y:.1}\t{}\t{}\n", u8::from(self.down), self.key);
        }
    }

    pub fn moves(&mut self, to: (f32, f32), pictures: usize) {
        let from = self.hand;
        for n in 1..=pictures {
            let far = n as f32 / pictures as f32;
            let far = far * far * (3.0 - 2.0 * far);
            self.hand = (from.0 + (to.0 - from.0) * far, from.1 + (to.1 - from.1) * far);
            let ((x, y), pointer) = (self.hand, stencil_ui::Pointer::default());
            self.s.does(stencil_ui::InputEvent::PointerMove { x, y, pointer, mods: PLAIN });
            self.runs(1);
        }
    }

    pub fn hold(&mut self, down: bool) {
        let ((x, y), button, pointer, mods) =
            (self.hand, PointerButton::Primary, stencil_ui::Pointer::default(), PLAIN);
        self.down = down;
        self.s.does(if down {
            stencil_ui::InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods }
        } else {
            stencil_ui::InputEvent::PointerUp { x, y, button, pointer, mods }
        });
    }

    /// The hand goes there and presses, and then one looks at it for a while.
    pub fn presses(&mut self, what: &str, nth: usize, rests: usize) {
        let node = self.s.all(what)[nth];
        let to = self.s.middle(node);
        self.moves(to, 26);
        self.hold(true);
        self.runs(4);
        self.hold(false);
        self.runs(rests);
    }

    pub fn keys(&mut self, key: Key, name: &'static str, rests: usize) {
        self.key = name;
        self.s.key(key, PLAIN);
        self.runs(16);
        self.key = "";
        self.runs(rests);
    }
}

/// The pretend agent writes this as a real one does, a few letters at a time.
pub fn written(says: &str) -> String {
    // A step loses the spaces at its ends, so it is not parted there.
    let mut bits = vec![String::new()];
    for letter in says.chars() {
        let last = bits.last_mut().unwrap();
        if last.chars().count() > 7 && !last.ends_with(' ') && letter != ' ' {
            bits.push(letter.into());
        } else {
            last.push(letter);
        }
    }
    let step = |(n, it): (usize, &String)| {
        format!("{} {}\nsleep 90", if n == 0 { "say" } else { "more" }, it.replace('\n', "\\n"))
    };
    bits.iter().enumerate().map(step).collect::<Vec<_>>().join("\n")
}

/// `NOVA_PICTURES=<folder>`: one asks for something, the answer comes with a card in it, that is answered by hand and by key,
/// and sent. Then the same put away. All of it with the real engine.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_card() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let wants = "Make a page where people can order our Easter boxes.";
    let says = format!(
        "I looked at last year's orders and at the price sheet. Five things only you can say, so I filled in what I would take.\n\n{EASTER}"
    );
    let back = "Before I begin\nWhich boxes? | Small, Family, Office | changed\nOrder until | 2027-03-18 | changed\nHow many at most? | 95 | changed\nHow do they get them? | By post | changed\nA picture for the top | | left open";
    let plays = serde_json::json!({
        wants: written(&says),
        back: "sleep 900\nsay Good, I begin with the page. The first one is there in ten minutes.",
        AWAY: "sleep 900\nsay I go on with Small and Family until 20 March, 120 at most.",
    });
    for (size, wide, high) in [("wide", 860.0, 720.0), ("400", 400.0, 760.0)] {
        for (name, sends) in [("card", true), ("not-now", false)] {
            let mut s = Screen::with(|it| std::fs::write(it.join("plays.json"), plays.to_string()).unwrap());
            s.window.nova.act(|d| d.set("frame", "black"));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.say(wants);
            s.until("it answers", |s| !s.all(".answer").is_empty());
            let folder = folder.join(format!("film-{name}-{size}"));
            std::fs::create_dir_all(&folder).unwrap();
            let mut it = Film { s, folder, hand: (wide * 0.72, high * 0.9), down: false, key: "", out: String::new() };
            while it.s.all(SEND).is_empty() {
                it.runs(1);
                assert!(it.out.lines().count() < 900, "it comes to its end: {}", it.s.text());
            }
            it.runs(40);
            if sends {
                it.presses(".ask-body.is-open .ask-one", 2, 20);
                it.presses(NEXT, 0, 26);
                it.presses(".ask-body.is-open .ask-day", 3, 26);
                let knob = it.s.one(".ask-body.is-open .ask-knob");
                let (x, y) = it.s.middle(knob);
                it.moves((x, y), 24);
                it.hold(true);
                let run = it.s.one(".ask-body.is-open .ask-run");
                let far = it.s.rect(run)[2] * 25.0 / 110.0;
                it.moves((x - far, y + 3.0), 34);
                it.hold(false);
                it.runs(14);
                it.keys(Key::Enter, "Enter", 14);
                it.keys(Key::Char('2'), "2", 8);
                it.keys(Key::Enter, "Enter", 14);
                it.presses(SKIP, 0, 14);
                it.presses(".ask-line", 0, 30);
                it.presses(SEND, 0, 0);
                assert_eq!(told(&it.s).last().map(String::as_str), Some(back));
            } else {
                it.presses(MINIMIZE, 0, 90);
                it.presses(".ask-away", 0, 0);
            }
            it.runs(100);
            std::fs::write(it.folder.join("hand.tsv"), &it.out).unwrap();
        }
    }
}

/// `NOVA_PICTURES=<folder>`: long words, many things to choose from, a day and a number without a guess, what Nova never asks,
/// and words in the box, in each look and wide, narrow and very wide.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_card_that_is_long() {
    let long = "```ask\ntitle What I have to know before the large order goes out to all of those who asked for one last year\nWhich of the many things that we talked about on Tuesday should be in it, and which of them can wait for the summer? | any of *Small boxes with six eggs and a hare made of dark chocolate (€18), Family (€32), Office with a card that everybody signs (€58), The one with flowers, Something for the neighbours, None | Nine of ten orders were for these two, and the third one took longer to pack than all of the others together\nHow much may it cost at most? | 1,000 to 250,000 € by 500\nBy when? | a day\nWhat is it called? | words, *The Easter shop | It stands at the top of the page and in the address\nWho pays? | Each of them, *The shop\nHow do we get in? | password\nThe rest I found out by myself.\n```\n";
    for look in ["black", "ultra", "night", "dusk"] {
        for (wide, high) in [(860.0, 760.0), (400.0, 900.0), (1440.0, 800.0)] {
            let mut s = asked(long);
            s.window.nova.act(|d| d.set("frame", look));
            for n in 1..=6 {
                s.over_nothing();
                s.shots(&format!("long-{look}-{n}"), &[(wide, high)], 400.0);
                if n < 6 {
                    let next = s.window.ui.query_all_in(s.one(".ask-list"), ".ask-line").unwrap()[n - 1];
                    s.press_with(next, PointerButton::Primary);
                }
            }
            s.window.nova.focus_box();
            s.types("And what about the big one?");
            s.shots(&format!("long-{look}-words"), &[(wide, high)], 400.0);
        }
    }
}

/// Twelve questions, so that numbers of one and of two digits stand under each other.
const TWELVE: &str = "```ask\ntitle Before the summer trip\nWhere to? | The sea, *The mountains, A city\nHow many of us? | 2 to 12, *7\nBy train or by car? | *Train, Car\nHow many nights? | 2 to 14, *6\nOne house or rooms? | *One house, Rooms\nA dog comes along? | Yes, *No\nWho cooks? | *We take turns, We eat out | Last year this took the longest\nWhat may it cost for each? | 100 to 900 €, *450\nA day off between? | *Yes, No\nWho drives at night? | Nobody, *Two of us\nWhat has to be there? | any of *A garden, *A washing machine, A pool, A piano\nWhat do we call it? | words, *Seven in the mountains\n```\n";

/// What was said to them: two were changed and one was left open.
const TWELVE_SAID: &str = "Before the summer trip\nWhere to? | The sea | changed\nHow many of us? | 7 | as you guessed\nBy train or by car? | Train | as you guessed\nHow many nights? | 6 | as you guessed\nOne house or rooms? | One house | as you guessed\nA dog comes along? | No | as you guessed\nWho cooks? | We take turns | as you guessed\nWhat may it cost for each? | 450 € | as you guessed\nA day off between? | Yes | as you guessed\nWho drives at night? | | left open\nWhat has to be there? | A garden, A pool | changed\nWhat do we call it? | Seven in the mountains | as you guessed";

/// A number of two digits had the line of its cell at both its sides. None has one around it now, so all of them stand alike:
/// as high, in the middle of one column, and with the same air before the words.
#[test]
fn a_number_of_two_digits_stands_as_one_of_one_does() {
    for (wide, high) in [(860.0, 940.0), (400.0, 940.0)] {
        let mut s = answer("Good");
        s.window.ui.set_viewport(wide, high, 1.0);
        hears(&mut s, [says_it("Plan our trip."), wrote(TWELVE)]);
        s.run(400.0);
        let mut seen = vec![];
        for line in s.all(".ask-line") {
            let (sign, number, words) = (s.part(line, ".ask-sign"), s.part(line, ".ask-sign span"), s.part(line, "b"));
            let nothing_else = s.window.ui.query_all_in(sign, "path").unwrap().is_empty();
            let says = s.window.ui.text_content(number);
            assert!(nothing_else, "{says} at {wide}: a line is around it");
            let [sign, number, words] = [sign, number, words].map(|it| s.rect(it));
            assert!(
                number[0] >= sign[0] && number[0] + number[2] <= sign[0] + sign[2],
                "{says} at {wide}: {number:?} in {sign:?}"
            );
            assert!(
                (number[0] + number[2] / 2.0 - sign[0] - sign[2] / 2.0).abs() < 0.6,
                "{says} at {wide} is in the middle"
            );
            assert!(words[0] - number[0] - number[2] >= 8.0, "{says} at {wide}: {number:?} beside {words:?}");
            seen.push((says, number[3], sign[0], words[0]));
        }
        assert_eq!(
            seen.iter().map(|it| it.0.as_str()).collect::<Vec<_>>(),
            ["2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"]
        );
        assert!(seen.iter().all(|it| (it.1, it.2, it.3) == (seen[0].1, seen[0].2, seen[0].3)), "{wide}: {seen:?}");
    }
}

/// Answered, the head alone says that it is. Its lines have a quiet tick, and what was left open has none and no number either.
#[test]
fn an_answered_card_has_one_blue_sign() {
    let mut s = answer("Good");
    hears(&mut s, [says_it("Plan our trip."), wrote(TWELVE), says_it(TWELVE_SAID), wrote("I look for houses.")]);
    s.run(400.0);
    assert_eq!(s.all(".is-over .ask-head .ask-mark .ico").len(), 1);
    assert_eq!(s.all(".is-over .ask-line").len(), 12);
    assert!(s.all(".is-over .ask-sign path[d^='M7.232']").is_empty(), "a full cell at each line");
    let ticks: Vec<_> = s
        .all(".is-over .ask-line")
        .into_iter()
        .map(|it| s.window.ui.query_all_in(it, ".ask-sign .ico").unwrap().len())
        .collect();
    assert_eq!(ticks, [1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1]);
    assert!(
        s.each(".is-over .ask-sign").iter().all(String::is_empty),
        "no number is left: {:?}",
        s.each(".is-over .ask-sign")
    );
    assert_eq!(lines(&s)[9], "Who drives at night?: Skipped");
}

/// `NOVA_PICTURES=<folder>`: twelve questions, as they come, with the tenth open, the last one open, and answered.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_card_with_twelve_questions() {
    for look in ["black", "night", "dusk"] {
        for (wide, high) in [(860.0, 940.0), (400.0, 940.0)] {
            let mut s = answer("Good");
            s.window.nova.act(|d| d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            let takes = |s: &mut Screen, name: &str| {
                s.over_nothing();
                s.shots(&format!("twelve-{look}-{name}"), &[(wide, high)], 500.0);
            };
            hears(&mut s, [says_it("Plan our trip."), wrote(TWELVE)]);
            takes(&mut s, "1");
            for _ in 0..9 {
                hit(&mut s, NEXT, 0);
            }
            takes(&mut s, "2-tenth");
            hit(&mut s, SKIP, 0);
            hit(&mut s, NEXT, 0);
            takes(&mut s, "3-last");
            hears(
                &mut s,
                [says_it("Plan our trip."), wrote(TWELVE), says_it(TWELVE_SAID), wrote("I look for houses.")],
            );
            takes(&mut s, "4-sent");
        }
    }
}

/// One question with twelve answers, of which the first is guessed.
const TOWNS: &str = "```ask\ntitle Before I book\nWhich town first? | *Aachen, Berlin, Bremen, Cologne, Dresden, Essen, Freiburg, Goslar, Hamburg, Jena, Kassel, Leipzig\nHow do we go? | *Train, Car\n```";

/// "The double digits, it just gets difficult to actually write and use." The others are reached by letter and by arrow.
#[test]
fn of_more_than_nine_answers_the_others_are_chosen_by_letter_or_arrow() {
    let mut s = asked(TOWNS);
    assert_eq!(s.each(".ask-body.is-open .ask-one .digits"), ["2", "3", "4", "5", "6", "7", "8", "9"]);
    s.window.nova.focus_box();
    s.run(100.0);
    s.key(Key::Tab, PLAIN);
    let mut comes = |key: Key, to: &str| {
        s.key(key, PLAIN);
        s.run(48.0);
        assert_eq!(on(&s), [to], "after {key:?}");
    };
    comes(Key::Char('9'), "Hamburg");
    comes(Key::Down, "Jena");
    comes(Key::Char('l'), "Leipzig");
    comes(Key::Char('b'), "Berlin");
    comes(Key::Char('r'), "Bremen");
    comes(Key::Char('b'), "Berlin");
    comes(Key::Char('b'), "Bremen");
    comes(Key::Char('1'), "Aachen");
    comes(Key::Char('2'), "Berlin");
    comes(Key::Char('k'), "Kassel");
    s.key(Key::Enter, PLAIN);
    s.run(300.0);
    assert_eq!(open(&s), "How do we go?");
    assert!(lines(&s).contains(&"Which town first?: Kassel".to_owned()), "{:?}", lines(&s));
}

/// `NOVA_PICTURES=<folder>`: a question with twelve answers.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_question_with_twelve_answers() {
    for (look, wide) in [("night", 1440.0), ("dusk", 480.0)] {
        let mut s = asked(TOWNS);
        s.window.nova.act(|d| d.set("frame", look));
        s.over_nothing();
        s.shots(&format!("towns-{look}"), &[(wide, 900.0)], 600.0);
    }
}
