//! The panels of Memory: what waits is decided where it stands, one is taken and put somewhere else and stays there, and all of
//! it goes by key, too. Every sentence and every name here is made up.

use nova_desk::whence::Known;
use nova_model::{
    Came, Down, Given, GivenDay, Got, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms, SortedBy,
    ThingId,
};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Modifiers, NodeId, Pointer, PointerButton, ScrollPhase};

use super::memory::{Studio, counted, hint, shop};
use super::*;
use crate::control::Only;
use crate::tests::PUT_TOGETHER;

const DAY: Ms = 24 * 3_600_000;
const NAMES: &str = ".panel-place .panel-name";

/// It is about this project, and older than anything new.
fn of(studio: &mut Studio, project: &str, text: &str) -> MemoryId {
    let folder = format!("/work/{project}");
    studio.knows(text, 30 * DAY, |it| it.folder = Some(folder))
}

/// You, and three projects, by how much there is of each: nothing was used yet.
fn four(s: &mut Screen) {
    let mut studio = Studio::new(s);
    studio.knows("Short answers", 40 * DAY, |_| ());
    for project in ["Bakery", "Harbour", "Tea"] {
        of(&mut studio, project, &format!("Something of {project}"));
    }
    studio.comes(s);
    memory(s);
    s.until("four panels", |s| s.each(NAMES).len() == 4);
    s.run(400.0);
}

fn outside(studio: &mut Studio, text: &str) -> MemoryId {
    studio.knows(text, 9 * DAY, |it| {
        shop(it);
        it.came = Came::Outside { what: "a letter of a guest".into(), instead: None };
    })
}

fn place(s: &Screen, name: &str) -> NodeId {
    let all = s.all(".panel-place");
    all.into_iter().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap_or_else(|| panic!("{name} is there"))
}

fn middle(s: &mut Screen, name: &str) -> (f32, f32) {
    let node = place(s, name);
    let [x, y, w, h] = s.rect(node);
    (x + w / 2.0, y + h / 2.0)
}

fn lets_go(s: &mut Screen, (x, y): (f32, f32)) {
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(400.0);
}

/// "With one or two sentences Keep and Forget are in the panel itself, so nobody opens it for one press."
#[test]
fn what_waits_for_my_yes_is_decided_on_its_panel() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let (keeps, goes) = (outside(&mut studio, "Guests get an answer"), outside(&mut studio, "Deploy with force"));
    studio.comes(&mut s);
    memory(&mut s);
    let waits = ".of-waits";
    s.until("both wait", |s| s.each(&format!("{waits} .panel-asks button")) == ["Keep", "Forget", "Keep", "Forget"]);
    s.press(&format!("#panel-asks-{keeps} [data-does=keep]"));
    s.until("one counts now", |s| s.window.nova.desk.memory_of(keeps).is_some_and(|it| it.counts()));
    s.run(200.0);
    assert!(s.all("#panel-back").is_empty(), "nothing opened for it");
    assert_eq!(s.each(&format!("{waits} .panel-asks button")), ["Keep", "Forget"]);
    s.press(&format!("#panel-asks-{goes} [data-does=forget]"));
    s.until("the other is forgotten", |s| s.window.nova.desk.memories().len() == 1);
    s.run(200.0);
    // It was the last one there, and the way back stands where it stood.
    assert!(s.says(waits).contains("Deploy with force"), "{}", s.says(".knows-panels"));
    s.press(&format!("{waits} .need-undo"));
    s.until("it waits again", |s| s.each(&format!("{waits} .panel-asks button")) == ["Keep", "Forget"]);
    // The head of it still opens all of it.
    s.press(&format!("{waits} .panel-opens"));
    s.until("open", |s| !s.all("#panel-back").is_empty());
}

/// "An address in a source is only its place: and the whole address under the pointer and behind a press."
#[test]
fn an_address_that_was_read_is_only_its_place_until_one_asks() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let till = studio.session("The till");
    let whole = "https://harbour.example/orders/how-we-do-it";
    let id = studio.knows("Orders go there first", DAY, |it| {
        (it.from, it.came) = (Some(till), Came::Outside { what: whole.into(), instead: None });
    });
    studio.comes(&mut s);
    memory(&mut s);
    let (says, place) = (format!("#panel-asks-{id} em"), format!("#panel-asks-{id} .knows-place"));
    s.until("it waits", |s| !s.all(&says).is_empty());
    assert_eq!(s.says(&says), "Noted yesterday in The till, after it had read harbour.example");
    assert_eq!(hint(&s, &place).as_deref(), Some(whole));
    s.press(&place);
    s.run(100.0);
    assert!(s.says(&says).ends_with(whole), "{}", s.says(&says));
    assert!(s.all("#panel-back").is_empty(), "nothing opened for it");
}

/// In the drawing of 29 December each that waits has its two answers beside it, on the panel. So that the page stays one of
/// panels, the first four stand there, and the next one comes when one of them was answered.
#[test]
fn of_many_that_wait_four_are_answered_on_the_panel_and_the_rest_come_after_them() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let texts = ["Guests get an answer", "Deploy with force", "Rent is shared", "Cups are blue", "Tea is hot"];
    texts.into_iter().for_each(|it| _ = outside(&mut studio, it));
    studio.comes(&mut s);
    memory(&mut s);
    s.until("four", |s| s.all(".panel-asks [data-does=keep]").len() == 4);
    s.press_with(s.all(".panel-asks [data-does=keep]")[0], PointerButton::Primary);
    s.until("one counts", |s| s.window.nova.desk.memories().iter().filter(|it| it.counts()).count() == 1);
    s.run(200.0);
    assert_eq!(s.all(".panel-asks [data-does=keep]").len(), 4, "the fifth came up");
    s.press(".of-waits .panel-opens");
    s.until("each with its two answers", |s| s.all(".knows [data-does=keep]").len() == 4);
}

/// "A panel is taken and put somewhere else, and stays there."
#[test]
fn a_panel_is_taken_and_put_somewhere_else() {
    let mut s = Screen::new();
    four(&mut s);
    assert_eq!(s.each(NAMES)[0], "You");
    let last = s.each(NAMES)[3].clone();
    let (from, to, second) = (middle(&mut s, &last), middle(&mut s, "You"), s.each(NAMES)[1].clone());
    let was = s.rect(place(&s, "You"));
    s.carries(from, to);
    // It is itself in the hand, and the others make room for it before it is let go.
    let held = middle(&mut s, &last);
    assert!((held.0 - to.0).abs() < 2.0 && (held.1 - to.1).abs() < 2.0, "{held:?} under the hand at {to:?}");
    s.run(400.0);
    assert!(s.rect(place(&s, "You"))[0] > was[0] + 50.0, "it made room");
    lets_go(&mut s, to);
    assert_eq!(s.each(NAMES)[..3], [last.clone(), "You".into(), second], "and there it stands");
    assert_eq!(s.rect(place(&s, &last)), was);
    assert!(s.all("#panel-back").is_empty(), "it was no press");
    s.until("the engine has it", |s| s.window.nova.desk.sorted().is_some_and(|it| it.by == SortedBy::Hand));
    assert_eq!(s.says("#panels-by"), "Your order");
    // Away and back it stands as it was put.
    let order = s.each(NAMES);
    super::super::itself::inbox(&mut s.window.nova, Only::Library);
    s.run(100.0);
    memory(&mut s);
    s.run(100.0);
    assert_eq!(s.each(NAMES), order);
    // And a press is a press.
    s.press("#panel-0");
    s.until("open", |s| s.says("#panel-back .panel-name") == last);
}

#[test]
fn escape_puts_a_panel_back_and_so_does_its_own_place() {
    let mut s = Screen::new();
    four(&mut s);
    let (order, last) = (s.each(NAMES), s.each(NAMES)[3].clone());
    let (from, to) = (middle(&mut s, &last), middle(&mut s, "You"));
    s.carries(from, to);
    key(&mut s, Key::Escape);
    s.run(400.0);
    let now = middle(&mut s, &last);
    assert_eq!((now, s.each(NAMES)), (from, order.clone()));
    lets_go(&mut s, to);
    s.carries(from, to);
    s.carries(to, from);
    lets_go(&mut s, from);
    assert_eq!(s.each(NAMES), order);
    assert!(s.window.nova.desk.sorted().is_none(), "nothing was said to any computer");
    assert!(s.all("#panel-back").is_empty() && !s.all(".knows-panels").is_empty());
}

/// "The two on top stay on top." Since 29 December there is one: what is new has no panel of its own any more.
#[test]
fn what_waits_cannot_be_put_elsewhere_and_nothing_goes_over_it() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    outside(&mut studio, "Deploy with force");
    studio.knows("Short answers", DAY, |_| ());
    for project in ["Bakery", "Harbour"] {
        of(&mut studio, project, &format!("Something of {project}"));
    }
    studio.comes(&mut s);
    memory(&mut s);
    s.until("all", |s| s.each(NAMES).len() == 4);
    s.run(400.0);
    let order = s.each(NAMES);
    assert_eq!(order[0], "Waiting for your yes");
    let (waits, last) = (middle(&mut s, &order[0]), middle(&mut s, &order[3]));
    s.carries(waits, last);
    lets_go(&mut s, last);
    assert_eq!(s.each(NAMES), order);
    s.press("#panel-back, .rail-one.on");
    s.run(100.0);
    // Over the one on top the nearest place is one after it.
    let top = middle(&mut s, &order[0]);
    s.carries(last, top);
    lets_go(&mut s, top);
    assert_eq!(s.each(NAMES), [0, 1, 3, 2].map(|it| order[it].clone()));
}

/// "One small button at the right of the field: Used most, Newest, Name. Who sorted by hand sees Your order there as well." In the
/// drawing of 29 December "Picture, Words, Use" has that place and nothing else is on top, so it stands under the panels.
#[test]
fn a_small_button_sorts_them_and_my_own_order_is_kept_beside_it() {
    let mut s = Screen::new();
    four(&mut s);
    let ([_, y, _, h], [_, by, ..]) = (s.rect(s.one(".knows-panels")), s.rect(s.one("#panels-by")));
    assert!((y + h..y + h + 30.0).contains(&by), "under the panels");
    assert_eq!(s.says("#panels-by"), "Used most");
    let menu = |s: &mut Screen| {
        s.press("#panels-by");
        s.run(200.0);
        s.each(".pop:not(.closing) .mi")
    };
    let to = |s: &mut Screen, says: &str, order: [&str; 4]| {
        s.choose(says);
        s.until(says, |s| s.each(NAMES) == order);
        s.run(200.0);
    };
    let mine = ["Bakery", "You", "Harbour", "Tea"];
    assert_eq!(menu(&mut s), ["Used most", "Newest", "Name"]);
    to(&mut s, "Name", ["Bakery", "Harbour", "Tea", "You"]);
    s.window.nova.act(|d| d.put_panel(&Known::You, Some(&Known::Project("Harbour".into()))));
    s.until("by hand", |s| s.each(NAMES) == mine);
    assert_eq!(menu(&mut s), ["Your order", "Used most", "Newest", "Name"]);
    to(&mut s, "Name", ["Bakery", "Harbour", "Tea", "You"]);
    menu(&mut s);
    to(&mut s, "Your order", mine);
}

/// "Given 41 times in four weeks, most on Friday", to who cannot see. It said "Used" until the lead: "A screen reader hears
/// 'Used 41 times' where the page says 'Given'" (#731). The bars that said it went with the drawing of 29 December:
/// "no count and no bar". Whoever sees reads it in "Use".
#[test]
fn a_panel_and_its_wave_say_in_words_how_often_it_was_given() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let id = studio.knows("Short answers", 40 * DAY, |_| ());
    let now = studio.now;
    studio.comes(&mut s);
    memory(&mut s);
    let today = nova_desk::table::day_of(now, super::super::wall());
    let friday = (0..7).map(|back| today - back).find(|it| nova_desk::words::weekday(*it) == "Friday").unwrap();
    let day = |day, times| GivenDay { folder: None, day, times };
    let given = Given {
        of: vec![(id, 41)],
        days: vec![day(friday, 20), day(friday - 7, 11), day(friday - 1, 10)],
        ..Given::default()
    };
    counted(&mut s, &given);
    let says = "Given 41 times in four weeks, most on Friday";
    let attr = |s: &Screen, node, what: &str| s.window.ui.attr(node, what).and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(attr(&s, s.one("#panel-0"), "aria-label").unwrap(), format!("You, 1 sentence. {says}"));
    assert_eq!(s.says(".knows-panels"), "YouShort answers", "and nothing of it on the panel");
    s.press("#memory-use");
    s.run(300.0);
    assert_eq!(s.says(".memory-wave .wave-name"), "You41 times");
    let field = s.window.ui.query_all(".memory-wave [aria-label]").unwrap()[0];
    assert_eq!(attr(&s, field, "aria-label").unwrap(), format!("You. {says}"));
}

/// "The chosen one comes into view when the page opens", where the places stand beside each other.
#[test]
fn in_a_narrow_window_the_chosen_place_is_whole_in_sight() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(400.0, 900.0, 1.0);
    four(&mut s);
    let sees = |s: &mut Screen| {
        let ([x, _, w, _], [from, _, wide, _]) = (s.rect(s.one(".rail-one.on")), s.rect(s.one(".rail")));
        // Its ends fade, and what lies under that is not whole.
        assert!(x >= from && x + w <= from + wide - 24.0, "{x} and {w} wide, in {from} and {wide}");
    };
    sees(&mut s);
    // Also when it was wide until now.
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(200.0);
    s.window.ui.set_viewport(400.0, 900.0, 1.0);
    s.run(200.0);
    sees(&mut s);
}

/// The keys go through the panels as they stand, open one, and are at it again afterwards. With Alt they take it along.
#[test]
fn the_keys_go_through_the_panels_open_one_and_put_it_elsewhere() {
    let mut s = Screen::new();
    four(&mut s);
    let order = s.each(NAMES);
    let here = |s: &Screen| s.says(".panel-place.here .panel-name");
    key(&mut s, Key::Down);
    assert_eq!(here(&s), order[0]);
    key(&mut s, Key::Right);
    assert_eq!(here(&s), order[1]);
    key(&mut s, Key::Left);
    key(&mut s, Key::Down);
    assert_eq!(here(&s), order[2], "under the first of two stands the third");
    key(&mut s, Key::Right);
    assert_eq!(here(&s), order[3]);
    key(&mut s, Key::Enter);
    s.until("open", |s| !s.all("#panel-back").is_empty());
    assert_eq!(s.says("#panel-back .panel-name"), order[3]);
    key(&mut s, Key::Escape);
    s.run(100.0);
    assert_eq!((s.all("#panel-back").len(), here(&s)), (0, order[3].clone()), "back at the same");
    s.key(Key::Left, Modifiers { alt: true, ..Modifiers::default() });
    s.run(100.0);
    assert_eq!(s.each(NAMES), [&order[0], &order[1], &order[3], &order[2]].map(String::clone));
    assert_eq!(here(&s), order[3], "the keys go with it");
}

/// The lead, after the film: "Please let both glide there too, with the time that they have under the hand, and at once with
/// less motion. Three quick presses are three places."
#[test]
fn with_alt_and_an_arrow_both_glide_to_their_places() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    (0..7).for_each(|n| _ = of(&mut studio, &format!("Project {n}"), &format!("Something of {n}")));
    studio.comes(&mut s);
    memory(&mut s);
    s.until("all", |s| s.each(NAMES).len() == 7);
    s.run(400.0);
    let names = s.each(NAMES);
    // No time goes by with it.
    let press = |s: &mut Screen, key: Key| {
        let (mods, physical) = (Modifiers { alt: true, ..Modifiers::default() }, Default::default());
        s.does(InputEvent::KeyDown { key, mods, repeat: false, physical });
        s.does(InputEvent::KeyUp { key, mods, physical });
    };
    let x = |s: &mut Screen, name: &str| s.rect(place(s, name))[0];
    let (one, two) = (names[0].clone(), names[1].clone());
    let (from, to) = (x(&mut s, &one), x(&mut s, &two));
    key(&mut s, Key::Down);
    press(&mut s, Key::Right);
    s.frame();
    assert_eq!(s.each(NAMES)[..2], [two.clone(), one.clone()], "it is there at once");
    assert!(
        x(&mut s, &one) < to - 20.0 && x(&mut s, &two) > from + 20.0,
        "and one sees both on their way: {} {}, {from} {to}",
        x(&mut s, &one),
        x(&mut s, &two)
    );
    s.run(32.0);
    let half = x(&mut s, &one);
    assert!(half > from + 20.0, "{half}");
    // Pressed again on the way, it goes on from where one sees it.
    press(&mut s, Key::Right);
    s.frame();
    assert!((x(&mut s, &one) - half).abs() < (to - from) / 2.0, "{half} and then {}", x(&mut s, &one));
    s.run(600.0);
    assert_eq!(s.each(NAMES)[2], one);
    press(&mut s, Key::Left);
    press(&mut s, Key::Left);
    press(&mut s, Key::Right);
    s.run(600.0);
    assert_eq!(s.each(NAMES)[..3], [two.clone(), one.clone(), names[2].clone()]);
    assert_eq!((x(&mut s, &two), x(&mut s, &one)), (from, to), "each at rest in its place");
    assert!(s.all(".in-the-hand").is_empty());
    s.window.ui.set_reduced_motion(true);
    press(&mut s, Key::Left);
    s.frame();
    assert_eq!((x(&mut s, &one), x(&mut s, &two)), (from, to), "at once");
}

/// Whoever put one down by hand goes on by key from there.
#[test]
fn after_the_hand_the_keys_go_on_from_the_panel_that_was_put_down() {
    let mut s = Screen::new();
    four(&mut s);
    let names = s.each(NAMES);
    let (from, to) = (middle(&mut s, &names[2]), middle(&mut s, &names[3]));
    s.carries(from, to);
    lets_go(&mut s, to);
    assert_eq!(s.each(NAMES), [0, 1, 3, 2].map(|it| names[it].clone()));
    let alt = Modifiers { alt: true, ..Modifiers::default() };
    s.key(Key::Left, alt);
    s.run(100.0);
    assert_eq!(s.says(".panel-place.here .panel-name"), names[2]);
    // One ring, at the one that the keys are at.
    assert!(s.window.ui.focused().is_none_or(|it| s.window.ui.closest(it, ".panel-place").is_none()));
    assert_eq!(s.each(NAMES), names);
    key(&mut s, Key::Down);
    assert_eq!(s.says(".panel-place.here .panel-name"), names[3]);
    s.key(Key::Left, alt);
    s.run(100.0);
    assert_eq!(s.each(NAMES), [0, 1, 3, 2].map(|it| names[it].clone()));
}

/// Far down in the list one is opened from its beginning, and back one is where one was.
#[test]
fn a_panel_opens_at_its_beginning_and_back_one_is_where_one_was() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    for n in 0..30 {
        of(&mut studio, &format!("Project {n:02}"), &format!("Something of {n}"));
    }
    studio.comes(&mut s);
    memory(&mut s);
    // Nine stand there, and one press shows the rest.
    s.until("nine", |s| s.each(NAMES).len() == 9 && s.says("#panels-more") == "21 more");
    let more = s.one("#panels-more");
    s.window.ui.scroll_into_view(more, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    s.press("#panels-more");
    s.until("all", |s| s.each(NAMES).len() == 30 && s.all("#panels-more").is_empty());
    s.run(300.0);
    let last = s.each(NAMES)[29].clone();
    let node = place(&s, &last);
    s.window.ui.scroll_into_view(node, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    let was = s.rect(place(&s, &last))[1];
    let at = middle(&mut s, &last);
    s.press_at(at.0, at.1, PointerButton::Primary);
    s.until("open", |s| !s.all("#panel-back").is_empty());
    s.run(300.0);
    let [_, top, ..] = s.rect(s.one("#panel-back"));
    assert!((0.0..300.0).contains(&top), "{top}");
    s.press("#panel-back");
    s.run(300.0);
    assert!((s.rect(place(&s, &last))[1] - was).abs() < 1.0);
}

/// "Beside them the cards of its moments." What came is taken away there line by line or whole, and comes back.
#[test]
fn what_came_is_taken_back_from_its_moment_and_comes_back() {
    const TEXTS: [&str; 3] = ["Mint is out", "Oolong is new", "We ship on Tuesdays"];
    let mut s = Screen::new();
    s.window.nova.act(|d| TEXTS.iter().for_each(|it| _ = d.remember(0, it, Some("/work/shop".into()))));
    let there = |s: &Screen| s.window.nova.desk.memories().len();
    s.until("three", |s| there(s) == 3);
    memory(&mut s);
    super::memory::panel(&mut s, "shop");
    let words = ".moment.first .moment-words";
    s.until("its moment", |s| s.each(words) == TEXTS);
    assert_eq!(s.says(".moment.first .moment-says"), "TodayYou");
    assert_eq!(s.says("#moment-all"), "Remove");
    s.press_with(s.all(".moment-goes")[1], PointerButton::Primary);
    s.until("one is gone", |s| there(s) == 2 && s.all(".moment [data-does=again]").len() == 1);
    assert!(s.window.nova.desk.memories().iter().all(|it| it.text != TEXTS[1]));
    assert_eq!(s.says("#moment-all"), "Remove");
    s.press(".moment [data-does=again]");
    s.until("it is there again", |s| there(s) == 3 && s.says("#moment-all") == "Remove");
    s.press("#moment-all");
    // The panel stays, or nobody could undo it.
    s.until("all are gone", |s| there(s) == 0 && s.says("#moment-all") == "Undo");
    s.press("#moment-all");
    s.until("all are there again", |s| there(s) == 3);
    // What I forget myself leaves no word there.
    let id = s.window.nova.desk.memories().iter().find(|it| it.text == TEXTS[0]).unwrap().id;
    s.window.nova.act(|d| d.forget_memory(id));
    s.until("its line went", |s| s.each(words) == TEXTS[1..]);
}

fn moments(s: &Screen, by: ThingId) -> Vec<Moment> {
    let (now, folder) = (s.window.nova.desk.now(), Some("/work/shop".to_owned()));
    let added = |text: &str| MomentChange::Added { id: MemoryId::new(), text: text.into() };
    let was = "The shop opens at ten".to_owned();
    let changed = MomentChange::Changed { id: MemoryId::new(), was, text: "The shop opens at nine".into() };
    let gone = MomentChange::Gone { id: MemoryId::new(), text: "Sundays are quiet".into() };
    let all = [
        (0, MomentBy::Person, vec![added("Oolong is new")]),
        (3, MomentBy::Session(by), vec![changed, gone]),
        (20, MomentBy::Session(ThingId::new()), vec![added("Cakes come from next door")]),
        (50, MomentBy::Person, vec![MomentChange::Unknown(serde_json::json!({"later": 1}))]),
    ];
    let one = |(ago, by, did): (Ms, MomentBy, Vec<MomentChange>)| Moment {
        id: MomentId::new(),
        at: now - ago * DAY,
        by,
        folder: folder.clone(),
        did: (0..).zip(did).map(|(n, change)| MomentLine { n, change, back: false }).collect(),
        until: (ago < 30).then_some(now + DAY),
    };
    all.into_iter().map(one).collect()
}

/// The older ones lie behind it, and a press, an arrow or the wheel brings the next one. In a narrow window they stand at the
/// lower end, and the sentences go under them: in the drawing of 29 December there is no button for them.
#[test]
fn older_moments_lie_behind_the_newest() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let till = studio.session("The till");
    (0..12).for_each(|n| _ = of(&mut studio, "shop", &format!("Shelf {n} is dry")));
    studio.comes(&mut s);
    memory(&mut s);
    let all = moments(&s, till);
    super::memory::panel(&mut s, "Shop");
    s.window
        .nova
        .act(|d| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Ok(Got::Moments(all.clone())) })));
    s.run(400.0);
    let words = |s: &Screen| s.each(".moment.first .moment-words");
    let tells = |s: &Screen| s.says(".moment.first .moment-says");
    assert_eq!((s.all(".moment").len(), words(&s)), (4, vec!["Oolong is new".to_owned()]));
    // They stand beside the sentences.
    let [x, .., high] = s.rect(s.one(".moments"));
    let [left, _, wide, _] = s.rect(s.all(".knows")[0]);
    assert!(left + wide <= x && high > 60.0, "{left} {wide} {x} {high}");
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.still_at(&format!("moments-{look}"), 1440.0, 900.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    key(&mut s, Key::Right);
    s.run(400.0);
    assert!(tells(&s).ends_with("The till"), "{}", tells(&s));
    assert_eq!(words(&s), ["The shop opens at nine", "Sundays are quiet"]);
    assert_eq!(
        (s.says(".moment.first .moment-was"), s.says("#moment-all")),
        ("The shop opens at ten".into(), "Remove".into())
    );
    // Of a session that is gone nothing is said, and what has another end than now is only read.
    s.press(".moment:not(.first) .moment-head[data-n=\"2\"]");
    s.run(400.0);
    assert_eq!(words(&s), ["Cakes come from next door"]);
    assert!(!tells(&s).contains("gone"), "{}", tells(&s));
    key(&mut s, Key::Right);
    s.run(400.0);
    assert!(
        s.says(".moment.first").contains("Update Nova") && s.all("#moment-all").is_empty(),
        "{}",
        s.says(".moment.first")
    );
    key(&mut s, Key::Right);
    key(&mut s, Key::Left);
    s.run(400.0);
    assert_eq!(words(&s), ["Cakes come from next door"], "the last one is the last one");
    let turn = |s: &mut Screen, dy: f32| {
        let (x, y) = s.middle(s.one(".moment.first"));
        let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
        s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods });
        s.run(400.0);
    };
    turn(&mut s, 30.0);
    assert_eq!(words(&s), ["Cakes come from next door"], "half a turn is none");
    turn(&mut s, -70.0);
    assert_eq!(words(&s), ["The shop opens at nine", "Sundays are quiet"]);
    turn(&mut s, 70.0);
    assert_eq!(words(&s), ["Cakes come from next door"]);
    // Narrow, both are in sight.
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    s.run(300.0);
    let ([_, top, _, high], [_, first, ..]) = (s.rect(s.one(".moments")), s.rect(s.all(".knows")[0]));
    assert!(first < top - 100.0 && top + high <= 900.0, "{first} {top} {high}");
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.still_at(&format!("moments-shown-{look}"), 480.0, 900.0);
    }
    key(&mut s, Key::Escape);
    s.until("all panels", |s| !s.all(NAMES).is_empty());
}

/// One of before that knows of no moments: the sentences have the page as before.
#[test]
fn without_moments_the_sentences_have_the_panel() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    of(&mut studio, "shop", "Mint is out");
    outside(&mut studio, "Deploy with force");
    studio.comes(&mut s);
    memory(&mut s);
    super::memory::panel(&mut s, "Shop");
    let no = nova_model::No { code: nova_model::NoCode::Invalid, words: "Update Nova there.".into() };
    s.window.nova.act(|d| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Err(no.clone()) })));
    s.run(300.0);
    assert!(s.all(".moments").is_empty());
    s.press("#panel-back");
    s.until("all", |s| !s.all(".of-waits .panel-opens").is_empty());
    s.press(".of-waits .panel-opens");
    s.run(300.0);
    assert!(s.all(".moments").is_empty(), "what waits is only answered");
}

/// So long takes a picture while one scrolls through so many: the half of them and the 95th of a hundred.
fn scrolls(panels: usize, sentences: usize) -> [f64; 2] {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    for n in 0..sentences {
        let (project, long) =
            (format!("Project {:02}", n % panels), "The page has to be read in the train, ".repeat(2));
        of(&mut studio, &project, &format!("{long}as in part {n}"));
    }
    let today = nova_desk::table::day_of(studio.now, super::super::wall());
    let day = |n: usize| {
        let folder = Some(format!("/work/Project {:02}", n % panels));
        GivenDay { folder, day: today - (n / panels) as i64, times: 1 + (n * 7 % 11) as u64 }
    };
    let given = Given { of: vec![], days: (0..panels * 28).map(day).collect(), ..Given::default() };
    studio.comes(&mut s);
    memory(&mut s);
    counted(&mut s, &given);
    // So low that three can be scrolled as well.
    s.window.ui.set_viewport(1440.0, 420.0, 2.0);
    // Two seconds after it began Nova looks once whether it is set up. That is not of the scrolling.
    s.run(3_000.0);
    let page = s.one(".inbox-all.centre-scroll");
    let (x, y) = s.middle(page);
    crate::news::CAME.set(Some(Default::default()));
    let mut took = vec![];
    for n in 0..240 {
        let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
        let dy = if n % 20 < 10 { 1.0 } else { -1.0 } * if n < 120 { 24.0 } else { 400.0 };
        let it = s.moment_of(|s| {
            s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods })
        });
        took.push(it.works);
    }
    let came = crate::news::CAME.take();
    assert!(came.as_ref().is_none_or(|it| it.is_empty()), "nothing is drawn again for it: {came:?}");
    took.sort_by(f64::total_cmp);
    [took[120], took[227]]
}

/// "40 panels and 300 sentences scroll as smoothly as three."
#[test]
fn forty_panels_scroll_like_three() {
    let ([half, few], [middle, many]) = (scrolls(3, 24), scrolls(40, 300));
    let says = format!(
        "3 panels with 24 sentences: p50 {half:.2} ms, p95 {few:.2} ms; 40 with 300: p50 {middle:.2} ms, p95 {many:.2} ms"
    );
    println!("{says}");
    crate::tests::notes("panels-forty", &says);
    assert!(many < (few * 2.0).max(8.0), "{says}");
}

/// Two thousand sentences of forty projects, or of one. 300 say which session they come from.
fn knows_much(s: &mut Screen, projects: usize) -> Given {
    let mut studio = Studio::new(s);
    let sessions: Vec<_> = (0..30).map(|n| studio.session(&format!("Session {n:02}"))).collect();
    for n in 0..2_000 {
        let text = format!("{}as in part {n}", "The page has to be read in the train, ".repeat(2));
        studio.knows(&text, 30 * DAY + n as Ms * 60_000, |it| {
            it.folder = Some(format!("/work/Project {:02}", n % projects));
            if n < 300 {
                (it.from, it.learned) = (Some(sessions[n % 30]), true);
            }
        });
    }
    let today = nova_desk::table::day_of(studio.now, super::super::wall());
    let day = |n: usize| {
        let folder = Some(format!("/work/Project {:02}", n % projects));
        GivenDay { folder, day: today - (n / projects) as i64, times: 1 + (n * 7 % 11) as u64 }
    };
    studio.comes(s);
    Given { of: vec![], days: (0..projects * 28).map(day).collect(), ..Given::default() }
}

/// The longest picture until all stands, and how long all of them worked. In ms.
fn stands(s: &mut Screen, does: impl FnOnce(&mut Screen)) -> [f64; 2] {
    let mut took = vec![s.moment_of(does)];
    took.extend((0..40).map(|_| s.moment_of(|_| ())));
    let each = took.iter().map(|it| it.works);
    [each.clone().fold(0.0, f64::max), each.sum()]
}

/// With 2,000 sentences: how many panels it opens with, and how long until it stands. Asked for by hand.
#[test]
#[ignore]
fn how_long_memory_takes_to_open() {
    let mut says = String::new();
    for projects in [40, 7, 1] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let given = knows_much(&mut s, projects);
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        s.window.nova.act(|d| d.go(View::Control));
        s.run(1_000.0);
        let opens = |s: &mut Screen| stands(s, |s| super::super::itself::knows(&mut s.window.nova));
        let [first, all] = opens(&mut s);
        let panels = s.all(".panel-place").len();
        counted(&mut s, &given);
        s.run(1_000.0);
        let [one, one_all] = stands(&mut s, |s| s.press("#panel-0"));
        let rows = s.all("[id^=\"knows-\"]").len();
        s.press("#panel-back");
        s.run(400.0);
        s.window.nova.act(|d| d.go(View::Control));
        s.press("#new-tab");
        s.run(1_000.0);
        let [again, again_all] = opens(&mut s);
        says += &format!(
            "{projects} projects, 2000 sentences: {panels} panels, first {first:.1} ms (all {all:.1}), again {again:.1} ms (all {again_all:.1}); one panel opens in {one:.1} ms (all {one_all:.1}), {rows} rows made\n"
        );
    }
    println!("{says}");
    crate::tests::notes("memory-opens", &says);
}

/// What is alive in the heap, in bytes: all pieces, and the large ones that stand alone.
#[cfg(target_os = "linux")]
fn alive() -> usize {
    /// `struct mallinfo2` of the C library.
    #[repr(C)]
    struct Info([usize; 10]);
    unsafe extern "C" {
        fn mallinfo2() -> Info;
    }
    // SAFETY: it only counts.
    let Info(it) = unsafe { mallinfo2() };
    it[7] + it[4]
}

/// "What the window holds more after it, and whether all of that is gone a minute after one left the page. The mend when it is
/// more than 5 MB."
#[cfg(target_os = "linux")]
#[test]
fn two_thousand_sentences_make_the_window_hardly_heavier() {
    let mb = |now: usize, before: usize| (now as f64 - before as f64) / 1e6;
    let mut says = String::new();
    let mut most = 0.0_f64;
    for projects in [40, 7, 1] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let empty = alive();
        let given = knows_much(&mut s, projects);
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        // Another page was there, so that what is made once for all of them is no part of it.
        s.window.nova.act(|d| d.go(View::Control));
        s.run(1_000.0);
        s.press("#new-tab");
        s.run(1_000.0);
        s.jump(61.0);
        let before = alive();
        memory(&mut s);
        counted(&mut s, &given);
        s.run(1_000.0);
        let page = alive();
        s.press("#panel-0");
        s.run(1_000.0);
        let panel = alive();
        let (x, y) = s.middle(s.one(".inbox-all.centre-scroll"));
        for _ in 0..200 {
            let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
            s.does(InputEvent::Wheel { x, y, dx: 0.0, dy: -400.0, precise: true, phase, momentum: phase, mods });
            s.frame();
        }
        let read = alive();
        s.press("#new-tab");
        s.run(1_000.0);
        s.jump(61.0);
        s.run(1_000.0);
        let [known, page, panel, read, later] =
            [mb(before, empty), mb(page, before), mb(panel, before), mb(read, before), mb(alive(), before)];
        most = [most, page, panel, read, later].into_iter().fold(0.0, f64::max);
        says += &format!(
            "{projects} projects, 2000 sentences: what the desk knows {known:.2} MB. More than before: the page {page:.2}, one panel open {panel:.2}, read to its end {read:.2}, a minute after it was left {later:.2} MB\n"
        );
    }
    println!("{says}");
    crate::tests::notes("memory-holds", &says);
    assert!(most < 5.0, "{says}");
}

/// To put them together, all sentences are looked at. So it is done once for a picture and not for each of its parts.
#[test]
fn the_panels_are_put_together_once_for_a_picture() {
    let mut s = Screen::new();
    let given = knows_much(&mut s, 40);
    memory(&mut s);
    counted(&mut s, &given);
    s.run(1_000.0);
    assert_eq!(s.all(".panel-place").len(), 9);
    super::super::change(&mut s.window.nova, |page, _| page.all_panels = true);
    s.run(200.0);
    assert_eq!(s.all(".panel-place").len(), 40);
    // Each has its name and at most nine sentences.
    let boxes = s.all(".knows-panels *").len();
    assert!(boxes <= 40 * 16, "{boxes} boxes for 40 panels");
    // Something changed, so all of the page is drawn again.
    let again = |s: &mut Screen| {
        PUT_TOGETHER.set(0);
        super::super::change(&mut s.window.nova, |_, _| ());
        s.frame();
        PUT_TOGETHER.get()
    };
    assert_eq!(again(&mut s), 1);
    s.press("#panel-0");
    s.run(1_000.0);
    assert_eq!(again(&mut s), 1, "of one that is open");
    // It has fifty, and only those near the sight are made.
    let made = s.all("[id^=\"knows-\"]").len();
    assert!((5..46).contains(&made), "{made} rows are made");
}

/// What stands in the drawings of 29 December (docs/ideas/memory), so that a picture can be laid beside them: the name, how
/// often it was given, and its sentences, what was given most first. All of it is made up.
const DRAWN: [(&str, u64, &[&str]); 9] = [
    (
        "How you like things",
        160,
        &[
            "Short answers, the result first",
            "Never send a letter without asking",
            "Prices with tax, always",
            "Tests before a page goes online",
            "No calls before ten",
            "Dates as 4 January, not 01/04",
            "One picture is better than a long text",
            "No exclamation marks in letters",
            "Newsletters can wait until Sunday",
        ],
    ),
    (
        "Tea shop",
        80,
        &[
            "Green tea sells best, 214 cups a day",
            "Order again when fewer than 12 are left",
            "The supplier in Hamburg delivers on Tuesdays",
            "The shop closes at six, on Sundays at four",
            "Orders are written on Mondays",
            "Mint is out of season until April",
            "Oolong is new, and people ask for it",
            "Cake sells with every third cup",
            "The price list goes out in March and September",
        ],
    ),
    (
        "You",
        76,
        &[
            "Runs a small tea shop with two people",
            "Works Monday to Thursday, Fridays are for the shop",
            "Writes in English, talks to suppliers in German",
            "Is away from 3 to 10 January",
        ],
    ),
    (
        "The till",
        74,
        &[
            "Built with Rust, the page with plain HTML",
            "Every sale is written down before it is shown",
            "Tests: cargo test, then the page by hand",
            "Runs on the Studio, port 8080",
        ],
    ),
    (
        "New website",
        36,
        &[
            "Four words at most in a heading",
            "Opens in under one second",
            "The front is dark blue with a gold sun",
            "German first, English behind a switch",
        ],
    ),
    ("Taxes", 26, &["Quarterly, the next one is due 10 January", "Receipts are in the folder Papers"]),
    ("Letters", 25, &["Suppliers get an answer the same day", "Ends with kind words and the first name"]),
    ("Trip to Oslo", 22, &["Three nights, not more than 1,000 a night", "Near the harbour, with breakfast"]),
    (
        "New counter",
        18,
        &["Oak, oiled, 3.20 m long", "Must stand before the first of March", "The old one goes to a school"],
    ),
];

/// Fourteen more of somebody who has much to do, one with a long name, for the pictures. Made up as well.
const MORE: [(&str, &[&str]); 14] = [
    ("The till", &["Every sale is written down before it is shown", "Runs on the Studio, port 8080"]),
    ("New website", &["Four words at most in a heading", "The front is dark blue with a gold sun", "German first"]),
    ("Taxes", &["Quarterly, the next one is due 10 January"]),
    (
        "Tasting evenings with the hotels by the harbour, spring and summer",
        &[
            "Twelve guests at most",
            "Four teas and one cake",
            "Tuesdays only",
            "The hotel sends the names a week before",
        ],
    ),
    ("Trip to Oslo", &["Near the harbour, with breakfast", "Three nights"]),
    (
        "New counter",
        &["Oak, oiled, 3.20 m long", "Must stand before the first of March", "The old one goes to a school"],
    ),
    ("Letters", &["Ends with kind words and the first name"]),
    ("Tea of the month", &["Never the same region twice in a row", "The picture is taken by daylight"]),
    ("Stock", &["Counted on the last evening of the month"]),
    ("Deliveries", &["Not before eight, the street is closed until then", "Tins stand upright"]),
    ("Garden tables", &["Six, and one of them for a wheelchair", "Out from April to October"]),
    ("Photos", &["No people without a yes from them"]),
    ("Recipes", &["Water at 80 degrees for green tea", "Weights in grams"]),
    ("Music", &["Quiet until noon", "Nothing with words"]),
];

/// All of that, as another computer of the person knows it. `more`: so many projects with one sentence after them.
fn drawn_then(s: &mut Screen, more: usize) {
    let mut studio = Studio::new(s);
    let now = studio.now;
    let sessions = ["What sold", "Stock", "Letters to Hamburg", "A walk through the shop"].map(|it| studio.session(it));
    let today = nova_desk::table::day_of(now, super::super::wall());
    let mut given = Given::default();
    let mut all: Vec<_> = DRAWN.map(|(name, times, texts)| (name.to_owned(), times, texts)).into();
    all.extend((0..more).map(|n| (format!("Project {n:02}"), 9, &["Nothing special"][..])));
    let mut tea = vec![];
    for (n, (name, times, texts)) in all.iter().enumerate() {
        let folder = (*name != "You").then(|| format!("/work/{name}"));
        for (at, text) in texts.iter().enumerate() {
            let id = studio.knows(text, (30 + n + at) as Ms * DAY, |it| {
                it.folder = folder.clone();
                (it.from, it.learned) = (Some(sessions[at % 2]), true);
                (it.used, it.by) = (now - (at as Ms + 1) * 3_600_000, Some(sessions[1]));
            });
            if name == "Tea shop" {
                tea.push(id);
            }
            // The last ones nobody needs any more.
            let part = times * (texts.len() - at) as u64 * 2 / (texts.len() * (texts.len() + 1)) as u64;
            given.of.push((id, if at < 8 { part.max(1) } else { 0 }));
        }
        // It comes and goes, each in its own way.
        let wave = |day: usize| {
            let at = day as f64;
            let one = |mid: f64, wide: f64| (-((at - mid) / wide).powi(2)).exp();
            let n = n as f64;
            one(3.0 + n * 0.7, 2.0)
                + 0.7 * one(11.0 + (n * 3.0) % 5.0, 1.8)
                + one(18.0 + (n * 2.0) % 4.0, 2.3)
                + 0.9 * one(27.0, 2.0)
        };
        let whole: f64 = (0..28).map(wave).sum();
        for day in 0..28 {
            let times = (wave(day) / whole * *times as f64).round() as u64;
            if times > 0 {
                given.days.push(GivenDay { folder: folder.clone(), day: today - 27 + day as i64, times });
            }
        }
    }
    let agents = [("claude", 212), ("codex", 119), ("devin", 67), ("antigravity", 52), ("grok", 41), ("omp", 27)];
    given.since = Some(0);
    given.agents = agents.map(|(name, times)| (name.to_owned(), times)).into();
    studio.comes(s);
    memory(s);
    counted(s, &given);
    let added = |at: usize| MomentChange::Added { id: tea[at], text: DRAWN[1].2[at].into() };
    let was = "Black tea sells best".to_owned();
    let changed = MomentChange::Changed { id: tea[0], was, text: DRAWN[1].2[0].into() };
    let all = [
        (0, MomentBy::Session(sessions[0]), vec![added(6), changed, added(7)]),
        (1, MomentBy::Session(sessions[1]), vec![added(1)]),
        (8, MomentBy::Person, vec![added(3)]),
        (15, MomentBy::Session(sessions[0]), vec![added(2)]),
        (21, MomentBy::Session(sessions[2]), vec![added(5)]),
        (28, MomentBy::Session(sessions[3]), vec![added(4)]),
        (33, MomentBy::Session(sessions[3]), vec![added(8)]),
    ];
    MOMENTS.set(all.into_iter().map(|(ago, by, did)| came(now - ago * DAY, by, did, Some("/work/Tea shop"))).collect());
    s.run(400.0);
}

thread_local! {
    /// What the other computer answers when it is asked when something came.
    static MOMENTS: std::cell::RefCell<Vec<Moment>> = const { std::cell::RefCell::new(vec![]) };
}

fn came(at: Ms, by: MomentBy, did: Vec<MomentChange>, folder: Option<&str>) -> Moment {
    let did = (0..).zip(did).map(|(n, change)| MomentLine { n, change, back: false }).collect();
    Moment { id: MomentId::new(), at, by, folder: folder.map(Into::into), did, until: Some(at + 60 * DAY) }
}

fn answers(s: &mut Screen) {
    let all = MOMENTS.with_borrow(|it| it.clone());
    s.window
        .nova
        .act(|d| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Ok(Got::Moments(all.clone())) })));
    s.run(400.0);
}

/// The three pictures for the owner, and the same page smaller. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_the_page_of_29_december() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    let sizes = [1440.0, 900.0, 480.0];
    let each = |s: &mut Screen, name: &str| {
        for look in ["night", "black", "dusk"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for wide in sizes {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(400.0);
                s.shots(&format!("43-{name}-{look}"), &[(wide, 900.0)], 400.0);
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
    };
    each(&mut s, "1-page");
    super::memory::panel(&mut s, "Tea shop");
    answers(&mut s);
    each(&mut s, "2-open");
    s.press_with(s.all(".knows-says")[2], PointerButton::Primary);
    each(&mut s, "3-one");
    s.instead(&"Black tea sells best on a cold day, and green tea on a warm one. ".repeat(5));
    each(&mut s, "9-too-long");
    key(&mut s, Key::Escape);
    s.press_with(s.all(".knows [data-does=forget]")[8], PointerButton::Primary);
    s.press("#panel-back");
    each(&mut s, "10-forgot");
    s.until("what went is over", |s| s.all(".need-undo").is_empty());
    s.press("#memory-words");
    each(&mut s, "4-words");
    s.press("#memory-use");
    each(&mut s, "5-use");
    // What waits, more than nine, one under the pointer, low and very wide.
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    outside(&mut studio, "Guests who write in the evening get an answer in the morning, and a very short one at once");
    outside(&mut studio, "Letters from hotels go to the front of the queue");
    MORE.iter().for_each(|(name, texts)| texts.iter().for_each(|text| _ = of(&mut studio, name, text)));
    studio.comes(&mut s);
    memory(&mut s);
    s.run(400.0);
    each(&mut s, "6-waits");
    let end = s.one("#panels-more");
    s.window.ui.scroll_into_view(end, stencil_ui::ScrollBlock::Center);
    each(&mut s, "7-foot");
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    answers(&mut s);
    let (x, y) = s.middle(s.all(".knows-says")[3]);
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    for (wide, high) in [(1440.0, 900.0), (1900.0, 1000.0), (1440.0, 560.0), (700.0, 560.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        s.shots(&format!("43-8-size-{high}"), &[(wide, high)], 400.0);
    }
}

/// The drawing of 29 December: "two in the first row, three in the second, four in all after them", most given first and widest,
/// at 1440 as at 900 and 480. No sign, no number and no bar on any of them.
#[test]
fn the_panels_stand_in_rows_what_was_given_most_first_and_widest() {
    let mut s = Screen::new();
    drawn_then(&mut s, 12);
    let names: Vec<_> = DRAWN.iter().map(|it| it.0.to_owned()).collect();
    assert_eq!(s.each(NAMES), names);
    assert_eq!(s.says("#panels-more"), "12 more");
    let rows = |s: &mut Screen| {
        let all: Vec<_> = s.all(".panel-place").into_iter().map(|it| s.rect(it)).collect();
        let mut rows: Vec<Vec<[f32; 4]>> = vec![];
        for it in all {
            match rows.last_mut().filter(|row| (row[0][1] - it[1]).abs() < 1.0) {
                Some(row) => row.push(it),
                None => rows.push(vec![it]),
            }
        }
        rows
    };
    let all = rows(&mut s);
    assert_eq!(all.iter().map(|it| (it.len(), it[0][3])).collect::<Vec<_>>(), [(2, 304.0), (3, 238.0), (4, 164.0)]);
    let [from, _, wide, _] = s.rect(s.one(".knows-panels"));
    for row in &all {
        assert!(row.windows(2).all(|it| it[0][2] >= it[1][2] - 0.1), "{row:?}");
        let last = row.last().unwrap();
        assert!((row[0][0] - from).abs() < 1.0 && (last[0] + last[2] - from - wide).abs() < 1.5, "{row:?} in {wide}");
    }
    assert!(all[0][0][2] > all[0][1][2] + 20.0, "{all:?}");
    for (wide, beside) in [(900.0, vec![1, 2, 2, 2, 2]), (480.0, vec![1; 9])] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        assert_eq!(rows(&mut s).iter().map(Vec::len).collect::<Vec<_>>(), beside, "at {wide}");
    }
    let of = |what: &str| s.window.ui.query_all(&format!(".knows-panel {what}")).unwrap().len();
    assert_eq!((of("svg"), of(".digits"), of("[style*=color]")), (0, 0, 0));
}

/// "It just looks super dense": a panel says what matters most and leaves room around it. All of it is one press away.
#[test]
fn a_panel_says_a_few_sentences_and_all_of_them_when_it_is_open() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    let says = |s: &Screen| -> Vec<usize> {
        let all = s.all(".panel-place").into_iter();
        all.map(|it| s.window.ui.query_all_in(it, ".panel-says > span").unwrap().len()).collect()
    };
    assert_eq!(says(&s), [4, 4, 2, 2, 2, 1, 1, 1, 1]);
    // None of them is cut off by the end of its panel.
    for place in s.all(".panel-place") {
        let [_, y, _, high] = s.rect(place);
        for it in s.window.ui.query_all_in(place, ".panel-says > span").unwrap() {
            let [_, top, _, its] = s.rect(it);
            assert!(top + its <= y + high, "{}", s.window.ui.text_content(it));
        }
    }
    super::memory::panel(&mut s, "Tea shop");
    assert_eq!(s.all(".knows-says").len(), 9);
}

/// Nine projects with four sentences each, of so many letters.
fn long(studio: &mut Studio, letters: impl Fn(usize) -> usize) {
    for project in 0..9 {
        for n in 0..4 {
            let text = format!("Number {n} of {project} says that {}", "the tea is packed in tins and ".repeat(10));
            of(studio, &format!("Project {project}"), text[..letters(project)].trim_end());
        }
    }
}

/// A sentence has up to 300 letters. However long they are, each on a panel ends over the part that fades, in every row.
#[test]
fn long_sentences_end_before_the_end_of_their_panel() {
    const FADES: f32 = 28.0;
    let mut wrong = vec![];
    for letters in [120, 300] {
        let mut s = Screen::new();
        let mut studio = Studio::new(&s);
        long(&mut studio, |_| letters);
        studio.comes(&mut s);
        memory(&mut s);
        s.until("nine panels", |s| s.all(".panel-place").len() == 9);
        for wide in [1440.0, 900.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            let mut many = vec![];
            for (n, place) in s.all(".panel-place").into_iter().enumerate() {
                let [_, y, _, high] = s.rect(place);
                let all = s.window.ui.query_all_in(place, ".panel-says > span").unwrap();
                many.push(all.len());
                // Under the words of the last one lies only its own room.
                let [_, top, _, its] = s.rect(*all.last().unwrap());
                let over = top + its - 10.0 - (y + high - FADES);
                if over > 0.0 {
                    wrong.push(format!("{letters} letters at {wide}, panel {n}: {over} too low"));
                }
            }
            if many != [4, 4, 2, 2, 2, 1, 1, 1, 1] {
                wrong.push(format!("{letters} letters at {wide}: {many:?} sentences"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same long ones, to be looked at. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_long_sentences_on_panels() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    long(&mut studio, |project| [120, 300][project % 2]);
    studio.comes(&mut s);
    memory(&mut s);
    for look in ["night", "black", "dusk"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (900.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.shots(&format!("long-{look}"), &[(wide, high)], 400.0);
        }
    }
    let mut s = Screen::new();
    memory(&mut s);
    s.shots("nothing-yet", &[(1440.0, 900.0), (480.0, 800.0)], 400.0);
}

/// "Seen as Picture, Words, Use": how one looks at it is kept, and all waves have one measure.
#[test]
fn use_says_how_often_sessions_were_given_it_and_how_it_is_seen_is_kept() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    s.press("#memory-use");
    s.run(400.0);
    assert_eq!(s.all(".knows-panel").len(), 0);
    let names = s.each(".wave-name b");
    assert_eq!((names.len(), names[0].as_str()), (9, "How you like things"));
    let agents = ["Claude Code212", "Codex119", "Devin67", "Antigravity52", "Grok Build41", "OMP27"];
    assert_eq!(s.each(".memory-agent p"), agents);
    assert_eq!(s.all(".memory-since").len(), 0, "all of the four weeks were counted");
    // Away and back it is seen as before.
    super::super::itself::inbox(&mut s.window.nova, Only::Library);
    s.run(200.0);
    memory(&mut s);
    s.run(200.0);
    assert_eq!(s.all(".memory-wave .wave-name").len(), 9);
    s.press("#memory-picture");
    s.until("panels", |s| s.all(".knows-panel").len() == 9);
}

/// Where no session was given anything, it says so and draws nothing.
#[test]
fn use_of_nothing_says_so() {
    let mut s = Screen::new();
    four(&mut s);
    s.press("#memory-use");
    s.run(200.0);
    assert_eq!(s.says(".memory-used"), "No session was given any of it yet.");
}

/// It opens from where the hand pressed it: its ground begins as large as the panel. By key and with less motion it is there.
#[test]
fn a_panel_grows_from_where_it_was_pressed() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    let from = s.rect(place(&s, "Tea shop"));
    let ground = |s: &mut Screen| s.rect(s.one(".panel-ground"));
    let at = (from[0] + 60.0, from[1] + 60.0);
    // The press goes on for some pictures, so it is on its way already.
    s.press_at(at.0, at.1, PointerButton::Primary);
    let (first, ways) = (ground(&mut s), s.rect(s.one("#may-0"))[1]);
    s.run(400.0);
    let whole = ground(&mut s);
    let near = |n: usize| first[n] > from[n].min(whole[n]) + 1.0 && first[n] < from[n].max(whole[n]) - 1.0;
    assert!(near(0) && near(2) && near(3), "{first:?} between {from:?} and {whole:?}");
    assert!((first[1] - from[1]).abs() < 0.5, "both begin at the same height: {first:?}");
    assert_eq!(s.rect(s.one("#may-0"))[1], ways, "and what stands under it is there at once");
    assert!(whole[2] > from[2] * 1.8 && whole[3] > from[3] * 1.8, "{whole:?}");
    s.press("#panel-back");
    s.run(300.0);
    s.window.ui.set_reduced_motion(true);
    s.press_at(at.0, at.1, PointerButton::Primary);
    s.frame();
    assert_eq!(ground(&mut s), whole, "at once");
}

/// On its panel a sentence says where it comes from once it is pressed, and nothing over it moves for that.
#[test]
fn on_its_panel_a_sentence_says_where_it_comes_from_when_it_is_pressed() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    s.run(300.0);
    assert_eq!((s.each(".knows-says").len(), s.all(".knows-from").len()), (9, 0));
    let third = s.all(".knows-says")[2];
    let was = s.rect(third);
    s.press_with(third, PointerButton::Primary);
    s.run(400.0);
    let field = s.rect(s.one("#centre-words"));
    assert_eq!((field[0], field[1], field[3]), (was[0], was[1], was[3]), "in its place");
    assert!(s.says(".knows.open .knows-from").starts_with("From what you said on "), "{}", s.says(".knows.open"));
}

/// In a narrow window the cards lie over the lower end, and the sentence that the keys are at is never under them.
#[test]
fn in_a_narrow_window_the_keys_bring_no_sentence_under_the_cards() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    answers(&mut s);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(300.0);
    for n in 0..9 {
        key(&mut s, Key::Down);
        s.run(200.0);
        let ([_, y, _, h], [_, top, ..]) = (s.rect(s.one(".knows.here")), s.rect(s.one(".moments")));
        assert!(y + h <= top, "the {n}. ends at {} and the cards begin at {top}", y + h);
    }
}

/// The lead: "Use says plainly from when it counts, so that an empty wave is not read as never used."
#[test]
fn use_says_from_when_it_counts() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    studio.knows("Short answers", 40 * DAY, |_| ());
    let day = nova_desk::table::day_of(studio.now, super::super::wall()) - 5;
    studio.comes(&mut s);
    memory(&mut s);
    let days = vec![GivenDay { folder: None, day, times: 3 }];
    counted(&mut s, &Given { days, since: Some(day), ..Given::default() });
    s.press("#memory-use");
    s.run(200.0);
    let says = s.says(".memory-since");
    assert!(says.starts_with("Counted since ") && says.ends_with(". Before that nothing was counted."), "{says}");
}

/// Of ten or more nine show. "After the last one that I see" is there, and not behind all.
#[test]
fn a_panel_that_is_put_last_stays_in_sight() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    (0..12).for_each(|n| _ = of(&mut studio, &format!("Project {n:02}"), "Something"));
    studio.comes(&mut s);
    memory(&mut s);
    s.until("nine", |s| s.each(NAMES).len() == 9);
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    s.run(400.0);
    let was = s.each(NAMES);
    let (from, to) = (middle(&mut s, &was[1]), middle(&mut s, &was[8]));
    s.carries(from, to);
    s.run(400.0);
    lets_go(&mut s, to);
    let mut now = was.clone();
    let taken = now.remove(1);
    now.push(taken.clone());
    assert_eq!(s.each(NAMES), now);
}

/// "Taken along past the ninth place by key: the panel stays in sight and the keys stay on it. The list opens when it has to."
#[test]
fn a_panel_that_is_taken_past_the_last_one_by_key_opens_the_list() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    (0..12).for_each(|n| _ = of(&mut studio, &format!("Project {n:02}"), "Something"));
    studio.comes(&mut s);
    memory(&mut s);
    s.until("nine", |s| s.each(NAMES).len() == 9);
    let was = s.each(NAMES);
    (0..5).for_each(|_| key(&mut s, Key::Down));
    while s.says(".panel-place.here .panel-name") != was[8] {
        key(&mut s, Key::Right);
    }
    s.key(Key::Right, Modifiers { alt: true, ..Modifiers::default() });
    s.run(400.0);
    let now = s.each(NAMES);
    assert_eq!((now.len(), &now[9]), (12, &was[8]));
    assert_eq!(s.says(".panel-place.here .panel-name"), was[8]);
    let at = s.one(".panel-place.here");
    let [_, y, _, h] = s.rect(at);
    let high = s.window.ui.viewport.h;
    assert!(y > 0.0 && y + h <= high, "{y} {h} of {high}");
}

/// "A panel whose last sentence was forgotten stays for the ten seconds, with Undo in it, also when one goes back from it."
#[test]
fn the_way_back_stays_on_its_panel_when_one_goes_back_to_all_of_them() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let only = of(&mut studio, "Harbour", "Boats leave at nine");
    (0..3).for_each(|n| _ = of(&mut studio, &format!("Project {n}"), "Something"));
    let first = of(&mut studio, "Project 0", "Something else");
    studio.comes(&mut s);
    memory(&mut s);
    s.until("four", |s| s.each(NAMES).len() == 4);
    let was = s.each(NAMES);
    let forgets = |s: &mut Screen, name: &str, id: nova_model::MemoryId, by_key: bool| {
        super::memory::panel(s, name);
        s.press(&format!("#knows-{id} [data-does=forget]"));
        s.until("it is forgotten", |s| s.window.nova.desk.memory_of(id).is_none());
        s.run(200.0);
        assert_eq!(s.all(".knows-gone .need-undo").len(), 1, "in its place");
        if by_key {
            key(s, Key::Escape)
        } else {
            s.press("#panel-back")
        }
        s.run(400.0);
    };
    forgets(&mut s, "Harbour", only, false);
    assert_eq!(s.each(NAMES), was, "it stays, and where it was");
    let place = |s: &Screen, name: &str| {
        let all = s.all(".panel-place");
        all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(name)).unwrap()
    };
    let harbour = place(&s, "Harbour");
    assert!(s.window.ui.text_content(harbour).contains("Boats leave at nineUndo"), "{}", s.says(".knows-panels"));
    s.press(".panel-place .need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().iter().any(|it| it.text == "Boats leave at nine"));
    s.run(200.0);
    assert!(s.all(".need-undo").is_empty());
    // One that has others keeps it in the same way, and a press on the rest of it opens it.
    forgets(&mut s, "Project 0", first, true);
    let node = place(&s, "Project 0");
    assert!(s.window.ui.text_content(node).contains("Something elseUndo"), "{}", s.says(".knows-panels"));
    s.jump(11.0);
    s.until("after ten seconds it is gone", |s| s.all(".need-undo").is_empty());
    let only = s.window.nova.desk.memories().iter().find(|it| it.text == "Boats leave at nine").unwrap().id;
    forgets(&mut s, "Harbour", only, false);
    assert_eq!(s.each(NAMES).len(), 4);
    s.jump(11.0);
    s.until("then the panel goes", |s| s.each(NAMES).len() == 3);
}

/// "An open panel that is no longer there goes back to all of them, once nothing in it can be taken back."
#[test]
fn an_open_panel_that_is_no_longer_there_leads_back_to_all_of_them() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let waits = outside(&mut studio, "Guests get an answer");
    let only = of(&mut studio, "Harbour", "Boats leave at nine");
    of(&mut studio, "Tea shop", "Tea is sold in tins");
    studio.comes(&mut s);
    memory(&mut s);
    s.until("three", |s| s.all(".panel-place").len() == 3);
    s.press(".of-waits .panel-opens");
    s.until("open", |s| !s.all("#panel-back").is_empty());
    s.press(&format!("#knows-{waits} [data-does=keep]"));
    s.until("all of them, for none waits", |s| s.all("#panel-back").is_empty() && s.all(".panel-place").len() == 3);
    super::memory::panel(&mut s, "Harbour");
    s.press(&format!("#knows-{only} [data-does=forget]"));
    s.until("it is forgotten", |s| s.window.nova.desk.memory_of(only).is_none());
    s.run(500.0);
    assert_eq!(s.all("#panel-back").len(), 1, "it can be taken back");
    s.jump(11.0);
    s.until("all of them", |s| s.all("#panel-back").is_empty() && s.each(NAMES).len() == 2);
    // The keys are for the page.
    key(&mut s, Key::Down);
    s.run(100.0);
    assert_eq!(s.all(".panel-place.here").len(), 1);
}

/// "The keyboard is lost when a panel opens or closes": with Tab and Enter one is at the way back, and that leads to the panel.
#[test]
fn the_keyboard_stays_with_a_panel_that_opens_and_closes() {
    let mut s = Screen::new();
    four(&mut s);
    let focused = |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
    let order = s.each(NAMES);
    while !s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, "#panel-2")) {
        key(&mut s, Key::Tab);
    }
    key(&mut s, Key::Enter);
    s.until("open", |s| !s.all("#panel-back").is_empty());
    s.run(200.0);
    assert_eq!(focused(&s), order[2], "at the way back");
    key(&mut s, Key::Enter);
    s.until("all of them", |s| s.each(NAMES).len() == 4);
    s.run(200.0);
    assert_eq!(s.says(".panel-place.here .panel-name"), order[2]);
    key(&mut s, Key::Right);
    s.run(100.0);
    assert_eq!(s.says(".panel-place.here .panel-name"), order[3], "the arrows go on from there");
    // By hand no panel is marked, and the arrows are for the page all the same.
    s.press("#panel-0");
    s.run(400.0);
    s.press("#panel-back");
    s.run(400.0);
    assert!(s.all(".panel-place.here").is_empty());
    key(&mut s, Key::Down);
    s.run(100.0);
    assert_eq!(s.says(".panel-place.here .panel-name"), order[0]);
}

/// The owner: "One has fading, a little bit better blacks." A panel goes from #1d1d1d to #171717, one that is open is #1b1b1b
/// and the field on top #1c1c1c, all on a page of #111111. In the other looks it lies as far from what it was.
#[test]
fn the_blacks_are_those_of_the_drawing() {
    use nova_desk::Ground;
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    let looks = [
        (Ground::Night, [0x1c, 0x1d, 0x17, 0x1b]),
        (Ground::Ultra, [0x1c, 0x1d, 0x17, 0x1b]),
        (Ground::Dusk, [0x2b, 0x2e, 0x28, 0x2c]),
        (Ground::Black, [0x10, 0x15, 0x0f, 0x13]),
    ];
    let mut wrong = vec![];
    for (look, are) in looks {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let at = |s: &mut Screen, what: &str, down: f32| {
            let node = s.all(what)[0];
            let [x, y, w, h] = s.rect(node);
            let (image, scale) = (s.image(), s.window.ui.scale);
            let y = if down < 0.0 { y + h + down } else { y + down };
            image.pixel(((x + w - 14.0) * scale) as u32, (y * scale) as u32).rgb().r()
        };
        let mut is = vec![at(&mut s, "#remember", 6.0), at(&mut s, "#panel-0", 8.0), at(&mut s, "#panel-0", -8.0)];
        s.press("#panel-0");
        s.run(400.0);
        is.push(at(&mut s, ".panel-ground", 14.0));
        s.press("#panel-back");
        // Under the pointer a panel is lighter.
        let away = s.one(".rail-side");
        s.over(away);
        s.run(400.0);
        if is.iter().zip(are).any(|(is, are)| is.abs_diff(are) > 1) {
            wrong.push(format!("{look:?}: {is:x?}, not {are:x?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Undo" stands on the plate of its row, in the opened panel and in Words: a ground of its own was a square on the page.
#[test]
fn the_way_back_lies_on_one_plate_with_the_words_that_went() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    s.press_with(s.all(".knows [data-does=forget]")[2], PointerButton::Primary);
    let away = s.one(".rail-side");
    for words in [false, true] {
        if words {
            s.press("#panel-back");
            s.press("#memory-words");
        }
        s.over(away);
        s.run(400.0);
        let (row, acts) = (s.rect(s.one(".knows-gone")), s.rect(s.one(".knows-gone .knows-acts")));
        let (image, scale) = (s.image(), s.window.ui.scale);
        let dot = |x: f32, y: f32| image.pixel((x * scale) as u32, (y * scale) as u32).rgb();
        let (beside, under) = (dot(acts[0] - 6.0, row[1] + 4.0), dot(acts[0] + 2.0, acts[1] + 4.0));
        assert_eq!(beside, under, "words: {words}");
    }
}

/// "The sentences of an opened panel go out towards the end, the one that is given least is the palest, and still readable."
#[test]
fn the_sentences_of_an_open_panel_go_out_towards_the_end() {
    use nova_desk::Ground;
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    let mut wrong = vec![];
    for look in Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let ground = s.one(".panel-ground");
        let colour = |s: &Screen, it, what| s.window.ui.node(it).style().computed.color(what).to_rgba8().rgb();
        let ground = colour(&s, ground, Property::BackgroundColor);
        let all: Vec<_> = s.all(".knows-says").into_iter().map(|it| colour(&s, it, Property::Color)).collect();
        let reads: Vec<_> = all.iter().map(|it| it.contrast(ground)).collect();
        if !reads.is_sorted_by(|a, b| a > b) || reads[8] < 4.5 {
            wrong.push(format!("{look:?}: {reads:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // The one that somebody is at is as bright as the first.
    s.press_with(s.all(".knows-says")[8], PointerButton::Primary);
    s.run(300.0);
    let bright = |s: &Screen, it| s.window.ui.node(it).style().computed.color(Property::Color);
    assert_eq!(bright(&s, s.one("#centre-words")), bright(&s, s.all(".knows-says")[0]));
}

/// The smallest window has room for its sentences: the cards come after them there.
#[test]
fn in_the_smallest_window_the_sentences_have_the_room() {
    let mut s = Screen::new();
    drawn_then(&mut s, 0);
    super::memory::panel(&mut s, "Tea shop");
    answers(&mut s);
    for high in [700.0, 760.0, 820.0] {
        s.window.ui.set_viewport(480.0, high, 1.0);
        s.run(400.0);
        let first = s.rect(s.all(".knows")[0])[1];
        let node = s.one(".moments");
        let room = s.rect(node)[1].min(high) - first;
        assert!(room >= 320.0, "{room} of {high}");
    }
}
