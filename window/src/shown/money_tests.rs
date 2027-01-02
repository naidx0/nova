//! A decision with money in it: lines that hang on a number, and cards of which one is taken with one press.

use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::card_tests::{Film, written};
use super::sums_tests::{asked, told};
use super::tests::{answer, said, wrote};
use crate::talk::tests::{hears, thing};
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

pub const MONEY: &str = "**I would buy the new one.** It costs €10,600 more today and burns a third less gas, so after three years it is the cheaper one.\n\n```chart\ntitle What it costs all together\nYears | *New one | Repair\n0 to 6 | €14,500 + Years * 12 * 400 | €3,900 + Years * 12 * Repairs\nThe old one costs {Repairs | €450 to €1,000 by 5, *695} each month.\n```\n\n```choice\ntitle Repair it or buy a new one?\n*Buy the new one | €14,500 today | Each month: €400 | In six years: €43,300\nRepair the old one | €3,900 today | Each month: {Repairs} | In six years: {€3,900 + 72 * Repairs}\nAsk for one more offer first\n```\n";

const TAKE: &str = ".pick-card .act";
const CARDS: [&str; 2] = [
    "Buy the new one Recommended €14,500 today Each month €400 In six years €43,300",
    "Repair the old one €3,900 today Each month €695 In six years €53,940",
];

/// The words of each card, without those of its button.
fn cards(s: &Screen) -> Vec<String> {
    let of = |card: NodeId| {
        let all = s.window.ui.query_all_in(card, "b, .pick-advice, strong, .pick-more, .pick-row > *").unwrap();
        all.into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>().join(" ")
    };
    s.all(".pick-card").into_iter().map(of).collect()
}

fn ends(s: &Screen) -> Vec<String> {
    s.each(".sum-end span")
}

/// The white buttons that one can press.
fn white(s: &mut Screen) -> usize {
    let all = s.all(".row-answer .act.main:not([disabled])");
    all.into_iter().filter(|it| s.rect(*it)[3] > 0.0).count()
}

fn pulls_down_to(s: &mut Screen, is: &str) {
    let field = s.one(".sum-chip input");
    s.window.ui.focus(field);
    s.frame();
    s.instead(is);
    s.key(Key::Enter, PLAIN);
    s.frame();
}

/// The lines, their ends, where they meet, and what the cards say change in the same picture, and the axis stands still.
#[test]
fn lines_and_cards_go_along_with_one_number() {
    let mut s = asked(MONEY);
    assert_eq!((s.all(".sum-line").len(), s.all(".sum-bar").len()), (2, 0));
    assert_eq!(
        (ends(&s), s.each(".sum-end b")),
        (vec!["€43,300".into(), "€53,940".into()], vec!["New one".into(), "Repair".into()])
    );
    assert_eq!(s.each(".sum-cross span"), ["The same after 3 years"]);
    assert_eq!(s.each(".sum-along"), ["Now", "1", "2", "3", "4", "5", "6 years"]);
    assert_eq!(cards(&s), CARDS);
    let axis = s.each(".sum-tick");
    assert_eq!(axis, ["0", "25k", "50k", "75k"]);
    pulls_down_to(&mut s, "500");
    assert_eq!(ends(&s), ["€43,300", "€39,900"]);
    assert!(s.all(".sum-cross").is_empty(), "within six years they do not meet: {:?}", s.each(".sum-cross"));
    assert_eq!(cards(&s)[1], "Repair the old one €3,900 today Each month €500 In six years €39,900");
    assert_eq!(s.each(".sum-tick"), axis);
    pulls_down_to(&mut s, "1000");
    assert_eq!((ends(&s)[1].as_str(), s.each(".sum-tick")), ("€75,900", axis));
    assert_eq!(told(&s).len(), 1, "its agent hears nothing of that");
}

/// Two with figures are cards, the third is a line below them. One press takes one and says its name.
#[test]
fn one_press_takes_a_card() {
    let mut s = asked(MONEY);
    assert_eq!((s.all(TAKE).len(), s.each(".pick-line")), (2, vec!["Ask for one more offer first".into()]));
    assert_eq!(s.all(".pick-colour").len(), 2, "the colours of the lines above them");
    assert_eq!(white(&mut s), 1, "what its agent would take");
    let send = s.all("[data-does=send-picks]");
    assert!(send.into_iter().all(|it| s.rect(it)[3] == 0.0), "nothing else waits to be sent");
    s.press_with(s.all(TAKE)[1], PointerButton::Primary);
    s.until("it was said", |s| told(s).len() == 2);
    assert_eq!(told(&s)[1], "Repair the old one");
    s.run(400.0);
    assert_eq!(s.each(".pick-card.on b"), ["Repair the old one"]);
    s.press_with(s.all(TAKE)[0], PointerButton::Primary);
    s.run(200.0);
    assert_eq!(told(&s).len(), 2, "it is said once");
    // The quiet line is taken in the same way.
    let mut s = asked(MONEY);
    s.press(".pick-line");
    s.until("it was said", |s| told(s).len() == 2);
    assert_eq!(told(&s)[1], "Ask for one more offer first");
}

/// An answer that is there already is drawn in one go, and its chart a moment after its cards. They have the colours of its lines
/// all the same.
#[test]
fn cards_have_the_colours_of_the_lines_when_their_answer_is_there_already() {
    let mut s = answer(MONEY);
    s.run(400.0);
    assert_eq!((s.all(".sum-line").len(), s.all(".pick-card").len(), s.all(".pick-colour").len()), (2, 2, 2));
}

/// Numbers that are changed go with what is taken, in one message, and there is one white button all the while.
#[test]
fn what_is_taken_goes_with_the_numbers_that_are_changed() {
    let mut s = asked(MONEY);
    pulls_down_to(&mut s, "500");
    assert_eq!(white(&mut s), 1);
    s.press_with(s.all(TAKE)[1], PointerButton::Primary);
    s.until("it was said", |s| told(s).len() == 2);
    let says = &told(&s)[1];
    assert!(says.contains("Repair it or buy a new one? | Repair the old one | answered"), "{says}");
    assert!(says.contains("The old one costs … each month. | €500 | changed"), "{says}");
    s.run(400.0);
    assert_eq!(s.each(".pick-card.on b"), ["Repair the old one"]);
    assert!(s.all("[data-does=send-numbers]").is_empty(), "nothing is left to send");
}

/// The field says 3 while everything else says €500, and the number is €450 with the press. One sees that first.
#[test]
fn a_card_is_not_taken_with_a_number_that_nobody_saw() {
    let mut s = asked(MONEY);
    pulls_down_to(&mut s, "500");
    s.window.ui.focus(s.one(".sum-chip input"));
    s.frame();
    s.instead("3");
    s.press_with(s.all(TAKE)[1], PointerButton::Primary);
    s.run(400.0);
    assert_eq!(told(&s).len(), 1, "nothing is said yet");
    assert!(s.all(".pick-card.on").is_empty());
    assert_eq!(s.window.ui.input_value(s.one(".sum-chip input")), "450");
    s.press_with(s.all(TAKE)[1], PointerButton::Primary);
    s.until("it was said", |s| told(s).len() == 2);
    assert!(told(&s)[1].contains("The old one costs … each month. | €450 | changed"), "{}", told(&s)[1]);
}

/// Who sends the numbers alone has taken nothing yet.
#[test]
fn numbers_that_are_sent_leave_the_choice_open() {
    let mut s = asked(MONEY);
    pulls_down_to(&mut s, "500");
    s.press("[data-does=send-numbers]");
    s.until("the numbers were said", |s| told(s).len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    s.wheel(".talk-scroll", -2_000.0);
    s.run(600.0);
    assert!(s.all(".pick-card.on").is_empty());
    assert!(super::picks::open(&s.window.nova, thing(&s)), "the button of the box is not the white one");
    s.window.ui.focus(s.all(TAKE)[0]);
    s.key(Key::Enter, PLAIN);
    s.until("it was said", |s| told(s).len() == 3);
    assert_eq!(told(&s)[2], "Buy the new one");
}

/// By key: a digit goes there and takes nothing, Enter takes it.
#[test]
fn a_card_is_taken_by_key() {
    let mut s = asked(MONEY);
    s.window.ui.focus(s.all(TAKE)[0]);
    s.frame();
    s.key(Key::Right, PLAIN);
    s.frame();
    assert_eq!(s.window.ui.focused(), Some(s.all(TAKE)[1]));
    s.key(Key::Char('3'), PLAIN);
    s.run(100.0);
    assert_eq!(s.window.ui.focused(), Some(s.one(".pick-line")));
    assert_eq!(told(&s).len(), 1, "a digit takes nothing");
    s.key(Key::Char('1'), PLAIN);
    s.key(Key::Enter, PLAIN);
    s.until("it was said", |s| told(s).len() == 2);
    assert_eq!(told(&s)[1], "Buy the new one");
}

/// Wide and narrow no name lies over another one, and none leaves its answer.
#[test]
fn nothing_lies_over_another_thing() {
    for wide in [1440.0, 860.0, 480.0, 400.0] {
        let mut s = asked(MONEY);
        s.window.ui.set_viewport(wide, 1200.0, 1.0);
        s.run(400.0);
        for is in ["695", "450", "610", "1000"] {
            pulls_down_to(&mut s, is);
            let [x, _, w, _] = s.rect(s.one(".sum-ground"));
            let mut all = vec![];
            for what in [".sum-along", ".sum-end", ".sum-cross span", ".sum-tick"] {
                all.extend(s.all(what).into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it))));
            }
            for (n, (name, a)) in all.iter().enumerate() {
                assert!(a[0] + a[2] <= x + w + 1.0, "{name} leaves it at {wide}: {a:?}");
                for (other, b) in &all[n + 1..] {
                    let apart = a[0] + a[2] <= b[0]
                        || b[0] + b[2] <= a[0]
                        || a[1] + a[3] <= b[1] + 1.0
                        || b[1] + b[3] <= a[1] + 1.0;
                    assert!(apart, "{name} lies over {other} at {wide} with {is}: {a:?} {b:?}");
                }
            }
        }
        let all: Vec<_> = s.all(".pick-card").into_iter().map(|it| s.rect(it)).collect();
        assert_eq!(all[0][1] == all[1][1], wide > 600.0, "beside each other where there is room: {all:?}");
    }
}

/// A number in a line of a list is reckoned too, of one that one takes and of several. What cannot be reckoned stands there as
/// it was written.
#[test]
fn a_list_shows_its_numbers_too() {
    let of = |lang: &str| {
        let text = format!(
            "```numbers\nGuests | 10 to 60 by 2, *24\n```\n\n```{lang}\nLoft | {{Guests * €10}}\nBarn | {{Chairs * 2}} | {{Guests}} seats\n```\n"
        );
        let mut s = asked(&text);
        let field = s.one(".part-number .ask-number");
        s.window.ui.focus(field);
        s.frame();
        s.instead("30");
        s.frame();
        s.each(".part-pick")
    };
    for lang in ["choice", "choices"] {
        let all = of(lang);
        assert!(all[0].contains("€300"), "{lang}: {all:?}");
        assert!(all[1].contains("{Chairs * 2}") && all[1].contains("30 seats"), "{lang}: {all:?}");
    }
}

/// Another window was not there when it was pressed, and has only the words.
#[test]
fn another_window_shows_what_was_taken_with_the_numbers() {
    let says = "What it costs all together\nRepair it or buy a new one? | Repair the old one | answered\nThe old one costs … each month. | €500 | changed";
    let mut s = answer("Good");
    hears(&mut s, [wrote(MONEY), said(says), wrote("It is ordered.")]);
    s.run(400.0);
    assert_eq!(s.each(".pick-card.on b"), ["Repair the old one"]);
    assert_eq!(cards(&s)[1], "Repair the old one €3,900 today Each month €500 In six years €39,900");
    // Those that only changed the numbers have taken nothing.
    let says = "What it costs all together\nThe old one costs … each month. | €500 | changed";
    let mut s = answer("Good");
    hears(&mut s, [wrote(MONEY), said(says), wrote("Then it is nearly the same.")]);
    s.run(400.0);
    assert!(s.all(".pick-card.on, .picks-rest").is_empty());
}

/// While the message waits for its agent it is taken, and once it is taken back one can take again.
#[test]
fn a_card_that_is_taken_back_can_be_taken_again() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    // It says nothing more, and works on.
    s.say(&format!("say {}\nread src/part.ts\nhold", MONEY.replace('\n', "\\n")));
    s.until("it answers and works", |s| s.all(&format!("{TAKE}:not([disabled])")).len() == 2);
    s.run(300.0);
    let seen = |s: &mut Screen, what: &str| {
        let all = s.all(what);
        all.into_iter().filter(|it| s.rect(*it)[3] > 0.0).count()
    };
    for (press, is) in [(".waits-away", "500"), (".waits-says", "500"), (".waits-away", "")] {
        if !is.is_empty() {
            pulls_down_to(&mut s, is);
        }
        s.press_with(s.all(TAKE)[1], PointerButton::Primary);
        s.until("it waits over the box", |s| s.all(".waits-line").len() == 1);
        s.run(400.0);
        assert_eq!((seen(&mut s, ".pick-taken"), seen(&mut s, ".pick-take")), (1, 1), "{press} {is}: it is taken");
        s.press_with(s.all(TAKE)[1], PointerButton::Primary);
        s.run(400.0);
        assert_eq!(s.all(".waits-line").len(), 1, "{press} {is}: once");
        s.over(s.one(".waits-line"));
        s.run(200.0);
        s.press(press);
        s.until("it waits no more", |s| s.all(".waits-line").is_empty());
        s.run(400.0);
        assert_eq!((seen(&mut s, ".pick-taken"), seen(&mut s, ".pick-take")), (0, 2), "{press} {is}: it is open");
        if !is.is_empty() {
            s.press("[data-does=as-it-was]");
            s.run(100.0);
        }
    }
}

/// While it is written what will be a card is one from its first line, and no rule is seen.
#[test]
fn while_it_is_written_a_card_is_a_card() {
    let mut s = answer("Good");
    let row = s.one(".row-answer");
    let at = s.window.ui.create(stencil_ui::Tag::Div);
    s.window.ui.append(row, at);
    let mut stood: Option<[f32; 2]> = None;
    for end in (1..MONEY.len()).filter(|end| MONEY.is_char_boundary(*end)) {
        crate::talk::rows::say(&mut s.window.ui, at, &MONEY[..end], Some(""));
        let text = s.says(".answer");
        assert!(!text.contains("title ") && !text.contains(['|', '*', '{']), "{text}");
        assert!(s.all(".part-pick").is_empty(), "it was a list first: {}", &MONEY[..end]);
        if MONEY[..end].ends_with('\n') {
            s.run(16.0);
            let now = s.all(".pick-card").first().map(|it| s.rect(*it)).map(|it| [it[0], it[1]]);
            assert!(stood.is_none() || stood == now, "{stood:?} {now:?}");
            stood = now;
        }
    }
    assert!(stood.is_some());
}

/// While more of the answer comes nothing in it is taken: it may ask something else too.
#[test]
fn a_card_waits_until_its_answer_is_whole() {
    let mut s = Screen::new();
    s.say(&format!("say {}\nhold", MONEY.replace('\n', "\\n")));
    s.until("the cards", |s| s.all(".pick-card").len() == 2 && s.all(".pick-line").len() == 1);
    s.run(300.0);
    assert!(!s.all(".still-comes").is_empty());
    for n in 0..2 {
        s.press_with(s.all(TAKE)[n], PointerButton::Primary);
        s.window.ui.focus(s.all(TAKE)[n]);
        s.key(Key::Enter, PLAIN);
    }
    s.press(".pick-line");
    s.run(300.0);
    assert!(s.all(".pick-card.on, .pick-line.on, .waits-line").is_empty());
    assert_eq!(told(&s).len(), 1);
}

/// The same for a list, which has its own button: taken back it is open again, with what was chosen.
#[test]
fn a_choice_that_is_taken_back_can_be_sent_again() {
    let send = "[data-does=send-picks]";
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say ```choice\\ntitle When?\\nThis week\\nNext week\\n```\\n\nread src/part.ts\nhold");
    s.until("it answers and works", |s| s.all(".part-pick").len() == 2 && s.all(".still-comes").is_empty());
    s.run(300.0);
    for _ in 0..2 {
        s.press_with(s.all(".part-pick")[1], PointerButton::Primary);
        s.press(send);
        s.until("it waits over the box", |s| s.all(".waits-line").len() == 1);
        s.run(400.0);
        assert!(!s.all(".picks-rest").is_empty() && s.all(".picks-open").is_empty());
        s.over(s.one(".waits-line"));
        s.run(200.0);
        s.press(".waits-away");
        s.until("it waits no more", |s| s.all(".waits-line").is_empty());
        s.run(400.0);
        assert!(s.all(".picks-rest").is_empty() && !s.all(".picks-open").is_empty(), "it is open again");
        assert_eq!(s.each(".part-pick.on b"), ["Next week"]);
    }
}

/// Where the same answer asks something else, a card waits for that, and one button sends both.
#[test]
fn a_card_waits_for_what_else_is_asked() {
    let mut s = asked(&format!("{MONEY}\n```choice\ntitle When?\nThis week\nNext week\n```\n"));
    s.press_with(s.all(TAKE)[0], PointerButton::Primary);
    s.run(300.0);
    assert_eq!((told(&s).len(), s.each(".pick-card.on b")), (1, vec!["Buy the new one".into()]));
    s.window.ui.focus(s.all(".part-pick")[1]);
    s.key(Key::Enter, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.until("both were said", |s| told(s).len() == 2);
    assert_eq!(told(&s)[1], "Repair it or buy a new one? Buy the new one\nWhen? Next week");
}

/// What agents read as an example is drawn as lines and as cards.
#[test]
fn the_examples_that_agents_read_are_lines_and_cards() {
    let all = include_str!("../../../crates/nova-host/src/fences.md");
    let s = answer(all);
    assert_eq!(s.all(".sum-lines").len(), 1);
    assert_eq!((s.all(".pick-card").len(), s.all(".pick-line").len()), (2, 1));
}

/// `NOVA_PICTURES=<folder>`: as it comes, with another number, and taken.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_money() {
    for (look, wide, high) in [("night", 1440.0, 1000.0), ("black", 1440.0, 1000.0), ("black", 480.0, 1200.0)] {
        let mut s = money(look, wide, high);
        s.until("it answers", |s| !s.all(".sum-foot").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        s.still(&format!("money-1-{look}-{wide}"));
        pulls_down_to(&mut s, "550");
        s.run(200.0);
        s.still(&format!("money-2-{look}-{wide}"));
        s.press_with(s.all(TAKE)[0], PointerButton::Primary);
        s.until("it goes on", |s| s.all(".row-answer").len() == 2 && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        s.still(&format!("money-3-{look}-{wide}"));
    }
}

/// The same talk in each of the pictures.
fn money(look: &str, wide: f32, high: f32) -> Screen {
    let wants = "The roaster broke down again. Repair it or buy a new one?";
    let taken = "What it costs all together\nRepair it or buy a new one? | Buy the new one | answered\nThe old one costs … each month. | €550 | changed";
    let plays = serde_json::json!({
        wants: written(MONEY),
        taken: "sleep 900\nsay Then I order it today. It comes on Thursday, and they take the old one along.",
    });
    let mut s = Screen::with(|it| {
        std::fs::write(it.join("plays.json"), plays.to_string()).unwrap();
        std::fs::write(it.join("models"), "Standard").unwrap();
    });
    s.window.nova.act(|d| d.set("frame", look));
    s.window.ui.set_viewport(wide, high, 2.0);
    s.say(wants);
    s
}

/// `NOVA_PICTURES=<folder>`: the answer comes, one pulls what a repair costs, and takes what its agent would.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_money() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let mut s = money("night", 1440.0, 1000.0);
    s.until("it answers", |s| !s.all(".answer").is_empty());
    let folder = folder.join("film-money");
    std::fs::create_dir_all(&folder).unwrap();
    let mut it = Film { s, folder, hand: (1000.0, 880.0), down: false, key: "", out: String::new() };
    while it.s.all(".sum-foot").is_empty() || !it.s.window.nova.desk.running().is_empty() {
        it.runs(1);
        assert!(it.out.lines().count() < 900, "it comes to its end: {}", it.s.text());
    }
    it.runs(50);
    let (x, y) = it.s.middle(it.s.one(".sum-chip"));
    it.moves((x, y), 30);
    it.runs(6);
    it.hold(true);
    for by in [120.0, -58.0, -63.0] {
        it.moves((x + by, y + 2.0), 60);
        it.runs(16);
    }
    it.hold(false);
    it.runs(24);
    assert_eq!(it.s.window.ui.input_value(it.s.one(".sum-chip input")), "550", "the reply is written for that");
    it.presses(TAKE, 0, 170);
    std::fs::write(it.folder.join("hand.tsv"), &it.out).unwrap();
}
