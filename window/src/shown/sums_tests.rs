use nova_desk::Is;
use nova_model::Body;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::card_tests::{Film, written};
use super::tests::{answer, says};
use crate::talk::rows::say;
use crate::talk::tests::thing;
use crate::tests::{Screen, worked};

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

pub const PARTY: &str = "Twenty-four come to €2,082, and the food is half of it.\n\n```numbers\ntitle Your summer party\nGuests | 10 to 60 by 2, *24\nFood, a head | €25 to €70 by 5, *45\n*Together | Guests * Food, a head + Guests * 18 + 570\n```\n\n```chart\ntitle Where the money goes\nFood | Guests * Food, a head\nDrinks | Guests * €18\nRoom | €320\nMusic | €250\n```\n\n```numbers\nWith {Guests} guests it is {Together}, so {round(Together / Guests)} a head.\n```\n";
/// How many agents at once, what they need of the memory, and when they are done.
const AGENTS: &str = "Six at once is a good number. They need 3.6 GB of your 24, and all 48 are done in under three hours.\n\n```numbers\ntitle Tonight\nAgents at once | 1 to 16, *6\nMemory of each | 0.4 GB to 1.2 GB by 0.1, *0.6 GB\n*Done in | 48 * 20 / Agents at once | min\n```\n\n```chart\ntitle Where your 24 GB go\nAgents | Agents at once * Memory of each\nAll else | 9\nFree | max(0, 24 - 9 - Agents at once * Memory of each)\n```\n\n```numbers\nWith {Agents at once} at once it takes {Done in}, and {Free | GB} stay free.\n```\n";
/// What goes to its agent with 30 guests.
const THIRTY: &str =
    "Your summer party\nGuests | 30 | changed\nFood, a head | €45 | as you guessed\nTogether | €2,460 | follows";
/// A bar that one can pull, and one that takes what the others leave.
const POTS: &str = "```chart\ntitle Where the €3,000 go\nPost | €0 to €3,000 by €50, *1200\nPaper | €800\n*Web | max(0, €3,000 - Post - Paper)\n```\n";

const SEND: &str = "[data-does=send-numbers]";
const BACK: &str = "[data-does=as-it-was]";
const FIELD: &str = ".part-number .ask-number";

/// An agent says this, so what is sent goes to it.
pub fn asked(text: &str) -> Screen {
    asks(Screen::new(), text)
}

fn asks(mut s: Screen, text: &str) -> Screen {
    s.say(&format!("say {}", text.replace('\n', "\\n")));
    s.until("it answers", |s| !s.all("[role=slider]").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    s
}

/// All that the person said, as its agent reads it.
pub fn told(s: &Screen) -> Vec<String> {
    let (desk, thing) = (&s.window.nova.desk, thing(s));
    let all = (0..desk.rows(thing)).filter_map(|i| desk.row(thing, i));
    all.filter_map(|it| if let Is::Said(it) = it.is { Some(it.text.to_owned()) } else { None }).collect()
}

/// The digits in each field, the numbers that follow, those on the bars and those in the sentence.
fn stands(s: &Screen) -> String {
    let fields = s.all(FIELD).into_iter().map(|it| s.window.ui.input_value(it).to_owned()).collect::<Vec<_>>();
    let mut all = vec![fields, s.each(".part-number > b"), s.each(".sum-cap")];
    let chips = s.all(".sum-chip input").into_iter().map(|it| s.window.ui.input_value(it).to_owned()).collect();
    all.extend([chips, s.each(".sum-says b")]);
    all.iter().filter(|it| !it.is_empty()).map(|it| it.join(" ")).collect::<Vec<_>>().join(" / ")
}

const BEGINS: &str = "24 45 / €2,082 / €1,080 €432 €320 €250 / 24 / €2,082 €87";
const WITH_30: &str = "30 45 / €2,460 / €1,350 €540 €320 €250 / 30 / €2,460 €82";

fn attr(s: &Screen, node: NodeId, name: &str) -> String {
    s.window.ui.attr(node, name).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

fn field(s: &mut Screen, n: usize) -> NodeId {
    let it = s.all(FIELD)[n];
    s.window.ui.focus(it);
    s.frame();
    it
}

/// "Send" by key: what was said since can have moved it out of sight.
fn enters(s: &mut Screen) {
    s.window.ui.focus(s.one(SEND));
    s.frame();
    s.key(Key::Enter, PLAIN);
}

/// The hand is down there and moves to these places, one picture each.
fn holds(s: &mut Screen, from: (f32, f32), to: &[(f32, f32)], mut each: impl FnMut(&mut Screen)) {
    use stencil_ui::{InputEvent, Pointer};
    let (pointer, button, mods) = (Pointer::default(), PointerButton::Primary, PLAIN);
    s.does(InputEvent::PointerMove { x: from.0, y: from.1, pointer, mods });
    s.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks: 1, pointer, mods });
    for (x, y) in to.iter().copied() {
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.frame();
        each(s);
    }
    let (x, y) = to.last().copied().unwrap_or(from);
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.frame();
}

/// By key, typed or pulled: the tile, the bars and the sentence change in the same picture. Its agent hears nothing of it.
#[test]
fn all_that_hangs_on_a_number_changes_in_the_same_picture() {
    let mut s = asked(PARTY);
    assert_eq!(stands(&s), BEGINS);
    field(&mut s, 0);
    for _ in 0..3 {
        s.key(Key::Up, PLAIN);
    }
    s.frame();
    assert_eq!(stands(&s), WITH_30);
    s.key(Key::Down, PLAIN);
    s.key(Key::PageUp, PLAIN);
    s.frame();
    assert_eq!(s.window.ui.input_value(s.all(FIELD)[0]), "32", "Page goes a tenth of the way");
    // Typed. A 3 on the way to 30 is none of its numbers yet, so nothing jumps to its end.
    s.instead("3");
    s.frame();
    assert!(stands(&s).starts_with("3 45 / €2,586 /"), "{}", stands(&s));
    s.types("0");
    s.frame();
    assert_eq!(stands(&s), WITH_30);
    // What is no number is none of its numbers, and with Enter the last one stands there again.
    s.instead("many");
    s.key(Key::Enter, PLAIN);
    s.frame();
    assert_eq!(stands(&s), WITH_30);
    s.instead("900");
    s.key(Key::Enter, PLAIN);
    s.frame();
    assert!(stands(&s).starts_with("60 45 / €4,350 /"), "never past its ends: {}", stands(&s));
    // Pulled along its rail, in one picture as well.
    let run = s.all(".part-number .ask-run")[0];
    let [x, y, w, h] = s.rect(run);
    let at = |far: f32| (x + w * far, y + h / 2.0);
    let mut seen = vec![];
    holds(&mut s, at(1.0), &[at(0.8), at(0.4)], |s| seen.push(stands(s)));
    assert!(seen[0].starts_with("50 45 / €3,720 / €2,250 €900"), "{seen:?}");
    assert_eq!(seen[1], WITH_30);
    assert_eq!(told(&s).len(), 1, "nothing goes to its agent by itself");
}

/// A number that one can pull stands in its line like a word, also with the sign of its money before or its unit behind it.
#[test]
fn a_number_in_a_sentence_stands_in_its_line() {
    let text = "```numbers\nIt costs {Repairs | €450 to €1,000 by 5, *695} for {Guests | 10 to 60, *24} at {Rate | 1% to 8%, *4%} now.\n```\n";
    let mut s = asked(text);
    let chips = s.all(".sum-chip");
    assert_eq!(chips.len(), 3);
    let [_, y, _, h] = s.rect(s.one(".sum-says"));
    for chip in chips {
        let [_, top, _, high] = s.rect(chip);
        assert!(
            (top + high / 2.0 - y - h / 2.0).abs() < 1.1,
            "{top} {high} in {y} {h}: {}",
            s.window.ui.text_content(chip)
        );
    }
}

/// Let go it stays, wherever the pointer goes then: over a rail, a number in a sentence, or a bar.
#[test]
fn what_one_let_go_stays() {
    use stencil_ui::{InputEvent, Pointer};
    for (text, what) in [(PARTY, ".part-number .ask-run"), (PARTY, ".sum-chip"), (POTS, ".sum-bar[role=slider]")] {
        let mut s = asked(text);
        let node = s.all(what)[0];
        let (x, y) = s.middle(node);
        holds(&mut s, (x, y), &[(x + 9.0, y - 9.0), (x + 20.0, y - 20.0)], |_| ());
        let is = stands(&s);
        for by in [15.0, 5.0, -10.0, -30.0] {
            s.does(InputEvent::PointerMove { x: x + by, y: y + by / 9.0, pointer: Pointer::default(), mods: PLAIN });
            s.frame();
            assert_eq!(stands(&s), is, "{what}");
        }
    }
}

/// In the middle of a sentence: pulled sideways, 240 points are the whole way, and it begins after three. A press alone is for
/// who wants to type.
#[test]
fn a_number_in_a_sentence_is_pulled_and_typed_too() {
    let mut s = asked(PARTY);
    let chip = s.one(".sum-chip");
    let (x, y) = s.middle(chip);
    let mut seen = vec![];
    holds(&mut s, (x, y), &[(x + 2.0, y), (x + 28.8, y + 40.0)], |s| seen.push(stands(s)));
    assert_eq!(seen, [BEGINS, WITH_30]);
    s.press(".sum-chip input");
    s.types("40");
    s.frame();
    assert!(stands(&s).contains("/ 40 / €3,090 €77"), "all of it is chosen, so one types over it: {}", stands(&s));
    s.key(Key::Escape, PLAIN);
    s.frame();
    assert_eq!(stands(&s), WITH_30, "as it was when one began");
    // Pulled, too, wherever one was before.
    field(&mut s, 1);
    holds(&mut s, (x, y), &[(x + 60.0, y)], |_| ());
    assert!(stands(&s).starts_with("42 45"), "{}", stands(&s));
    s.key(Key::Escape, PLAIN);
    s.frame();
    assert_eq!(stands(&s), WITH_30);
    // It is as high as its line and moves nothing in it.
    let line = s.one(".sum-says");
    let [_, _, _, high] = s.rect(line);
    assert!(high <= 30.0, "{high}");
}

/// Escape gives back what was there when one began, Enter takes it. "As it was" and "Send" are there only once something is
/// changed, and nothing moves when they come.
#[test]
fn one_gets_back_what_was_there() {
    let mut s = asked(PARTY);
    let foot = s.one(".sum-foot");
    let stood = s.rect(foot);
    assert!(s.all(SEND).is_empty() && s.all(BACK).is_empty());
    assert_eq!(s.says(".sum-foot"), "Drag a number to see the rest change");
    field(&mut s, 0);
    s.key(Key::Up, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.key(Key::Up, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.frame();
    assert!(stands(&s).starts_with("26 45"), "Enter took the 26: {}", stands(&s));
    s.run(100.0);
    assert_eq!((s.all(SEND).len(), s.all(BACK).len(), s.rect(foot)), (1, 1, stood));
    s.press(BACK);
    s.run(100.0);
    assert_eq!(stands(&s), BEGINS);
    assert!(s.all(SEND).is_empty() && s.all(BACK).is_empty());
    // Changed by hand to what it was, it is not changed.
    field(&mut s, 1);
    s.key(Key::Up, PLAIN);
    s.key(Key::Down, PLAIN);
    s.run(100.0);
    assert!(s.all(SEND).is_empty());
    // With nothing to give back Escape goes to the box, as from a card.
    s.key(Key::Enter, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.run(100.0);
    assert!(s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, ".dock").is_some()));
}

/// Its agent reads facts, and every other window begins with what was sent.
#[test]
fn what_was_changed_is_sent_with_one_press_and_stays() {
    let mut s = asked(PARTY);
    field(&mut s, 0);
    s.instead("30");
    s.run(100.0);
    let talk = thing(&s);
    s.press(SEND);
    s.until("it was said", |s| told(s).len() == 2);
    assert_eq!(told(&s)[1], THIRTY);
    s.until("it was heard", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let bubble = s.each(".row-mine .bubble").pop().unwrap();
    assert_eq!(bubble, "Guests30Together€2,460The rest unchanged");
    let mut b = s.beside();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    for s in [&mut s, &mut b] {
        s.until("the answer", |s| s.all(".sum-foot").len() == 1);
        s.run(400.0);
        assert_eq!(stands(s), WITH_30);
        assert!(s.all(SEND).is_empty(), "nothing is changed since");
    }
    // One goes on from there, and back to there.
    field(&mut b, 1);
    b.key(Key::Up, PLAIN);
    b.run(100.0);
    assert!(stands(&b).starts_with("30 50"));
    b.press(BACK);
    b.run(100.0);
    assert_eq!(stands(&b), WITH_30);
}

/// The round arrow of an empty box is not white beside "Send". Once one said something else, "Send" is not white either.
#[test]
fn one_button_is_white_at_a_time_with_numbers_too() {
    let mut s = asked(PARTY);
    let white = |s: &Screen| (s.all(&format!("{SEND}.main")).len(), s.all(".send.send-below").is_empty());
    assert_eq!(white(&s), (0, true));
    field(&mut s, 0);
    s.key(Key::Up, PLAIN);
    s.run(100.0);
    assert_eq!(white(&s), (1, false));
    s.key(Key::Enter, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.say("say Good.");
    s.until("it says more", |s| s.all(".row-answer").len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    assert_eq!((white(&s), s.all(SEND).len()), ((0, true), 1));
}

/// Taken back before its agent read it, it is in the numbers again and nowhere else.
#[test]
fn numbers_that_are_taken_back_are_where_they_were_changed() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say(&format!("say {}\nhold", PARTY.replace('\n', "\\n")));
    s.until("it answers and works", |s| s.all("[role=slider]").len() == 3);
    s.run(300.0);
    for press in [".waits-says", ".waits-away"] {
        field(&mut s, 0);
        s.instead("30");
        s.run(100.0);
        s.press(SEND);
        s.until("it waits over the box", |s| !s.all(".waits-line").is_empty());
        s.run(400.0);
        assert!(s.all(SEND).is_empty());
        s.over(s.one(".waits-line"));
        s.run(200.0);
        s.press(press);
        s.until("it can be sent again", |s| !s.all(SEND).is_empty());
        s.run(400.0);
        assert_eq!(stands(&s), WITH_30);
        assert!(s.all(".waits-line, .waits-edit").is_empty());
        assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "", "and not in the box");
        let (foot, dock) = (s.one(".sum-foot"), s.one(".dock"));
        assert!(s.rect(foot)[1] + 30.0 < s.rect(dock)[1], "and in sight");
        s.press(BACK);
        s.run(100.0);
        assert_eq!(stands(&s), BEGINS);
    }
}

/// What is changed and not sent is there after the talk was scrolled away, and in the next Nova.
#[test]
fn what_is_changed_and_not_sent_stays() {
    let mut s = asked(PARTY);
    field(&mut s, 0);
    s.instead("30");
    s.key(Key::Enter, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.run(100.0);
    let more: String = (0..80).map(|n| format!("Line {n}.\\n\\n")).collect();
    s.say(&format!("say {more}"));
    s.until("much more", |s| s.each(".answer").iter().any(|it| it.contains("Line 79.")));
    s.run(900.0);
    assert!(s.all(".sum-foot").is_empty(), "it is out of sight");
    let mut s = s.again();
    s.until("the talk", |s| !s.all(".answer").is_empty());
    s.run(400.0);
    for _ in 0..60 {
        s.wheel(".talk-scroll", -900.0);
    }
    s.until("the numbers", |s| !s.all(".sum-foot").is_empty());
    s.run(300.0);
    assert_eq!((stands(&s), s.all(SEND).len()), (WITH_30.into(), 1));
}

/// A bar is as high as its number, by layout and with the next picture. The axis stands still while one pulls.
#[test]
fn a_bar_is_as_high_as_its_number_and_its_axis_stands_still() {
    let mut s = asked(PARTY);
    let highs = |s: &mut Screen| s.all(".sum-bar").into_iter().map(|it| s.rect(it)[3]).collect::<Vec<_>>();
    let was = highs(&mut s);
    let one = was[0] / 1080.0;
    let fits = |all: &[f32], is: [f32; 4]| all.iter().zip(is).all(|(high, is)| (high - is * one).abs() < 0.6);
    assert!(was[0] > 50.0 && fits(&was, [1080.0, 432.0, 320.0, 250.0]), "{was:?}");
    let feet: Vec<_> = s.all(".sum-bar").into_iter().map(|it| s.rect(it)).map(|it| it[1] + it[3]).collect();
    assert!(feet.iter().all(|it| (it - feet[0]).abs() < 0.1), "{feet:?}");
    let run = s.all(".part-number .ask-run")[0];
    let [x, y, w, h] = s.rect(run);
    let at = |far: f32| (x + w * far, y + h / 2.0);
    let mut seen = vec![];
    holds(&mut s, at(0.28), &[at(0.4), at(0.2)], |s| seen.push(highs(s)));
    assert!(fits(&seen[0], [1350.0, 540.0, 320.0, 250.0]), "{seen:?}");
    assert!(fits(&seen[1], [900.0, 360.0, 320.0, 250.0]), "{seen:?}");
    // Also when one goes to the end of one number, and then to that of another one.
    for (n, food) in [(0, [1800.0, 2250.0, 2700.0]), (1, [3000.0, 3600.0, 4200.0])] {
        let run = s.all(".part-number .ask-run")[n];
        let [x, y, w, h] = s.rect(run);
        let (at, mut seen) = (|far: f32| (x + w * far, y + h / 2.0), vec![]);
        let to = if n == 0 { [0.6, 0.8, 1.0] } else { [0.555, 0.777, 1.0] };
        holds(&mut s, at(to[0] - 0.1), &to.map(at), |s| seen.push(highs(s)[0]));
        let scales: Vec<_> = seen.iter().zip(food).map(|(high, is)| high / is).collect();
        assert!(scales.iter().all(|it| (it - scales[0]).abs() < 0.001), "{seen:?} {scales:?}");
    }
    // Nothing of it goes there by a movement of its own.
    for it in s.all(".sum-bar, .sum-cap") {
        let is = |what| s.window.ui.node(it).style().computed.get(what).to_string();
        assert!(!is(Property::TransitionProperty).contains("height"), "{}", is(Property::TransitionProperty));
    }
}

/// A free bar is pulled at its upper end, and is a slider for who hears it.
#[test]
fn a_bar_can_be_pulled_and_stepped() {
    let mut s = asked(POTS);
    assert_eq!(s.each(".sum-cap"), ["€1,200", "€800", "€1,000"]);
    let bar = s.one(".sum-bar[role=slider]");
    let [x, y, w, high] = s.rect(bar);
    let (x, y) = (x + w / 2.0, y + 4.0);
    let up = high / 1200.0 * 600.0;
    let mut seen = vec![];
    holds(&mut s, (x, y), &[(x, y - 2.0), (x, y - up)], |s| seen.push(s.each(".sum-cap")));
    assert_eq!(seen, [["€1,200", "€800", "€1,000"], ["€1,800", "€800", "€400"]]);
    assert!((s.rect(bar)[3] - high * 1.5).abs() < 1.0, "its end is under the hand");
    assert_eq!(s.window.ui.focused(), Some(bar));
    s.key(Key::Down, PLAIN);
    s.key(Key::Left, PLAIN);
    s.frame();
    assert_eq!(s.each(".sum-cap"), ["€1,700", "€800", "€500"]);
    s.key(Key::Escape, PLAIN);
    s.frame();
    assert_eq!(s.each(".sum-cap"), ["€1,200", "€800", "€1,000"]);
}

/// A screen reader hears a slider with its name, its number and its two ends, and a chart as a table.
#[test]
fn who_hears_it_hears_sliders() {
    let mut s = asked(&format!("{PARTY}\n{POTS}"));
    let hears = |s: &Screen, it: NodeId| {
        ["aria-label", "aria-valuetext", "aria-valuenow", "aria-valuemin", "aria-valuemax"]
            .map(|name| attr(s, it, name))
    };
    let all: Vec<_> = s.all("[role=slider]").into_iter().map(|it| hears(&s, it)).collect();
    let guests = ["Guests", "24", "24", "10", "60"].map(String::from);
    assert_eq!(all[..2], [guests.clone(), ["Food, a head", "€45", "45", "25", "70"].map(String::from)]);
    assert_eq!(all[2..], [guests, ["Post", "€1,200", "1200", "0", "3000"].map(String::from)]);
    let chart = s.all(".sum-chart")[0];
    assert_eq!(
        attr(&s, chart, "aria-label"),
        "Where the money goes\nFood\t€1,080\nDrinks\t€432\nRoom\t€320\nMusic\t€250"
    );
    field(&mut s, 0);
    s.key(Key::Up, PLAIN);
    s.frame();
    assert!(attr(&s, chart, "aria-label").contains("Food\t€1,170"));
    assert_eq!(hears(&s, s.all("[role=slider]")[2])[1], "26");
    // Tab goes through them in their order, and to what one does with them.
    let mut names = vec![];
    for _ in 0..5 {
        s.key(Key::Tab, PLAIN);
        let at = s.window.ui.focused().unwrap();
        names.push(attr(&s, at, "aria-label") + &attr(&s, at, "data-does"));
    }
    assert_eq!(names, ["Food, a head", "Guests", "Post", "as-it-was", "send-numbers"]);
}

/// In a narrow pane nothing lies beside each other that has no room there: no name on another one, nothing over an edge.
#[test]
fn it_has_its_room_in_a_narrow_window() {
    let mut s = asked(PARTY);
    for (wide, lies) in [(1440.0, false), (860.0, false), (480.0, false), (400.0, false)] {
        s.window.ui.set_viewport(wide, 1800.0, 1.0);
        s.run(400.0);
        let [left, _, w, _] = s.rect(s.all(".answer").last().copied().unwrap());
        for what in [".part-number", ".sum-name", ".sum-cap", ".sum-foot", ".ask-ends span", ".sum-says"] {
            let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).collect();
            assert!(!all.is_empty(), "{what}");
            for (n, a) in all.iter().enumerate() {
                assert!(a[0] >= left - 0.5 && a[0] + a[2] <= left + w + 0.5, "{wide}: {what} {n} {a:?} in {left} {w}");
                for b in &all[n + 1..] {
                    let over = |i: usize| a[i] + a[i + 2] > b[i] + 0.5 && b[i] + b[i + 2] > a[i] + 0.5;
                    assert!(!(over(0) && over(1)), "{wide}: {what} {a:?} {b:?}");
                }
            }
        }
        let names: Vec<_> = s.all(".sum-name").into_iter().map(|it| s.rect(it)[1]).collect();
        assert_eq!(names[0] != names[1], lies, "{wide}: {names:?}");
    }
    // Long names lie below each other, everywhere or where it is narrow.
    let long = "```chart\nEverything that we eat and drink on that evening | €1 to €9, *5\nThe room and the garden | €4\n```\n";
    let some = "```chart\nFood | €1 to €9, *5\nDrinks | €4\nThe room | €3\nThe music | €2\nThe helpers | €2\nThe flowers | €1\n```\n";
    for (text, wide, lies) in [(long, 1440.0, true), (some, 1440.0, false), (some, 480.0, true)] {
        let mut s = asked(text);
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        let names: Vec<_> = s.all(".sum-name").into_iter().map(|it| s.rect(it)).collect();
        assert_eq!(names[0][1] != names[1][1], lies, "{wide}: {names:?}");
        let bars: Vec<_> = s.all(".sum-bar").into_iter().map(|it| s.rect(it)).collect();
        let long = if lies { 2 } else { 3 };
        assert!((bars[1][long] / bars[0][long] - 0.8).abs() < 0.03, "{wide}: {bars:?}");
    }
}

/// While it is written its numbers are words, and none that is there moves. Half a rule is never seen.
#[test]
fn while_it_is_written_it_is_words() {
    let mut s = answer("Good");
    let row = s.one(".row-answer");
    let at = s.window.ui.create(stencil_ui::Tag::Div);
    s.window.ui.append(row, at);
    let mut stood: Vec<f32> = vec![];
    for end in (1..PARTY.len()).filter(|end| PARTY.is_char_boundary(*end)) {
        say(&mut s.window.ui, at, &PARTY[..end], Some(""));
        assert!(s.all("[role=slider], .sum-foot").is_empty(), "{}", &PARTY[..end]);
        let text = s.says(".answer");
        assert!(!text.contains("title ") && !text.contains(" | ") && !text.contains('*'), "{text}");
        if PARTY[..end].ends_with('\n') {
            s.run(16.0);
            let now: Vec<_> = s.all(".part-number, .part-title").into_iter().map(|it| s.rect(it)[1]).collect();
            assert!(now.len() >= stood.len() && stood.iter().zip(&now).all(|(a, b)| a == b), "{stood:?} {now:?}");
            stood = now;
        }
    }
}

/// What the window cannot read stays as the agent wrote it, beside what it can.
#[test]
fn what_cannot_be_read_stands_there_as_it_was_written() {
    for (text, stays) in [
        ("```chart\nFood | €4\nDrinks | many\n```\n", "Drinks | many"),
        ("```chart\nFood | Guests * 3\n```\n", "Food | Guests * 3"),
        ("```numbers\nOnly words.\n```\n", "Only words."),
        ("```numbers\nGuests | 10 to 60, *24\nTogether | Guests * price\n```\n", "Guests * price"),
        (
            "```numbers\nGuests | 10 to 60, *24\nWith {nobody} it is {Guests ^ 2}.\n```\n",
            "With {nobody} it is {Guests ^ 2}.",
        ),
    ] {
        let s = answer(text);
        assert!(s.says(".answer").contains(stays), "{text}: {}", s.says(".answer"));
        assert!(!s.all(".answer pre").is_empty() || !s.all("[role=slider]").is_empty(), "{text}");
    }
    // One that is not there any more takes its numbers along.
    let mut s = answer(PARTY);
    s.run(100.0);
    says(&mut s, "```numbers\nPrice | €5 to €9, *7\nTwice | Price * 2\n```\n");
    s.run(100.0);
    assert_eq!(s.each(".part-number > b").last().map(String::as_str), Some("€14"));
}

/// Digits on the way to a number say one thing in the field and are another one everywhere else. The press that settles it shows
/// that, and sends nothing.
#[test]
fn a_press_that_changes_the_number_shows_it_first() {
    let mut s = asked(PARTY);
    for by_key in [false, true] {
        for (typed, is) in [("3", "10"), ("many", "36"), ("36.4", "36"), ("900", "60")] {
            field(&mut s, 0);
            s.instead("36");
            s.instead(typed);
            s.frame();
            assert_eq!(s.window.ui.input_value(s.all(FIELD)[0]), typed);
            if by_key {
                s.key(Key::Enter, Modifiers { primary: true, ..PLAIN });
            } else {
                s.press(SEND);
            }
            s.run(400.0);
            assert_eq!(told(&s).len(), 1, "{typed}: nobody saw {is} there");
            assert_eq!(s.window.ui.input_value(s.all(FIELD)[0]), is, "{typed}");
        }
        s.press(BACK);
        s.run(100.0);
    }
    // Now it is in sight, and the next press sends it.
    field(&mut s, 0);
    s.instead("36");
    s.instead("3");
    s.press(SEND);
    s.run(100.0);
    s.press(SEND);
    s.until("it was said", |s| told(s).len() == 2);
    assert!(told(&s)[1].contains("Guests | 10 | changed"), "{}", told(&s)[1]);
    // What stands there as it is goes with the first press, also with its sign.
    s.until("it was heard", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    field(&mut s, 1);
    s.instead("€50");
    enters(&mut s);
    s.until("it was said", |s| told(s).len() == 3);
}

/// All that hangs on how many agents work at once, with units that are words.
#[test]
fn an_evening_with_many_agents_is_reckoned_too() {
    let mut s = asked(AGENTS);
    assert_eq!(stands(&s), "6 0.6 / 160 min / 3.6 9 11.4 / 6 / 160 min 11.4 GB");
    field(&mut s, 0);
    s.instead("16");
    field(&mut s, 1);
    s.instead("1.2");
    s.frame();
    assert_eq!(stands(&s), "16 1.2 / 60 min / 19.2 9 0 / 16 / 60 min 0 GB");
}

/// What is typed has no more digits than what is shown, so each sum is one that a person can add up.
#[test]
fn what_is_typed_is_reckoned_as_it_is_shown() {
    let mut s = asked(PARTY);
    field(&mut s, 1);
    s.instead("42.40");
    s.key(Key::Enter, PLAIN);
    s.run(100.0);
    assert_eq!(stands(&s), "24 42 / €2,010 / €1,008 €432 €320 €250 / 24 / €2,010 €84");
    s.press(SEND);
    s.until("it was said", |s| told(s).len() == 2);
    assert!(told(&s)[1].ends_with("Food, a head | €42 | changed\nTogether | €2,010 | follows"), "{}", told(&s)[1]);
}

/// These are all that stand in the talk, each the same one as before.
fn stand(s: &mut Screen, rev: u64, all: &[(nova_model::ItemId, Body)]) {
    let thing = thing(s);
    let items = all.iter().zip(1..).map(|((id, body), n)| {
        let (id, body) = (*id, body.clone());
        nova_model::Item { id, thing, n, rev, at: n as i64, run: None, stands: None, body }
    });
    let down = nova_model::Down::Items { thing, rev, items: items.collect(), older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(100.0);
}

/// Its last line gives a link its place, and with that all of it is drawn once more.
const LINKED: &str = "\nAll of it is in [the plan][1].\n\n[1]: https://example.com/plan\n";

/// While one types the answer goes on and is drawn once more: the next digit still belongs to the number. In the box the first
/// Enter would send it.
#[test]
fn the_keyboard_stays_at_the_number_while_more_comes() {
    let mut s = answer("Good");
    let id = nova_model::ItemId::new();
    let words = |text: String, done| [(id, Body::Words { text, done })];
    stand(&mut s, 60, &words(format!("{PARTY}\nThat is"), false));
    field(&mut s, 0);
    s.instead("3");
    let was = s.all(FIELD)[0];
    stand(&mut s, 61, &words(format!("{PARTY}{LINKED}"), true));
    assert_ne!(s.all(FIELD)[0], was, "it was drawn once more");
    s.types("0");
    s.frame();
    assert_eq!(stands(&s), WITH_30);
    assert_eq!(s.window.ui.focused(), Some(s.all(FIELD)[0]));
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "");
    // It is still what one began there, and Escape gives that back.
    s.key(Key::Escape, PLAIN);
    s.frame();
    assert_eq!(stands(&s), BEGINS);
}

/// The hand has a number when it is drawn once more. That pull ends, and none goes on when no button is down.
#[test]
fn a_pull_ends_when_its_button_is_up() {
    use stencil_ui::{InputEvent, Pointer};
    let mut s = answer("Good");
    let id = nova_model::ItemId::new();
    let words = |text: String, done| [(id, Body::Words { text, done })];
    stand(&mut s, 60, &words(format!("{PARTY}\nThat is"), false));
    let chip = |s: &mut Screen| {
        let it = s.one(".sum-chip");
        let [x, y, w, h] = s.rect(it);
        (x + w / 2.0, y + h / 2.0)
    };
    let (pointer, button, mods) = (Pointer::default(), PointerButton::Primary, PLAIN);
    let (x, y) = chip(&mut s);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.does(InputEvent::PointerMove { x: x + 48.0, y, pointer, mods });
    s.frame();
    let pulled = stands(&s);
    assert!(pulled.starts_with("34 45 /"), "{pulled}");
    stand(&mut s, 61, &words(format!("{PARTY}{LINKED}"), true));
    s.does(InputEvent::PointerUp { x: x + 48.0, y: 4.0, button, pointer, mods });
    s.frame();
    // No button is down any more, and one only goes over it.
    let (x, y) = chip(&mut s);
    for by in [-6.0, 0.0, 6.0] {
        s.does(InputEvent::PointerMove { x: x + by, y, pointer, mods });
        s.frame();
    }
    assert_eq!(stands(&s), pulled);
    // It is written down as what one lets go is: another window has it.
    s.run(300.0);
    let item = s.window.nova.desk.in_cards(thing(&s), id).map(|it| it.1.to_owned()).collect::<Vec<_>>();
    assert_eq!(item, [r#"{"numbers":[[0,34.0]]}"#]);
}

/// Two are in one talk. What one of them pulled and has not sent lies over what the other one sends, and only that.
#[test]
fn what_another_one_sends_leaves_what_i_pulled() {
    let mut s = asked(PARTY);
    let talk = thing(&s);
    let mut b = s.beside();
    b.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    b.until("the answer", |s| s.all(".sum-foot").len() == 1);
    b.run(400.0);
    // One has the field of it, and the other one is done there.
    for (n, (mine, theirs, both)) in [("50", "36", "36 50"), ("55", "40", "40 55")].into_iter().enumerate() {
        field(&mut s, 1);
        s.instead(mine);
        if n == 1 {
            s.key(Key::Enter, PLAIN);
            s.window.nova.focus_box();
        }
        s.run(100.0);
        field(&mut b, 0);
        b.instead(theirs);
        b.run(100.0);
        enters(&mut b);
        b.goes_out();
        s.until("the other one said it", |s| told(s).len() == 2 + 2 * n && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        assert!(stands(&s).starts_with(both), "{both}: {}", stands(&s));
        enters(&mut s);
        s.goes_out();
        s.until("both are said", |s| told(s).len() == 3 + 2 * n && s.window.nova.desk.running().is_empty());
        let all = told(&s);
        let [guests, seat] = [0, 1].map(|n| both.split(' ').nth(n).unwrap());
        assert!(
            all[2 + 2 * n].contains(&format!("Guests | {guests} | changed\nFood, a head | €{seat} | changed")),
            "{all:?}"
        );
        b.until("it is here too", |b| told(b).len() == 3 + 2 * n && b.window.nova.desk.running().is_empty());
        b.run(600.0);
        assert!(stands(&b).starts_with(both), "{both}: {}", stands(&b));
    }
}

/// One sent the numbers while the answer still came, and it goes on with one more that can be changed.
#[test]
fn what_was_sent_early_stays_when_more_comes() {
    let mut s = answer("Good");
    let said = Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: THIRTY.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let text = format!("{PARTY}\n```numbers\nNights | 1 to 5, *2\nAll nights | Nights * Together\n```\n");
    let ids = [nova_model::ItemId::new(), nova_model::ItemId::new()];
    stand(&mut s, 60, &[(ids[0], Body::Words { text, done: true }), (ids[1], said)]);
    assert!(stands(&s).starts_with("30 45 2 / €2,460 €4,920 /"), "{}", stands(&s));
}

/// The same is asked once more, with the same title and names. What is sent there is nothing of the answer above.
#[test]
fn an_older_answer_with_the_same_names_stays_as_it_is() {
    let mut s = asked(PARTY);
    s.say(&format!("say {}", PARTY.replace('\n', "\\n")));
    s.until("it answers again", |s| s.all(FIELD).len() == 4 && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    field(&mut s, 2);
    s.instead("30");
    s.run(100.0);
    enters(&mut s);
    s.until("it was said", |s| told(s).len() == 3 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let mut fields = vec![];
    for _ in 0..4 {
        fields = s.all(FIELD).into_iter().map(|it| s.window.ui.input_value(it).to_owned()).collect();
        s.wheel(".talk-scroll", -300.0);
        s.run(200.0);
        if fields.len() == 4 {
            break;
        }
    }
    assert_eq!(fields, ["24", "45", "30", "45"]);
}

/// The numbers of an answer above are read once, and not again for each word that comes below.
#[test]
fn what_streams_below_does_not_read_it_again() {
    let mut s = asked(PARTY);
    field(&mut s, 0);
    s.instead("30");
    s.press(SEND);
    s.until("it was said", |s| told(s).len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let talk = thing(&s);
    let of = |n: usize| {
        let row = s.window.nova.desk.row(talk, n).unwrap();
        (row.id.item, matches!(row.is, Is::Words { .. }))
    };
    let answer = (0..s.window.nova.desk.rows(talk)).map(of).find(|it| it.1).unwrap().0;
    let (words, said) = (Body::Words { text: PARTY.into(), done: true }, THIRTY);
    let said = Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: said.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let (said, more) = ((nova_model::ItemId::new(), said), nova_model::ItemId::new());
    stand(&mut s, 5_000, &[(answer, words.clone()), said.clone()]);
    super::sums::READ.set(0);
    for n in 0..20 {
        let text = "One more word. ".repeat(n + 1);
        stand(
            &mut s,
            5_001 + n as u64,
            &[(answer, words.clone()), said.clone(), (more, Body::Words { text, done: false })],
        );
    }
    assert!(stands(&s).starts_with("30 45"), "{}", stands(&s));
    assert!(super::sums::READ.get() < 3, "it was read {} times", super::sums::READ.get());
}

/// Whatever an agent writes into a fence, in whatever language it names: nothing ends, and what is there is seen, as itself or
/// as its words. Each has its number, by which it is made again. The reading alone has a larger storm in `nova-model`.
#[test]
fn a_storm_of_broken_fences_is_drawn() {
    const BITS: &[&str] = &[
        "|",
        "|",
        " | ",
        " | ",
        "{",
        "}",
        "{a | 1 to 9, *5}",
        "\n",
        "\n",
        "\n",
        "\\|",
        "*",
        "**",
        " to ",
        " by ",
        ", ",
        ";",
        ": ",
        "€25 to €70 by 5, *45",
        "10 to 60, 24",
        "0 to 6",
        "title ",
        "from ",
        "×",
        "÷",
        "·",
        "\u{2212}",
        "+",
        "-",
        "/",
        "(",
        ")",
        "[",
        "]",
        "%",
        "€",
        "a",
        "x",
        "Guests",
        "Gäste",
        "客数",
        "İ",
        "e\u{301}",
        "\u{1f600}",
        "\u{202f}",
        "\u{200f}",
        "3",
        "24",
        "1,240",
        "1 240",
        "9e9",
        "٣٤",
        "５",
        "½",
        "min(",
        "round(",
        "2026-03",
        "2026-03-04",
        "now",
        "n/a",
        "09:00",
        "Mon",
        "any of ",
        "|--|",
        "x-axis ",
        "bar ",
        "99999999999999999999999999999999999999999999",
    ];
    let langs = [super::parts::LANGS, super::sums::LANGS, &["mermaid", "rust"]].concat();
    let mut s = answer("Good");
    let row = s.one(".row-answer");
    let mut slow = vec![];
    for n in 0..1_200_u64 {
        let mut seed = (n + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut any = |to: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % to as u64) as usize
        };
        let mut text = String::new();
        for _ in 0..1 + any(3) {
            text += &format!("```{}\n", langs[any(langs.len())]);
            (0..1 + any(24)).for_each(|_| text += BITS[any(BITS.len())]);
            text += "\n```\n\n";
        }
        let at = s.window.ui.create(stencil_ui::Tag::Div);
        s.window.ui.append(row, at);
        // What others do on this machine in the meantime is no work of ours.
        let begun = worked();
        let end = (0..=text.len() / 2).rfind(|it| text.is_char_boundary(*it)).unwrap_or(0);
        say(&mut s.window.ui, at, &text[..end], Some(""));
        say(&mut s.window.ui, at, &text, None);
        s.frame();
        let took = worked() - begun;
        if took > 0.4 {
            slow.push((n, took, text.clone()));
        }
        let seen = s.window.ui.text_content(at);
        let letters = |it: &str| it.chars().any(|it| it.is_ascii_digit() || it.is_alphabetic());
        let body: String = text.lines().filter(|it| !it.starts_with("```")).collect();
        // Pictures are looked for by the row of an answer, and here is none.
        let pictures =
            [super::pictures::TWO, super::pictures::ROW].iter().any(|it| text.contains(&format!("```{it}\n")));
        assert!(letters(&seen) || pictures || !letters(&body), "{n}: nothing is seen of {text:?}");
        s.window.ui.remove(at);
    }
    assert!(slow.is_empty(), "{slow:?}");
}

/// The first one stands with the next picture, fifty hold up none, and one that nobody touches costs nothing.
#[test]
fn fifty_answers_with_numbers_stand_quickly_and_cost_nothing() {
    let mut s = answer("Good");
    let begun = worked();
    says(&mut s, PARTY);
    s.frame();
    let first = worked() - begun;
    assert!(!s.all(".sum-chart").is_empty() && first < 0.1, "the first took {first} s of work");
    s.run(600.0);
    s.moment();
    for n in 0..10 {
        let it = s.moment();
        assert_eq!((it.drawn, it.laid), (false, 0), "picture {n}");
    }
    // Beside the same fifty with numbers that nobody can change, as they were before there were others.
    let fixed = PARTY
        .replace("10 to 60 by 2, *24", "24")
        .replace("€25 to €70 by 5, *45", "€45")
        .replace("Guests * Food, a head + Guests * 18 + 570", "€2,082")
        .replace("Guests * Food, a head", "€1,080")
        .replace("Guests * €18", "€432")
        .replace("With {Guests} guests it is {Together}, so {round(Together / Guests)} a head.", "All | €2,082");
    assert!(!nova_model::sums::may_change(&fixed), "{fixed}");
    let mut all = [[std::time::Duration::MAX; 100]; 2];
    for _ in 0..3 {
        for (all, text) in all.iter_mut().zip([&*fixed, PARTY]) {
            let many: Vec<_> = (0..50).map(|_| Body::Words { text: text.into(), done: true }).collect();
            let mut s = answer("Good");
            crate::talk::tests::hears(&mut s, many);
            let scroll = s.one(".talk-scroll");
            for (n, frame) in all.iter_mut().enumerate() {
                let begun = std::time::Instant::now();
                // From where it is: what comes into sight is as high as it is, and moves the rest.
                let y = if n == 0 { 0.0 } else { s.window.ui.node(scroll).scroll.y + 40.0 };
                s.window.ui.set_scroll(scroll, 0.0, y);
                s.frame();
                *frame = begun.elapsed().min(*frame);
            }
        }
    }
    // The first one is a jump from the end to the beginning, with a whole screen of answers that were not there.
    let jumps = [all[0][0], all[1][0]];
    all.iter_mut().for_each(|it| it[1..].sort());
    let [middle, worst] = [50, 99].map(|n| [all[0][n], all[1][n]]);
    println!("fixed and free: the jump {jumps:?}, a picture while scrolling, middle {middle:?} and worst {worst:?}");
    assert!(worst[1].as_millis() < 50, "{worst:?}");
    assert!(jumps[1].as_millis() < 50, "{jumps:?}");
    assert!(jumps[1] < jumps[0] * 3, "as quick as before there were others: {jumps:?}");
    assert!(middle[1] < middle[0] * 2, "{middle:?}");
}

/// One asks something, and the answer comes. `sent`: what goes back, and what is said to that. `looks`: how the window looks.
fn asks_for(wants: &str, text: &str, sent: (&str, &str), look: &str, (wide, high): (f32, f32)) -> Screen {
    let plays = serde_json::json!({ wants: written(text), sent.0: format!("sleep 900\nsay {}", sent.1) });
    let mut s = Screen::with(|it| {
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
        std::fs::write(it.join("models"), "Standard").unwrap();
    });
    s.window.nova.act(|d| d.set("frame", look));
    s.window.ui.set_viewport(wide, high, 2.0);
    s.say(wants);
    s
}

fn party(look: &str, wide: f32, high: f32) -> Screen {
    let wants = "What does our summer party cost? About 24 of us.";
    let sent = "Your summer party\nGuests | 36 | changed\nFood, a head | €40 | changed\nTogether | €2,658 | follows";
    let then = "Then I ask for a table for 36 at €40 a head. The room holds 50, so nobody has to stand.";
    asks_for(wants, PARTY, (sent, then), look, (wide, high))
}

/// `NOVA_PICTURES=<folder>`: as it comes, changed by hand, and sent, wide and narrow.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_party() {
    for (look, wide, high) in [
        ("night", 1440.0, 900.0),
        ("black", 1440.0, 900.0),
        ("night", 480.0, 1000.0),
        ("black", 480.0, 1000.0),
        ("dusk", 860.0, 900.0),
    ] {
        let mut s = party(look, wide, high);
        s.until("it answers", |s| !s.all(".sum-foot").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        s.still(&format!("party-1-{look}-{wide}"));
        field(&mut s, 0);
        s.instead("36");
        s.frame();
        s.still(&format!("party-2-{look}-{wide}"));
        field(&mut s, 1);
        s.key(Key::Down, PLAIN);
        s.press(SEND);
        s.until("it goes on", |s| s.all(".row-answer").len() == 2 && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        s.still(&format!("party-3-{look}-{wide}"));
    }
}

/// The answer comes, picture by picture, and one looks at it. Nothing when no pictures are asked for.
fn films(name: &str, of: impl FnOnce() -> Screen) -> Option<Film> {
    let folder = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from)?.join(format!("film-{name}"));
    let mut s = of();
    s.until("it answers", |s| !s.all(".answer").is_empty());
    std::fs::create_dir_all(&folder).unwrap();
    let mut it = Film { s, folder, hand: (1000.0, 780.0), down: false, key: "", out: String::new() };
    while it.s.all(".sum-foot").is_empty() || !it.s.window.nova.desk.running().is_empty() {
        it.runs(1);
        assert!(it.out.lines().count() < 900, "it comes to its end: {}", it.s.text());
    }
    it.runs(40);
    Some(it)
}

/// The hand takes this and goes so far, one after the other.
fn pulled(it: &mut Film, what: &str, by: &[f32]) {
    let node = it.s.all(what)[0];
    let (x, y) = it.s.middle(node);
    it.moves((x, y), 30);
    it.runs(6);
    it.hold(true);
    for by in by {
        it.moves((x + by, y + 2.0), 50);
        it.runs(12);
    }
    it.hold(false);
    it.runs(24);
}

/// `NOVA_PICTURES=<folder>`: the answer comes, one pulls the guests, steps the food by key, pulls the number in the sentence,
/// takes it back and sends it. All of it with the real engine.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_party() {
    let Some(mut it) = films("party", || party("night", 1440.0, 900.0)) else { return };
    let run = it.s.all(".part-number .ask-run")[0];
    let way = it.s.rect(run)[2];
    pulled(&mut it, ".part-number .ask-knob", &[way * 0.62, way * 0.12, way * 0.24]);
    it.presses(FIELD, 1, 14);
    it.keys(Key::Up, "\u{2191}", 6);
    it.keys(Key::Down, "\u{2193}", 6);
    it.keys(Key::Down, "\u{2193}", 20);
    pulled(&mut it, ".sum-chip", &[70.0]);
    it.keys(Key::Escape, "Esc", 30);
    assert_eq!(stands(&it.s), "36 40 / €2,658 / €1,440 €648 €320 €250 / 36 / €2,658 €74");
    it.presses(SEND, 0, 170);
    std::fs::write(it.folder.join("hand.tsv"), &it.out).unwrap();
}

/// `NOVA_PICTURES=<folder>`: an evening with 48 tasks. One pulls the agents up until hardly any memory is free, tries what it
/// is when each needs more, takes that back, goes down to ten in the sentence and sends it.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_evening() {
    let wants = "I have 48 small tasks for tonight. How many agents at once?";
    let sent =
        "Tonight\nAgents at once | 10 | changed\nMemory of each | 0.6 GB | as you guessed\nDone in | 96 min | follows";
    let then = "Then ten begin now. In about an hour and a half all 48 are done, and 9 GB stay free for you.";
    let of = || asks_for(wants, AGENTS, (sent, then), "night", (1440.0, 900.0));
    let Some(mut it) = films("evening", of) else { return };
    let run = it.s.all(".part-number .ask-run")[0];
    let way = it.s.rect(run)[2];
    pulled(&mut it, ".part-number .ask-knob", &[way * 0.4, way * 0.667]);
    it.presses(FIELD, 1, 14);
    for _ in 0..3 {
        it.keys(Key::Up, "\u{2191}", 10);
    }
    it.runs(20);
    it.keys(Key::Escape, "Esc", 30);
    pulled(&mut it, ".sum-chip", &[-96.0]);
    assert_eq!(stands(&it.s), "10 0.6 / 96 min / 6 9 9 / 10 / 96 min 9 GB");
    it.presses(SEND, 0, 170);
    std::fs::write(it.folder.join("hand.tsv"), &it.out).unwrap();
}

mod read;
