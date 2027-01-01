use nova_model::{Body, Said, Sent, Who};
use nova_windows::{Holder, News};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer};

use super::*;
use crate::talk::tests::hears;
use crate::tests::Screen;
use crate::windows::tests::{did, is_ended, lies_open, news, window};
use crate::{alerts, control};

/// The small window as the system makes it: as high as it wants to be.
fn stands_large(post: Post) {
    both(|b| b.larges = vec![Large { no: 1, post, holds: vec![], gone: false, window: None, stands: None }]);
}

fn small(s: &Screen) -> Screen {
    let mut small = s.small();
    small.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    small.window.nova.focus_box();
    grown(&mut small);
    small
}

fn grown(s: &mut Screen) -> f32 {
    for _ in 0..3 {
        s.run(100.0);
        let high = s.window.nova.see::<Mine>().high;
        s.window.ui.set_viewport(WIDE, high, 2.0);
    }
    s.window.nova.see::<Mine>().high
}

fn kept(s: &Screen) -> Set {
    serde_json::from_slice(&std::fs::read(s.folder().join(FILE)).unwrap()).unwrap()
}

fn waits(s: &Screen) -> usize {
    s.window.nova.see::<Mine>().does.len()
}

#[test]
fn what_is_said_over_another_program_stands_in_novas_one_talk() {
    let mut large = Screen::new();
    let mut s = small(&large);
    // It types at once, and only the box is there.
    s.types("say Tuesday.");
    let box_alone = grown(&mut s);
    assert!(s.says(".talk-scroll").is_empty() || s.rect(s.one(".talk-scroll"))[3] == 0.0);
    let [_, y, w, h] = {
        let it = s.one(".box");
        s.rect(it)
    };
    if cfg!(target_os = "macos") {
        assert!(crate::glass_tests::glass(&s, s.one(".box")).1);
    }
    assert!(y >= BAR && y + h <= box_alone && w > 400.0, "{y} {w} {h} in {box_alone}");
    s.key(Key::Enter, Modifiers::default());
    s.until("its answer", |s| s.says(".answer").contains("Tuesday."));
    let with_answer = grown(&mut s);
    assert!(with_answer >= box_alone + STEP && with_answer < HIGH, "{box_alone}, then {with_answer}");
    // What is told of an answer stands under its last words, and not on them.
    s.until("what is told of it", |s| !s.all(".row-newest .told").is_empty());
    let [bubble, told] = [".row-newest .bubble", ".row-newest .told"].map(|it| s.rect(*s.all(it).last().unwrap()));
    assert!(told[1] >= bubble[1] + bubble[3] - 4.0, "{told:?} on {bubble:?}");
    // The other window of the same person has it, and so has every other computer.
    crate::reach::come(&mut large.window.nova);
    large.until("the same words", |s| s.says(".from-nova .answer").contains("Tuesday."));
    // Escape only puts it away: what was half written is there again.
    s.types("and then");
    s.key(Key::Escape, Modifiers::default());
    s.frame();
    assert_eq!(waits(&s), 1);
    let nova = s.window.nova.desk.nova().unwrap();
    assert_eq!(s.window.nova.desk.paper(nova).text, "and then");
}

/// Nothing stands beside its one talk, so nothing there offers a session that nobody would see.
#[test]
fn the_small_window_offers_no_session_beside() {
    let large = Screen::new();
    let mut s = small(&large);
    s.press(".with-plus");
    s.run(300.0);
    let all = s.each(".pop:not(.closing) .mi");
    assert!(!all.is_empty() && !all.iter().any(|it| it.contains(crate::panes::BESIDE_IT)), "{all:?}");
}

#[test]
fn what_else_is_opened_from_it_opens_in_the_large_window() {
    let large = Screen::new();
    let mut s = small(&large);
    let mine = s.window.nova.desk.front();
    assert_eq!(mine.thing(), s.window.nova.desk.nova());
    assert_eq!(waits(&s), 0);
    s.window.nova.act(|d| d.run(nova_desk::Command::Settings));
    s.run(100.0);
    assert_eq!((waits(&s), s.window.nova.desk.over(), s.window.nova.desk.front()), (1, Lies::Nothing, mine));
    s.window.nova.act(|d| d.go(View::Changes(mine.thing().unwrap())));
    s.run(100.0);
    assert_eq!((waits(&s), s.window.nova.desk.front()), (2, mine));
}

/// Out of sight it draws nothing, so its first picture is the one with which it comes over another program. What it finds in
/// front then nobody pressed, and the large window would take the person out of the program, and off the desk, they are at.
#[test]
fn what_it_finds_in_front_when_it_comes_opens_no_large_window() {
    let mut large = Screen::new();
    large.say("say Something else.");
    large.until("a session", |s| s.says(".answer").contains("Something else."));
    let session = View::Thing(large.window.nova.here().unwrap());
    let mut s = small(&large);
    // It went there and was closed before its next picture.
    s.window.nova.act(|d| d.go(session));
    s.window.nova.turn();
    drop(s);
    let s = small(&large);
    let mine = s.window.nova.desk.nova().map(View::Thing);
    assert_ne!(mine, Some(session));
    assert_eq!((waits(&s), Some(s.window.nova.desk.front())), (0, mine));
}

/// How strong this word is over a program that is as light as this, 0 black and 1 white, when nothing but that is behind the
/// glass. The kit draws straight colors one over the other.
#[cfg(target_os = "macos")]
fn strong(s: &Screen, word: NodeId, below: [f32; 3]) -> f32 {
    use stencil_ui::css::Property;
    let ui = &s.window.ui;
    let mut up: Vec<NodeId> =
        std::iter::successors(Some(word), |it| ui.parent(*it)).filter(|it| !ui.node(*it).is_text()).collect();
    let over = |ground: [f32; 3], color: [f32; 4], part: f32| {
        std::array::from_fn(|i| ground[i] + (color[i] - ground[i]) * color[3] * part)
    };
    // What only the pointer brings is measured as it is then.
    let shows = up
        .iter()
        .filter_map(|it| ui.node(*it).style().computed.number(Property::Opacity))
        .filter(|it| *it > 0.0)
        .product::<f32>();
    let ink = ui.node(up[0]).style().computed.color(Property::Color).0;
    up.reverse();
    let ground = up
        .iter()
        .fold(below, |ground, it| over(ground, ui.node(*it).style().computed.color(Property::BackgroundColor).0, 1.0));
    let light = |color: [f32; 3]| {
        let [r, g, b] = color.map(|it| if it <= 0.04045 { it / 12.92 } else { ((it + 0.055) / 1.055).powf(2.4) });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(ground), light(over(ground, ink, shows)));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(target_os = "macos")]
#[test]
fn each_word_is_read_over_a_white_program_a_black_one_and_every_strong_colour() {
    let mut s = small(&Screen::new());
    lies_open(&mut s, vec![window(1, "Opening hours", None)]);
    focus(&mut s.window.nova, true);
    s.types("read hours.csv\nsay At **nine**, says `hours.csv`.");
    s.key(Key::Enter, Modifiers::default());
    s.until("its answer", |s| s.says(".answer").contains("nine"));
    s.types("And on Sunday?");
    grown(&mut s);
    s.run(1_000.0);
    let own = |s: &Screen, it: NodeId| {
        s.window
            .ui
            .children(it)
            .iter()
            .any(|it| s.window.ui.node(*it).is_text() && !s.window.ui.text_content(*it).trim().is_empty())
    };
    let mut words = s.all(".window.over *");
    words.retain(|it| own(&s, *it) && s.rect(*it)[2] > 0.0);
    let all: Vec<_> = words
        .iter()
        .flat_map(|it| {
            // The corners of all colours: whatever a photo has lies between them.
            let corner = |n: u8| [n & 1, n >> 1 & 1, n >> 2 & 1].map(f32::from);
            (0..8)
                .map(corner)
                .map(|below| (strong(&s, *it, below), below, s.window.ui.text_content(*it)))
                .collect::<Vec<_>>()
        })
        .collect();
    all.iter().for_each(|it| println!("{:.1} over {:?}: {}", it.0, it.1, it.2));
    let weak: Vec<_> = all.iter().filter(|it| it.0 < 4.5).collect();
    assert!(all.len() > 48 && weak.is_empty(), "{weak:?}");
}

const ONE: Rect = Rect::new(0.0, 25.0, 1440.0, 875.0);
/// At the left of the first one.
const TWO: Rect = Rect::new(-1920.0, 0.0, 1920.0, 1080.0);

#[test]
fn it_grows_upwards_from_where_it_was_left_and_is_never_lost() {
    let at = |at, high, screens: &[Rect]| stands(at, high, 1.0, screens, Vec2::new(-10.0, 500.0)).unwrap();
    // The first time low in the middle of the screen where the pointer is.
    assert_eq!(at(None, 150.0, &[ONE, TWO]), Rect::new(-1180.0, 800.0, 440.0, 150.0));
    // Higher: its lower edge stays.
    let left = Some((700.0, 860.0));
    assert_eq!(at(left, 150.0, &[ONE, TWO]), Rect::new(480.0, 710.0, 440.0, 150.0));
    assert_eq!(at(left, 480.0, &[ONE, TWO]), Rect::new(480.0, 380.0, 440.0, 480.0));
    // Pulled half out at the side, or up so far that the words have no room: all of it stays in sight.
    assert_eq!(at(Some((1430.0, 860.0)), 150.0, &[ONE]).x, 1000.0);
    assert_eq!(at(Some((700.0, 200.0)), 480.0, &[ONE]).y, 25.0);
    // That screen is gone.
    assert_eq!(at(Some((-900.0, 700.0)), 150.0, &[ONE]), Rect::new(500.0, 645.0, 440.0, 150.0));
    assert!(stands(None, 150.0, 1.0, &[], Vec2::default()).is_none());
}

#[test]
fn the_program_ends_with_its_last_window_and_not_with_the_large_one_while_the_small_one_stays() {
    let large = || stands_large(Screen::new().window.nova.post());
    // Closed for good, for a newer Nova: the small one has nothing more to do.
    large();
    assert!(last(false, 1));
    assert!(!last(true, 1), "it was done already");
    // Closed by the person.
    both(|b| b.ends = false);
    large();
    both(|b| b.larges.clear());
    assert!(!last(false, 1) && alone());
    assert!(last(true, 1), "now it is the last");
}

/// How often a window was pictured since this was asked last.
fn pictured(s: &mut Screen) -> usize {
    did(s).iter().filter(|it| **it == "picture").count()
}

/// What the last message took along, by the names of its files.
fn went_along(s: &Screen) -> Vec<String> {
    let nova = s.window.nova.desk.nova().unwrap();
    let rows = (0..s.window.nova.desk.rows(nova)).rev().filter_map(|i| s.window.nova.desk.row(nova, i));
    let said = rows.filter_map(|row| if let nova_desk::Is::Said(it) = row.is { Some(it.files.to_vec()) } else { None });
    said.take(1)
        .flatten()
        .map(|it| std::path::Path::new(&it).file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn the_window_in_front_is_named_and_pictured_only_when_the_message_is_sent() {
    let mut s = small(&Screen::new());
    let comes = |s: &mut Screen, id: usize, name: &str| {
        lies_open(s, vec![window(id, name, None), window(9, "Behind it", None)]);
        focus(&mut s.window.nova, false);
        focus(&mut s.window.nova, true);
        s.run(32.0);
    };
    let enter = |s: &mut Screen, words: &str, said: usize| {
        s.types(words);
        s.run(100.0);
        assert_eq!(pictured(s), 0, "nothing before it is sent");
        s.key(Key::Enter, Modifiers::default());
        s.until("it is said", |s| s.all(".row-mine").len() == said);
    };
    comes(&mut s, 1, "Order: 12/7");
    assert_eq!(s.says("#over-sees"), "Order: 12/7");
    enter(&mut s, "say One.", 1);
    assert_eq!(pictured(&mut s), 1);
    let along = went_along(&s);
    assert!(along.len() == 1 && along[0].starts_with("Shop, Order 127 ") && along[0].ends_with(".png"), "{along:?}");
    // It was for that one message. The keys, or a press on the box, look again.
    s.until("its answer", |s| s.says(".answer").contains("One."));
    assert!(s.all("#over-sees").is_empty());
    // One press leaves it out, also when the person was at it in between. Another window is another question.
    comes(&mut s, 1, "Order: 12/7");
    s.press("#over-sees");
    comes(&mut s, 1, "Order: 12/7");
    assert_eq!(s.all("#over-sees.off").len(), 1);
    enter(&mut s, "say Two.", 2);
    assert_eq!((pictured(&mut s), went_along(&s)), (0, vec![]));
    comes(&mut s, 2, "Stock list");
    assert_eq!((s.says("#over-sees").as_str(), s.all("#over-sees.off").len()), ("Stock list", 0));
    // The system does not let Nova see it: said there, and the words go without it.
    s.window.nova.my::<sees::Front>().shut = true;
    s.run(32.0);
    assert_eq!(s.says("#over-sees"), "Let Nova see Shop");
    // A press leads to the page that says what is missing, in the large window.
    let before = waits(&s);
    s.press("#over-sees");
    assert_eq!(waits(&s), before + 1);
    s.window.nova.my::<Mine>().does.clear();
    s.window.nova.focus_box();
    enter(&mut s, "say Three.", 3);
    assert_eq!((pictured(&mut s), went_along(&s)), (0, vec![]));
}

#[test]
fn nova_works_in_that_window_until_it_has_answered_and_what_goes_out_can_be_stopped() {
    let mut s = small(&Screen::new());
    lies_open(&mut s, vec![window(1, "Order form", None)]);
    focus(&mut s.window.nova, true);
    s.types("read order.txt\nhold\nsay Done.");
    s.key(Key::Enter, Modifiers::default());
    s.until("it reads", |s| s.says(".typing").contains("Reading"));
    assert!(!is_ended(&s), "the window went back before its agent had a chance to read it");
    assert_eq!(s.says(".tab-line"), "May use Order formStop lending");
    news(&mut s, News::Held(Holder::Agent(nova_windows::Uuid::nil())));
    assert_eq!(s.says(".tab-line"), "Works on Order formTake back");
    assert_eq!(waits(&s), 0, "put away it stays away");
    news(&mut s, News::Soon(Some("press \"Send\"".into())));
    assert_eq!(waits(&s), 1, "and comes back when there is something to stop");
    assert_eq!(s.says(".tab-line"), "In 3 seconds: press \"Send\"Stop");
    let _ = did(&mut s);
    // The window is as high as this wants, so Stop is in sight.
    let high = grown(&mut s);
    let [_, y, _, h] = {
        let it = s.one(".tab-does.main");
        s.rect(it)
    };
    assert!(y >= BAR && y + h <= high, "{y} and {h} in {high}");
    s.press(".tab-does.main");
    assert_eq!(did(&mut s), ["no mouse"]);
    let before = waits(&s);
    news(&mut s, News::Soon(None));
    assert_eq!(waits(&s), before, "nothing of it opens in the large window");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over with its answer", |s| s.window.nova.desk.running().is_empty());
    s.run(100.0);
    assert_eq!(did(&mut s).first(), Some(&"end"), "it was for this one message");
}

#[test]
fn who_answers_is_chosen_over_its_box_and_without_anybody_nothing_is_pictured_or_lent() {
    let mut s = small(&Screen::new());
    let nova = s.window.nova.desk.nova().unwrap();
    let alone = grown(&mut s);
    s.press(&format!("#model-{nova}"));
    assert_eq!(grown(&mut s), HIGH, "there is room for the list");
    let [list, box_] = [".reach-models", ".box"].map(|it| s.rect(s.one(it)));
    assert!(list[1] >= BAR && list[3] > 100.0 && list[1] + list[3] <= box_[1], "{list:?} over {box_:?}");
    s.key(Key::Escape, Modifiers::default());
    assert_eq!((grown(&mut s), waits(&s), s.all(".reach-models").len()), (alone, 0, 0), "only the list goes");
    // A long name gives way to who answers.
    let wide = |s: &mut Screen| {
        let it = s.one(".model");
        s.rect(it)[2]
    };
    let before = wide(&mut s);
    lies_open(&mut s, vec![window(1, &"Order form ".repeat(9), None)]);
    focus(&mut s.window.nova, true);
    s.run(100.0);
    let after = wide(&mut s);
    assert!(s.all("#over-sees").len() == 1 && (after - before).abs() < 0.05, "{before}, then {after}");
    // What is refused goes to nobody, so nobody has the window.
    s.window.nova.act(|d| d.attach(nova, vec!["much/".repeat(300_000) + "of-it"]));
    s.say("Look at this.");
    s.until("nobody has the window any more", is_ended);
    s.run(100.0);
    assert_eq!(did(&mut s), ["picture", "end"]);
    // Where nobody can answer the large window comes, and the words wait.
    let mut s = small(&Screen::with(|data| std::fs::write(data.join("absent"), "").unwrap()));
    lies_open(&mut s, vec![window(1, "Order form", None)]);
    focus(&mut s.window.nova, true);
    s.until("that is known", |s| s.window.nova.desk.nobody(s.window.nova.desk.nova().unwrap()));
    s.say("Fill it in.");
    s.run(100.0);
    let nova = s.window.nova.desk.nova().unwrap();
    assert_eq!((waits(&s), did(&mut s).len(), s.window.nova.desk.paper(nova).text), (2, 0, "Fill it in."));
}

/// Else each message of the system would come twice.
#[test]
fn what_needs_the_person_is_told_by_one_window_and_by_the_small_one_when_it_is_alone() {
    let mut large = Screen::new();
    let mut s = small(&large);
    stands_large(large.window.nova.post());
    s.window.nova.act(|d| d.focus(false));
    let mut asks = |words: &str, many: usize| {
        large.press("#new-tab");
        large.say(words);
        for it in [&mut large, &mut s] {
            it.until("it asks", |it| it.window.nova.desk.needs().len() == many);
            it.run(32.0);
        }
        (s.window.nova.see::<alerts::Told>().posts.clone(), large.window.nova.here().unwrap())
    };
    assert_eq!(asks("choose Red, Green\nwait", 1).0, [], "the large one says it");
    both(|b| b.larges.clear());
    let (posts, asked) = asks("choose Left, Right\nwait", 2);
    assert_eq!(posts.len(), 1, "and this one what came since");
    assert!(posts[0].title.contains("Left"), "{posts:?}");
    assert_eq!(posts[0].leads, View::Thing(asked));
}

/// On this test's own thread, so no other one knows of it, and the system is asked for nothing.
#[test]
fn its_keys_are_changed_in_settings_and_it_is_switched_off_there() {
    let mut s = Screen::new();
    let start = Start { data: s.folder().into(), program: None, pretend: true, small: false, no: 1 };
    begins(start, &s.window.nova);
    let shown = |s: &Screen| s.each("#over-keys .settings-cap").join("+");
    s.press("#settings");
    s.press("#list-keys");
    assert_eq!(shown(&s), if cfg!(target_os = "macos") { "Ctrl+Shift+Space" } else { "Alt+Shift+Space" });
    let light = |s: &Screen, of: &str| {
        let caps = s.all(of);
        s.window
            .ui
            .node(*caps.last().unwrap())
            .style()
            .computed
            .number(stencil_ui::css::Property::Opacity)
            .unwrap_or(1.0)
    };
    assert_eq!(light(&s, "#over-keys .settings-cap"), light(&s, ".settings-cap"), "as bright as every other key");
    // A letter alone belongs to whoever writes, and Escape leaves the keys and the settings as they are.
    s.press("#over-keys");
    s.key(Key::Char('n'), Modifiers::default());
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert_eq!((shown(&s).ends_with("Shift+Space"), s.all("#over-keys.asks").len()), (true, 0));
    s.press("#over-keys");
    s.key(Key::Char('n'), Modifiers { primary: true, alt: true, ..Modifiers::default() });
    s.run(100.0);
    assert_eq!(shown(&s), if cfg!(target_os = "macos") { "Cmd+Option+N" } else { "Ctrl+Alt+N" });
    assert_eq!(kept(&s).keys, "CmdOrCtrl+Alt+N");
    // Somebody else has them.
    both(|b| b.refused = true);
    s.window.nova.my::<Asks>();
    s.run(100.0);
    assert!(s.says(".settings-about").contains("Another app uses this shortcut. Click to change it."));
    s.press("#over-on");
    assert!(!kept(&s).on && s.all("#over-keys").is_empty());
}

/// The box has a step to its ground in each look, whatever lies below: over a black program it is lighter, over a white one the
/// ground comes up to it.
#[test]
fn the_box_is_seen_over_a_black_and_over_a_white_program() {
    let mut s = small(&Screen::new());
    let mut wrong = vec![];
    for (below, least) in [("#000", 1.15), ("#fff", 1.08)] {
        s.window.ui.replace_sheet("below", &format!("html, body:has(> .over) {{ background: {below}; }}"));
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.run(400.0);
            let [x, y, w, h] = s.rect(s.one(".box"));
            let (image, scale) = (s.image(), s.window.ui.scale);
            let at = |x: f32, y: f32| image.pixel((x * scale) as u32, (y * scale) as u32).rgb();
            let (paper, ground) = (at(x + w / 2.0, y + 5.0), at(x - 4.0, y + h / 2.0));
            if paper.contrast(ground) < least {
                wrong.push(format!("{look:?} over {below}: {paper:?} on {ground:?}, {:.3}", paper.contrast(ground)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_small_window() {
    let mut s = small(&Screen::new());
    // The system blurs what is below, and here that is one white program: `NOVA_BELOW=#000` for a black one.
    let below = std::env::var("NOVA_BELOW").unwrap_or("#fff".into());
    s.window.ui.add_sheet("below", &format!("html, body:has(> .over) {{ background: {below}; }}"));
    s.still("over-box");
    lies_open(&mut s, vec![window(1, "Opening hours of the shop", None)]);
    focus(&mut s.window.nova, true);
    s.types("When does the shop open on the 31st?");
    s.still("over-typed");
    s.instead("read hours.csv\nhold\nsay Good.");
    s.key(Key::Enter, Modifiers::default());
    s.until("it reads", |s| s.says(".typing").contains("Reading"));
    grown(&mut s);
    s.still("over-works");
    news(&mut s, News::Soon(Some("press \"Send to 3 people\"".into())));
    grown(&mut s);
    s.still("over-soon");
    news(&mut s, News::Soon(None));
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("its answer", |s| s.says(".answer").contains("Good."));
    let saw = s.folder().join("pasted").join("Pages, Opening hours of the shop 14.32.05.png");
    std::fs::create_dir_all(saw.parent().unwrap()).unwrap();
    Screen::new().picture(&saw);
    let said = Said {
        by: Who::Me,
        text: "When does the shop open on the 31st?".into(),
        files: vec![saw.to_string_lossy().into_owned()],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    let words = "At 9, and it closes at **14:00**.\n\nThe page still says 18:00. Shall I put it right?".into();
    hears(&mut s, [Body::Said(said), Body::Words { text: words, done: true }]);
    grown(&mut s);
    s.run(600.0);
    s.still("over-answer");
    // What the signs without a word do.
    for (what, name) in [("#over-words", "over-hint-words"), ("#over-into", "over-hint-into")] {
        let sign = s.one(what);
        s.over(sign);
        s.run(1_500.0);
        // The kit draws it beside what is ours.
        let mut layer = stencil_kit::TooltipLayer::default();
        assert!(layer.sync(&mut s.window.ui), "{what} says what it does");
        s.run(400.0);
        s.still(name);
        let hint = s.one(".tooltip");
        s.window.ui.remove(hint);
    }
    // The longest names, and who answers.
    let long = "Re: Fwd: Vierteljahresabschlussbesprechung mit allen Beteiligten, \u{8b70}\u{4e8b}\u{9332} (Entwurf 14, schreibgesch\u{fc}tzt)";
    lies_open(&mut s, vec![window(2, long, None)]);
    focus(&mut s.window.nova, true);
    s.press("#over-words");
    grown(&mut s);
    s.still("over-long");
    let model = format!("#model-{}", s.window.nova.desk.nova().unwrap());
    s.press(&model);
    grown(&mut s);
    s.run(300.0);
    s.still("over-models");
    s.press(&model);
    s.instead("read hours.csv\nsay Good.");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is lent", |s| !s.all(".tab-line").is_empty());
    news(&mut s, News::Soon(Some(format!("choose \"Nachricht > An alle Beteiligten von {long} senden\""))));
    grown(&mut s);
    s.still("over-long-soon");
    // One renderer draws one document.
    let mut s = Screen::new();
    s.press("#settings");
    s.press("#list-keys");
    s.run(400.0);
    s.still("over-keys");
    s.press("#over-keys");
    s.run(200.0);
    s.still("over-keys-asks");
}

#[cfg(target_os = "macos")]
#[test]
fn one_page_leads_to_what_a_mac_has_to_allow_and_nobody_meets_it_unasked() {
    use nova_windows::Right;
    let mut s = Screen::new();
    both(|b| {
        b.start = Some(Start { data: s.folder().to_path_buf(), program: None, pretend: true, small: false, no: 1 })
    });
    // Who begins with Nova wants to say what to do, and no list of what it may.
    rights::again(&mut s.window.nova);
    s.run(400.0);
    assert!(s.all(".set-page").is_empty());
    control::open(&mut s.window.nova, control::List::Computers);
    s.run(400.0);
    let text = s.says(".set-page");
    for says in ["Computers", "Screen Recording", "Accessibility", "Microphone", "Press it once to try"] {
        assert!(text.contains(says), "{says} in {text}");
    }
    let asked = |s: &Screen| s.window.nova.see::<rights::Page>().asked.clone();
    assert!(asked(&s).is_empty(), "nobody is asked by looking");
    for (at, what) in [("see", Right::See), ("press", Right::Press), ("listen", Right::Listen)] {
        s.press(&format!("#right-{at} button"));
        assert_eq!(asked(&s).last(), Some(&what));
    }
    assert!(s.all(".right-line.has").is_empty(), "to ask is not to have");
    // They say yes in the settings of the system, and press nothing here.
    s.window.nova.my::<rights::Page>().pretend[0] = true;
    s.run(1_200.0);
    assert_eq!(
        (s.all("#right-see.has").len(), s.all("#right-see button").len(), s.all(".right-line.has").len()),
        (1, 0, 1)
    );
    // The keys: they bring the small window, and here it is said that they work.
    assert!(both(|b| b.tries));
    rights::tries(&mut s.window.nova);
    s.run(100.0);
    assert_eq!(s.says("#right-try"), "It works");
    // A Mac that opens Nova anew for a yes finds the page again. Whoever left it does not.
    assert!(kept(&s).allows);
    // One way out, as every page of the settings has it.
    assert!(s.each(".set-page button").iter().all(|it| it.trim() != "Done"));
    s.press("#settings-close");
    s.run(400.0);
    assert!(s.all(".set-page").is_empty() && !kept(&s).allows);
    rights::again(&mut s.window.nova);
    s.run(400.0);
    assert!(s.all(".set-page").is_empty(), "who left it is not led back");
    both(|b| b.set.allows = true);
    rights::again(&mut s.window.nova);
    s.run(400.0);
    assert!(s.says(".set-page").contains("Screen Recording"), "who was at it is");
    s.press("#settings-close");
    s.run(400.0);
    s.general();
    s.run(400.0);
    s.press("#list-computers");
    s.run(100.0);
    assert_eq!(s.all("#right-see.has").len(), 1, "and it stays in the settings");
}

#[cfg(target_os = "macos")]
fn goes_to_the_settings_and_back(s: &mut Screen) {
    rights::focus(&mut s.window.nova, false);
    s.run(1_200.0);
    rights::focus(&mut s.window.nova, true);
}

#[cfg(target_os = "macos")]
#[test]
fn each_press_on_what_a_mac_allows_leads_on_and_none_is_silent() {
    use nova_windows::Right;
    let mut s = Screen::new();
    both(|b| {
        b.start = Some(Start { data: s.folder().to_path_buf(), program: None, pretend: true, small: false, no: 1 })
    });
    s.window.nova.my::<rights::Page>().pretend_cannot = true;
    control::open(&mut s.window.nova, control::List::Computers);
    s.run(1_200.0);
    // Nobody can ask for this one, and it says why.
    assert!(s.says("#right-listen").contains("Made without the words to ask."), "{}", s.says("#right-listen"));
    assert!(s.all("#right-listen button").is_empty());
    s.press("#right-see button");
    s.run(100.0);
    assert!(s.says("#right-see").contains("Turn it on in System Settings"), "{}", s.says("#right-see"));
    assert_eq!(s.says("#right-see button"), "Open System Settings");
    s.press("#right-see button");
    assert_eq!(s.window.nova.see::<rights::Page>().asked, [Right::See; 2], "that opens the page there once more");
    // Back, and still no. Not at once: the system takes a moment.
    goes_to_the_settings_and_back(&mut s);
    s.run(3_000.0);
    assert_eq!(s.says("#right-see button"), "Open System Settings");
    s.run(4_000.0);
    assert_eq!(s.says("#right-see button"), "Ask macOS again");
    assert!(s.window.nova.see::<rights::Page>().again.is_empty(), "only a press does that");
    s.press("#right-see button");
    s.run(100.0);
    assert_eq!(s.window.nova.see::<rights::Page>().again, [Right::See]);
    assert_eq!(s.says("#right-see button"), "Open System Settings", "it was asked anew");
    // They said yes, and the system tells it only to a Nova that starts now.
    s.window.nova.my::<rights::Page>().pretend_anew = true;
    s.run(1_200.0);
    s.run(1_200.0);
    assert!(s.says("#right-see").contains("On. Restart Nova to finish."), "{}", s.says("#right-see"));
    assert_eq!(s.says("#right-see button"), "Restart Nova");
    s.press("#right-see button");
    assert!(s.window.nova.see::<rights::Page>().opens_again);
    s.window.nova.my::<rights::Page>().opens_again = false;
    s.window.nova.my::<rights::Page>().pretend[0] = true;
    s.run(1_200.0);
    assert_eq!((s.all("#right-see .right-tick").len(), s.all("#right-see button").len()), (1, 0));
    assert_eq!(s.says("#right-press button"), "Allow", "each stands for itself");
}

#[cfg(target_os = "macos")]
#[test]
fn an_agent_that_may_not_see_the_screen_leads_the_person_to_the_page() {
    use nova_windows::Right;
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("its answer", |s| s.says(".answer").contains("Hello"));
    let thing = s.window.nova.desk.front().thing().unwrap();
    assert!(s.all(".right-says").is_empty());
    rights::wants(&mut s.window.nova, thing, Right::See);
    s.run(200.0);
    assert_eq!(s.says(".right-says"), "Nova can't see the screen yet");
    s.press(".right-shows");
    s.run(400.0);
    assert!(s.says(".set-page").contains("Screen Recording"));
    s.window.nova.my::<rights::Page>().pretend[0] = true;
    s.run(1_200.0);
    assert!(s.all(".right-says").is_empty(), "with the yes the line goes");
    rights::wants(&mut s.window.nova, thing, Right::See);
    s.run(200.0);
    assert!(s.all(".right-says").is_empty(), "who may see is told nothing");
}

/// `NOVA_PICTURES=<folder>`: every state of a line, and the line in a talk.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_a_mac_allows() {
    use nova_windows::Right;
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.say("say I would like to look at your screen.");
    s.until("its answer", |s| s.says(".answer").contains("screen."));
    let thing = s.window.nova.desk.front().thing().unwrap();
    rights::wants(&mut s.window.nova, thing, Right::See);
    s.run(600.0);
    s.still("rights-talk");
    s.press(".right-shows");
    s.window.nova.my::<rights::Page>().pretend_cannot = true;
    s.run(1_200.0);
    s.still("rights-allow-cannot");
    s.press("#right-see button");
    s.press("#right-press button");
    s.run(1_200.0);
    s.still("rights-asked");
    goes_to_the_settings_and_back(&mut s);
    s.run(7_000.0);
    s.still("rights-stale");
    s.window.nova.my::<rights::Page>().pretend_anew = true;
    s.run(2_400.0);
    s.still("rights-opens-again");
    s.window.nova.my::<rights::Page>().pretend = [true, true, false, false];
    s.run(1_200.0);
    s.still("rights-has");
}

/// `NOVA_PICTURES=<folder>`: the page of what a Mac allows, before and after, at two widths.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_time() {
    let mut s = Screen::new();
    for (wide, high) in [(1440.0, 900.0), (900.0, 700.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.window.nova.my::<rights::Page>().pretend = [false; 4];
        control::open(&mut s.window.nova, control::List::Computers);
        s.run(1_200.0);
        s.still(&format!("first-{wide}"));
        s.window.nova.my::<rights::Page>().pretend = [true, false, true, false];
        rights::tries(&mut s.window.nova);
        s.run(1_200.0);
        s.still(&format!("first-some-{wide}"));
        s.press("#settings-close");
        s.run(600.0);
        s.press(".voice");
        voice::hears(
            &mut s.window.nova,
            nova_windows::Heard::Words("Write to the shop that we open at nine on Thursday".into()),
        );
        s.run(300.0);
        s.still(&format!("voice-{wide}"));
        voice::leaves(&mut s.window.nova);
        s.window.nova.act(|d| d.run(Command::Settings));
        s.run(300.0);
    }
}

/// Two large windows of this program on one folder, the second one in front.
pub fn two_large() -> [Screen; 2] {
    let one = Screen::new();
    let other = one.second();
    let mut all = [one, other];
    both(|b| b.larges = all.iter().map(|it| Large { holds: vec![], ..Large::of(&it.window.nova) }).collect());
    fronts(&mut all, 1);
    all
}

/// As the system says it: often the new one has the keyboard before the old one lost it.
fn fronts(all: &mut [Screen; 2], at: usize) {
    for (n, on) in [(at, true), (1 - at, false)] {
        focus(&mut all[n].window.nova, on);
        all[n].window.nova.act(|d| d.focus(on));
    }
    all.iter_mut().for_each(|it| it.run(64.0));
}

/// The setting that lets agents use my sign-ins is so in both, and so is what I said of one site.
#[test]
fn a_site_that_i_closed_is_closed_to_agents_in_every_window() {
    use crate::pages::signed;
    use nova_pages::Agents;
    let mut all = two_large();
    for s in &mut all {
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        for site in ["shut.example", "other.example"] {
            signed::came(&mut s.window.nova, &format!("https://{site}/home"), None, vec!["sid".into()]);
        }
    }
    signed::let_agents(&mut all[0].window.nova, "shut.example", false);
    all[0].window.nova.act(|d| d.set(nova_desk::SIGN_INS, "everywhere"));
    let open = [("shut.example".to_owned(), Agents::Never), ("other.example".to_owned(), Agents::May)];
    for _ in 0..20 {
        all.iter_mut().for_each(|it| it.run(100.0));
    }
    assert_eq!(all.each_ref().map(|it| signed::open_to(&it.window.nova)), [open.to_vec(), open.to_vec()]);
}

/// A page has the keyboard, and asks before the window whether Escape is for it.
#[test]
fn escape_is_for_what_fills_the_window_in_front_and_not_another() {
    let mut all = two_large();
    fronts(&mut all, 0);
    let escape = || crate::pages::ours(nova_pages::Chord { key: 0x1b, ctrl: false, shift: false, alt: false });
    let fills = |s: &mut Screen| {
        let pane = s.window.nova.desk.tab().unwrap().panes()[0].id;
        s.window.nova.act(|d| d.fill(pane));
    };
    assert!(!escape());
    fills(&mut all[0]);
    // The other one draws last, and nothing fills it.
    all.iter_mut().for_each(|it| it.run(64.0));
    all[1].press("#new-tab");
    all[1].run(64.0);
    assert!(escape(), "the one in front goes back with it");
    fronts(&mut all, 1);
    assert!(!escape(), "here it is the page's");
    fronts(&mut all, 0);
    assert!(escape());
}

#[test]
fn what_is_set_in_one_large_window_is_so_in_the_other_and_each_keeps_its_tabs() {
    let mut all = two_large();
    // An empty one would go at the next start.
    all[1].types("half a thought");
    all[1].press("#new-tab");
    let tabs = |s: &Screen| s.window.nova.desk.tabs().len();
    let had = all.each_ref().map(tabs);
    all[1].window.nova.act(|d| (d.set("lines", "3"), d.resize(1)));
    all[1].run(32.0);
    all[0].run(32.0);
    let set = |s: &Screen| (s.window.nova.desk.lines(), s.window.nova.desk.size());
    assert_eq!(set(&all[0]), set(&all[1]));
    assert_ne!(set(&all[0]).1, 100);
    assert_eq!(all.each_ref().map(tabs), had);
    // It is on the disk once, beside the first one, and each finds it at the next start.
    let (was, data) = (set(&all[0]), all[0].folder().to_path_buf());
    let [one, other] = all;
    drop(other);
    let other = one.second();
    assert_eq!((set(&other), tabs(&other)), (was, had[1]));
    assert!(data.join("window/taste").exists() && !data.join("window-2/taste").exists());
    assert!(data.join("window-2/places").exists());
}

/// Else each message of the system would come twice.
#[test]
fn what_needs_the_person_is_told_by_the_large_window_that_was_in_front_last() {
    let mut all = two_large();
    let words = |s: &Screen| s.window.nova.see::<alerts::Told>().posts.first().map(|it| it.title.clone());
    let asks = |all: &mut [Screen; 2], say: &str, many: usize| {
        all[0].press("#new-tab");
        all[0].say(say);
        for it in all.iter_mut() {
            it.until("it asks", |it| it.window.nova.desk.needs().len() == many);
            it.run(32.0);
        }
    };
    // They went to another program out of the second one.
    focus(&mut all[1].window.nova, false);
    all[1].window.nova.act(|d| d.focus(false));
    asks(&mut all, "choose Red, Green\nwait", 1);
    assert_eq!(words(&all[0]), None);
    assert!(words(&all[1]).is_some_and(|it| it.contains("Red")));
    // Back in the first one the message goes, and what was told is not told again when they leave from there.
    fronts(&mut all, 0);
    assert_eq!(words(&all[0]), None);
    focus(&mut all[0].window.nova, false);
    all[0].window.nova.act(|d| d.focus(false));
    all.iter_mut().for_each(|it| it.run(64.0));
    assert_eq!(words(&all[0]), None, "nothing new");
    // Where it leads: to the window in which the session stands, also when the other one was in front last.
    let asked = View::Thing(all[0].window.nova.here().unwrap());
    fronts(&mut all, 1);
    let no = |view| both(|b| holder(b, view).map(|it| it.no));
    assert_eq!((no(Some(asked)), no(None), no(Some(View::Usage))), (Some(1), Some(2), Some(2)));
}

/// One large window with a session that has words in its box, and that session in a window of its own.
fn parted() -> ([Screen; 2], nova_model::ThingId) {
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    one.say("say One is here");
    one.until("the answer", |s| s.says(".talk").contains("One is here"));
    one.types("half a thought");
    let (thing, tab) = (one.window.nova.here().unwrap(), one.window.nova.desk.tab().unwrap().id);
    assert!(!larges::can_part(&one.window.nova, tab), "it is in a window of its own");
    one.press("#new-tab");
    one.types("stays");
    let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
    let other = one.holding(new);
    one.run(64.0);
    ([one, other], thing)
}

#[test]
fn a_tab_goes_into_a_window_of_its_own_with_its_words_and_works_on_there() {
    let ([mut one, mut other], thing) = parted();
    let text = |s: &Screen| s.window.nova.desk.paper(thing).text.to_owned();
    // With its first picture, before its engine said a word.
    assert_eq!((other.window.nova.no, other.window.nova.here()), (2, Some(thing)));
    assert!(!other.all(".session").is_empty(), "its list is there");
    assert_eq!([text(&other), text(&one)], ["half a thought", ""]);
    assert_eq!((one.window.nova.desk.tabs().len(), other.window.nova.desk.tabs().len()), (1, 1));
    assert_ne!(one.window.nova.here(), Some(thing));
    assert!(both(|b| b.larges.last().is_some_and(|it| it.no == 2)), "it is in front");
    other.until("what was said", |s| s.says(".talk").contains("One is here"));
    // The first one leads there, and does not open it a second time.
    assert!(elsewhere(&one.window.nova, View::Thing(thing)) && !elsewhere(&other.window.nova, View::Thing(thing)));
    other.key(Key::Char('a'), Modifiers { primary: true, ..Modifiers::default() });
    other.say("say Two is here");
    other.until("an answer there", |s| s.says(".talk").contains("Two is here"));
    one.until("that it was sent once", |s| s.window.nova.desk.thing(thing).is_some_and(|it| !it.name.is_empty()));
    // Nova ends: both are there at the next start, each with its own.
    let data = one.folder().to_path_buf();
    drop(other);
    assert_eq!(larges::left(&data), [2]);
    let other = one.second();
    assert_eq!(other.window.nova.here(), Some(thing));
}

/// On the disk the list is what it was when the engine was reached, and one saw that until the new window had reached it too.
#[test]
fn a_new_window_has_the_list_as_it_is_now_in_its_first_picture() {
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    let lies = one.folder().join("window");
    one.until("the list of the start is on the disk", |_| {
        std::fs::read_dir(&lies).unwrap().flatten().any(|it| it.file_name().to_string_lossy().starts_with("host-"))
    });
    for words in ["Bread", "Garden"] {
        one.press("#new-tab");
        one.say(&format!("say {words}"));
        one.until("the answer", |s| s.says(".pane.on .answer").contains(words));
    }
    let tab = one.window.nova.desk.tab().unwrap().id;
    let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
    let other = one.holding(new);
    let list = other.all(".session").into_iter().map(|it| other.window.ui.text_content(it)).collect::<String>();
    assert!(["Bread", "Garden"].iter().all(|it| list.contains(it)), "{list}");
}

#[test]
fn a_window_that_is_closed_gives_its_words_to_the_other_and_leaves_nothing_behind() {
    let ([mut one, other], thing) = parted();
    let data = one.folder().to_path_buf();
    stays(2);
    drop(other);
    one.run(64.0);
    assert_eq!(one.window.nova.desk.paper(thing).text, "half a thought");
    assert!(!data.join("window-2").exists());
    assert!(larges::left(&data).is_empty());
}

/// What lies there of the windows this moment. A file that gets its name just then is not there under the old one: once more.
fn copies(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    for it in std::fs::read_dir(from)? {
        let it = it?;
        let name = it.file_name().into_string().unwrap();
        if name.starts_with("window") && it.path().is_dir() || name.starts_with("words-") {
            std::fs::create_dir(to.join(&name))?;
            for one in std::fs::read_dir(it.path())? {
                let one = one?;
                std::fs::copy(one.path(), to.join(&name).join(one.file_name()))?;
            }
        }
    }
    Ok(())
}

/// As when Nova is killed now, and Nova again on that.
fn killed(s: &Screen) -> Screen {
    let has = (0..50).find_map(|_| {
        let to = tempfile::tempdir().unwrap();
        copies(s.folder(), to.path()).ok().map(|()| to)
    });
    let has = has.expect("the files never stood still");
    let mut s = Screen::with(|to| {
        copies(has.path(), to).unwrap();
        larges::settles(to);
    });
    larges::rest(&mut s.window.nova);
    s.run(200.0);
    s
}

#[test]
fn nova_can_be_killed_while_a_closed_window_gives_its_words_away() {
    for first in [false, true] {
        let ([one, other], thing) = parted();
        let (closes, stays_open, no) = if first { (one, other, 1) } else { (other, one, 2) };
        let its = if first { closes.window.nova.here().unwrap() } else { thing };
        let words = if first { "stays" } else { "half a thought" };
        stays(no);
        drop(closes);
        // The other one has not heard of it yet.
        let mut again = killed(&stays_open);
        assert_eq!(again.window.nova.desk.paper(its).text, words, "window {no}");
        // And killed once more, when it has them and what was given lies there still.
        again = killed(&again);
        assert_eq!(again.window.nova.desk.paper(its).text, words, "window {no}, only once");
    }
}

#[test]
fn a_tab_stays_with_its_words_when_the_disk_does_not_take_them_for_the_new_window() {
    let mut s = Screen::new();
    both(|b| b.larges = vec![Large::of(&s.window.nova)]);
    s.say("say One is here");
    s.until("the answer", |s| s.says(".talk").contains("One is here"));
    s.types("half a thought");
    let (thing, tab) = (s.window.nova.here().unwrap(), s.window.nova.desk.tab().unwrap().id);
    s.press("#new-tab");
    s.types("stays");
    // Nothing can be written under this name.
    std::fs::create_dir_all(s.folder().join(format!("window-2/slip-{thing}.sending"))).unwrap();
    let new = larges::parts(&mut s.window.nova, tab).unwrap().unwrap();
    let other = s.holding(new);
    let mut all = [s, other];
    both_run(&mut all);
    let [mut s, mut other] = all;
    assert_eq!(s.window.nova.desk.tabs().len(), 2, "it is back");
    assert!(
        s.says(".note").contains("Couldn't move the tab. The disk is full or can't be written to."),
        "it says so: {:?}",
        s.says(".note")
    );
    other.run(64.0);
    // Beside it only the number of the sign in the dock is asked of the system.
    assert!(other.window.nova.gave_back && !other.window.nova.take_asks().is_empty(), "that window closes");
    stays(2);
    drop(other);
    s.run(64.0);
    assert_eq!(s.window.nova.desk.paper(thing).text, "half a thought");
    assert!(s.window.nova.desk.tabs().iter().any(|it| it.main == nova_desk::View::Thing(thing)), "the tab is there");
    assert!(larges::left(s.folder()).is_empty(), "no window opens for it at the next start");
}

/// The window it comes from has the talk in hand: nobody looks at an empty page until the engine says it again.
#[test]
fn the_talk_is_in_the_first_picture_of_the_new_window() {
    for works in [false, true] {
        let mut one = Screen::new();
        both(|b| b.larges = vec![Large::of(&one.window.nova)]);
        one.say(if works { "say One is here\nhold\nsay And more" } else { "say One is here" });
        one.until("the answer", |s| {
            s.says(".answer").contains("One is here") && s.window.nova.desk.running().is_empty() != works
        });
        let (thing, tab) = (one.window.nova.here().unwrap(), one.window.nova.desk.tab().unwrap().id);
        one.press("#new-tab");
        let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
        // This draws it once, and nothing was heard yet.
        let mut other = one.holding(new);
        assert!(other.says(".talk").contains("One is here"), "works {works}: {:?}", other.says(".talk"));
        other.run(300.0);
        other.say("say Two is here");
        other.until("what comes next", |s| s.says(".talk").contains("Two is here"));
        assert_eq!(other.says(".answer").matches("One is here").count(), 1, "it stands there once");
        assert_eq!(other.window.nova.here(), Some(thing));
    }
}

/// Two windows stand beside each other, so their lists are one list.
#[test]
fn the_sessions_stand_in_one_order_in_both_windows() {
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    for words in ["Bread", "Garden", "Week"] {
        one.press("#new-tab");
        one.say(&format!("say {words}"));
        one.until("the answer", |s| {
            s.window.nova.desk.running().is_empty() && s.says(".pane.on .answer").contains(words)
        });
    }
    // The first two are in a tab, each in its own window. The last one ended and is in none.
    let tabs = one.window.nova.desk.tabs();
    let id = |words: &str| tabs.iter().find(|it| it.look.name.contains(words)).unwrap().id;
    let (bread, week) = (id("Bread"), id("Week"));
    one.window.nova.act(|d| d.close_tab(week));
    let new = larges::parts(&mut one.window.nova, bread).unwrap().unwrap();
    let mut two = one.holding(new);
    let same = |one: &mut Screen, two: &mut Screen, when: &str| {
        // The new one hears from its engine what it does not know yet.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut all = [vec![], vec![]];
        for n in 0.. {
            (one.run(64.0), two.run(64.0));
            all = [one.each(".session .what"), two.each(".session .what")];
            if n > 4 && all[0] == all[1] || std::time::Instant::now() > end {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(all[0].len() == 3 && all[0] == all[1], "{when}: {all:?}");
    };
    same(&mut one, &mut two, "a tab went");
    let garden = one.window.nova.desk.tabs().iter().find(|it| it.look.name.contains("Garden")).unwrap().id;
    one.press("#new-tab");
    one.window.nova.act(|d| d.close_tab(garden));
    same(&mut one, &mut two, "a tab was closed");
}

/// Each sets something before it hears of the other.
#[test]
fn what_is_set_in_both_windows_at_once_is_so_in_both() {
    let ([mut one, mut other], _) = parted();
    (one.run(64.0), other.run(64.0));
    let was = one.window.nova.desk.size();
    one.window.nova.act(|d| d.show_lines(nova_desk::Lines::Three));
    other.window.nova.act(|d| d.resize(1));
    // Both say so before one of them listens.
    (one.window.nova.turn(), other.window.nova.turn());
    for _ in 0..3 {
        (one.run(32.0), other.run(32.0));
    }
    let has = |s: &Screen| (s.window.nova.desk.lines(), s.window.nova.desk.size());
    assert_eq!(has(&one), has(&other), "the same in both");
    assert!(has(&one).0 == nova_desk::Lines::Three && has(&one).1 > was, "and nothing was lost: {:?}", has(&one));
    let data = one.folder().to_path_buf();
    // The folder goes with the last of them, so both are still there when it is read.
    (one.window.nova.leave(), other.window.nova.leave());
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("window/taste")).unwrap()).unwrap();
    assert_eq!((&kept["lines"], &kept["size"]), (&"three".into(), &110.into()), "and on the disk");
}

#[test]
fn when_the_first_window_was_closed_the_other_one_is_simply_the_window() {
    let ([mut one, mut other], thing) = parted();
    let data = one.folder().to_path_buf();
    one.window.nova.act(|d| d.resize(1));
    one.run(32.0);
    let size = one.window.nova.desk.size();
    let stays_here = one.window.nova.here().unwrap();
    stays(1);
    drop(one);
    other.run(64.0);
    assert_eq!(other.window.nova.desk.paper(stays_here).text, "stays");
    assert!(!data.join("window/places").exists() && data.join("window/taste").exists());
    std::fs::write(data.join("window-2").join(crate::stood::FILE), "{}").unwrap();
    // As at a start: that one is on the disk, and lies where the window lies.
    let had = other.window.nova.desk.in_tabs();
    other.window.nova.leave();
    larges::settles(&data);
    assert!(!data.join("window-2").exists() && data.join(crate::stood::FILE).exists());
    let again = other.beside();
    assert_eq!((again.window.nova.desk.in_tabs(), again.window.nova.desk.size()), (had, size));
    assert_eq!(again.window.nova.desk.paper(thing).text, "half a thought");
    // A second time nothing moves.
    larges::settles(&data);
    assert!(data.join("window/places").exists());
}

#[test]
fn a_tab_says_that_it_can_go_into_a_window_only_where_that_changes_something() {
    let mut s = Screen::new();
    s.say("say One is here");
    s.until("the answer", |s| s.says(".talk").contains("One is here"));
    let menu = |s: &mut Screen| {
        let more = s.all("[title=More]").into_iter().next_back().unwrap();
        s.press_with(more, stencil_ui::PointerButton::Primary);
        s.run(100.0);
        let says = s.says(".pop:not(.closing)");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        says
    };
    assert!(!menu(&mut s).contains(larges::PART));
    s.press("#new-tab");
    s.types("stays");
    let first = s.window.nova.desk.tabs()[0].main;
    s.window.nova.act(|d| d.go(first));
    s.run(200.0);
    assert!(menu(&mut s).contains(larges::PART));
}

/// The engine's half is `a_page_goes_into_another_window_as_it_is`.
#[test]
fn a_page_goes_along_with_its_tab_and_what_it_says_on_the_way_is_heard_there() {
    use crate::pages::tests::{page, says_of};
    use nova_pages::News as Says;
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    one.types("stays");
    let thing = page(&mut one);
    says_of(&mut one, thing, Says::Loaded { ok: true });
    says_of(&mut one, thing, Says::Title("A long read".into()));
    let tab = one.window.nova.desk.tab().unwrap().id;
    let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
    let mut other = one.holding(new);
    // The engine still says it to the window that the page came from.
    crate::pages::tests::says(&mut one, Says::CanGo { back: true, forward: false });
    one.run(48.0);
    other.run(48.0);
    let title = |s: &Screen| crate::pages::tests::title(s, thing);
    assert_eq!((title(&one), title(&other).as_deref()), (None, Some("A long read")));
    assert!(crate::pages::tests::goes_back(&other, thing));
    assert_eq!(other.window.nova.here(), Some(thing));
}

/// The new window took down that its page is open before there was an engine to hear it. That one went on with the time since
/// when the talk was out of sight in the old window, and put the page away while one worked with it.
#[test]
fn a_page_beside_a_talk_is_told_anew_to_the_engine_when_its_tab_got_a_window_of_its_own() {
    use crate::pages::tests::{has_arrived, page, stands};
    use nova_desk::{Hold, Onto, Side};
    use nova_pages::Stands;
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    let page = page(&mut one);
    one.press("#new-tab");
    one.say("say One is here");
    one.until("the answer", |s| s.says(".talk").contains("One is here"));
    let (tab, pane) = one.window.nova.desk.tab().map(|it| (it.id, it.at)).unwrap();
    one.window.nova.act(|d| d.put_down(Hold::Thing(page), Onto::Pane(pane, Side::Right)));
    one.press("#new-tab");
    one.types("stays");
    one.until("the talk is out of sight", |s| stands(s, page) == Some(Stands::Aside));
    let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
    let mut other = one.holding(new);
    other.run(48.0);
    assert_eq!(stands(&other, page), None, "there is no engine yet that could know it");
    // The engine is there and has taken it over.
    has_arrived(&mut other);
    other.run(48.0);
    assert_eq!(stands(&other, page), Some(Stands::Open));
}

/// A shell has one size at a time. That of the window in which nobody types would wrap its lines for whoever types.
#[test]
fn a_terminal_in_both_windows_is_as_large_as_in_the_one_in_front() {
    use crate::terminal::tests::{shell, size};
    let mut all = two_large();
    fronts(&mut all, 0);
    let id = shell(&mut all[0]);
    let wide = size(&all[0], id);
    all[1].window.ui.set_viewport(900.0, 600.0, 1.0);
    all[1].until("it is known there", |s| s.window.nova.desk.thing(id).is_some());
    all[1].window.nova.act(|d| d.go(View::Thing(id)));
    for _ in 0..20 {
        all.iter_mut().for_each(|it| it.run(64.0));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!([size(&all[0], id), size(&all[1], id)], [wide, wide], "it only stands there");
    let mut comes = |at: usize| {
        fronts(&mut all, at);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            all.iter_mut().for_each(|it| it.run(64.0));
            let now = [size(&all[0], id), size(&all[1], id)];
            if now[0] == now[1] && (now[0] == wide) == (at == 0) {
                return now[0];
            }
            assert!(std::time::Instant::now() < end, "{at} is in front, and it is {now:?}, not {wide:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let small = comes(1);
    assert!(small.0 < wide.0 && small.1 < wide.1, "{small:?} {wide:?}");
    assert_eq!(comes(0), wide);
}

/// Pulled out of the row and let go beside the window. Until then all of it can still be taken back.
#[test]
fn a_tab_that_is_let_go_outside_gets_a_window_of_its_own() {
    use stencil_ui::PointerButton;
    let mut s = Screen::new();
    both(|b| b.larges = vec![Large::of(&s.window.nova)]);
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let lets_go = |s: &mut Screen, (x, y): (f32, f32)| {
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(300.0);
    };
    let windows = || both(|b| b.larges.len());
    s.say("say One is here");
    s.until("the answer", |s| s.says(".talk").contains("One is here"));
    s.types("half a thought");
    let (x, y) = s.middle(s.one(".tab"));
    s.carries((x, y), (1700.0, 300.0));
    lets_go(&mut s, (1700.0, 300.0));
    assert_eq!((s.window.nova.desk.tabs().len(), windows()), (1, 1), "the only one is in a window of its own");

    s.press("#new-tab");
    s.types("stays");
    s.run(300.0);
    let tabs = s.window.nova.desk.tabs();
    let (goes, thing, front) = (tabs[0].id, tabs[0].main.thing().unwrap(), s.window.nova.desk.tab().unwrap().id);
    assert_ne!(goes, front);
    let (x, y) = s.middle(s.all(".tab")[0]);
    for out in [(1700.0, 300.0), (x, -60.0), (-80.0, 400.0), (700.0, 1000.0)] {
        s.carries((x, y), out);
        s.run(100.0);
        assert!(s.all(".lands").is_empty(), "no light in this window for what goes out of it");
        s.key(Key::Escape, Modifiers::default());
        lets_go(&mut s, out);
        assert_eq!((s.window.nova.desk.tabs().len(), windows()), (2, 1), "Escape at {out:?}");
        assert_eq!(s.window.nova.desk.tab().unwrap().id, front, "as before the press");
    }
    s.carries((x, y), (1700.0, 300.0));
    s.run(100.0);
    lets_go(&mut s, (1700.0, 300.0));
    assert_eq!((s.window.nova.desk.tabs().len(), windows()), (1, 2));
    assert_eq!(s.window.nova.desk.tab().unwrap().id, front, "what was in front is in front");
    assert!(s.window.nova.desk.tabs().iter().all(|it| it.main != nova_desk::View::Thing(thing)));
    assert!(s.all(".carried").is_empty());
    // That it has its words there: `a_tab_goes_into_a_window_of_its_own_with_its_words_and_works_on_there`.
    let there = both(|b| b.larges.iter().find(|it| it.no == 2).map(|it| it.holds.clone()));
    assert_eq!(there, Some(vec![nova_desk::View::Thing(thing)]));
}

/// Between two windows nothing was drawn. It is only there while the hand is out, however the pull ends.
#[test]
fn what_is_held_has_a_window_of_its_own_only_while_the_hand_is_outside() {
    use stencil_ui::PointerButton;
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let mut all = beside_each_other();
    // None: there is no such window. Else whether one sees it.
    let hand = || both(|b| b.hand.as_ref().map(|it| it.lies));
    let from = {
        let tab = all[0].all(".tab")[1];
        all[0].middle(tab)
    };
    let (between, there) = ((1460.0, 300.0), (2200.0, 500.0));
    all[0].carries(from, (700.0, 400.0));
    all[0].run(100.0);
    assert_eq!(hand(), None, "it never was outside");
    all[0].key(Key::Escape, Modifiers::default());
    all[0].does(InputEvent::PointerUp { x: 700.0, y: 400.0, button, pointer, mods });

    let ways: [(&str, fn(&mut Screen)); 3] = [
        ("Escape", |s| s.key(Key::Escape, Modifiers::default())),
        ("the keyboard goes, or the screen is locked", |s| stencil_window::Doc::window_focus(&mut s.window, false)),
        ("its window closes", |s| larges::closes(&mut s.window.nova)),
    ];
    for (way, ends) in ways {
        let front = all[0].window.nova.desk.tab().unwrap().id;
        all[0].carries(from, between);
        all[0].frame();
        assert_eq!(hand(), Some(true), "{way}: under the hand");
        all[0].does(InputEvent::PointerMove { x: there.0, y: there.1, pointer, mods });
        all[0].frame();
        assert_eq!(hand(), Some(false), "{way}: the other window shows it");
        all[0].does(InputEvent::PointerMove { x: between.0, y: between.1, pointer, mods });
        all[0].frame();
        assert_eq!(hand(), Some(true), "{way}: out again");
        ends(&mut all[0]);
        all[0].frame();
        assert_eq!(hand(), None, "{way}: gone with the next picture");
        // The button is still down, and the hand still moves.
        all[0].does(InputEvent::PointerMove { x: 1470.0, y: 310.0, pointer, mods });
        all[0].frame();
        if way != "its window closes" {
            assert_eq!(hand(), None, "{way}: and stays so");
            assert_eq!(all[0].window.nova.desk.tab().unwrap().id, front, "{way}: as before the press");
        } else {
            all[0].key(Key::Escape, Modifiers::default());
        }
        all[0].does(InputEvent::PointerUp { x: 1470.0, y: 310.0, button, pointer, mods });
        both_run(&mut all);
        assert_eq!((names(&all[0]).len(), hand()), (2, None), "{way}: it is where it was");
    }
    all[0].carries(from, between);
    all[0].frame();
    assert_eq!(hand(), Some(true));
    // Nearer than that somebody only went over the edge.
    let (x, y) = (between.0 + 10.0, between.1);
    all[0].does(InputEvent::PointerMove { x, y, pointer, mods });
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    all[0].frame();
    assert_eq!((names(&all[0]).len(), hand()), (1, None), "let go");
}

/// `NOVA_PICTURES=<folder>`: the small window under the hand, over a light and a dark ground.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_is_held_between_two_windows() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut all = beside_each_other();
    let tab = all[0].all(".tab")[1];
    let from = all[0].middle(tab);
    all[0].carries(from, (1460.0, 300.0));
    all[0].frame();
    let (mut card, size) = both(|b| b.hand.as_mut().unwrap().card.take()).unwrap();
    let ui = stencil_window::Doc::ui(&mut card);
    ui.set_viewport(size.w, size.h, 2.0);
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    for (name, ground) in [("light", "#d8dadd"), ("dark", "#101214")] {
        assert_eq!(
            ui.canvas_color().a(),
            if name == "light" { 0.0 } else { 1.0 },
            "nothing is around it but its shadow"
        );
        // As the screen behind it.
        let body = ui.body();
        ui.set_style(body, format!("background: {ground}"));
        let image = crate::tests::drawn(ui, &gpu, &mut renderer);
        stencil_image::write_png(&folder.join(format!("held-{name}.png")), image.width, image.height, &image.pixels)
            .unwrap();
    }
}

/// Two windows beside each other, each with two sessions in tabs and an empty one with words in the first.
fn beside_each_other() -> [Screen; 2] {
    let mut all = two_large();
    for (s, words) in all.iter_mut().zip([["Bread", "Garden"], ["Week", "Song"]]) {
        for words in words {
            s.press("#new-tab");
            s.say(&format!("say {words}"));
            s.until("the answer", |s| {
                s.says(".pane.on .answer").contains(words) && s.window.nova.desk.running().is_empty()
            });
        }
        // The empty tab that each began with went when it was left.
        assert_eq!(s.window.nova.desk.tabs().len(), 2);
        s.run(300.0);
    }
    both(|b| {
        for it in &mut b.larges {
            it.stands = Some(stencil_window::Rect::new(1500.0 * (it.no - 1) as f32, 0.0, 1440.0, 900.0));
        }
    });
    fronts(&mut all, 0);
    // It is read now, and in the list of the other one it goes down for that.
    let read = all[0].window.nova.desk.front().thing().unwrap();
    both_until(&mut all, "it is read", |all| {
        all.iter().all(|s| s.window.nova.desk.thing(read).unwrap().mark == nova_model::Mark::Seen)
    });
    all
}

fn names(s: &Screen) -> Vec<String> {
    let tabs = s.window.nova.desk.tabs();
    tabs.iter().map(|it| it.look.name.trim_start_matches("Say ").trim_start_matches("say ").to_owned()).collect()
}

/// Long enough for what goes over a disk.
fn both_run(all: &mut [Screen; 2]) {
    for _ in 0..12 {
        all.iter_mut().for_each(|it| it.run(32.0));
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Until it is so: a disk under load takes as long as it takes.
fn both_until(all: &mut [Screen; 2], what: &str, mut is: impl FnMut(&mut [Screen; 2]) -> bool) {
    for _ in 0..600 {
        if is(all) {
            return;
        }
        all.iter_mut().for_each(|it| it.run(32.0));
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    panic!("never: {what}");
}

#[test]
fn a_tab_that_is_let_go_over_another_window_is_in_its_row() {
    use stencil_ui::PointerButton;
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let mut all = beside_each_other();
    assert_eq!([names(&all[0]), names(&all[1])], [["Bread", "Garden"], ["Week", "Song"]]);
    let from = {
        let tab = all[0].all(".tab")[1];
        all[0].middle(tab)
    };
    let (before_all, behind) = {
        let tab = all[1].all(".tab")[0];
        let [x, y, _, h] = all[1].rect(tab);
        ((x + 40.0, y + h / 2.0), (700.0, 500.0))
    };
    let there = |(x, y): (f32, f32)| (x + 1500.0, y);
    let shows = |s: &Screen| (s.all(".carried").len(), s.all(".carried.in-row").len());

    // It is seen there while the hand is over it, and nowhere once it is taken back.
    all[0].carries(from, there(before_all));
    both_run(&mut all);
    assert_eq!(shows(&all[1]), (1, 1), "a tab in its row");
    all[0].does(InputEvent::PointerMove { x: 1460.0, y: 300.0, pointer, mods });
    both_run(&mut all);
    assert_eq!(shows(&all[1]), (0, 0), "between the two it is in none");
    let (x, y) = there(behind);
    all[0].does(InputEvent::PointerMove { x, y, pointer, mods });
    both_run(&mut all);
    assert_eq!(shows(&all[1]), (1, 0), "under the hand");
    all[0].key(Key::Escape, Modifiers::default());
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    assert_eq!(shows(&all[1]), (0, 0), "Escape");
    // It is there with the first picture of the hand over that window, and has every picture of the screen from then on.
    all[1].window.rate.screen = 120.0;
    all[1].run(2_000.0);
    let most = |s: &Screen| s.window.rate.most(&s.window.ui);
    assert_eq!(most(&all[1]), Some(60), "it rests");
    all[0].carries(from, (1460.0, 300.0));
    let (x, y) = there((20.0, 300.0));
    all[0].does(InputEvent::PointerMove { x, y, pointer, mods });
    all.iter_mut().for_each(Screen::frame);
    assert_eq!((shows(&all[1]), most(&all[1])), ((1, 0), None));
    all[0].key(Key::Escape, Modifiers::default());
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    assert_eq!([names(&all[0]), names(&all[1])], [["Bread", "Garden"], ["Week", "Song"]]);

    // Before the first one, with its words, and no third window.
    all[0].types("half a thought");
    let thing = all[0].window.nova.here().unwrap();
    let (x, y) = there(before_all);
    all[0].carries(from, (x, y));
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    let there_too = all[0].folder().join(format!("window-2/slip-{thing}"));
    both_until(&mut all, "its words are on the disk of the other", |_| there_too.exists());
    both_run(&mut all);
    assert_eq!([names(&all[0]), names(&all[1])], [vec!["Bread"], vec!["Garden", "Week", "Song"]]);
    assert_eq!(
        (all[1].window.nova.here(), &*all[1].window.nova.desk.paper(thing).text),
        (Some(thing), "half a thought")
    );
    assert_eq!((&*all[0].window.nova.desk.paper(thing).text, shows(&all[0]), shows(&all[1])), ("", (0, 0), (0, 0)));
    assert!(all[1].says(".talk").contains("Garden"));
    all[0].window.nova.take_asks();

    // The only one is let go in the middle of the other: it is behind all, and its window closes.
    let from = {
        let tab = all[0].one(".tab");
        all[0].middle(tab)
    };
    let (x, y) = there(behind);
    all[0].carries(from, (x, y));
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    // It closes when the last one is on the disk of the other, and asks for that once.
    let mut asked = 0;
    both_until(&mut all, "it closes", |all| {
        asked += all[0].window.nova.take_asks().len();
        asked > 0
    });
    both_run(&mut all);
    assert_eq!(names(&all[1]), ["Garden", "Week", "Song", "Bread"]);
    assert_eq!(asked + all[0].window.nova.take_asks().len(), 1, "it closes");
    assert_eq!(both(|b| b.larges.len()), 2, "and no third one opened");
}

/// What is given goes into the other window by the same table: that one shows it under the hand, and takes it there.
#[test]
fn what_is_given_goes_to_a_session_in_the_list_of_another_window_too() {
    use stencil_ui::PointerButton;
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let mut all = beside_each_other();
    let shows = |s: &Screen| (s.all(".carried").len(), s.all(".lands").len());
    // A session of the list: into the row it is a tab there, and on the row of another one that one gets it.
    let bread = all[0].window.nova.desk.tabs()[0].main.thing().unwrap();
    let song = all[1].window.nova.desk.tabs()[1].main.thing().unwrap();
    let from = {
        let row = crate::table::tests::row_of(&all[0], bread);
        all[0].middle(row)
    };
    let onto = {
        let row = crate::table::tests::row_of(&all[1], song);
        all[1].middle(row)
    };
    let there = |(x, y): (f32, f32)| (x + 1500.0, y);
    let (x, y) = there(onto);
    all[0].carries(from, (x, y));
    both_run(&mut all);
    assert_eq!((shows(&all[0]).1, shows(&all[1]).0), (0, 1), "that window shows it");
    assert!(all[1].says(".gives-to").starts_with("Send to "), "{}", all[1].says(".gives-to"));
    all[0].key(Key::Escape, Modifiers::default());
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    all.iter_mut().for_each(|it| it.run(400.0));
    assert_eq!((shows(&all[0]), shows(&all[1])), ((0, 0), (0, 0)), "Escape");
    assert_eq!(all[1].window.nova.desk.paper(song).files.len(), 0);
    all[0].carries(from, (x, y));
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_until(&mut all, "it lies there", |all| !all[1].window.nova.desk.paper(song).files.is_empty());
    both_run(&mut all);
    assert_eq!(all[1].window.nova.desk.paper(song).files.len(), 1, "and nothing is sent");
    all.iter_mut().for_each(|it| it.run(400.0));
    assert_eq!((shows(&all[0]), shows(&all[1])), ((0, 0), (0, 0)));

    // Over its row of tabs that one goes there itself.
    let (x, y) = there((700.0, 18.0));
    all[0].carries(from, (x, y));
    both_run(&mut all);
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_until(&mut all, "it is in the other one", |all| names(&all[0]).len() == 1 && names(&all[1]).len() == 3);
    assert_eq!([names(&all[0]), names(&all[1])], [vec!["Garden"], vec!["Week", "Song", "Bread"]]);
}

/// A file of an answer, and letters. Between the two windows it is let go nowhere, and goes back.
#[test]
fn a_file_goes_from_an_answer_into_another_window() {
    use stencil_ui::PointerButton;
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let mut one = Screen::new();
    let (other, _, folder) = crate::gives::files_tests::made(&mut one);
    let two = one.second();
    let mut all = [one, two];
    both(|b| b.larges = all.iter().map(|it| Large { holds: vec![], ..Large::of(&it.window.nova) }).collect());
    both(|b| {
        for it in &mut b.larges {
            it.stands = Some(stencil_window::Rect::new(1500.0 * (it.no - 1) as f32, 0.0, 1440.0, 900.0));
        }
    });
    all[1].until("the list", |s| s.window.nova.desk.thing(other).is_some());
    fronts(&mut all, 0);
    let from = {
        let card = all[0].one(".made-go");
        all[0].middle(card)
    };
    let (x, y) = {
        let row = crate::table::tests::row_of(&all[1], other);
        let (x, y) = all[1].middle(row);
        (x + 1500.0, y)
    };
    all[0].carries(from, (x, y));
    both_run(&mut all);
    assert_eq!((all[0].all(".carried").len(), all[1].all(".carried").len()), (0, 1), "it is seen where the hand is");
    assert_eq!(all[1].says(".gives-to"), "Send to Till on one page");
    all[0].does(InputEvent::PointerMove { x: 1460.0, y, pointer, mods });
    both_run(&mut all);
    assert_eq!((all[0].all(".carried").len(), all[1].all(".carried").len()), (1, 0), "between the two");
    all[0].does(InputEvent::PointerUp { x: 1460.0, y, button, pointer, mods });
    both_run(&mut all);
    all.iter_mut().for_each(|it| it.run(400.0));
    assert_eq!((all[0].all(".carried").len(), all[1].all(".carried").len()), (0, 0));
    all[0].carries(from, (x, y));
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    assert_eq!(all[1].window.nova.desk.paper(other).files, [folder.join("notes.md").display().to_string()]);
    // Where nobody takes it there, it goes back to its card here.
    let nowhere = (1500.0 + 700.0, 899.0);
    all[0].carries(from, nowhere);
    both_run(&mut all);
    all[0].does(InputEvent::PointerUp { x: nowhere.0, y: nowhere.1, button, pointer, mods });
    both_run(&mut all);
    all.iter_mut().for_each(|it| it.run(400.0));
    assert_eq!((all[0].all(".carried").len(), all[1].all(".carried").len()), (0, 0));
}

/// A letter too, marked as what came from outside. When its window closes in the middle of it, nothing is left in the other.
#[test]
fn a_letter_goes_to_a_session_in_another_window() {
    use stencil_ui::PointerButton;
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let one = crate::control::came::tests::beside_a_session();
    let two = one.second();
    let mut all = [one, two];
    both(|b| b.larges = all.iter().map(|it| Large { holds: vec![], ..Large::of(&it.window.nova) }).collect());
    both(|b| {
        for it in &mut b.larges {
            it.stands = Some(stencil_window::Rect::new(1500.0 * (it.no - 1) as f32, 0.0, 1440.0, 900.0));
        }
    });
    // Its Inbox was never open, so it does not know the letter.
    all[1].until("the list", |s| !s.all(".session .what").is_empty());
    fronts(&mut all, 0);
    let from = {
        let row = crate::control::came::tests::row_of(&all[0], "The boat");
        all[0].middle(row)
    };
    let (x, y) = {
        let row = all[1].one(".session .what");
        let (x, y) = all[1].middle(row);
        (x + 1500.0, y)
    };
    let thing = all[1].window.nova.desk.awake().find(|it| all[1].window.nova.desk.nova() != Some(it.id)).unwrap().id;
    all[0].carries(from, (x, y));
    both_run(&mut all);
    assert_eq!(all[1].all(".carried").len(), 1);
    // With the sign of its source, which that window does not know either.
    assert_eq!(all[1].all("#in-hand .gmail-a").len(), 1);
    all[0].shot("two-letter-from");
    all[1].shot("two-letter-to");
    larges::closes(&mut all[0].window.nova);
    both_run(&mut all);
    assert_eq!((all[1].all(".carried").len(), all[1].all(".lands").len()), (0, 0), "its window closes");
    all[0].key(Key::Escape, Modifiers::default());
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    all[0].run(400.0);
    all[0].carries(from, (x, y));
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    let lies = all[1].window.nova.desk.paper(thing).files.clone();
    assert_eq!(lies.len(), 1);
    assert!(nova_model::Letter::of(&lies[0]).is_some(), "as a letter and not as its words: {lies:?}");
    assert_eq!(all[0].window.nova.desk.paper(thing).files.len(), 0, "in the box of the window where it was let go");
}

#[test]
fn a_tab_stays_where_it_was_when_the_disk_of_the_other_window_does_not_take_it() {
    use stencil_ui::PointerButton;
    let mut all = beside_each_other();
    all[0].types("half a thought");
    let thing = all[0].window.nova.here().unwrap();
    let blocks = all[0].folder().join(format!("window-2/slip-{thing}.sending"));
    std::fs::create_dir_all(&blocks).unwrap();
    let from = {
        let tab = all[0].all(".tab")[1];
        all[0].middle(tab)
    };
    let (x, y) = (2200.0, 500.0);
    all[0].carries(from, (x, y));
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    all[0].does(InputEvent::PointerUp { x, y, button, pointer, mods });
    both_run(&mut all);
    assert_eq!([names(&all[0]).len(), names(&all[1]).len()], [2, 2]);
    assert_eq!(all[0].window.nova.desk.paper(thing).text, "half a thought");
    all[0].until("this one goes on", |s| {
        s.says(".note").contains("Couldn't move the tab. The disk is full or can't be written to.")
    });
    all[0].say("say More");
    all[0].until("an answer", |s| s.says(".talk").contains("More"));
    std::fs::remove_dir(blocks).unwrap();
}

/// `NOVA_PICTURES=<folder>`: a session goes by its menu into a window of its own, both windows at 120 pictures a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_that_goes_into_its_own_window() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("two-windows");
    std::fs::create_dir_all(&folder).unwrap();
    let mut one = Screen::new();
    both(|b| b.larges = vec![Large::of(&one.window.nova)]);
    for words in ["Which bread keeps longest", "The garden in spring", "Plan the week"] {
        one.press("#new-tab");
        one.say(&format!("say {words}"));
        one.until("the answer", |s| s.says(".pane.on .talk").matches(words).count() > 1);
    }
    let tab = one.window.nova.desk.tabs()[1].id;
    one.until("all rest", |s| s.window.nova.desk.running().is_empty());
    one.window.nova.act_then_type(|d| d.go_tab(tab));
    one.run(200.0);
    one.types("half a thought");
    let thing = one.window.nova.here().unwrap();
    assert_eq!(one.window.nova.desk.paper(thing).text, "half a thought");
    let ready = |s: &mut Screen| {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        s.window.ui.set_viewport(960.0, 640.0, 2.0);
        s.window.rate.screen = 120.0;
        s.run(600.0);
        s.pictures.invalidate();
    };
    ready(&mut one);
    let mut n = 0;
    let mut films = |all: &mut [(&str, &mut Screen)], many: usize| {
        for _ in 0..many {
            for (name, s) in &mut *all {
                // What the other one said wakes a real window.
                s.pictures.invalidate();
                s.moment();
                s.picture(&folder.join(format!("{name}-{n:04}.png")));
            }
            n += 1;
        }
    };
    films(&mut [("one", &mut one)], 12);
    let row = one.all(".session.on")[0];
    one.press_with(row, stencil_ui::PointerButton::Secondary);
    films(&mut [("one", &mut one)], 48);
    let new = larges::parts(&mut one.window.nova, tab).unwrap().unwrap();
    one.key(Key::Escape, Modifiers::default());
    let mut two = one.holding(new);
    let root = two.window.ui.root();
    two.window.ui.toggle_class(root, "by-key", false);
    two.window.ui.set_viewport(960.0, 640.0, 2.0);
    two.window.rate.screen = 120.0;
    films(&mut [("one", &mut one), ("two", &mut two)], 60);
    for letter in ", and more".chars() {
        two.types(&letter.to_string());
        films(&mut [("one", &mut one), ("two", &mut two)], 6);
    }
    assert_eq!(two.window.nova.desk.paper(thing).text, "half a thought, and more");
}

/// `NOVA_PICTURES=<folder>`, Ultra black: a tab is pulled out of the row, along the one of another window, let go there, and
/// comes back in the same way.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_that_is_pulled_into_another_window() {
    pulled_and_back(960.0);
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_tab_that_is_pulled_into_another_window_at_480() {
    pulled_and_back(480.0);
}

fn pulled_and_back(wide: f32) {
    use stencil_ui::PointerButton;
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let next = wide + 40.0;
    std::fs::create_dir_all(&folder).unwrap();
    let mut all = beside_each_other();
    // 40 points lie between the two, as in the film.
    both(|b| {
        for it in &mut b.larges {
            it.stands = Some(stencil_window::Rect::new(next * (it.no - 1) as f32, 0.0, wide, 640.0));
        }
    });
    for s in &mut all {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        s.window.ui.set_viewport(wide, 640.0, 2.0);
        s.window.rate.screen = 120.0;
        s.window.nova.act(|d| _ = d.set("frame", "black"));
        s.run(900.0);
        s.pictures.invalidate();
    }
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let mut n = 0;
    let mut films = |all: &mut [Screen; 2], hand: (f32, f32), many: usize| {
        for _ in 0..many {
            n += 1;
            for (name, s) in ["one", "two"].iter().zip(&mut *all) {
                // What the other one said wakes a real window.
                s.pictures.invalidate();
                s.moment();
                if n % 2 == 0 {
                    s.picture(&folder.join(format!("27-drag-window-{wide}-{name}-{:04}.png", n / 2)));
                }
            }
            if n % 2 == 0 {
                let at = format!("{} {}", hand.0, hand.1);
                std::fs::write(folder.join(format!("27-drag-window-{wide}-hand-{:04}", n / 2)), at).unwrap();
            }
        }
    };
    // From the first one into the second, and back. Each window knows only where the hand is in itself.
    let mut hand = (wide / 2.0, 500.0);
    for (from, to) in [(0, 1), (1, 0)] {
        let left = |of: usize| next * of as f32;
        let tab = *all[from].all(".tab").last().unwrap();
        let start = all[from].middle(tab);
        let start = (start.0 + left(from), start.1);
        let last = {
            let tab = *all[to].all(".tab").last().unwrap();
            let [x, y, w, h] = all[to].rect(tab);
            (left(to) + x + w * 0.8, y + h / 2.0)
        };
        let mut goes = |all: &mut [Screen; 2], hand: &mut (f32, f32), at: (f32, f32), many: usize| {
            let was = *hand;
            for step in 1..=many {
                let part = step as f32 / many as f32;
                let part = part * part * (3.0 - 2.0 * part);
                *hand = (was.0 + (at.0 - was.0) * part, was.1 + (at.1 - was.1) * part);
                all[from].does(InputEvent::PointerMove { x: hand.0 - left(from), y: hand.1, pointer, mods });
                films(all, *hand, 1);
            }
        };
        fronts(&mut all, from);
        goes(&mut all, &mut hand, start, 40);
        let (x, y) = (hand.0 - left(from), hand.1);
        all[from].does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        // Down over its own window, over to the middle of the other, up into its row.
        for (at, many) in
            [((left(from) + wide * 0.6, 260.0), 50), ((left(to) + wide / 2.0, 330.0), 60), (last, 50), (last, 16)]
        {
            goes(&mut all, &mut hand, at, many);
        }
        let (x, y) = (hand.0 - left(from), hand.1);
        all[from].does(InputEvent::PointerUp { x, y, button, pointer, mods });
        goes(&mut all, &mut hand, last, 70);
        let many = if to == 1 { [1, 3] } else { [2, 2] };
        assert_eq!([names(&all[0]).len(), names(&all[1]).len()], many);
    }
}
