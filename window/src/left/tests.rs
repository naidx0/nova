use nova_desk::{Lines, Opens, Sign, Strip, View};
use nova_model::{Kind, Profile};
use stencil_ui::css::{Image, Property, Value};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId, PointerButton};

use crate::calm_tests::{list_of_a_day, row};
use crate::tests::Screen;

fn attr(s: &Screen, node: stencil_ui::NodeId, name: &str) -> String {
    s.window.ui.attr(node, name).and_then(|it| it.text()).unwrap_or_default().into_owned()
}

/// Two sessions that rest, the last one first.
fn two(s: &mut Screen) {
    for words in ["The first", "The second"] {
        s.press("#new-tab");
        s.say(&format!("say {words}"));
        s.until("an answer", |s| s.says(".answer").contains(words));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    }
    s.until("both", |s| s.all(".session").len() == 2);
}

/// One more, which works in a project.
fn third_in_shop(s: &mut Screen) {
    let place = s.folder().join("Shop");
    std::fs::create_dir_all(&place).unwrap();
    let shop = s.window.nova.act(|d| d.make_project(0, "Shop", Some(place.to_string_lossy().into_owned())));
    s.press("#new-tab");
    let new = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.choose_project(new, shop));
    s.say("say The third");
    s.until("all three", |s| s.all(".session").len() == 3 && s.window.nova.desk.running().is_empty());
}

/// The host makes a name of a few words from what was said first. The card says all of that.
#[test]
fn the_card_says_all_of_what_a_session_was_asked_when_its_name_is_only_the_beginning() {
    let mut s = Screen::new();
    s.say("say Clear out the old builds of last year");
    s.until("its answer", |s| s.window.nova.desk.running().is_empty() && !s.all(".session").is_empty());
    let line = s.one(".session");
    s.over(line);
    s.run(900.0);
    assert_eq!(s.says(".about-name"), "Say Clear out");
    assert_eq!(s.each(".about-asked"), ["say Clear out the old builds of last year"]);
    // A name that says all of it stands there alone.
    s.press("#new-tab");
    s.say("say Prices");
    s.until("two", |s| s.window.nova.desk.running().is_empty() && s.all(".session").len() == 2);
    let line = *s.all(".session").iter().find(|it| s.window.ui.text_content(**it).contains("Prices")).unwrap();
    s.over(line);
    s.run(900.0);
    assert_eq!((s.says(".about-name"), s.all(".about-asked").len()), ("Say Prices".into(), 0));
}

#[test]
fn a_pointer_that_rests_on_a_session_gets_a_card_beside_it() {
    let mut s = Screen::new();
    two(&mut s);
    let [one, other] = s.all(".session")[..] else { panic!() };
    let name = |s: &Screen, of| s.window.ui.text_content(s.window.ui.query_all(".name").unwrap()[of]);
    // 0.8 s until 29 December, and that again on each: "a little bit delayed. When I'm searching or moving, it should be pretty fast".
    s.over(one);
    s.run(250.0);
    assert!(s.all("#about").is_empty(), "not while it only passes");
    s.run(100.0);
    assert_eq!(s.says(".about-name"), name(&s, 0));
    // Since 25 December a sign said what a line is, and no word did. "Legible text for waiting, running and finished, not just an
    // icon" (#730): what is done says so, and one that was read and rests has nothing to say.
    // The project and the whole name of the computer are there with every number of lines (decided 88).
    for lines in [Lines::One, Lines::Two] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(100.0);
        let facts = s.each(".about-says");
        assert_eq!(facts[..2], ["Home", "MacBook Pro"]);
        assert_eq!((s.says(".about-facts"), s.all(".about-sign .ico").len()), (facts.concat(), facts.len()));
    }
    let rect = |s: &mut Screen, node| s.window.ui.rect(node).raw();
    let (line, card) = (rect(&mut s, one), {
        let node = s.one("#about");
        rect(&mut s, node)
    });
    assert!(card.y == line.y && card.x > line.x + line.w, "{card:?} beside {line:?}");
    // Who looks through the list has the next one at once, beside that one, also after a way over something else.
    s.over(other);
    s.run(17.0);
    assert_eq!(s.says(".about-name"), name(&s, 1));
    s.over(s.one("#foot"));
    s.run(200.0);
    assert!(s.all("#about").is_empty(), "{}", s.says(".about"));
    s.over(other);
    s.run(17.0);
    assert_eq!(s.says(".about-name"), name(&s, 1));
    let (line, card) = (rect(&mut s, other), {
        let node = s.one("#about");
        rect(&mut s, node)
    });
    assert_eq!(card.y, line.y);
    // Who presses has seen it.
    s.press_with(other, PointerButton::Primary);
    s.run(600.0);
    assert!(s.all("#about").is_empty(), "{}", s.says(".about"));
    // Nor while something is open over the window: its menu, or a list that hangs elsewhere.
    s.press_with(one, PointerButton::Secondary);
    s.run(1200.0);
    assert!(s.all("#about").is_empty() && !s.all(".pop:not(.closing) .mi").is_empty(), "{}", s.says(".about"));
    s.key(Key::Escape, Modifiers::default());
    s.press(".model");
    s.over(one);
    s.run(1200.0);
    assert!(s.all("#about").is_empty() && s.all(".sheet:not(.bye) .models").len() == 1, "{}", s.says(".about"));
}

/// Decided 88: the card has all that the row leaves out. How it stands with its time, the whole question or what came, and who
/// helps, one line each.
#[test]
fn the_card_says_how_a_session_stands_the_whole_question_and_who_helps() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1_400.0, 1.0);
    list_of_a_day(&mut s);
    let long = LONG.repeat(3);
    turns_to(&mut s, "Receipt one cent off", nova_model::Mark::Asks, &long);
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.over_nothing();
        s.run(600.0);
        let card = |s: &mut Screen, name: &str| {
            s.over(row(s, name));
            s.run(400.0);
            assert_eq!(s.says(".about-name"), name);
            assert_eq!(s.all(".about-mark .ico, .about-mark .glyph").len(), 1, "{name}");
            [".about-word", ".about-time"].map(|it| s.says(it))
        };
        let ink = |s: &Screen, of: &str| s.window.ui.node(s.one(of)).style().computed.color(Property::Color);
        let look = |s: &Screen, name: &str| s.window.ui.node(s.one("#about")).style().computed.var_color(name).unwrap();
        assert_eq!(card(&mut s, "Receipt one cent off"), ["Needs you", "2 min ago"]);
        assert_eq!(ink(&s, ".about-stands"), look(&s, "--ask"));
        assert_eq!(s.says(".about-asks"), long);
        let asks = s.one(".about-asks");
        assert!(s.rect(asks)[3] >= 5.0 * 22.0, "all of its lines: {:?}", s.rect(asks));
        assert_eq!(card(&mut s, "Send the invoices"), ["Failed", "5 min ago"]);
        assert_eq!(
            (s.says(".about-does.broke"), ink(&s, ".broke")),
            ("No room left on the disk".into(), look(&s, "--stopped"))
        );
        assert_eq!(s.each(".about-says")[..2], ["Accounts", "Mac mini"], "{lines:?}");
        assert_eq!(card(&mut s, "Prices for the summer"), ["Done", "9 min ago"]);
        assert_eq!(s.says(".about-does"), "The prices are in.");
        for (name, count, last) in
            [("Order form on the phone", 4, "Letters after the order3 min"), ("Search finds nothing", 5, "3 more")]
        {
            card(&mut s, name);
            let crew = s.each(".about-crew p");
            assert_eq!((crew.len(), crew.last().map(|it| &**it)), (count, Some(last)), "{crew:?}");
            assert_eq!(s.all(".about-crew .who").len(), 4, "each has its sign");
            assert!(s.all(".about-does").is_empty(), "how many they are one sees: {:?}", s.each(".about-does"));
        }
        card(&mut s, "Till for the market");
        assert_eq!(s.each(".about-crew p")[0], "Coins of the market3 min", "who needs the person is the first");
    }
    let does = nova_model::Mark::Working { work: nova_model::Work::Run };
    turns_to(&mut s, "Order form on the phone", does, "Trying the form at 390 wide");
    s.over(row(&s, "Order form on the phone"));
    s.run(400.0);
    assert_eq!(s.says(".about-does"), "Trying the form at 390 wide", "what it does itself stays, also with helpers");
    assert_eq!(s.all(".about-crew p").len(), 4);
}

/// The person has seen it: what happens to its row afterwards draws that anew under the pointer, and brings no card.
#[test]
fn after_a_press_the_card_comes_only_with_another_row() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    let name = "Prices for the summer";
    let at = row(&s, name);
    s.over(at);
    s.run(500.0);
    assert_eq!(s.all("#about").len(), 1);
    s.press_with(at, PointerButton::Primary);
    turns_to(&mut s, name, nova_model::Mark::Working { work: nova_model::Work::Read }, "");
    let (x, y) = s.middle(row(&s, name));
    for step in 0..12 {
        let x = x - 20.0 + step as f32;
        s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
        s.run(100.0);
        assert!(s.all("#about").is_empty(), "after {step} steps");
    }
    s.over_nothing();
    s.over(row(&s, name));
    s.run(1_000.0);
    assert!(s.all("#about").is_empty(), "nor when the pointer comes back to it");
    s.over(row(&s, "Letter to all customers"));
    s.run(500.0);
    assert_eq!(s.says(".about-name"), "Letter to all customers");
    s.over(row(&s, name));
    s.run(500.0);
    assert_eq!(s.says(".about-name"), name);
}

/// A hand that goes slowly over a line means the one below it.
#[test]
fn a_card_waits_until_the_pointer_lies_still() {
    let mut s = Screen::new();
    two(&mut s);
    let one = s.all(".session")[0];
    let (x, y) = s.middle(one);
    for step in 0..20 {
        let x = x - 60.0 + step as f32 * 5.0;
        s.does(stencil_ui::InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
        s.run(100.0);
        assert!(s.all("#about").is_empty(), "after {step} steps");
    }
    s.run(350.0);
    assert_eq!(s.all("#about").len(), 1);
    // Who was away for longer begins anew.
    s.over(s.one("#foot"));
    s.run(600.0);
    s.over(one);
    s.run(250.0);
    assert!(s.all("#about").is_empty(), "it only passes again");
}

/// Its row can go at once, with less motion or where only the lines in sight are drawn, and then nobody says that the keyboard
/// left it. The card stayed over the talk, and no key put it away.
#[test]
fn the_card_goes_with_the_row_of_a_session_that_is_settled_by_key() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    s.window.ui.set_reduced_motion(true);
    s.over_nothing();
    let line = s.part(row(&s, "Letter to all customers"), ".what");
    let head = s.one("#default");
    s.window.ui.focus(head);
    let mut key = |s: &mut Screen, key| {
        s.key(key, Modifiers::default());
        s.run(17.0);
    };
    for _ in 0..12 {
        if s.window.ui.focused() != Some(line) {
            key(&mut s, Key::Down);
        }
    }
    assert_eq!(s.says(".about-name"), "Letter to all customers");
    key(&mut s, Key::Right);
    key(&mut s, Key::Right);
    key(&mut s, Key::Enter);
    s.until("it is put away", |s| s.window.nova.desk.settled().len() == 3);
    s.run(400.0);
    let about = s.each(".about-name");
    assert!(about.iter().all(|it| it != "Letter to all customers"), "{about:?}");
}

/// The slim list has what is settled in a sheet beside it. The card stands beside that, and not behind it.
#[test]
fn the_card_of_a_settled_session_stands_beside_the_sheet_of_the_slim_list() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    s.window.nova.act(|d| d.make_slim(true));
    s.run(400.0);
    s.press("#settled");
    s.run(600.0);
    let line = s.all(".put-away .session")[0];
    s.over(line);
    s.run(600.0);
    let (sheet, about) = (s.rect(s.one(".put-away")), s.rect(s.one("#about")));
    assert!(about[0] >= sheet[0] + sheet[2], "{about:?} beside {sheet:?}");
}

/// Decided 88: who goes through the list by key has the card of each row at once, without a pointer.
#[test]
fn the_card_of_a_session_comes_with_the_keys_and_goes_with_escape() {
    let mut s = Screen::new();
    two(&mut s);
    s.over_nothing();
    let names = s.each(".session .name");
    let (head, last) = (s.one("#default"), s.all(".session .what")[1]);
    let key = |s: &mut Screen, key| {
        s.key(key, Modifiers::default());
        s.run(17.0);
    };
    let card = |s: &Screen| s.each(".about-name");
    s.window.ui.focus(head);
    key(&mut s, Key::Down);
    assert_eq!(card(&s), names[..1]);
    key(&mut s, Key::Down);
    assert_eq!(card(&s), names[1..]);
    let (row, about) = (s.rect(s.all(".session")[1]), s.rect(s.one("#about")));
    assert_eq!(about[1], row[1], "beside its row");
    // To pin and settle it is the same session.
    key(&mut s, Key::Right);
    assert_eq!(card(&s), names[1..]);
    // Escape puts it away and leaves the keyboard where it is, and what happens to that session does not bring it back.
    key(&mut s, Key::Left);
    key(&mut s, Key::Escape);
    s.run(600.0);
    assert!(card(&s).is_empty() && s.window.ui.focused() == Some(last), "{:?}", card(&s));
    let id = s.window.nova.desk.things().find(|it| attr(&s, last, "id") == format!("side-{}", it.id)).unwrap().id;
    s.window.nova.act(|d| d.rename(id, "Plums".into()));
    key(&mut s, Key::Right);
    s.run(600.0);
    assert!(card(&s).is_empty(), "{:?}", card(&s));
    // The next one has its own. On a head there is none.
    key(&mut s, Key::Left);
    key(&mut s, Key::Up);
    assert_eq!(card(&s), names[..1]);
    key(&mut s, Key::Up);
    s.run(600.0);
    assert!(card(&s).is_empty(), "{:?}", card(&s));
    // Who opens it has seen it, and so has who goes elsewhere.
    key(&mut s, Key::Down);
    key(&mut s, Key::Enter);
    s.run(600.0);
    assert!(card(&s).is_empty(), "{:?}", card(&s));
    let head = s.one("#default");
    s.window.ui.focus(head);
    key(&mut s, Key::Down);
    key(&mut s, Key::Down);
    assert_eq!(card(&s), ["Plums"]);
    s.press(".pane.on .field");
    s.run(600.0);
    assert!(card(&s).is_empty(), "{:?}", card(&s));
    // Settled by key it takes its card along.
    let head = s.one("#default");
    s.window.ui.focus(head);
    for it in [Key::Down, Key::Right, Key::Right, Key::Enter] {
        key(&mut s, it);
    }
    s.run(600.0);
    assert_eq!(s.each(".session .name"), ["Plums"]);
    assert!(card(&s).is_empty() || card(&s) == ["Plums"], "{:?}", card(&s));
}

/// Decided 88: beside the list that lies over a narrow window it is as wide as there is room, and with less than 180 it does not
/// come. The list has no more than two fifths of the window there, and 200 at least.
#[test]
fn in_a_narrow_window_the_card_is_as_wide_as_there_is_room() {
    for (window, wide) in [(700.0, Some(280.0)), (480.0, Some(260.0)), (400.0, Some(180.0)), (396.0, None)] {
        let mut s = Screen::new();
        two(&mut s);
        s.window.ui.set_viewport(window, 800.0, 1.0);
        s.run(100.0);
        crate::left::come(&mut s.window.nova);
        s.run(600.0);
        let rows = s.all(".left.over .session");
        s.over(rows[0]);
        s.run(600.0);
        let card = s.all("#about").first().map(|it| s.rect(*it));
        assert_eq!(card.map(|it| it[2]), wide, "{window}");
        let Some([x, y, w, _]) = card else { continue };
        let ([lx, _, lw, _], [_, top, ..]) = (s.rect(s.one(".left.over")), s.rect(rows[0]));
        assert_eq!((x, y), (lx + lw + 4.0, top), "beside its row");
        assert!(x + w <= window - 8.0, "{x} and {w}");
        // It lies over the list's sheet and takes no press, and goes with the list.
        s.over(rows[1]);
        s.run(17.0);
        assert_eq!(s.all("#about").len(), 1, "the next one has it at once");
        s.key(Key::Escape, Modifiers::default());
        s.run(600.0);
        assert_eq!(
            (s.all("#about").len(), s.all(".left.over").len()),
            (0, 0),
            "{window}: {}",
            s.window.nova.is_open(super::OVER)
        );
        s.over_nothing();
        crate::left::come(&mut s.window.nova);
        s.run(600.0);
        assert!(s.all("#about").is_empty(), "the pointer is on none");
    }
}

#[test]
fn a_card_that_has_no_room_below_stands_higher() {
    let mut s = Screen::new();
    two(&mut s);
    // The face of Nova over the list takes 119.
    s.window.ui.set_viewport(1000.0, 380.0, 1.0);
    s.run(64.0);
    let last = s.all(".session")[1];
    s.over(last);
    s.run(1000.0);
    let [card, foot] = ["#about", "#foot"].map(|it| {
        let node = s.one(it);
        s.window.ui.rect(node).raw()
    });
    assert!(card.y >= 8.0 && card.y + card.h <= foot.y, "{card:?} over {foot:?}");
}

/// What an agent does changes all the time, and its words take one line or two. The card beside a row low in the list goes up
/// once to have room, and then it stands.
#[test]
fn a_card_low_in_the_list_does_not_go_up_and_down_with_each_step() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    let name = "Letter to all customers";
    let works = || nova_model::Mark::Working { work: nova_model::Work::Write };
    let low = s.window.ui.rect(row(&s, name)).raw();
    s.window.ui.set_viewport(1000.0, low.y + low.h + 110.0, 1.0);
    turns_to(&mut s, name, works(), "Reads till.ts");
    s.over(row(&s, name));
    s.run(1000.0);
    let mut stood = vec![];
    for n in 0..8 {
        turns_to(&mut s, name, works(), if n % 2 == 0 { LONG } else { "Reads till.ts" });
        let [card, foot] = ["#about", "#foot"].map(|it| s.window.ui.rect(s.one(it)).raw());
        assert!(card.y >= 8.0 && card.y + card.h <= foot.y, "{card:?} over {foot:?}");
        stood.push((card.y, card.h));
    }
    assert!(stood[0].1 != stood[1].1, "its words take one line or two: {stood:?}");
    assert!(stood.iter().all(|it| it.0 == stood[0].0), "{stood:?}");
}

/// Those of the lists that fade at their end, because they go on there.
fn fade(s: &Screen, what: &str) -> usize {
    // Further down it fades above too, so its last colour is what counts.
    let below = |it: &Image| matches!(it, Image::Linear(it) if it.stops.last().is_some_and(|end| end.color != it.stops[1].color));
    let fades = |it: &NodeId| matches!(s.window.ui.node(*it).style().computed.get(Property::MaskImage), Value::Images(all) if all.first().is_some_and(below));
    s.all(what).iter().filter(|it| fades(it)).count()
}

/// The last point of a line that is drawn, when it fades away at its end.
fn ends(s: &mut Screen, line: NodeId) -> f32 {
    let r = s.window.ui.rect(line).raw();
    let style = &s.window.ui.node(line).style().computed;
    let Value::Images(all) = style.get(Property::MaskImage) else { return r.x + r.w };
    let Some(Image::Linear(fades)) = all.first() else { return r.x + r.w };
    r.x + fades
        .stops
        .last()
        .and_then(|it| it.position.as_ref())
        .map_or(r.w, |it| it.resolve(&style.length_context(r.w)))
}

/// With two and three lines, also without a project and while it rests. With one it is only its name (decided 88).
#[test]
fn a_session_says_in_which_folder_it_works_and_on_which_computer() {
    let mut s = Screen::new();
    two(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.run(100.0);
    assert_eq!(s.each(".session .works-in .far"), ["MacBook"; 2]);
    assert_eq!(s.each(".session .works-in .fades"), ["Home"; 2], "no project is a place too");
    for (lines, says) in [(Lines::One, &[][..]), (Lines::Two, &["HomeMacBook"; 2])] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(100.0);
        assert_eq!(s.each(".session .works-in"), says);
    }
}

/// The folder begins the line and the computer ends it, in a project as in none.
#[test]
fn the_computer_ends_the_line_beside_every_folder() {
    let mut s = Screen::new();
    two(&mut s);
    third_in_shop(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    all_work(&mut s);
    s.over_nothing();
    s.run(400.0);
    s.still("list-both");
    let mut seen = [0, 0];
    for row in s.all(".session") {
        let [name, folder, end, far] = [".name", ".where-it-works", ".end", ".far"].map(|it| s.rect(s.part(row, it)));
        seen[usize::from(s.window.ui.text_content(row).contains("Shop"))] += 1;
        assert!((folder[0] - name[0]).abs() < 0.6, "it begins where the name does: {folder:?} {name:?}");
        assert!((far[0] + far[2] - end[0] - end[2]).abs() < 0.6, "it ends the line: {far:?} {end:?}");
    }
    assert_eq!(seen, [2, 1]);
}

/// The head of an opened folder says the project once, so under the name of a session that rests in it stands the computer.
/// One that asks leaves the folder for Default, and there it says what it asks.
#[test]
fn in_an_opened_folder_a_session_that_rests_says_its_computer_and_one_that_asks_leaves() {
    let mut s = real();
    s.window.nova.act(|d| {
        d.show_lines(Lines::Two);
        d.fold_group("Shop");
    });
    s.over_nothing();
    s.run(400.0);
    let rows = |s: &Screen| -> Vec<_> {
        let all = s.all(".list .session").into_iter();
        all.filter(|it| !s.window.ui.query_all_in(*it, "[id^='in-']").unwrap().is_empty()).collect()
    };
    let name = s.window.ui.text_content(s.part(rows(&s)[0], ".name"));
    let mut asks = s.window.nova.desk.things().find(|it| it.is_thread() && it.name == name).unwrap().clone();
    let link = if s.window.nova.desk.entry(asks.id).unwrap().laptop { nova_desk::HERE } else { "office" };
    (asks.rev, asks.mark, asks.line) = (4, nova_model::Mark::Asks, "May I take the old key out?".into());
    let changed = nova_model::Down::Rows { rev: 4, rows: vec![nova_model::Row::Thing(asks)], anew: false };
    s.window.nova.act(|d| d.hear(link, changed));
    s.run(600.0);
    s.still("list-folder");
    let asked = s.all(".list .session").into_iter().find(|it| s.window.ui.text_content(*it).contains("May I")).unwrap();
    let rest = rows(&s);
    assert!(rest.len() > 3 && !rest.contains(&asked), "it asks in Default");
    assert_eq!(s.window.ui.text_content(s.part(asked, ".asks-whole")), "May I take the old key out?");
    for row in rest {
        let (second, far) = (s.part(row, ".works-in"), s.part(row, ".far-name"));
        assert_eq!(s.window.ui.text_content(second), s.window.ui.text_content(far));
        assert!(!s.window.ui.text_content(far).is_empty());
        assert_eq!(s.rect(row)[3], 58.0);
    }
}

/// Its agent works in a folder that is no project yet. One press makes it one, and the session is in it.
#[test]
fn a_session_goes_by_one_press_into_the_project_of_the_folder_that_it_works_in() {
    let mut s = Screen::new();
    two(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    let folder = s.folder().join("pay-app");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    s.say(&format!("edit {}/notes.txt one", folder.display()).replace('\\', "/"));
    s.until("where it works", |s| s.says(".works-in").contains("pay-app"));
    let its = |s: &Screen| s.window.nova.desk.project_at(s.window.nova.here().unwrap()).map(|p| p.name.to_owned());
    assert_eq!(its(&s).as_deref(), Some("No project"));
    let says =
        |s: &Screen| s.all(".pop:not(.closing) .mi").iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>();
    let [one, other] = s.all(".session")[..] else { panic!() };
    s.press_with(other, PointerButton::Secondary);
    s.run(300.0);
    // One with a tab can also move to its own window, which has nothing to do with a project.
    assert!(
        !says(&s).iter().any(|it| it.starts_with("Move to") && it != "Move to new window"),
        "nothing is known of that one: {:?}",
        says(&s)
    );
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press_with(one, PointerButton::Secondary);
    s.run(300.0);
    let at = says(&s).iter().position(|it| it == "Move to pay-app").unwrap_or_else(|| panic!("{:?}", says(&s)));
    s.press_with(s.all(".pop:not(.closing) .mi")[at], PointerButton::Primary);
    s.until("it is there", |s| its(s).as_deref() == Some("pay-app"));
    s.run(300.0);
    // The line says the same as before, so a word says that something came of it.
    assert_eq!((s.says(".note"), s.says(".works-in").contains("pay-app")), ("Moved to pay-app.".into(), true));
}

/// The pin and the tick come over the end of a session, however many lines it has, with a project and without one.
#[test]
fn no_word_of_a_session_is_under_what_one_can_do_with_it() {
    let mut s = Screen::new();
    two(&mut s);
    third_in_shop(&mut s);
    all_work(&mut s);
    let mut wrong = vec![];
    for (lines, count) in [(Lines::One, 1), (Lines::Two, 2), (Lines::Three, 3)] {
        // While the pointer is in the list no row changes its height, and it lay there since a new tab was pressed: rows that
        // were at rest then, with one line, kept that one. Whoever chooses how many lines there are is in the settings.
        s.over_nothing();
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for row in s.all(".session") {
            s.over(row);
            s.run(200.0);
            let within = |s: &Screen, what: &str| s.window.ui.query_all_in(row, what).unwrap();
            let can = within(&s, ".can")[0];
            let begins = s.rect(can)[0];
            let all = within(&s, ".first, .works-in");
            assert_eq!(all.len(), count, "each has as many lines as were chosen: {}", s.window.ui.text_content(row));
            // They stand on the line of the name, and the signs in them reach no other one.
            let [_, top, _, high] = s.rect(s.part(can, ".ico"));
            for line in all {
                let [_, y, _, h] = s.rect(line);
                if y >= top + high || y + h <= top {
                    continue;
                }
                assert!(s.window.ui.has_class(line, "first"), "{count} lines: what one can do lies on another line");
                let ends = ends(&mut s, line);
                if ends > begins + 0.5 {
                    wrong.push(format!(
                        "{count} lines: {:?} ends at {ends} under what begins at {begins}",
                        s.window.ui.text_content(line)
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What one can do stands on the line of the name, so the computer is read as before: also the widest name in the narrowest
/// list.
#[test]
fn under_the_pointer_the_name_of_a_computer_stays_as_it_is() {
    let mut s = Screen::new();
    two(&mut s);
    all_work(&mut s);
    let name = "W".repeat(nova_model::NICK);
    s.window.nova.act(|d| d.call(0, &name));
    s.until("its name", |s| s.each(".session .far").iter().all(|it| *it == name));
    for wide in [200.0, 240.0, 271.0, 272.0, 352.0] {
        s.over_nothing();
        let grip = s.one(".beside-list .divider");
        let ([x, _, w, _], at) = (s.rect(s.one(".left")), s.middle(grip));
        s.pulls(at, (at.0 + wide - x - w, at.1));
        s.run(300.0);
        let [x, _, w, _] = s.rect(s.one(".left"));
        assert_eq!(x + w, wide);
        let row = s.all(".session")[0];
        let (line, far) = (s.part(row, ".works-in"), s.part(row, ".far"));
        let rests = s.rect(far);
        s.over(row);
        s.run(300.0);
        let seen = s.window.ui.node(far).style().computed.number(Property::Opacity).unwrap_or(1.0);
        assert!(
            seen == 1.0 && !fades(&s, line),
            "{wide}: it is seen at {seen}, and its line fades: {}",
            fades(&s, line)
        );
        assert_eq!(s.rect(far), rests, "{wide}");
    }
}

/// Whether something of it is faded away.
fn fades(s: &Screen, it: NodeId) -> bool {
    matches!(s.window.ui.node(it).style().computed.get(Property::MaskImage), Value::Images(all) if matches!(all.first(), Some(Image::Linear(_))))
}

/// Decided 88: "The time, the project and the computer do not fade under the pointer. Only the line with the name makes room."
#[test]
fn under_the_pointer_only_the_line_of_the_name_fades() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    for lines in [Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.over_nothing();
        s.run(400.0);
        for name in ["Receipt one cent off", "Order form on the phone", "Letter to all customers"] {
            let it = row(&s, name);
            s.over(it);
            s.run(400.0);
            assert!(fades(&s, s.part(it, ".first")), "{lines:?}, {name}: the name makes room");
            for part in s.window.ui.query_all_in(it, ".works-in, .works-in *").unwrap() {
                let seen = s.window.ui.node(part).style().computed.number(Property::Opacity).unwrap_or(1.0);
                let its = s.window.ui.text_content(part);
                assert!(seen == 1.0, "{lines:?}, {name}: {its:?} is seen at {seen}");
            }
            for line in s.window.ui.query_all_in(it, ".works-in").unwrap() {
                assert!(!fades(&s, line), "{lines:?}, {name}: {:?} fades", s.window.ui.text_content(line));
            }
        }
    }
}

#[test]
fn a_line_is_as_many_whole_points_as_fit_and_words_never_stand_on_half_a_one() {
    let is = |points| crate::start::whole_points(points);
    assert_eq!(is(1.0), "--line-wide: 1px; --half-down: 0px");
    assert_eq!(is(1.25), "--line-wide: 0.8px; --half-down: 0px");
    assert_eq!(is(1.5), "--line-wide: 0.6666667px; --half-down: 0.8px");
    assert_eq!(is(2.0), "--line-wide: 1px; --half-down: 0px");
}

#[test]
fn a_long_name_has_faded_away_before_what_stands_at_the_end() {
    let mut s = Screen::new();
    s.asks_first();
    let long = "say Sort the pictures of the last ten years by the place where each of them was taken";
    for (more, light) in [("\nask touch a.txt", "asks"), ("\nfail It broke", "wrong"), ("", "read")] {
        s.press("#new-tab");
        s.say(&format!("{long}{more}"));
        s.until("it rests", |s| {
            !s.all(&format!(".session.on.{light}")).is_empty() && s.window.nova.desk.running().is_empty()
        });
        let [name, end] = [".session.on .first .name", ".session.on .first .end"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
        assert!(name[2] > 60.0, "there is a name: {name:?}");
        assert!(name[0] + name[2] + 8.0 <= end[0], "{light}: {name:?} runs into {end:?}");
    }
}

#[test]
fn the_head_of_a_group_says_who_waits_there_and_who_failed_and_else_how_many_are_in_it() {
    let says =
        [(0, 0), (1, 0), (2, 0), (0, 1), (2, 3)].map(|(asks, failed)| nova_desk::words::in_group(asks, failed, 7));
    assert_eq!(says, ["7", "1 needs you", "2 need you", "1 failed", "2 need you, 3 failed"]);
}

/// Nobody goes up because it asks or failed, so the head says it, folded or open, and a press on that leads to the row: also
/// where it is out of sight, where only those in sight are drawn, and in a group that is folded.
#[test]
fn a_head_says_who_asks_and_who_failed_and_a_press_on_that_leads_there() {
    use nova_model::{Down, Mark, Row, Thing, ThingId, WorkspaceId};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 460.0, 1.0);
    list_of_a_day(&mut s);
    let head = ".first-head .stuck";
    let at = |s: &Screen| {
        s.window
            .nova
            .desk
            .things()
            .find(|it| {
                let line = s.window.ui.get_element_by_id(&super::line_of(&s.window.nova, it.id));
                line.is_some() && s.window.ui.focused() == line
            })
            .map(|it| it.name.clone())
    };
    let leads = |s: &mut Screen, press: &str, to: &str| {
        // It went out of sight with the last press, when the row stands far below.
        let head = s.one(press);
        s.window.ui.scroll_into_view(head, stencil_ui::ScrollBlock::Nearest);
        s.run(100.0);
        s.press(press);
        s.run(600.0);
        assert_eq!(at(s).as_deref(), Some(to), "{press}");
        let (row, list) = (row(s, to), s.one(".left .list"));
        let (row, list) = (s.rect(row), s.rect(list));
        assert!(row[1] >= list[1] - 1.0 && row[1] + row[3] <= list[1] + list[3] + 1.0, "{to}: {row:?} in {list:?}");
    };
    assert_eq!(s.says(head), "1 needs you1 failed");
    let ink = |s: &Screen, of: &str| s.window.ui.node(s.one(of)).style().computed.color(Property::Color);
    assert_ne!(ink(&s, ".stuck .asks"), ink(&s, ".stuck .fails"));
    // In no list do the words lie over the name or over each other, also with many and with the pointer there.
    for wide in [200, 272] {
        s.window.nova.act(|d| d.make_left(Some(wide)));
        for over in [false, true] {
            s.over_nothing();
            if over {
                s.over(s.one("#default"));
            }
            s.run(400.0);
            let of = |s: &mut Screen, what: &str| {
                let all = s.window.ui.query_all(what).unwrap();
                all.into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect::<Vec<_>>()
            };
            let ends = |it: &[f32; 4]| it[0] + it[2];
            let (name, says) = (of(&mut s, "#default .turns-open")[0], of(&mut s, ".first-head .stuck > span"));
            assert!(ends(&name) <= says[0][0] + 0.5, "{wide}, {over}: {name:?} and {says:?}");
            assert!(says.windows(2).all(|it| ends(&it[0]) <= it[1][0]), "{wide}: {says:?}");
            assert_eq!(says.len(), if wide < 232 { 1 } else { 2 }, "who asks goes before who failed");
        }
    }
    s.window.nova.act(|d| d.make_left(None));
    s.over_nothing();
    s.run(400.0);
    // Who asks is first, and each press goes to the next.
    for to in ["Receipt one cent off", "Send the invoices", "Receipt one cent off"] {
        leads(&mut s, head, to);
        // The pointer is on the head: what one presses stays where it is.
        assert_eq!(s.says(head), "1 needs you1 failed");
    }
    s.press("#default");
    s.run(400.0);
    assert_eq!(s.says(head), "1 needs you1 failed", "folded too");
    leads(&mut s, head, "Send the invoices");
    // In a group of the person, folded, and behind more lines than are drawn.
    s.window.nova.act(|d| {
        let id = d.things().find(|it| it.name == "Send the invoices").unwrap().id;
        d.put_in_group(id, Some("Launch"));
    });
    let more: Vec<_> = (0..60)
        .map(|n| Thing {
            rev: 1,
            mark: Mark::Seen,
            group: Some("Launch".into()),
            ..Thing::new(
                ThingId::new(),
                WorkspaceId::new(),
                Kind::Thread { pick: None },
                format!("Page {n}"),
                crate::nova::now() + n,
            )
        })
        .map(Row::Thing)
        .collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 2, rows: more, anew: false }));
    s.over_nothing();
    s.run(400.0);
    if !s.all("#group-Launch[aria-expanded=true]").is_empty() {
        s.press("#group-Launch");
        s.run(400.0);
    }
    assert_eq!(s.says(".group-head .stuck"), "1 failed");
    leads(&mut s, ".group-head .stuck", "Send the invoices");
    // By key: Right goes to it as to what one can do with a row.
    s.wheel(".left .list", -50_000.0);
    s.run(400.0);
    let line = s.one("#default");
    s.window.ui.focus(line);
    s.key(Key::Right, Modifiers::default());
    assert_eq!(s.window.ui.focused(), Some(s.one(head)));
}

/// Its line closes where it stood, and what is under it comes up by as much.
#[test]
fn a_session_that_is_settled_goes_from_its_place_and_the_others_follow() {
    let mut s = Screen::new();
    for name in ["One", "Two", "Three"] {
        s.press("#new-tab");
        s.say(&format!("say {name}"));
        s.until("it rests", |s| s.says(".pane.on .answer").contains(name) && s.window.nova.desk.running().is_empty());
    }
    s.run(400.0);
    let line = |s: &mut Screen, name: &str| {
        let it = s.all(".list .line").into_iter().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap();
        s.rect(it)
    };
    let (goes, under) = (line(&mut s, "Two"), line(&mut s, "One"));
    assert!(under[1] > goes[1]);
    let row = s.all(".list .session").into_iter().find(|it| s.window.ui.text_content(*it).contains("Two")).unwrap();
    // The one in front, whose ground is the brightest.
    s.press_with(row, PointerButton::Primary);
    s.run(1_000.0);
    s.over(row);
    s.tap(".list .session:hover [title=\"Settle\"]");
    let mut was = under[1];
    for _ in 0..3 {
        s.frame();
        // Laid out it has no height any more: what one sees of it ends where the next line begins.
        let (gone, now) = (line(&mut s, "Two"), line(&mut s, "One")[1]);
        let ends = gone[1] + crate::glide::shown(&s.window.ui, s.one(".line.bye .session"), 0.0);
        assert!(
            gone[1] == goes[1] && now < was + 0.01 && now > goes[1] && (ends - now).abs() < 0.1,
            "{gone:?} of {goes:?} ends at {ends}, {now} after {was}"
        );
        was = now;
        let ground = s.window.ui.node(s.one(".line.bye .session")).style().computed.color(Property::BackgroundColor);
        assert_eq!(ground.a(), 0.0, "what goes is still lit beside the next one");
    }
    s.run(200.0);
    assert_eq!(line(&mut s, "One")[1], goes[1]);
}

/// Whoever settles something has to see where it went before they need it. A closed tab is no session and is not there.
#[test]
fn settled_appears_at_the_foot_with_the_first_item_and_has_no_closed_tab() {
    let mut s = Screen::new();
    // The first item brings the heading with it. Before that there is nothing to open.
    assert!(s.all("#settled").is_empty());
    s.window.nova.focus_box();
    s.run(50.0);
    s.say("say Done with it");
    s.until("it rests", |s| s.says(".answer").contains("Done with it") && s.window.nova.desk.running().is_empty());
    let thread = s.window.nova.here().unwrap();
    let shell = crate::terminal::tests::shell(&mut s);
    assert!(s.all("#settled").is_empty(), "what has a tab is not put away");
    s.window.nova.act(|d| d.close_tab(d.tab().unwrap().id));
    s.run(400.0);
    assert!(s.all("#settled").is_empty(), "a terminal that runs on without its tab is no session");
    s.window.nova.act(|d| d.settle(thread, true));
    s.until("it is there", |s| !s.all("#settled").is_empty() && s.says("#settled") == "Settled1");
    let [list, foot] = [".list", "#settled"].map(|it| {
        let node = s.one(it);
        s.rect(node)
    });
    assert!(foot[1] >= list[1] + list[3] && foot[3] == 32.0, "{foot:?} under {list:?}");
    // Like every other group: what it holds comes from under its head.
    s.tap("#settled");
    let at = |s: &mut Screen, it: &str| {
        let node = s.one(it);
        s.rect(node)
    };
    s.frame();
    let first = at(&mut s, ".rest")[3];
    let mut tops: Vec<_> = (0..40).map(|_| (s.frame(), at(&mut s, "#settled")[1]).1).collect();
    tops.dedup();
    assert_eq!(s.all(".rest .session").len(), 1);
    assert!(
        tops.len() > 3 && tops.is_sorted_by(|a, b| a > b),
        "its head goes up with what comes, it does not jump: {tops:?}"
    );
    let (head, rest) = (at(&mut s, "#settled"), at(&mut s, ".rest"));
    assert_eq!(first, rest[3], "it is whole in the first picture, and only uncovered");
    assert!(head[1] < foot[1] && rest[1] >= head[1] + head[3], "{rest:?} under {head:?}");
    assert!((rest[1] + rest[3] - foot[1] - foot[3]).abs() < 1.0, "{rest:?} ends where the foot was, {foot:?}");
    s.press("#settled");
    s.run(400.0);
    assert_eq!((at(&mut s, "#settled"), s.all(".rest").len()), (foot, 0));
    s.press("#settled");
    s.run(400.0);
    assert_eq!(s.all(".rest .session").len(), 1);
    // One that is open to be read stays there, and is the chosen line.
    s.press(&format!("#side-{thread}"));
    s.until("it is open", |s| s.says(".answer").contains("Done with it"));
    assert_eq!((s.says("#settled").as_str(), s.all(".rest .session.on").len()), ("Settled1", 1));
    // What was closed is at the small arrow, and one press has it again.
    s.press("#closed-tabs");
    s.run(300.0);
    s.press(".all-tabs > .all-go");
    s.run(100.0);
    assert!(s.window.nova.desk.tab().unwrap().pane_of(View::Thing(shell)).is_some(), "it has its tab again");
    assert_eq!(s.says("#settled"), "Settled1");
}

/// The one that was done first is settled last: it stands on top, and its time says when it was put away.
#[test]
fn the_settled_stand_as_they_were_put_away_with_the_time_of_that() {
    let mut s = Screen::new();
    let mut all = vec![];
    for name in ["The first", "The second"] {
        s.press("#new-tab");
        s.say(&format!("called {name}\nsay Done"));
        s.until("it rests", |s| s.says(".answer").contains("Done") && s.window.nova.desk.running().is_empty());
        all.push(s.window.nova.here().unwrap());
    }
    s.press("#new-tab");
    for id in [all[1], all[0]] {
        s.window.nova.act(|d| d.settle(id, true));
        s.run(200.0);
    }
    s.press("#settled");
    s.until("both", |s| s.all(".rest .session").len() == 2);
    let first = s.all(".rest .session .what")[0];
    assert_eq!(s.window.ui.attr(first, "id").unwrap().text().unwrap(), format!("side-{}", all[0]));
    let it = s.window.nova.desk.thing(all[0]).unwrap();
    assert!(it.settled_at.is_some_and(|at| at > it.touched && at == it.put_away()));
}

/// Opens an address in a tab of its own.
fn page(s: &mut Screen, name: &str) -> u64 {
    s.window.nova.act(|d| {
        let new = d.new_tab(Strip::Browser);
        d.start(new, Kind::Page { url: format!("https://example.com/{name}"), profile: Profile::Mine }, name);
    });
    s.until("the page", |s| s.says(".opened-all").contains(name));
    s.window.nova.desk.tab().unwrap().id
}

/// A session beside the others that is done and put away.
fn settled_one(s: &mut Screen) {
    s.press("#new-tab");
    s.say("say Done with it");
    s.until("an answer", |s| s.says(".pane.on .answer").contains("Done with it"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let done = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.settle(done, true));
    s.until("it is put away", |s| !s.all("#settled").is_empty());
}

/// A list that shows what is inside a session as well is one in which nobody finds the session.
#[test]
fn the_list_has_sessions_and_under_the_line_the_open_pages_and_nothing_that_is_inside_a_session() {
    let mut s = Screen::new();
    s.say("edit src/pay.rs one => two\nsay It is mended");
    s.until("it rests", |s| s.says(".answer").contains("It is mended") && s.window.nova.desk.running().is_empty());
    let thread = s.window.nova.here().unwrap();
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(thread)).unwrap();
    s.window.nova.act(|d| d.open_tool(pane, Opens::Terminal));
    s.until("the terminal", |s| s.window.nova.desk.tools_of(thread).len() == 1);
    s.run(100.0);
    assert_eq!((s.all(".list .session").len(), s.all(".opened-all, .pages-part").len()), (1, 0));
    assert!(!s.says(".left").contains("Terminal") && !s.says(".left").contains("Changes"), "{}", s.says(".left"));

    // One that is settled keeps the heading present while pages come and go.
    settled_one(&mut s);
    s.until("put away", |s| !s.all("#settled").is_empty());
    let docs = page(&mut s, "Stripe docs");
    let shop = page(&mut s, "shop.local");
    // The row that was put away goes out for a moment.
    s.run(400.0);
    assert_eq!(s.says(".opened").lines().collect::<Vec<_>>(), ["Stripe docs", "shop.local"]);
    let rects = [".list", ".pages-part", ".opened-all", "#settled"].map(|it| {
        let node = s.one(it);
        s.rect(node)
    });
    assert!(rects.windows(2).all(|r| r[0][1] + r[0][3] <= r[1][1]), "one below the other: {rects:?}");
    assert_eq!(rects[1][3], 1.0, "one line, and it is as thin as that");
    assert_eq!(s.all(".list .session").len(), 1, "a page is no session");

    // A press goes there, and its cross closes the tab.
    s.press(&format!("#web-{docs}"));
    assert_eq!(s.window.nova.desk.tab().unwrap().id, docs);
    assert_eq!(s.says(".opened.on"), "Stripe docs");
    let cross = s.all(".opened-shut")[1];
    s.press_with(cross, PointerButton::Primary);
    s.run(100.0);
    assert_eq!(s.says(".opened"), "Stripe docs");
    assert!(s.window.nova.desk.tabs().iter().all(|tab| tab.id != shop));
    let last = s.one(".opened-go");
    s.press_with(last, PointerButton::Auxiliary);
    s.run(100.0);
    assert!(s.all(".opened-all, .pages-part").is_empty(), "without a page there is no line either");
    assert_eq!(s.says("#settled"), "Settled1", "a page that is closed is only closed");
}

/// Two that are called the same looked the same, and nobody knew which one a press would bring.
#[test]
fn pages_of_the_same_name_say_their_address_in_the_list_and_others_do_not() {
    let mut s = Screen::new();
    let mut all = vec![];
    for (name, url) in [
        ("Sign in", "https://example.org/one"),
        ("Bread", "https://example.org/bread"),
        ("Sign in", "https://example.org/two"),
        ("Opening hours on Sundays in the harbour", "https://example.org/hours/of/the/bakery/1"),
        ("Opening hours on Sundays in the harbour", "https://example.org/hours/of/the/bakery/2"),
    ] {
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: url.into(), profile: Profile::Mine }, name);
        });
        s.run(100.0);
        all.push(s.window.nova.desk.tab().unwrap().id);
    }
    s.over_nothing();
    s.run(300.0);
    s.shot("left-same-name");
    let heard = |s: &Screen| -> Vec<String> {
        let label = |it| s.window.ui.attr(it, "aria-label")?.text().map(|it| it.into_owned());
        s.all(".opened-go").into_iter().filter_map(label).collect()
    };
    assert_eq!(s.each(".opened-whose")[..2], ["example.org/one", "example.org/two"]);
    assert_eq!(heard(&s)[..3], ["Sign in, example.org/one", "Bread", "Sign in, example.org/two"]);
    assert_eq!(s.all(".opened-whose").len(), 4, "Bread needs none");
    for it in s.all(".opened-whose") {
        let (row, [x, _, w, _]) = (s.window.ui.closest(it, ".opened").unwrap(), s.rect(it));
        let [left, _, wide, _] = s.rect(row);
        assert!(w > 60.0 && x + w <= left + wide - 11.0, "its end is to be seen: {x} {w} in {left} {wide}");
        let name = s.part(row, ".fades");
        let [begins, _, long, _] = s.rect(name);
        assert!(
            long > 40.0 && begins + long <= x,
            "and the name beside it, apart also where both are cut: {begins} {long} before {x}"
        );
    }
    // As soon as one is alone with its name it needs no more than that.
    s.window.nova.act(|d| d.close_tab(all[0]));
    s.run(300.0);
    assert_eq!(s.each(".opened-go .fades")[..2], ["Bread", "Sign in"]);
}

/// Pages without a title are called like their site, and each address begins with that: "docs.exam ocs.example/signing" stood
/// there, the same name twice and both of them cut (#747).
#[test]
fn a_page_that_is_called_like_its_site_has_its_address_as_its_one_name() {
    let mut s = Screen::new();
    for url in ["https://docs.example/signing", "https://docs.example/keys"] {
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: url.into(), profile: Profile::Mine }, "docs.example");
        });
        s.run(100.0);
    }
    s.over_nothing();
    s.run(300.0);
    s.still("left-same-site");
    assert_eq!(s.each(".opened-go"), ["docs.example/signing", "docs.example/keys"]);
    assert!(s.all(".opened-whose").is_empty());
    let heard = |it| s.window.ui.attr(it, "aria-label").unwrap().text().unwrap().into_owned();
    assert_eq!(s.all(".opened-go").into_iter().map(heard).collect::<Vec<_>>(), s.each(".opened-go"));
}

/// With many of them the one in front stood below the edge, and nothing said that there were more, beside an empty half.
#[test]
fn many_pages_take_the_room_the_sessions_leave_and_the_one_in_front_is_in_sight() {
    let mut s = Screen::new();
    two(&mut s);
    let mut all = vec![];
    for n in 0..15 {
        all.push(page(&mut s, &format!("Page {n}")));
    }
    s.over_nothing();
    let see = |s: &mut Screen, of: String| {
        s.run(400.0);
        let (list, row) = (s.one(".opened-all"), s.one(&of));
        let ([_, top, _, high], [_, y, _, h]) = (s.rect(list), s.rect(row));
        (high, y >= top - 0.6 && y + h <= top + high + 0.6)
    };
    // The face of Nova over the list takes 119.
    s.window.ui.set_viewport(1200.0, 1020.0, 1.0);
    assert_eq!(see(&mut s, format!("#web-{}", all[14])), (15.0 * 36.0, true), "two sessions leave room for all");
    assert_eq!(fade(&s, ".left .scrolls"), 0);

    s.window.ui.set_viewport(1200.0, 720.0, 1.0);
    s.run(64.0);
    let list = s.one(".list");
    assert!(fade(&s, ".list") == 0 && s.rect(list)[3] > 90.0, "the sessions are all there");
    assert!(see(&mut s, format!("#web-{}", all[14])).1, "it does not go out of sight because the window got lower");
    for at in [0, 14, 3] {
        s.window.nova.act(|d| d.go_tab(all[at]));
        let (high, seen) = see(&mut s, format!("#web-{}", all[at]));
        assert!(seen && high >= 240.0, "{at} is in sight in {high}");
        assert_eq!(fade(&s, ".opened-all"), usize::from(at != 14), "{at}: it fades while more lies below");
    }
    // Who reads further up is not taken away from there.
    let list = s.one(".opened-all");
    s.window.nova.act(|d| d.go_tab(all[14]));
    s.run(100.0);
    s.window.ui.scroll_to(list, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto);
    s.run(100.0);
    s.window.nova.act(|d| d.fold_default());
    s.run(100.0);
    s.window.ui.set_viewport(1200.0, 680.0, 1.0);
    s.run(100.0);
    assert_eq!(s.window.ui.node(list).scroll.y, 0.0);
}

/// A name that begins somewhere else than the others makes a list look crooked.
#[test]
fn a_group_begins_at_20_what_is_in_it_at_36_and_every_end_stops_20_before_the_right() {
    let mut s = Screen::new();
    two(&mut s);
    settled_one(&mut s);
    page(&mut s, "Stripe docs");
    let first = s
        .window
        .nova
        .desk
        .left()
        .iter()
        .find_map(|it| if let nova_desk::Left::One(id) = it { Some(*id) } else { None })
        .unwrap();
    s.window.nova.act(|d| d.pin(first, true));
    all_work(&mut s);
    s.until("it is pinned", |s| !s.all(".pins").is_empty());
    s.over_nothing();
    s.run(400.0);
    let words = |s: &mut Screen, of: &str| {
        let node = s.all(of)[0];
        s.window.ui.rect(node).raw()
    };
    for (of, begins) in [
        (".pins span", 20.0),
        ("#default span", 20.0),
        (".session .name", 36.0),
        (".session .works-in", 36.0),
        (".opened-go .fades", 36.0),
        ("#settled span", 20.0),
    ] {
        let r = words(&mut s, of);
        assert!((r.x - begins).abs() < 0.6, "{of} begins at {}", r.x);
    }
    for of in ["#default .count", ".session .end"] {
        let r = words(&mut s, of);
        assert!((r.x + r.w - 252.0).abs() < 0.6, "{of} stops at {}", r.x + r.w);
    }
}

/// Two sessions side by side have two lines, and the one with the keyboard is the bright one.
#[test]
fn of_two_side_by_side_the_one_with_the_keyboard_is_chosen_in_the_list() {
    let mut s = Screen::new();
    two(&mut s);
    let ids: Vec<_> = s
        .window
        .nova
        .desk
        .left()
        .iter()
        .filter_map(|it| if let nova_desk::Left::One(id) = it { Some(*id) } else { None })
        .collect();
    let here = s.window.nova.here().unwrap();
    let other = *ids.iter().find(|it| **it != here).unwrap();
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window
        .nova
        .act(|d| d.put_down(nova_desk::Hold::Thing(other), nova_desk::Onto::Pane(pane, nova_desk::Side::Right)));
    s.until("both stand there", |s| s.all(".pane").len() == 2);
    s.run(100.0);
    assert_eq!(s.all(".session").len(), 2);
    for (at, id) in [(0, here), (1, other)] {
        let pane = s.all(".pane")[at];
        s.press_with(pane, PointerButton::Primary);
        s.run(100.0);
        let on = s.one(".session.on .what");
        let is = s.window.ui.attr(on, "id").and_then(|it| it.text()).unwrap_or_default().into_owned();
        assert_eq!(is, format!("side-{id}"));
    }
}

/// The empty room is the list, and so is a head that is no group.
#[test]
fn a_right_press_beside_the_sessions_begins_a_group() {
    let mut s = Screen::new();
    two(&mut s);
    let head = s.one("#default");
    s.press_with(head, PointerButton::Secondary);
    assert!(
        s.says(".pop .mi").starts_with("New group") && s.all(".session").len() == 2,
        "and nothing folds: {}",
        s.says(".pop .mi")
    );
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let room = s.one(".left-rest");
    let room = s.window.ui.rect(room).raw();
    assert!(room.h > 100.0, "there is room below the sessions: {room:?}");
    s.press_at(room.x + room.w / 2.0, room.y + room.h - 20.0, PointerButton::Secondary);
    assert!(s.says(".pop .mi").starts_with("New group"), "{}", s.says(".pop .mi"));
    s.choose("New group");
    s.types("Launch");
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| s.says(".group .fades") == "Launch");
}

/// A line that is cut through the middle looks broken, and nobody sees that the list goes on.
#[test]
fn a_list_that_goes_on_fades_and_one_that_fits_does_not() {
    let mut s = Screen::new();
    two(&mut s);
    s.run(64.0);
    assert_eq!(fade(&s, ".left .scrolls"), 0);
    s.window.ui.set_viewport(1200.0, 200.0, 1.0);
    s.run(64.0);
    assert_eq!(fade(&s, ".list"), 1);
}

/// The sign stands at the left in the middle of all lines, 7 before the words, and the end of the line has the time alone. Where
/// it is the person's turn a reader hears the word.
#[test]
fn how_a_session_stands_has_its_sign_and_one_that_was_read_has_none() {
    let mut s = real();
    // Solid is what the person has to do something about, open what goes on without them.
    let all = [
        ("asks", ".ico", ""),
        ("ready", ".ico", ""),
        ("wrong", ".ico", ""),
        ("busy", ".glyph", "1 min"),
        // Two that hold have two signs since 31 December, and each its word: one waited as a Comb that stood still, and that is no
        // other sign in a glance.
        ("holds", ".ico", ""),
        ("holds", ".ico", "Until "),
    ];
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        let mut ends = vec![];
        for (light, sign, says) in all {
            let has = |s: &Screen, it: &NodeId| {
                !s.window.ui.query_all_in(*it, &format!(".stands {sign}")).unwrap().is_empty()
            };
            let limit = |s: &Screen, it: &NodeId| s.window.ui.text_content(s.part(*it, ".end")).starts_with("Until ");
            let row = s.all(&format!(".session.{light}")).into_iter();
            let row = row.into_iter().find(|it| has(&s, it) && limit(&s, it) == (says == "Until ")).unwrap();
            let (stands, end, name) = (s.part(row, ".stands"), s.part(row, ".end"), s.part(row, ".name"));
            let time = s.window.ui.text_content(end);
            assert!(time.starts_with(says) && !time.is_empty() && time != "Waiting", "{light}: {time}");
            assert!(s.window.ui.query_all_in(end, ".ico, .glyph").unwrap().is_empty(), "{light}: the time alone");
            let [icon] = s.window.ui.query_all_in(stands, ".ico, .glyph").unwrap()[..] else { panic!("{light}") };
            let ([x, y, w, h], [rx, ry, rw, rh]) = (s.rect(icon), s.rect(row));
            let ([ex, ey, ew, _], [nx, ny, nw, nh]) = (s.rect(end), s.rect(name));
            assert_eq!((w, h, x + w + 7.0), (14.0, 14.0, nx), "{light}");
            assert!((y + h / 2.0 - ny - nh / 2.0).abs() <= 0.5, "{light} beside the name");
            if lines == Lines::Three {
                assert!((ny + nh / 2.0 - ry - rh / 2.0).abs() <= 0.5 && ey > ny, "the title is in the middle");
            } else {
                assert!(nx + nw <= ex - 10.0 + 0.5, "the title gives way: {light}");
            }
            assert_eq!(ex + ew, rx + rw - 12.0, "{light} ends where the line ends");
            ends.push(ey - ry);
        }
        assert!(ends.iter().all(|it| *it == ends[0]), "{ends:?}");
    }
    for read in s.all(".list .session.read:not(.holds)") {
        let (dot, name) = (s.part(read, ".stands .idle"), s.part(read, ".name"));
        let ([x, y, w, h], [_, ry, _, rh], [nx, ..]) = (s.rect(dot), s.rect(read), s.rect(name));
        assert_eq!((w, h, x + w + 10.5), (7.0, 7.0, nx), "at rest it has a small dot, on the middle of the others");
        assert!((y + h / 2.0 - ry - rh / 2.0).abs() <= 0.5);
    }
    let turned = s.all(".turned").len();
    assert_eq!(turned, 0, "nothing moves when the program begins");
}

/// "Every state has its word, in the row, in the list and for a screen reader" (#730). What works has a light that goes round, and
/// what rests has its dot, and neither has a word.
#[test]
fn every_state_that_one_waits_for_has_its_word_in_the_list_and_for_a_reader() {
    let mut s = real();
    let states =
        [("asks", "Needs you"), ("ready", "Done"), ("wrong", "Failed"), ("holds", "Waiting for npm run build")];
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        s.run(400.0);
        for (light, word) in states {
            for row in s.all(&format!(".list .session.{light}")) {
                let (what, seen) = (s.part(row, ".what"), s.window.ui.text_content(row));
                let heard = attr(&s, what, "aria-label");
                if seen.contains("Until ") {
                    assert!(heard.contains("Until "), "{heard}");
                    continue;
                }
                assert!(heard.contains(word), "{light}: {heard}");
                // With one line the sign says it alone, and the card and a reader have the word (decided 88).
                assert_eq!(seen.contains(word), lines != Lines::One, "{light} in {lines:?}: {seen}");
            }
        }
        for light in ["busy", "read:not(.holds)"] {
            let all = s.all(&format!(".list .session.{light}"));
            assert!(!all.is_empty());
            assert!(
                all.iter().all(|it| s.window.ui.query_all_in(*it, ".how, .comes-for").unwrap().is_empty()),
                "{light}"
            );
        }
    }
    // The slim list has no room for a word: the hint has it, on the card beside the tile.
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    s.run(400.0);
    s.over(s.all(".list .session.holds")[0]);
    s.run(600.0);
    let says = s.says(".about-stands");
    assert!(says.starts_with("Waiting for ") || says.starts_with("Until "), "{says}");
}

#[test]
fn the_ring_becomes_the_sign_in_one_short_move() {
    for calm in [false, true] {
        let mut s = Screen::new();
        s.asks_first();
        s.window.ui.reduced_motion = calm;
        // Only a ring that was seen turns into the sign: on a full computer both can come in one picture.
        s.say("hold on\nask rm -r old");
        s.until("its ring", |s| !s.all(".session.busy .stands .glyph").is_empty());
        s.goes_on("on");
        s.until("it asks", |s| !s.all(".session.asks.turned .stands .ico").is_empty());
        let seen = |s: &Screen| {
            s.window.ui.node(s.one(".session .stands .ico")).style().computed.number(Property::Opacity).unwrap_or(1.0)
        };
        assert_eq!(seen(&s) < 1.0, !calm, "less motion: {calm}");
        s.run(250.0);
        // Nor again when its row is drawn again.
        s.press("#new-tab");
        for _ in 0..20 {
            assert_eq!(seen(&s), 1.0);
            s.frame();
        }
    }
}

/// How bright the sign is at this part of its square, of 255, against what lies beside it.
fn sign_at(s: &mut Screen, [x, y]: [f32; 2]) -> i32 {
    let ([left, top, wide, high], scale) = (s.rect(s.one(".session .stands")), s.window.ui.scale);
    let image = s.image();
    let dot = |x: f32, y: f32| {
        i32::from(image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize].0[1])
    };
    (dot(left + x * wide, top + y * high) - dot(left - 3.0, top + y * high)).abs()
}

/// "Out of the dot of a session at rest, over into the tick": the ring was there and gone in one picture.
#[test]
fn the_ring_comes_out_of_the_dot_and_goes_out_in_its_place() {
    // The middle, and a place on the way where the line also stands with less motion.
    const MIDDLE: [f32; 2] = [0.5, 0.5];
    const LEFT: [f32; 2] = [0.155, 0.5];
    for calm in [false, true] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1200.0, 800.0, 2.0);
        s.asks_first();
        s.say("say Good");
        // One that is new has the dot for a moment before it begins as well.
        s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
        s.until("its dot", |s| !s.all(".session.read .stands .idle").is_empty());
        s.run(600.0);
        s.window.ui.reduced_motion = calm;
        s.types("hold on\nask rm -r old");
        s.for_an_agent();
        // Next to no time goes by until the engine answers, or the beginning is over before one looks.
        s.does(InputEvent::KeyDown {
            key: Key::Enter,
            mods: Modifiers::default(),
            repeat: false,
            physical: Default::default(),
        });
        s.comes("its ring", |s| !s.all(".session.busy .stands .glyph").is_empty());
        let (dot, first) = (sign_at(&mut s, MIDDLE), sign_at(&mut s, LEFT));
        assert!(dot > 20, "the middle is there at once: {dot}");
        assert_eq!(first < 8, !calm, "the line comes out of it: {first}, less motion: {calm}");
        // It runs, so it is not at every place at once: within a round it comes by here.
        let mut line = 0;
        for _ in 0..28 {
            s.run(50.0);
            line = line.max(sign_at(&mut s, LEFT));
        }
        assert!(line > 20, "and the line is there: {line}");

        s.goes_on("on");
        s.until("it asks", |s| !s.all(".session.asks .stands .ico").is_empty());
        let there = |s: &Screen| {
            let ring = s.all(".session .stands .ring-in").first().copied()?;
            Some(s.window.ui.node(ring).style().computed.number(Property::Opacity).unwrap_or(1.0))
        };
        let mut goes = vec![];
        while let Some(it) = there(&s) {
            assert!(goes.len() < 40, "it stays: {goes:?}");
            goes.push(it);
            s.frame();
        }
        if calm {
            assert!(goes.is_empty(), "with less motion it is gone at once: {goes:?}");
        } else {
            assert!(goes.len() >= 5 && goes.is_sorted_by(|a, b| a >= b), "it goes out in its place: {goes:?}");
            let leap = goes.windows(2).map(|it| it[0] - it[1]).fold(0.0, f32::max);
            assert!(leap < 0.4, "without a leap: {goes:?}");
        }
    }
}

/// A build that runs on behind the turn, on the real engine.
#[test]
fn a_session_whose_command_runs_on_waits_and_is_not_done() {
    let mut s = Screen::new();
    s.say("behind npm run build => 3 files\nsay It builds.");
    s.until("it waits", |s| !s.all(".session.holds .stands .ico").is_empty());
    assert_eq!(s.says(".session .end"), "now");
    assert!(s.window.nova.desk.running().is_empty(), "its turn is over");
    let heard = s
        .window
        .ui
        .attr(s.one(".session .what"), "aria-label")
        .and_then(|it| it.text())
        .unwrap_or_default()
        .into_owned();
    assert!(heard.contains("Waiting for npm run build") && !heard.contains("Done"), "{heard}");
    assert!(s.says(".session .where-it-works").starts_with("Waiting for npm run build"));
}

/// Else it looks like one that is done, and somebody who comes back does not know which of them they ended.
#[test]
fn a_session_that_i_stopped_says_so_until_its_next_message() {
    let mut s = Screen::new();
    s.say("say On it\nwait");
    // Its name is lit from the moment it was sent. Stopped before its agent has it, the message was never sent.
    s.until("it works, and its name is lit", |s| {
        s.says(".answer").contains("On it") && !s.all(".session.busy .name").is_empty()
    });
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.stop(thing));
    s.until("it says so", |s| s.says(".session .end") == "Stopped");
    assert_eq!(s.all(".session.read").len(), 1, "in the grey of the time");
    let line = s.one(".session .what");
    let heard = s.window.ui.attr(line, "aria-label").and_then(|it| it.text()).unwrap_or_default().into_owned();
    assert!(heard.contains("Stopped") && !heard.contains("Done"), "{heard}");
    s.press("#new-tab");
    s.run(100.0);
    assert_eq!(s.says(".session .end"), "Stopped", "also when it was looked at");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.window.nova.focus_box();
    s.run(100.0);
    s.say("say Hello");
    s.until("its answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.run(100.0);
    assert_ne!(s.says(".session .end"), "Stopped");
}

/// "Needs you" asked a person to go and look. The thing itself is often enough, and the title has the room of the word.
#[test]
fn a_row_that_is_my_turn_says_the_thing_itself_and_is_one_line_once_it_is_read() {
    let mut s = Screen::new();
    s.asks_first();
    let mut all = vec![];
    for (name, does) in [
        ("Old builds", "ask rm -r builds/2025"),
        ("Money back", "choose Giver, Taker"),
        ("Price list", "fail prices.csv is not there"),
        ("Slow checkout", "hold\nsay One request now, not 41"),
    ] {
        s.press("#new-tab");
        s.say(&format!("called {name}\n{does}"));
        all.push(s.window.nova.here().unwrap());
    }
    let long = [
        "Clear out the old builds of last year",
        "Who should get the money back this time",
        "Import the price list of every supplier",
        "Checkout is so slow on phones and laptops",
    ];
    all.iter().zip(long).for_each(|(id, name)| s.window.nova.act(|d| d.rename(*id, name)));
    s.press("#new-tab");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("all four", |s| {
        s.all(".session.asks").len() == 2 && s.all(".session.wrong").len() == 1 && s.all(".session.ready").len() == 1
    });
    let mine = |s: &Screen, id, what: &str| s.says(&format!("#side-{id} {what}"));
    let thing = |s: &Screen, id| mine(s, id, ".where-it-works") + &mine(s, id, ".asks-whole");
    s.until("their names", |s| all.iter().all(|id| mine(s, *id, ".name").len() > 30));
    assert_eq!(s.rect(s.one(".left"))[2], 272.0);
    let says = ["rm -r builds/2025", "Which one?", "prices.csv is not there", "One request now, not 41"];
    assert_eq!(all.iter().map(|id| thing(&s, *id)).collect::<Vec<_>>(), says);
    for (id, word) in all.iter().zip(["Needs you", "Needs you", "Failed", "Done"]) {
        assert_eq!(s.all(&format!("#side-{id} .stands")).len(), 1);
        assert!(!mine(&s, *id, ".end").contains(word), "the sign says it, and here is the time");
        assert!(mine(&s, *id, ".far").is_empty(), "the line is for what it says");
        let heard = attr(&s, s.one(&format!("#side-{id}")), "aria-label");
        assert!(heard.contains(word), "{heard}");
        // The first 22 letters are whole: they end before the name begins to fade. They were 24 while no time stood there.
        let name = s.one(&format!("#side-{id} .name"));
        let [_, _, wide, _] = s.rect(name);
        assert!(wide >= 22.0 * 8.0, "{wide} for {}", mine(&s, *id, ".name"));
    }
    // It was read: where it is stands there again in place of its last words.
    s.press(&format!("#side-{}", all[3]));
    s.until("it is open", |s| s.says(".answer").contains("One request now"));
    s.press("#new-tab");
    s.until("it was read", |s| s.all(".session.ready").is_empty());
    s.over_nothing();
    s.run(400.0);
    assert_eq!(mine(&s, all[3], ".works-in"), format!("Home{}", mine(&s, all[3], ".far-name")));
    assert!(!mine(&s, all[3], ".end").is_empty());
    // With three lines the project is there all the time, and a word when the person has to come. What it does is not in the list.
    s.window.nova.act(|d| d.set("lines", "3"));
    s.run(100.0);
    let word = |id| mine(&s, id, ".comes-for");
    // "Needs you" in the list and over the box, and the word for what is done is the owner's: "not just an icon" (#730).
    assert_eq!([all[0], all[2], all[3]].map(word), ["Needs you", "Failed", ""]);
    assert!(
        all.iter()
            .all(|id| !mine(&s, *id, "").contains("prices.csv") && mine(&s, *id, ".works-in").starts_with("Home"))
    );
}

/// "May I ch" stood right before "1 needs you", as if it were one word. The question has that line now, and nobody who helps
/// stands in it (decided 88). A reader hears of both.
#[test]
fn a_question_has_its_line_without_those_who_help() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("called Till\ntool start {\"words\": \"ask rm old.txt\", \"name\": \"Cleaner\"}\nask touch a-long-name-of-a-file.txt");
    let label = |s: &Screen| s.all(".session.asks .what").first().map(|it| attr(s, *it, "aria-label"));
    s.until("both ask", |s| {
        label(s).is_some_and(|it| it.contains("1 needs you")) && !s.all(".session .wants").is_empty()
    });
    for wide in [200, 272, 352] {
        s.window.nova.act(|d| d.make_left(Some(wide)));
        s.over_nothing();
        s.run(400.0);
        s.shot(&format!("asks-{wide}"));
        let row = s.one(".session.asks");
        assert!(s.window.ui.query_all_in(row, ".crew").unwrap().is_empty(), "{wide}");
        assert!(s.window.ui.query_all_in(row, ".far").unwrap().is_empty(), "{wide}");
        let ([asks, row], left) = ([s.part(row, ".wants"), row].map(|it| s.rect(it)), 28.0);
        assert!(
            (asks[0] - row[0] - left).abs() < 0.6 && asks[2] <= row[2] - left - 12.0,
            "{wide}: {asks:?} in {row:?}"
        );
    }
}

/// The list says it in a line. The whole of it is a card away.
#[test]
fn a_session_that_needs_me_says_what_for_on_its_card() {
    let mut s = Screen::new();
    s.asks_first();
    for (words, whole) in [("ask rm -r old", "rm -r old"), ("choose Red, Blue", "Which one?")] {
        s.press("#new-tab");
        s.say(words);
        s.until("the list says it", |s| !s.all(".session.on.asks").is_empty());
        let name = s.one(".session.on .name");
        s.over(name);
        s.until("the whole of it", |s| s.says("#about").contains(whole));
        s.over_nothing();
    }
}

/// The one in front was the darkest name in the list, on its brightest ground.
#[test]
fn the_session_in_front_has_a_bright_name_also_when_it_was_read() {
    let mut s = Screen::new();
    two(&mut s);
    let ink = |s: &Screen, what: &str| s.window.ui.node(s.one(what)).style().computed.color(Property::Color);
    s.until("both were read", |s| s.all(".session.read").len() == 2);
    assert_eq!(ink(&s, ".session.on .name"), ink(&s, ".tab.on"));
    assert_ne!(ink(&s, ".session.on .name"), ink(&s, ".session:not(.on) .name"));
}

#[test]
fn one_surround_reaches_the_footer_and_every_pane_edge() {
    for (mode, frame) in [("night", 26), ("ultra", 7)] {
        check_surround(mode, frame);
    }
}

fn check_surround(mode: &str, frame: u8) {
    let mut s = Screen::new();
    assert!(s.window.nova.act(|d| d.set("frame", mode)));
    two(&mut s);
    let mut wrong = Vec::new();
    for (name, width) in [("wide", 1440.0), ("narrow", 640.0), ("split", 1440.0)] {
        s.window.ui.set_viewport(width, 840.0, 1.0);
        if name == "split" {
            s.window.nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
        }
        s.over_nothing();
        s.run(600.0);
        s.shot(&format!("{mode}-{name}"));
        let image = s.image();
        let mut check = |x: f32, y: f32, grey| {
            let rgb = image.pixels[y as usize * image.width as usize + x as usize].rgb().0;
            if rgb != [grey; 3] {
                wrong.push((name, x, y, rgb, grey));
            }
        };
        // The selected frame runs unbroken from the tabs through the footer.
        check(2.0, 2.0, frame);
        check(2.0, 400.0, frame);
        check(width - 2.0, 400.0, frame);
        check(width / 2.0, 838.0, frame);
        let panes = s.all(".pane");
        assert_eq!(panes.len(), if name == "split" { 2 } else { 1 });
        for pane in panes {
            let [x, y, w, h] = s.rect(pane);
            for edge in [x, x + w - 1.0] {
                check(edge, y, frame);
                check(edge, y + h - 1.0, frame);
            }
            check(x + w / 2.0, y - 4.0, frame);
            check(x + w / 2.0, y + h + 2.0, frame);
            check(x + w + 2.0, y + 64.0, frame);
            check(x + 4.0, y + 64.0, 17);
            // The fade behind the composer must not paint over the lower half of the rim.
            for (a, b) in [(x + 40.0, y), (x + 40.0, y + h - 1.0), (x, y + h - 28.0), (x + w - 1.0, y + h - 28.0)] {
                let rim = image.pixels[b as usize * image.width as usize + a as usize].rgb().0;
                assert!(rim.iter().all(|v| (23..=30).contains(v)), "{name} rim at {a}, {b}: {rim:?}");
            }
        }
    }
    assert!(wrong.is_empty(), "scene, x, y, pixel, expected grey: {wrong:?}");
}

#[test]
fn the_list_and_tabs_share_a_darker_ground_and_keep_their_quiet_words_legible() {
    for mode in ["dusk", "night", "ultra", "black"] {
        navigation_contrast(mode);
    }
}

fn navigation_contrast(mode: &str) {
    let mut s = Screen::new();
    assert!(s.window.nova.act(|d| d.set("frame", mode)));
    s.window.ui.set_viewport(1200.0, 660.0, 1.0);
    two(&mut s);
    s.over_nothing();
    s.run(400.0);
    s.shot(&format!("{mode}-navigation"));
    let image = s.image();
    let mut ground = |what| {
        let [x, y, _, _] = s.rect(s.one(what));
        image.pixels[(y as usize + 2) * image.width as usize + x as usize + 2].rgb()
    };
    let left = ground(".left");
    assert_eq!(left, ground(".top"));
    let [x, y, w, _] = s.rect(s.one(".pane"));
    let above = image.pixels[(y as usize - 4) * image.width as usize + (x + w / 2.0) as usize].rgb();
    assert_eq!(above, left, "no lighter stripe between the tabs and the pane");
    let pane = s.window.ui.node(s.one(".pane")).style().computed.color(Property::BackgroundColor).to_rgba8().rgb();
    if mode == "ultra" {
        assert!(pane.0[1].saturating_sub(left.0[1]) >= 10, "{left:?} beside {pane:?}");
    } else {
        let [frame, page] = match mode {
            "dusk" => [43, 33],
            "black" => [11, 4],
            _ => [26, 17],
        };
        assert_eq!((left.0, pane.0), ([frame; 3], [page; 3]));
    }
    let chosen = s.window.ui.node(s.one(".tab.on")).style().computed.color(Property::BackgroundColor).to_rgba8().rgb();
    // With three lines each says its computer.
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.run(100.0);
    for (what, paper, least) in [
        (".tab:not(.on):not(.bright)", left, 7.0),
        (".session:not(.on) .name", left, 9.0),
        (".session:not(.on) .far", left, 7.0),
        // On the lighter grounds of Dusk even white has no more than 11.4 where one is chosen, and 16 on the pane.
        (".tab.on", chosen, if mode == "dusk" { 10.0 } else { 12.0 }),
        (".foot", left, 7.0),
        (".told", pane, 6.5),
        (".foot-under-box", pane, 6.5),
        (".answer .md p", pane, if mode == "dusk" { 13.0 } else { 15.0 }),
    ] {
        let ink = s.window.ui.node(s.all(what)[0]).style().computed.color(Property::Color).to_rgba8().rgb();
        assert!(ink.contrast(paper) >= least, "{what}: {ink:?} on {paper:?}");
    }
    let tab = *s.all(".tab:not(.on):not(.bright)").last().unwrap();
    s.over(tab);
    s.run(200.0);
    s.shot(&format!("{mode}-navigation-hover"));
    let style = &s.window.ui.node(tab).style().computed;
    assert_eq!(Some(style.color(Property::BackgroundColor)), style.var_color("--raised"));
}

#[test]
fn a_thousand_waiting_sessions_take_one_screen_on_the_left() {
    use nova_model::{Down, Host, HostId, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = Screen::new();
    let space = WorkspaceId::new();
    let mut project = Workspace::new(space, "Shop".into(), None, 1);
    project.rev = 1;
    let mut rows = vec![Row::Workspace(project)];
    for i in 1..=1_000 {
        let mut thread = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, format!("Question {i}"), i);
        thread.rev = 1;
        thread.mark = Mark::Asks;
        rows.push(Row::Thing(thread));
    }
    s.window.nova.act(|d| {
        d.link("other");
        d.hear(
            "other",
            Down::Welcome {
                protocol: PROTOCOL,
                host: Host {
                    id: HostId::new(),
                    name: "Studio".into(),
                    system: "macos".into(),
                    laptop: false,
                    made: None,
                    version: "1".into(),
                },
                start: StartId::new(),
                nova: ThingId::new(),
            },
        );
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
    });
    s.until("a thousand waiting sessions", |s| s.window.nova.desk.needs().len() == 1_000);
    s.press("#control");
    s.run(400.0);
    let count = s.all(".list .session").len();
    assert!((1..40).contains(&count), "{count} sessions mounted for one screen");
    assert_eq!(s.each(".list .name").first().unwrap(), "Question 1000");
    s.wheel(".list", 100_000.0);
    s.run(400.0);
    assert_eq!(s.each(".list .name").last().unwrap(), "Question 1");
    assert!(s.all(".list .session").len() < 40);

    s.window.nova.act(|d| d.make_group("Launch"));
    s.run(400.0);
    s.wheel(".list", 100_000.0);
    s.run(400.0);
    let row = |s: &Screen, name: &str| {
        s.all(".list .name").into_iter().find(|&node| s.window.ui.text_content(node) == name).unwrap()
    };
    s.press_with(row(&s, "Question 4"), PointerButton::Secondary);
    s.choose("Rename");
    s.run(200.0);
    s.types("Ticket 4");
    s.does(InputEvent::Command(EditCommand::MoveLeft { extend: false }));
    s.types("number ");
    s.does(InputEvent::Command(EditCommand::MoveRight { extend: false }));
    s.types("!");
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    let name = "Ticket number 4!";
    let line = row(&s, name);
    let group = s.one("#group-Launch");
    let (from, to) = (s.middle(line), s.middle(group));
    s.pulls(from, to);
    s.run(400.0);
    s.wheel(".list", 100_000.0);
    s.run(400.0);
    assert_eq!(s.each(".list [id^=in-] .name"), [name]);
    assert!(s.each(".list [id^=side-] .name").contains(&"Question 3".to_owned()));
}

/// The list with twelve sessions, each named after what a person said first: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "for looking at"]
fn pictures_of_twelve_names() {
    use nova_model::{Down, Host, HostId, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let said = [
        "hey can you have a look at the till, it charges twice when I press pay",
        "I would like you to have a look at why the build is so slow",
        "there is a bug in checkout.ts where the total is wrong after a refund",
        "Look into the memory leak in the image viewer and fix it",
        "refactor src/payments/gateway.rs so that retries are idempotent",
        "how do I deploy this to the server",
        "can u check why my tests keep failing on ci",
        "i think the invoices are sent twice, can you check?",
        "kannst du dir mal die Kasse anschauen, sie bucht doppelt ab",
        "es gibt einen Fehler in warenkorb.tsx wenn man zur\u{fc}ck geht",
        "ich m\u{f6}chte dass die Seite schneller l\u{e4}dt",
        "make the sidebar wider and remember its width",
    ];
    let mut s = Screen::new();
    let space = WorkspaceId::new();
    let mut project = Workspace::new(space, "Shop".into(), None, 1);
    project.rev = 1;
    let mut rows = vec![Row::Workspace(project)];
    for (said, at) in said.iter().zip(1..) {
        let mut thread =
            Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, nova_model::NEW.into(), 100 - at);
        thread.called_after(said, &[]);
        (thread.rev, thread.mark) = (1, Mark::Seen);
        rows.push(Row::Thing(thread));
    }
    s.window.nova.act(|d| {
        d.link("other");
        d.hear(
            "other",
            Down::Welcome {
                protocol: PROTOCOL,
                host: Host {
                    id: HostId::new(),
                    name: "Studio".into(),
                    system: "macos".into(),
                    laptop: false,
                    made: None,
                    version: "1".into(),
                },
                start: StartId::new(),
                nova: ThingId::new(),
            },
        );
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
    });
    s.run(600.0);
    s.press("#group-Shop");
    s.run(600.0);
    s.shot("names");
    s.press_with(s.all(".list .name")[0], PointerButton::Secondary);
    s.run(400.0);
    s.shot("names-menu");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    s.sheet("appearance");
    s.run(400.0);
    s.shot("names-settings");
}

/// The name comes in its place, and until then the old one stands there.
#[test]
fn a_session_is_named_anew_from_its_menu_and_agents_name_none_when_it_is_off() {
    let mut s = Screen::new();
    two(&mut s);
    let row =
        |s: &Screen, name: &str| s.all(".list .name").into_iter().find(|&node| s.window.ui.text_content(node) == name);
    let name = s.each(".list .name").first().unwrap().clone();
    s.press_with(row(&s, &name).unwrap(), PointerButton::Secondary);
    s.choose("Rename");
    s.run(200.0);
    s.types("Mine");
    s.key(Key::Enter, Modifiers::default());
    s.until("the person's name", |s| row(s, "Mine").is_some() && row(s, &name).is_none());
    s.press_with(row(&s, "Mine").unwrap(), PointerButton::Secondary);
    s.choose("Rename automatically");
    // Its agent has none, so it is the one of its first words.
    s.until("another name", |s| row(s, &name).is_some() && row(s, "Mine").is_none());

    assert!(s.window.nova.desk.names_sessions(), "agents do it by themselves");
    s.sheet("sessions");
    s.run(300.0);
    s.press("#names");
    s.run(300.0);
    assert!(!s.window.nova.desk.names_sessions());
    s.press("#names");
    s.run(300.0);
    assert!(s.window.nova.desk.names_sessions());
}

/// It was one block of up to twelve lines: what it is, where it stands and what ends it each have their own.
#[test]
fn the_menu_of_a_session_has_three_kinds_of_things_each_by_itself() {
    let mut s = Screen::new();
    two(&mut s);
    let row = s.all(".session:not(.on)")[0];
    s.press_with(row, PointerButton::Secondary);
    s.run(300.0);
    s.shot("menu-session");
    let mut groups = vec![vec![]];
    for it in s.all(".pop:not(.closing) :is(.mi, [role=separator])") {
        if s.window.ui.attr(it, "role").and_then(|it| Some(it.text()? == "separator")) == Some(true) {
            groups.push(vec![]);
        } else {
            groups.last_mut().unwrap().push(s.window.ui.text_content(it).trim().to_owned());
        }
    }
    assert_eq!(
        groups,
        [
            vec!["RenameF2", "Rename automatically", "Pin", "Copy link", "Fork"],
            // Its tab is one of two, so it can go into a window of its own.
            vec!["Send to…", "Move to new window", "Open beside", "Add to group", "Lines per session"],
            vec![nova_desk::words::SETTLE, "Delete"]
        ]
    );
    // How many lines each has is chosen there, too, and the one that holds has the tick.
    s.choose("Lines per session");
    s.run(300.0);
    let ticked = |s: &Screen| {
        s.each(".pop:not(.closing) .mi[aria-checked=true]").iter().map(|it| it.trim().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!((s.window.nova.desk.lines(), ticked(&s)), (Lines::Two, vec!["Two".to_owned()]));
    s.choose("Three");
    s.run(300.0);
    assert_eq!(s.window.nova.desk.lines(), Lines::Three);
    assert!(s.all(".session").into_iter().all(|it| s.window.ui.rect(it).raw().h == 76.0));
}

/// One waits for a command of its own, the other only for its helper. Stop is there where it ends something.
#[test]
fn the_menu_has_stop_only_where_something_can_be_stopped() {
    let builder = "tool start {\"words\": \"behind npm test\\nsay Ready\", \"name\": \"Builder\"}\nsay On it";
    for (words, stops) in [("behind npm test\nsay Ready", true), (builder, false)] {
        let mut s = Screen::new();
        s.say(words);
        let it = s.window.nova.here().unwrap();
        let waits = |s: &Screen| s.window.nova.desk.entry(it).is_some_and(|it| it.sign == Sign::Waits);
        s.until("it waits", |s| waits(s) && s.window.nova.desk.running().is_empty());
        s.press_with(s.all(".session")[0], PointerButton::Secondary);
        s.run(300.0);
        let lines: Vec<_> =
            s.all(".pop:not(.closing) .mi").into_iter().map(|it| s.window.ui.text_content(it)).collect();
        assert_eq!(lines.iter().any(|it| it.trim() == nova_desk::words::STOP), stops, "{lines:?}");
    }
}

/// A page that has no address yet has the same picture here as on its tab.
#[test]
fn a_new_page_has_one_picture_in_the_list_and_on_its_tab() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.press("#new-tab");
    s.press("#new-page");
    s.until("it stands in the list", |s| !s.all(".opened").is_empty());
    s.window.ui.set_viewport(1000.0, 700.0, 4.0);
    s.run(400.0);
    let shot = s.image();
    let scale = shot.width as f32 / 1000.0;
    // Which of its dots are lit, on a grid of its own: the two have another grey and another size.
    let mut lit = |what: &str| {
        let sign = s.one(what);
        let [x, y, w, h] = s.rect(sign);
        let at = |n: usize, from: f32, long: f32| ((from + long * (n as f32 + 0.5) / 28.0) * scale) as usize;
        let all: Vec<_> =
            (0..28 * 28).map(|n| shot.pixels[at(n / 28, y, h) * shot.width as usize + at(n % 28, x, w)].0[1]).collect();
        let half = all.iter().min().unwrap() / 2 + all.iter().max().unwrap() / 2;
        all.into_iter().map(|it| it > half).collect::<Vec<_>>()
    };
    let (here, there) = (lit(".opened-go svg"), lit(".tab.on .sign svg"));
    // A line may lie one dot beside where it is in the larger one.
    let near = |all: &[bool], n: usize| {
        (0..9).any(|d| {
            let (y, x) = ((n / 28 + d / 3).wrapping_sub(1), (n % 28 + d % 3).wrapping_sub(1));
            y < 28 && x < 28 && all[y * 28 + x]
        })
    };
    let other = |a: &[bool], b: &[bool]| (0..a.len()).filter(|n| a[*n] && !near(b, *n)).count();
    let (seen, others) = (there.iter().filter(|it| **it).count(), other(&here, &there) + other(&there, &here));
    assert!(seen > 60, "the test sees no picture");
    assert!(others < 5, "{others} dots are others where {seen} are lit");
}

/// 25 December: "it automatically added 2 to 3 new groups, but I wanted to put them under my own group."
#[test]
fn a_folder_makes_no_group_and_what_begins_in_it_goes_into_the_one_that_was_pressed() {
    let (mut s, folder) = (Screen::new(), tempfile::Builder::new().prefix("shop").tempdir().unwrap());
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(|d| _ = d.make_group("Launch"));
    s.run(200.0);
    let group = s.one(".group");
    s.press_with(group, PointerButton::Secondary);
    s.choose("Add a folder here");
    s.run(200.0);
    assert!(s.window.nova.take_dialogs().is_empty());
    s.press(".folders-system .folder-one");
    s.run(64.0);
    let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
    then(&mut s.window.nova, vec![folder.path().to_owned()]);
    s.run(200.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let it = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap();
    assert_eq!(it.group.as_deref(), Some("Launch"));
    assert_eq!(s.all(".group").len(), 1, "{:?}", s.each(".group"));
}

/// In the empty room of the list, with the right button.
fn opens_a_folder(s: &mut Screen) {
    super::change::list(&mut s.window.nova, crate::float::Under::Point(60.0, 150.0));
    s.run(200.0);
    s.choose("Open folder");
    s.run(200.0);
}

/// What it offers, from top to bottom.
fn folders(s: &Screen) -> Vec<String> {
    s.each(".sheet:not(.bye) .folder-name")
}

/// More repositories lie on the disk than the list has lines, and the folder one worked in last is none.
#[test]
fn a_folder_is_opened_from_the_list_with_where_one_worked_last_on_top() {
    let mut s = Screen::with(|data| {
        for n in 0..9 {
            std::fs::create_dir_all(data.join(format!("disk/code/clone-{n}/.git"))).unwrap();
        }
        std::fs::create_dir_all(data.join("disk/papers/taxes")).unwrap();
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let disk = s.folder().join("disk");
    // One that is a repository too, and in which nobody worked.
    crate::talk::projects::of(&mut s.window.nova, &disk.join("code/clone-0"));
    let taxes = crate::talk::projects::of(&mut s.window.nova, &disk.join("papers/taxes"));
    super::begin_in(&mut s.window.nova, taxes);
    s.run(200.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    opens_a_folder(&mut s);
    s.until("the disk was walked", |s| folders(s).len() >= 9);
    let all = folders(&s);
    assert_eq!(all[0], "taxes", "{all:?}");
    assert!(all[1..8].iter().all(|it| it.starts_with("clone-")), "{all:?}");
    let once: std::collections::HashSet<_> = all.iter().collect();
    assert_eq!(once.len(), all.len(), "none stands twice: {all:?}");
}

/// The disk is walked while one looks at what was found the last time, and a key was at the list before the newest is found.
#[test]
fn what_is_found_later_stands_below_and_the_chosen_folder_stays_chosen() {
    let mut s = Screen::with(|data| {
        for name in ["one", "two"] {
            std::fs::create_dir_all(data.join(format!("disk/code/{name}/.git"))).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    // The first time they stand as they are found, and then in their order.
    let mut before = vec![];
    for _ in 0..2 {
        opens_a_folder(&mut s);
        s.until("both", |s| folders(s).len() == 3);
        before = folders(&s);
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
    opens_a_folder(&mut s);
    s.key(Key::Down, Modifiers::default());
    std::fs::create_dir_all(s.folder().join("disk/code/late/.git")).unwrap();
    // After a while the disk is walked again.
    s.jump(31.0);
    crate::talk::folders::look(&mut s.window.nova, vec![]);
    s.until("the new one", |s| folders(s).len() == 4);
    let all = folders(&s);
    assert_eq!((&all[..2], &*all[2]), (&before[..2], "late"), "no line went away from under the hand");
    assert_eq!(s.says(".folder-row.on .folder-name"), before[1]);
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).project, Some(&*before[1]));
}

/// A path is pasted, and these keys come before the disk said anything about it.
fn pastes_and_presses(s: &mut Screen, path: &str, keys: &[Key]) {
    s.does(InputEvent::Text(path.into()));
    for &key in keys {
        let mods = Modifiers::default();
        s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
        s.does(InputEvent::KeyUp { key, mods, physical: Default::default() });
    }
}

#[test]
fn enter_before_the_disk_answers_opens_the_very_path_or_nothing() {
    let mut s = Screen::with(|data| {
        for name in ["tea-old", "coffee", "coffee-old"] {
            std::fs::create_dir_all(data.join("disk/work").join(name)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let (here, tabs) = (s.window.nova.here(), s.window.nova.desk.tabs().len());
    opens_a_folder(&mut s);
    // It is gone, and another one begins so.
    pastes_and_presses(&mut s, "~/work/tea", &[Key::Enter]);
    s.until("the disk answers", |s| folders(s).is_empty() || folders(s)[0] == "tea-old");
    s.run(200.0);
    assert_eq!(folders(&s).len(), 2, "what is there instead stands there, and nobody opened it");
    assert_eq!((s.window.nova.here(), s.window.nova.desk.tabs().len()), (here, tabs));
    // It is said over that one, and nobody chose it yet.
    let [says, row] = [".folders .models-none", ".folders-all .folder-row"].map(|it| {
        let node = s.one(it);
        s.rect(node)
    });
    assert_eq!((&*s.says(".folders .models-none"), says[1] < row[1]), ("This folder doesn't exist.", true));
    assert!(s.all(".folder-row.on").is_empty());
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert_eq!((s.window.nova.here(), s.window.nova.desk.tabs().len()), (here, tabs));
    assert_eq!(s.says(".folders .models-none"), "This folder doesn't exist.");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    opens_a_folder(&mut s);
    pastes_and_presses(&mut s, "~/work/coffee", &[Key::Enter]);
    s.until("a session there", |s| {
        s.window.nova.here().is_some_and(|it| s.window.nova.desk.paper(it).project == Some("coffee"))
    });
}

#[test]
fn a_path_typed_by_hand_is_said_to_be_missing_only_after_enter_while_something_begins_so() {
    let mut s = Screen::with(|data| {
        for name in ["t-one", "te-two", "tea-old"] {
            std::fs::create_dir_all(data.join("disk/work").join(name)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    opens_a_folder(&mut s);
    pastes_and_presses(&mut s, "~/work/", &[]);
    s.until("the disk answers", |s| folders(s)[0] == "work");
    let types = |s: &mut Screen, letter: &str, all: &[&str]| {
        s.does(InputEvent::Text(letter.into()));
        assert!(s.all(".folders .models-none").is_empty(), "{letter}");
        s.until("the disk answers", |s| {
            let there = folders(s);
            there[..there.len() - 1] == *all
        });
        assert!(s.all(".folders .models-none").is_empty() && s.all(".folder-row.on").is_empty(), "{letter}");
    };
    types(&mut s, "t", &["t-one", "te-two", "tea-old"]);
    types(&mut s, "e", &["te-two", "tea-old"]);
    let tabs = s.window.nova.desk.tabs().len();
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.says(".folders .models-none"), "This folder doesn't exist.");
    assert_eq!((s.window.nova.desk.tabs().len(), s.all(".folder-row.on").len()), (tabs, 0));
    types(&mut s, "a", &["tea-old"]);
    // Where nothing begins so it is said at once.
    s.does(InputEvent::Text("x".into()));
    s.until("the disk answers", |s| s.says(".folders-all") == "This folder doesn't exist.");
}

#[test]
fn the_window_of_the_system_opens_at_once_while_a_path_is_looked_for() {
    let mut s = Screen::with(|data| std::fs::create_dir_all(data.join("disk/work/tea")).unwrap());
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    opens_a_folder(&mut s);
    let tabs = s.window.nova.desk.tabs().len();
    // It is the last line, and that is where Up begins.
    pastes_and_presses(&mut s, "~/work/", &[Key::Up, Key::Enter]);
    assert_eq!(s.window.nova.take_dialogs().len(), 1);
    s.run(200.0);
    assert!(folders(&s).is_empty(), "{:?}", folders(&s));
    assert_eq!(s.window.nova.desk.tabs().len(), tabs, "no session began in a folder that nobody chose");
}

#[test]
fn what_stands_there_stays_until_the_disk_answers_and_no_line_is_lit_by_itself() {
    let mut s = Screen::with(|data| {
        for name in ["code/shop/.git", "work/tea"] {
            std::fs::create_dir_all(data.join("disk").join(name)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    opens_a_folder(&mut s);
    s.until("the repository", |s| folders(s).len() == 2);
    let before = folders(&s);
    pastes_and_presses(&mut s, "~/work/", &[]);
    assert_eq!((folders(&s), s.all(".folder-row.on").len()), (before, 0));
    s.until("the disk answers", |s| folders(s).len() == 3);
    assert_eq!(folders(&s)[..2], ["work", "tea"]);
    assert_eq!(s.says(".folder-row.on .folder-name"), "work");
}

/// What ran at night, and what an agent began for its own work, is not where the person was.
#[test]
fn a_run_of_a_routine_and_a_helper_are_not_where_one_worked_last() {
    use nova_model::{Down, Row, Thing};
    let names = ["mine", "nightly", "helped", "inside"];
    let mut s = Screen::with(|data| {
        names.iter().for_each(|it| std::fs::create_dir_all(data.join("disk").join(it)).unwrap());
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let disk = s.folder().join("disk");
    let all = names.map(|it| crate::talk::projects::of(&mut s.window.nova, &disk.join(it)));
    super::begin_in(&mut s.window.nova, all[0]);
    s.run(200.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let mine = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap().clone();
    let later = |n: i64| Thing {
        workspace: all[n as usize],
        touched: mine.touched + n,
        ..Thing::new(nova_model::ThingId::new(), all[0], Kind::Thread { pick: None }, "Orders".into(), mine.touched)
    };
    let rows = [
        Thing { routine: Some(nova_model::RoutineId::new()), ..later(1) },
        Thing { from: Some(mine.id), ..later(2) },
        Thing { from: Some(mine.id), inside: true, ..later(3) },
    ];
    let rows = rows.map(Row::Thing).to_vec();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
    opens_a_folder(&mut s);
    s.until("the folders", |s| folders(s).len() == 5);
    assert_eq!(folders(&s)[0], "mine", "{:?}", folders(&s));
}

/// A project of that name lies somewhere else, and nobody asked for that one.
#[test]
fn a_path_that_is_not_there_offers_no_project_from_elsewhere() {
    let mut s = Screen::with(|data| std::fs::create_dir_all(data.join("disk/code/shop")).unwrap());
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let shop = s.folder().join("disk/code/shop");
    crate::talk::projects::of(&mut s.window.nova, &shop);
    let tabs = s.window.nova.desk.tabs().len();
    opens_a_folder(&mut s);
    pastes_and_presses(&mut s, "~/shop", &[Key::Enter]);
    s.until("the disk answers", |s| s.says(".folders-all") == "This folder doesn't exist.");
    assert_eq!(folders(&s).len(), 1, "{:?}", folders(&s));
    assert_eq!(s.window.nova.desk.tabs().len(), tabs);
}

/// The folders come later than the words, and the hand is already on Enter.
#[test]
fn what_is_lit_by_itself_stays_lit_while_the_list_settles_until_a_hand_is_on_it() {
    let mut s = Screen::with(|data| std::fs::create_dir_all(data.join("disk/code/early/.git")).unwrap());
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    opens_a_folder(&mut s);
    s.until("the first one", |s| folders(s).len() == 2);
    // Each is newer than the one before it, and the disk is walked again while one looks.
    let comes = |s: &mut Screen, name: &str| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::create_dir_all(s.folder().join("disk/code").join(name).join(".git")).unwrap();
        s.jump(31.0);
        crate::talk::folders::look(&mut s.window.nova, vec![]);
        s.until("the new one", |s| folders(s).iter().any(|it| it == name));
    };
    comes(&mut s, "newer");
    assert_eq!(folders(&s)[..2], ["newer", "early"], "nobody touched it, so it stands in its order");
    assert_eq!(s.says(".folder-row.on .folder-name"), "early");
    let first = s.all(".sheet:not(.bye) .folder-one")[0];
    s.over(first);
    comes(&mut s, "newest");
    assert_eq!(folders(&s)[..3], ["newer", "early", "newest"], "the pointer is on it");
    assert_eq!(s.says(".folder-row.on .folder-name"), "early");
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).project, Some("early"));
}

/// Enter opens what a picture lit. Where somebody went to the line that goes, that is nothing more. Where the sheet had lit it
/// by itself, that is the next one, and only once one sees it.
#[test]
fn when_the_first_line_goes_enter_opens_no_other_in_its_place() {
    for by_key in [true, false] {
        let mut s = Screen::with(|data| {
            ["one", "two"].iter().for_each(|it| std::fs::create_dir_all(data.join("disk").join(it)).unwrap());
        });
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        let disk = s.folder().join("disk");
        let [one, _] = ["one", "two"].map(|it| crate::talk::projects::of(&mut s.window.nova, &disk.join(it)));
        super::begin_in(&mut s.window.nova, one);
        s.run(200.0);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".answer").contains("Hello"));
        opens_a_folder(&mut s);
        s.until("both", |s| folders(s).len() == 3);
        if by_key {
            s.key(Key::Down, Modifiers::default());
            s.key(Key::Up, Modifiers::default());
        }
        assert_eq!(s.says(".folder-row.on .folder-name"), "one");
        let tabs = s.window.nova.desk.tabs().len();
        s.window.nova.act(|d| d.close_project(one, true));
        // The hand was on its way to the line that was still lit.
        s.key(Key::Enter, Modifiers::default());
        s.until("it is gone", |s| folders(s)[0] == "two");
        let still = |s: &Screen| (s.window.nova.desk.tabs().len(), s.all(".sheet:not(.bye) .folders").len());
        assert_eq!(still(&s), (tabs, 1));
        if by_key {
            assert!(s.all(".folder-row.on").is_empty());
            s.key(Key::Enter, Modifiers::default());
            s.run(200.0);
            assert_eq!(still(&s), (tabs, 1));
            s.key(Key::Down, Modifiers::default());
        }
        assert_eq!(s.says(".folder-row.on .folder-name"), "two");
        s.key(Key::Enter, Modifiers::default());
        s.until("a session there", |s| {
            s.window.nova.here().is_some_and(|it| s.window.nova.desk.paper(it).project == Some("two"))
        });
    }
}

#[test]
fn an_arrow_to_a_line_that_is_gone_with_the_answer_leaves_the_very_path_lit() {
    let mut s = Screen::with(|data| {
        for name in ["code/shop/.git", "work/tea"] {
            std::fs::create_dir_all(data.join("disk").join(name)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    opens_a_folder(&mut s);
    s.until("the repository", |s| folders(s).len() == 2);
    pastes_and_presses(&mut s, "~/work/tea", &[Key::Down]);
    assert_eq!(s.says(".folder-row.on .folder-name"), "shop");
    s.until("the disk answers", |s| folders(s)[0] == "tea");
    assert_eq!(s.says(".folder-row.on .folder-name"), "tea");
    s.key(Key::Enter, Modifiers::default());
    s.until("a session there", |s| {
        s.window.nova.here().is_some_and(|it| s.window.nova.desk.paper(it).project == Some("tea"))
    });
}

/// The same with Cmd+T first: the new tab knows where one stood when it was opened.
#[test]
fn a_folder_let_go_on_a_new_tab_begins_in_the_group_one_came_from() {
    use stencil_ui::{DragData, DragKinds, DragOps, DropOp, InputEvent};
    let (mut s, folder) = (Screen::new(), tempfile::Builder::new().prefix("shop").tempdir().unwrap());
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let first = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.put_in_group(first, Some("Launch")));
    s.run(200.0);
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(200.0);
    let ((x, y), allowed, mods) = (s.middle(s.one(".left")), DragOps::COPY, Modifiers::default());
    s.does(InputEvent::DragEnter { x, y, kinds: DragKinds { files: 1, text: false, urls: false }, allowed, mods });
    s.does(InputEvent::Drop {
        x,
        y,
        data: DragData { files: vec![folder.path().to_owned()], ..Default::default() },
        op: DropOp::Copy,
    });
    s.run(200.0);
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let it = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap();
    assert!(it.id != first && it.group.as_deref() == Some("Launch"), "{:?}", it.group);
}

/// The owner, 25 December: "it could minimize to just icons or letters on the side rail as one column, if the user chose to".
#[test]
fn the_slim_list_is_one_column_of_letters_with_the_same_sessions_signs_and_places() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let mut all = vec![];
    for (name, does) in [
        ("Fix the till", "choose Yes, No"),
        ("Fix the address", "fail The disk is full."),
        ("Launch page", "wait"),
        ("tea", "hold\nsay Done."),
    ] {
        s.press("#new-tab");
        s.say(&format!("called {name}\n{does}"));
        all.push(s.window.nova.here().unwrap());
    }
    s.press("#new-tab");
    // An answer that comes while its talk is in front has been seen, and the list never says "Done" of it. So it waits until
    // the person is somewhere else, however slow this window is.
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("all of it", |s| {
        [".wrong", ".ready", ".asks"].iter().all(|it| !s.all(&format!(".session{it}")).is_empty())
    });
    let order = |s: &Screen| s.all(".list .what").into_iter().map(|it| attr(s, it, "id")).collect::<Vec<_>>();
    let (whole, was) = (s.rect(s.one(".left"))[2], order(&s));
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    let slim = crate::panes::SLIM;
    assert_eq!((s.rect(s.one(".left"))[2], s.rect(s.all(".pane")[0])[0]), (slim, slim));
    assert_eq!(order(&s), was, "the same ones in the same order");
    let says = |s: &Screen, id| s.says(&format!("#side-{id} .letters"));
    // Its first words were its name until it was called something.
    s.until("its own name", |s| s.window.nova.desk.entry(all[3]).is_some_and(|it| it.name.eq_ignore_ascii_case("tea")));
    s.run(100.0);
    assert_eq!(all.iter().map(|id| says(&s, *id)).collect::<Vec<_>>(), ["Fi", "Fa", "Lp", "Te"]);
    // Each is a tile in the middle, with its sign at its corner. What works has light in its letters and no sign.
    for (id, sign) in all.iter().zip([true, true, false, true]) {
        let row = s.one(&format!(".session:has(#side-{id})"));
        let [x, _, w, h] = s.rect(row);
        assert_eq!((w, h, (x + w / 2.0 - slim / 2.0).abs() <= 0.5), (36.0, 36.0, true), "{:?}", s.rect(row));
        assert_eq!(s.all(&format!("#side-{id} .end .ico")).len(), usize::from(sign));
    }
    // Inbox, Find and Nova stand over them, each once.
    for what in ["#control", "#find", "#nova-tile"] {
        let [x, y, w, _] = s.rect(s.one(what));
        assert!(x >= 0.0 && x + w <= slim && y >= 48.0, "{what}");
        assert_eq!(w, 36.0, "{what} is as wide as the tiles below it");
    }
    // The thumb of the scrollbar is 6 wide at the end of the list, and no sign lies under it.
    let [x, _, w, _] = s.rect(s.one(".list"));
    let [sx, _, sw, _] = s.rect(s.one(&format!("#side-{} .end", all[0])));
    assert!(sx + sw + 8.0 <= x + w, "the sign ends at {}, the list at {}", sx + sw, x + w);
    // A reader hears all of it.
    let heard = attr(&s, s.one(&format!("#side-{}", all[1])), "aria-label");
    assert!(heard.contains("Fix the address") && heard.contains("Failed"), "{heard}");
    // A press goes there, and the same key brings the names back, as wide as they were.
    s.press(&format!("#side-{}", all[1]));
    assert_eq!(s.window.nova.here(), Some(all[1]));
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    assert_eq!((s.rect(s.one(".left"))[2], s.all(".letters").len()), (whole, 0));
    assert!(s.says(".list").contains("Fix the address"));
}

#[test]
fn a_tile_says_who_it_is_soon_and_settings_make_it_slim_and_whole() {
    let mut s = Screen::new();
    two(&mut s);
    s.window.nova.act(|d| d.set("slim", "on"));
    s.run(300.0);
    let tile = s.all(".session")[0];
    let named = attr(&s, s.all(".session .what")[0], "aria-label");
    let (x, y) = s.middle(tile);
    s.does(stencil_ui::InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
    s.run(250.0);
    assert!(s.all("#about").is_empty(), "not while it only passes");
    s.run(100.0);
    assert!(!s.says(".about-name").is_empty() && named.starts_with(&s.says(".about-name")), "{named}");
    assert_eq!(s.each(".about-says")[..2], ["Home", "MacBook Pro"], "what a tile leaves out");
    let card = s.rect(s.one("#about"));
    assert!(card[0] >= crate::panes::SLIM, "beside the tiles: {card:?}");
    s.press_with(tile, PointerButton::Secondary);
    assert!(s.says(".pop .mi").contains("Rename"), "{}", s.says(".pop .mi"));
    // There is no room to write a name in a tile, so the whole list comes over the window for that.
    s.choose("Rename");
    s.run(300.0);
    s.instead("Launch page");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!((s.all(".left.over").len(), s.says(".letters").contains("Lp")), (0, true), "{}", s.says(".letters"));
}

/// It had no place there: who had put something away had to make the list wide to find it.
#[test]
fn what_is_settled_opens_from_the_foot_of_the_slim_list_beside_it() {
    let mut s = with(33, |n, it| it.settled = n >= 20);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("both parts", |s| s.says("#settled") == "Settled13");
    s.press("#settled");
    s.run(300.0);
    let rows = |s: &Screen| s.each(".rest .session .what");
    let wide = rows(&s);
    assert_eq!(wide.len(), 5);
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    assert!(rows(&s).is_empty(), "there is no room for them in one column");
    let (tile, list, foot) = (s.rect(s.one("#settled")), s.rect(s.one(".list")), s.rect(s.one("#foot")));
    assert!(
        tile[2] == 36.0 && tile[1] >= list[1] + list[3] && tile[1] + tile[3] <= foot[1],
        "{tile:?} between {list:?} and {foot:?}"
    );
    assert_eq!(
        (s.says("#settled"), s.all("#settled .ico").len(), attr(&s, s.one("#settled"), "aria-label")),
        ("13".into(), 1, "Settled, 13".into())
    );
    s.press("#settled");
    s.run(300.0);
    assert_eq!(rows(&s), wide, "the same, in the same words");
    let card = s.rect(s.one(".sheet:not(.bye)"));
    assert!(
        card[0] >= crate::panes::SLIM && (card[1] + card[3] - tile[1] - tile[3]).abs() < 1.0,
        "{card:?} beside {tile:?}"
    );
    assert!(s.all(".left.slim .session .letters").len() > 5, "and the column stays");
    s.press("#settled-more");
    s.run(300.0);
    assert_eq!(rows(&s).len(), 13);
    s.press("#settled");
    s.run(300.0);
    assert!(rows(&s).is_empty(), "the same press closes it");
    // One of them leads to its session, and the card goes.
    s.press("#settled");
    s.run(300.0);
    let first = s.all(".rest .session .what")[0];
    let id = attr(&s, first, "id");
    s.press_with(first, PointerButton::Primary);
    s.run(300.0);
    assert_eq!((s.window.nova.here().map(|it| format!("side-{it}")), rows(&s).len()), (Some(id), 0));
}

/// With the last one brought back there is nothing to show.
#[test]
fn the_card_of_what_is_settled_goes_with_the_last_of_it() {
    let mut s = Screen::new();
    s.say("say Done with it");
    s.until("it rests", |s| s.says(".answer").contains("Done with it") && s.window.nova.desk.running().is_empty());
    let id = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.close_tab(d.tab().unwrap().id));
    s.window.nova.act(|d| d.settle(id, true));
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("its tile", |s| !s.all("#settled").is_empty());
    s.press("#settled");
    s.run(300.0);
    let row = s.one(".rest .session");
    s.over(row);
    s.run(100.0);
    s.press(".rest .tick");
    s.until("it is back", |s| s.all("#settled").is_empty());
    s.run(300.0);
    assert!(s.all(".sheet:not(.bye)").is_empty());
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_slim_list() {
    let mut s = real();
    let all: Vec<_> = s
        .window
        .nova
        .desk
        .things()
        .filter(|it| it.mark == nova_model::Mark::Seen && it.is_thread())
        .map(|it| it.id)
        .collect();
    let put: std::collections::HashSet<_> = all.into_iter().take(12).collect();
    s.window.nova.act(|d| {
        let rows: Vec<_> = d
            .things()
            .filter(|it| put.contains(&it.id))
            .cloned()
            .map(|mut it| {
                (it.rev, it.settled) = (3, true);
                nova_model::Row::Thing(it)
            })
            .collect();
        d.hear("office", nova_model::Down::Rows { rev: 3, rows, anew: false });
    });
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.over_nothing();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(500.0);
    s.shot("slim");
    if !s.all(".slim #settled .ico").is_empty() {
        s.press("#settled");
        s.over_nothing();
        s.run(500.0);
        s.shot("slim-settled");
    }
}

/// "2" alone does not say of what.
#[test]
fn a_closed_group_is_a_tile_with_its_letters_and_its_number() {
    let mut s = with(8, |n, it| it.group = Some(if n < 3 { "Launch" } else { "Taxes" }.into()));
    s.until("both groups", |s| s.all(".group").len() == 2);
    for (group, open) in [("#group-Launch", "true"), ("#group-Taxes", "false")] {
        if attr(&s, s.one(group), "aria-expanded") != open {
            s.press(group);
            s.run(300.0);
        }
    }
    s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
    let tile = s.one("#group-Taxes");
    let (all, letters, count) = (s.rect(tile), s.part(tile, ".letters"), s.part(tile, ".count"));
    let (letters, [x, y, w, h]) = (s.rect(letters), s.rect(count));
    assert_eq!((s.window.ui.text_content(tile), all[2], all[3]), ("Ta5".into(), 36.0, 36.0));
    assert!(
        x + w <= all[0] + 36.5 && y + h <= all[1] + 36.5 && x >= letters[0] + letters[2] - 6.0,
        "{all:?} {letters:?} {:?}",
        [x, y, w, h]
    );
    assert_eq!(s.rect(s.one("#group-Launch"))[2], 0.0, "of an open one its sessions stand there");
}

#[test]
fn pulled_very_narrow_the_list_snaps_to_letters_and_pulled_out_again_it_has_its_names() {
    let mut s = Screen::new();
    two(&mut s);
    let grip = s.one(".beside-list .divider");
    let wide = |s: &mut Screen| s.rect(s.one(".left"))[2];
    let from = s.middle(grip);
    s.pulls(from, (150.0, from.1));
    s.run(300.0);
    assert_eq!((wide(&mut s), s.all(".session .letters").len()), (crate::panes::SLIM, 2));
    let from = s.middle(s.one(".beside-list .divider"));
    s.pulls(from, (from.0 + 20.0, from.1));
    s.run(300.0);
    assert_eq!(wide(&mut s), crate::panes::SLIM, "a little is not enough");
    let from = s.middle(s.one(".beside-list .divider"));
    s.pulls(from, (300.0, from.1));
    s.run(300.0);
    let now = wide(&mut s);
    assert!(now > 250.0 && s.all(".letters").is_empty(), "{now}");
}

/// A hundred sessions, in eight groups of the person: twelve in each, and four in Default.
fn hundred() -> Screen {
    let mut s = with(100, |n, it| it.group = (n >= 4).then(|| format!("Group{}", n % 8)));
    s.until("all groups", |s| s.all(".group").len() == 8);
    s.run(600.0);
    s
}

#[test]
fn a_settled_helper_can_be_renamed_in_its_pane_without_opening_settled() {
    use super::change::{Named, name};
    let [parent, helper] = [nova_model::ThingId::new(), nova_model::ThingId::new()];
    let mut s = with(3, |n, it| {
        if n == 0 {
            it.id = parent;
        } else {
            it.settled = true;
            if n == 1 {
                it.id = helper;
                it.from = Some(parent);
            }
        }
    });
    s.window.nova.act(|d| {
        d.make_left(Some(272));
        d.go(View::Thing(helper));
    });
    // Opening the tab updates the desk before its list is drawn.
    s.until("the helper and the list", |s| s.window.nova.here() == Some(helper) && !s.all("#settled").is_empty());
    assert_eq!(s.says("#settled"), "Settled1");
    name(&mut s.window.nova, Named::Session(helper));
    s.run(300.0);
    assert_eq!(s.all("#naming").len(), 1);
    assert!(s.all(".rest").is_empty());
}

#[test]
fn rename_from_a_background_helper_tab_shows_the_field_now() {
    use super::change::{Named, name};
    let [parent, helper] = [(); 2].map(|_| nova_model::ThingId::new());
    let mut s = with(2, |n, it| {
        if n == 0 {
            it.id = parent;
        } else {
            it.id = helper;
            it.from = Some(parent);
            it.settled = true;
        }
    });
    s.window.nova.act(|d| {
        d.go(View::Thing(helper));
        d.go(View::Thing(parent));
    });
    s.run(300.0);
    assert!(s.window.nova.desk.has_tab(View::Thing(helper)));
    assert_eq!(s.window.nova.here(), Some(parent));
    name(&mut s.window.nova, Named::Session(helper));
    s.run(300.0);
    assert_eq!(s.all("#naming").len(), 1);
    assert_eq!(s.window.nova.here(), Some(helper));
    assert!(s.all(".rest").is_empty());
}

#[test]
fn rename_from_the_slim_list_when_a_settled_session_asks() {
    use super::change::{Named, is_listed, name};
    for helper in [false, true] {
        let [parent, asks] = [(); 2].map(|_| nova_model::ThingId::new());
        let mut s = with(2, |n, it| {
            it.settled = true;
            if n == 0 {
                it.id = parent;
            } else {
                it.id = asks;
                it.from = helper.then_some(parent);
                it.mark = nova_model::Mark::Asks;
            }
        });
        if helper {
            s.window.nova.act(|d| d.go(View::Thing(asks)));
        }
        s.run(300.0);
        assert!(is_listed(&s.window.nova, asks));
        s.key(Key::Char('b'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        assert!(s.window.nova.slim());
        name(&mut s.window.nova, Named::Session(asks));
        s.run(300.0);
        assert_eq!(s.all(".left.over #naming").len(), 1, "helper {helper}");
    }
}

/// So many sessions on another computer, the newest first, all of them read.
pub fn with(count: i64, more: impl Fn(i64, &mut nova_model::Thing)) -> Screen {
    use nova_model::{Down, Host, HostId, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
    space.rev = 1;
    let mut rows = vec![Row::Workspace(space.clone())];
    for n in 0..count {
        let mut it =
            Thing::new(ThingId::new(), space.id, Kind::Thread { pick: None }, format!("Session {n}"), now - n * 60_000);
        (it.rev, it.mark) = (1, Mark::Seen);
        more(n, &mut it);
        rows.push(Row::Thing(it));
    }
    s.window.nova.act(|d| {
        d.link("other");
        let host = Host {
            id: HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
    });
    s
}

/// Words that wait for a session on a computer that is not there are the ones one forgets.
#[test]
fn what_is_unsent_stands_in_the_row_while_its_computer_is_away() {
    let mut s = with(3, |_, _| {});
    let id = s.window.nova.desk.things().find(|it| it.name == "Session 1").unwrap().id;
    s.window.nova.act(|d| d.typed(id, "Is Friday right?"));
    s.window.nova.act(|d| d.link("other"));
    s.run(400.0);
    assert!(!s.window.nova.desk.away_from(id).is_empty());
    let says = |s: &Screen| s.all(".unsent").into_iter().map(|it| attr(s, it, "title")).collect::<Vec<_>>();
    assert_eq!(says(&s), ["Unsent message"]);
    s.window.nova.act(|d| d.typed(id, ""));
    s.run(32.0);
    assert_eq!(says(&s), [""; 0]);
}

/// Forty that help somebody else took a tenth of a core once: with each of their steps the list, the tabs, the heads and the
/// open talk were made anew, and all that is settled was sorted, also while nobody saw it.
#[test]
fn what_happens_to_somebody_who_is_not_shown_draws_nothing() {
    use nova_model::{Down, Mark, Row, Thing, ThingId, Work};
    let mut s = with(33, |n, it| it.settled = n >= 20);
    let called = |s: &Screen, name: &str| s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let (front, away) = (called(&s, "Session 3"), called(&s, "Session 26"));
    s.window.nova.act(|d| d.go(View::Thing(front.id)));
    let hears = |s: &mut Screen, it: Thing| {
        s.window.nova.act(|d| d.hear("other", Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }));
        s.run(100.0);
    };
    let mut helper = Thing::new(ThingId::new(), away.workspace, Kind::Thread { pick: None }, "Helps".into(), away.made);
    (helper.rev, helper.inside, helper.from) = (2, true, Some(away.id));
    helper.mark = Mark::Working { work: Work::Run };
    hears(&mut s, helper.clone());
    s.run(600.0);
    let drawn =
        || [super::DRAWS.get(), crate::top::DRAWS.get(), crate::panes::FRAMES.get(), crate::panes::tests::WORKED.get()];
    crate::news::CAME.set(Some(Default::default()));
    let before = drawn();
    for step in 3..13 {
        (helper.rev, helper.line, helper.touched) = (step, format!("Step {step}"), helper.touched + 1_000);
        hears(&mut s, helper.clone());
    }
    let came = crate::news::CAME.take();
    assert_eq!(drawn(), before, "the list, the tabs, the heads and the talk, for ten steps of somebody else: {came:?}");
    // What is shown says at once what is new, and so does its tab.
    let mut front = front;
    (front.rev, front.name) = (20, "Another name".into());
    hears(&mut s, front.clone());
    assert!(drawn().iter().zip(before).all(|(now, was)| *now > was), "{before:?} and then {:?}", drawn());
    assert!(s.says(".list").contains("Another name") || s.says("#tabs").contains("Another"), "{}", s.text());
    // One of the settled is looked at only while they are unfolded.
    s.press("#settled");
    s.run(400.0);
    let (before, mut settled) = (super::DRAWS.get(), called(&s, "Session 21"));
    (settled.rev, settled.name) = (21, "Settled long ago".into());
    hears(&mut s, settled);
    assert!(super::DRAWS.get() > before && s.says(".rest").contains("Settled long ago"), "{}", s.says(".rest"));
}

/// The owner, 25 December: "Settled should only show about 5, and under that 'Show more', and then obviously a 'Show less'".
#[test]
fn settled_shows_five_and_more_with_each_press_below_them() {
    let mut s = with(33, |n, it| it.settled = n >= 20);
    s.until("both parts", |s| s.says("#settled") == "Settled13" && s.all(".list .session").len() >= 8);
    s.run(300.0);
    let rows = |s: &Screen| s.all(".rest .session");
    let first = |s: &mut Screen| s.rect(s.all(".list .session")[0]);
    let heard = |s: &Screen| attr(s, s.one("#settled"), "aria-label");
    let above = first(&mut s);
    assert_eq!(heard(&s), "Settled, 13");
    s.tap("#settled");
    let grows: Vec<_> = (0..30).map(|_| (s.frame(), s.rect(s.one(".rest-place"))[3]).1).collect();
    let end = *grows.last().unwrap();
    assert!(grows.windows(2).all(|two| two[1] - two[0] < end * 0.45), "it does not jump: {grows:?}");
    assert!(grows.iter().filter(|it| (1.0..end - 1.0).contains(*it)).count() > 5, "{grows:?}");
    s.run(300.0);
    assert_eq!((rows(&s).len(), s.says("#settled-more"), s.all("#settled-less").len()), (5, "Show 8 more".into(), 0));
    assert_eq!((heard(&s), first(&mut s)), ("Settled, 13, 5 shown".into(), above));
    let (names, five) = (s.each(".rest .name"), rows(&s));
    assert_eq!(names, ["Session 20", "Session 21", "Session 22", "Session 23", "Session 24"], "the newest");
    let head = s.rect(s.one("#settled"));
    let stood: Vec<_> = five.iter().map(|it| s.rect(*it)).collect();
    s.press("#settled-more");
    s.run(400.0);
    assert_eq!(rows(&s)[..5], five, "those that were there are the same ones");
    assert_eq!(s.rect(s.one("#settled")), head, "nor does its head move");
    assert_eq!(
        five.iter().map(|it| s.rect(*it)[1] - stood[0][1]).collect::<Vec<_>>(),
        stood.iter().map(|it| it[1] - stood[0][1]).collect::<Vec<_>>()
    );
    assert_eq!((rows(&s).len(), s.all("#settled-more").len(), s.says("#settled-less")), (13, 0, "Show less".into()));
    // It takes less than half of the list, and the open sessions keep the rest.
    let (left, rest) = (s.rect(s.one(".left")), s.rect(s.one(".rest")));
    assert!(rest[3] <= left[3] * 0.45 + 1.0 && first(&mut s) == above, "{rest:?} in {left:?}");
    to_the_end(&mut s);
    let (less, rest) = (s.rect(s.one("#settled-less")), s.rect(s.one(".rest")));
    assert!(less[1] + less[3] <= rest[1] + rest[3] - 28.0, "it does not lie in what fades: {less:?} in {rest:?}");
    s.press("#settled-less");
    s.run(400.0);
    assert_eq!(rows(&s).len(), 5);
    // Folded and opened again it begins at five, whatever it was before.
    s.press("#settled-more");
    s.press("#settled");
    s.run(400.0);
    s.press("#settled");
    s.run(400.0);
    assert_eq!((rows(&s).len(), s.each(".rest .tick").len()), (5, 5), "each can be brought back");
}

/// What stands last in the list ("53 more") can be read: it is above what fades there.
#[test]
fn the_last_line_of_the_list_stands_above_what_fades() {
    for count in [16, 60] {
        let mut s = with(count, |_, _| {});
        s.window.ui.set_viewport(1440.0, 500.0, 1.0);
        s.until("the list", |s| s.all(".list .session").len() > 3);
        for _ in 0..6 {
            s.wheel(".list", 100_000.0);
            s.run(100.0);
        }
        let list = s.rect(s.one(".list"));
        let last = s.all(".list .line").into_iter().map(|it| s.rect(it)).map(|it| it[1] + it[3]).fold(0.0, f32::max);
        assert!(last > list[1] + 100.0 && (list[1] + list[3] - last - 28.0).abs() < 1.5, "{count}: {last} in {list:?}");
    }
}

/// To the end of what is settled.
fn to_the_end(s: &mut Screen) {
    for _ in 0..6 {
        s.wheel(".rest", 100_000.0);
        s.run(100.0);
    }
}

/// All of them can be reached there, and what nobody sees is not drawn.
#[test]
fn five_hundred_settled_ones_are_all_there_and_only_those_in_sight_are_drawn() {
    let mut s = with(504, |n, it| it.settled = n >= 4);
    s.until("both parts", |s| s.says("#settled") == "Settled500");
    s.press("#settled");
    s.run(300.0);
    assert_eq!(s.says("#settled-more"), "Show 10 more");
    for _ in 0..50 {
        if s.all("#settled-more").is_empty() {
            break;
        }
        to_the_end(&mut s);
        s.press("#settled-more");
        s.run(200.0);
    }
    s.run(400.0);
    assert_eq!(attr(&s, s.one("#settled"), "aria-label"), "Settled, 500, 500 shown");
    let drawn = s.all(".rest .session").len();
    assert!((5..60).contains(&drawn), "{drawn} rows for a room of ten");
    to_the_end(&mut s);
    assert_eq!(s.each(".rest .name").last().map(String::as_str), Some("Session 503"));
    s.press("#settled-less");
    s.run(400.0);
    assert_eq!(s.each(".rest .name").len(), 5);
}

/// 25 December, of a group that opens or folds: "it still jumps". With few lines and with so many that only those in sight are
/// drawn, and where the one becomes the other.
#[test]
fn a_group_opens_and_folds_and_what_is_below_glides_there() {
    let mut s = hundred();
    // So high that what is below stays in sight, also when three groups are open.
    s.window.ui.set_viewport(1440.0, 3200.0, 1.0);
    s.run(100.0);
    let top = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.rect(it)[1]
    };
    let folds = |s: &mut Screen, group: usize, looks: usize| {
        let below = format!("#group-Group{looks}");
        let was = top(s, &below);
        s.tap(&format!("#group-Group{group}"));
        let mut way = vec![];
        for _ in 0..20 {
            s.frame();
            // Down there it is not drawn any more.
            if s.all(&below).is_empty() {
                break;
            }
            way.push(top(s, &below));
        }
        let end = *way.last().unwrap();
        assert!((end - was).abs() > 100.0, "group {group}: nothing opened, {was} {way:?}");
        assert!((way[0] - was).abs() < (end - was).abs() * 0.7, "group {group}: it jumps from {was}, {way:?}");
        assert!(way.windows(2).all(|it| (it[1] - it[0]) * (end - was) >= -0.01), "group {group}: a step back, {way:?}");
        assert!(
            way.iter().filter(|it| (**it - was).abs() > 1.0 && (**it - end).abs() > 1.0).count() >= 2,
            "group {group}: {way:?}"
        );
    };
    let lines = |s: &Screen| s.window.nova.desk.left().len();
    folds(&mut s, 0, 1);
    assert!(lines(&s) <= super::MOST && s.all(".left-lines").is_empty());
    folds(&mut s, 0, 1);
    for group in [7, 6] {
        s.tap(&format!("#group-Group{group}"));
        s.run(300.0);
    }
    folds(&mut s, 0, 1);
    assert!(lines(&s) > super::MOST && !s.all(".left-lines").is_empty(), "{}", lines(&s));
    folds(&mut s, 0, 1);
    s.tap("#group-Group5");
    s.run(300.0);
    assert!(lines(&s) > super::MOST);
    folds(&mut s, 0, 1);
    folds(&mut s, 0, 1);
    // By key all of it stands there at once.
    let was = top(&mut s, "#group-Group1");
    let head = s.one("#group-Group0");
    s.window.ui.focus(head);
    s.does(InputEvent::KeyDown {
        key: Key::Enter,
        mods: Modifiers::default(),
        repeat: false,
        physical: Default::default(),
    });
    s.does(InputEvent::KeyUp { key: Key::Enter, mods: Modifiers::default(), physical: Default::default() });
    s.frame();
    let now = top(&mut s, "#group-Group1");
    s.run(300.0);
    assert!(now - was > 100.0 && now == top(&mut s, "#group-Group1"), "{was} {now}");
}

/// Decided 88 and #755: who helps has the icon of its provider in the row, up to three of them. From four on there are two and how
/// many more. In words the row says it to a reader, and none of it is under what stands behind it.
#[test]
fn who_helps_a_session_stands_in_its_row_as_small_signs() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        for wide in [200, 272] {
            s.window.nova.act(|d| {
                d.show_lines(lines);
                d.make_left(Some(wide));
            });
            s.run(300.0);
            for (name, signs, more, says) in [
                ("Till for the market", 3, "", "1 needs you"),
                ("Order form on the phone", 2, "+2", "4 helpers"),
                ("Search finds nothing", 2, "+5", "7 helpers"),
            ] {
                let row = row(&s, name);
                let within = |s: &Screen, what: &str| s.window.ui.query_all_in(row, what).unwrap();
                let signed = within(&s, ".crew-one");
                let count = within(&s, ".crew").iter().map(|it| s.window.ui.text_content(*it)).collect::<String>();
                assert_eq!((signed.len(), &*count), (signs, more), "{name}, {lines:?}, {wide}");
                let icons = within(&s, ".crew-one > .who[data-agent] > .who-is");
                assert_eq!(icons.len(), signs, "each the icon of its provider");
                // They stand side by side, and only the small sign at the foot of each lies over the next.
                let mut at: Vec<_> = icons.iter().map(|it| s.window.ui.rect_now(*it).raw().x).collect();
                at.sort_by(f32::total_cmp);
                assert!(at.windows(2).all(|it| it[1] - it[0] == 14.0), "{at:?}");
                let label = attr(&s, s.part(row, ".what"), "aria-label");
                assert!(label.contains(says), "{label}");
                if lines == Lines::Two {
                    let project = s.rect(s.part(row, ".where-it-works"))[2];
                    assert!(project > 40.0, "{name}, {wide}: a letter of the project: {project}");
                }
                // Side by side, and whole.
                let crew = s.part(row, ".crew");
                let ([x, y, w, h], [rx, ry, rw, rh]) = (s.rect(crew), s.rect(row));
                assert!(x >= rx && x + w <= rx + rw - 12.0 && y >= ry && y + h <= ry + rh, "{:?}", [x, y, w, h]);
                for beside in within(&s, ".far > .ico, .end, .name, .where-it-works") {
                    let [bx, by, bw, bh] = s.rect(beside);
                    let apart = x + w <= bx || bx + bw <= x || y + h <= by || by + bh <= y;
                    assert!(apart, "{name}, {lines:?}, {wide}: {:?} and {:?}", [x, y, w, h], [bx, by, bw, bh]);
                }
            }
        }
    }
    // The same in the list over a narrow window, which is drawn anew there.
    let mut narrow = Screen::new();
    narrow.window.ui.set_viewport(480.0, 800.0, 1.0);
    list_of_a_day(&mut narrow);
    crate::left::come(&mut narrow.window.nova);
    narrow.run(800.0);
    let it = row(&narrow, "Search finds nothing");
    let [project, crew, far] =
        [".where-it-works", ".crew", ".far"].map(|of| narrow.part(it, of)).map(|of| narrow.rect(of));
    let [x, _, w, _] = narrow.rect(it);
    assert!(project[2] > 40.0 && crew[0] >= project[0] + project[2], "{project:?} {crew:?}");
    assert!(crew[0] + crew[2] <= far[0] && far[0] + far[2] <= x + w - 12.0, "{crew:?} {far:?} in {x} and {w}");
    // With one line they make room for what one can do, whole and not half of one.
    s.window.nova.act(|d| d.show_lines(Lines::One));
    s.run(100.0);
    let row = row(&s, "Order form on the phone");
    s.over(row);
    s.run(300.0);
    let crew = s.part(row, ".crew");
    assert_eq!(s.window.ui.node(crew).style().computed.number(Property::Opacity), Some(0.0));
}

/// All sessions work, so with two lines each has its second one.
fn all_work(s: &mut Screen) {
    let work = nova_model::Mark::Working { work: nova_model::Work::Write };
    let all: Vec<_> = s.window.nova.desk.things().filter(|it| it.is_thread() && !it.inside).cloned().collect();
    let all = all.into_iter().map(|it| nova_model::Thing { rev: it.rev + 1_000, mark: work.clone(), ..it });
    let changed = nova_model::Down::Rows { rev: 1_000, rows: all.map(nova_model::Row::Thing).collect(), anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, changed));
    s.run(400.0);
}

/// It stands like that now, and says this.
fn turns_to(s: &mut Screen, name: &str, mark: nova_model::Mark, says: &str) {
    let mut it = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let link = if name.starts_with("Letter") { "ssh:mini" } else { nova_desk::HERE };
    (it.rev, it.mark, it.line) = (it.rev + 1, mark, says.into());
    let changed = nova_model::Down::Rows { rev: it.rev, rows: vec![nova_model::Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(link, changed));
    s.run(400.0);
}

const LONG: &str = "May I change the till too, and with it all of the receipts of the last year?";

/// With two lines each row has two, and only a long question has two for itself (decided 88).
#[test]
fn a_row_with_two_lines_has_both_and_a_long_question_one_more() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    s.run(300.0);
    let high = |s: &mut Screen, name: &str| s.window.ui.rect(row(s, name)).raw().h;
    for name in [
        "Plan for the spring market",
        "Labels for the honey jars",
        "Names for the new teas and their labels",
        "Letter to all customers",
        "Order form on the phone",
        "Send the invoices",
        "Prices for the summer",
        "Receipt one cent off",
    ] {
        assert_eq!(high(&mut s, name), 58.0, "{name}");
        // The name and its sign stand at the same place in each of them.
        let it = row(&s, name);
        let [_, top, ..] = s.rect(it);
        let [[_, name_at, _, name_high], [_, sign, _, sign_high]] =
            [".first", ".stands"].map(|of| s.rect(s.part(it, of)));
        assert_eq!((name_at - top, sign - top), (9.0, 11.0), "{name}");
        assert_eq!(name_at + name_high / 2.0, sign + sign_high / 2.0, "{name}");
        assert_eq!(s.window.ui.query_all_in(it, ".works-in, .asks-whole").unwrap().len(), 1, "{name}");
    }
    for says in [LONG.to_owned(), LONG.repeat(3)] {
        turns_to(&mut s, "Receipt one cent off", nova_model::Mark::Asks, &says);
        assert_eq!(high(&mut s, "Receipt one cent off"), 75.0);
        let part = s.part(row(&s, "Receipt one cent off"), ".asks-whole");
        let asks = s.rect(part);
        assert!(asks[3] == 34.0 && asks[2] > 200.0, "{asks:?}");
    }
    turns_to(&mut s, "Receipt one cent off", nova_model::Mark::Seen, "");
    assert_eq!(high(&mut s, "Receipt one cent off"), 58.0);
}

/// The words of a row that grew come out when the next row is off them: where that one still is, none of them shows. Nothing but
/// where a row stands and how clear its words are moves for that.
#[test]
fn what_a_row_grew_by_shows_when_the_next_row_is_off_it() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    s.run(500.0);
    let (it, next) = ("Plan for the spring market", "#default");
    let high = |s: &Screen| s.window.ui.box_size(row(s, it)).h;
    assert_eq!(high(&s), 58.0);
    let mut asks = s.window.nova.desk.things().find(|of| of.name == it).unwrap().clone();
    (asks.rev, asks.mark, asks.line) = (asks.rev + 1, nova_model::Mark::Asks, LONG.into());
    let changed = nova_model::Down::Rows { rev: asks.rev, rows: vec![nova_model::Row::Thing(asks)], anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, changed));
    let mut seen = vec![];
    for _ in 0..24 {
        s.run(16.0);
        let new = s.part(row(&s, it), ".asks-whole");
        let ([_, top, _, rest], head) = (s.rect(new), s.rect(s.one(next)));
        let ui = &s.window.ui;
        let clear = ui.node(new).style().computed.number(Property::Opacity).unwrap_or(1.0);
        // The words of that head stand in its middle.
        let over = top + rest - (head[1] + (head[3] - 16.0) / 2.0);
        assert!(clear == 0.0 || over <= 0.5, "{clear} of it shows and the next lies {over} over it");
        let line = ui.closest(new, ".session").unwrap();
        assert_eq!(ui.node(line).style().computed.get(Property::ClipPath).to_string(), "none");
        seen.push((clear, over > 0.5));
    }
    // It grows by one line from two, and the words of the next one begin below that from the first picture on.
    assert!(seen[0].0 == 0.0 && seen.last() == Some(&(1.0, false)), "{seen:?}");
}

/// Decided 88: while the pointer is in the list no row changes its height. What needs more shows as much as fits.
#[test]
fn no_row_changes_its_height_while_the_pointer_is_in_the_list() {
    use nova_model::Mark;
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    s.run(300.0);
    let [rests, asks, works] = ["Labels for the honey jars", "Receipt one cent off", "Letter to all customers"];
    let rows = |s: &mut Screen| {
        let all = s.all(".list .session").into_iter().map(|it| s.window.ui.rect(it).raw());
        all.map(|it| [it.y, it.h]).collect::<Vec<_>>()
    };
    let count = |s: &Screen, name: &str, of: &str| s.window.ui.query_all_in(row(s, name), of).unwrap().len();
    let before = rows(&mut s);
    let at = row(&s, "Search finds nothing");
    s.over(at);
    turns_to(&mut s, rests, Mark::Asks, LONG);
    turns_to(&mut s, asks, Mark::Asks, LONG);
    turns_to(&mut s, works, Mark::Seen, "");
    assert_eq!(rows(&mut s), before);
    assert_eq!((count(&s, rests, ".stands .ico"), count(&s, rests, ".works-in")), (1, 0));
    for it in [rests, asks] {
        let part = s.part(row(&s, it), ".asks-whole");
        assert_eq!(s.rect(part)[3], 17.0, "one line of it");
    }
    assert_eq!(count(&s, works, ".works-in"), 1, "it says where it is");
    s.over_nothing();
    s.run(400.0);
    assert_eq!([rests, asks, works].map(|it| s.window.ui.rect(row(&s, it)).raw().h), [75.0, 75.0, 58.0]);
    // And down again.
    let at = row(&s, "Search finds nothing");
    s.over(at);
    turns_to(&mut s, asks, Mark::Asks, "May I?");
    assert_eq!(s.window.ui.rect(row(&s, asks)).raw().h, 75.0);
    s.over_nothing();
    s.run(400.0);
    assert_eq!(s.window.ui.rect(row(&s, asks)).raw().h, 58.0);
}

/// A long question makes its row higher. With few lines and with so many that only those in sight are drawn, each stands
/// right under the one before, and who goes to the end sees the last one whole.
#[test]
fn rows_of_two_heights_stand_one_under_the_other_down_to_the_last() {
    use nova_model::{Down, Mark, Row};
    for count in [12, 60] {
        let mut s = Screen::new();
        s.window.nova.act(|d| crate::crowd::elsewhere(d, "studio", "Studio", false, 0..1, count, d.now()));
        s.run(300.0);
        let ids: Vec<_> = s.window.nova.desk.things().filter(|it| it.pinned || !it.inside).map(|it| it.id).collect();
        s.window.nova.act(|d| ids.iter().for_each(|it| d.pin(*it, true)));
        s.run(300.0);
        let all: Vec<_> = ids
            .iter()
            .enumerate()
            .map(|(n, id)| {
                let mut it = s.window.nova.desk.thing(*id).unwrap().clone();
                it.rev = 2;
                (it.mark, it.line) = if n % 2 == 0 { (Mark::Seen, String::new()) } else { (Mark::Asks, LONG.into()) };
                Row::Thing(it)
            })
            .collect();
        s.window.nova.act(|d| d.hear("studio", Down::Rows { rev: 2, rows: all, anew: false }));
        s.run(300.0);
        let highs: std::collections::HashMap<_, _> =
            ids.iter().enumerate().map(|(n, it)| (*it, [58, 75][n % 2])).collect();
        let rows = s.window.nova.desk.left().iter().filter(|it| matches!(it, super::Line::One(_))).count();
        assert_eq!((rows > super::MOST, s.all(".left-lines").is_empty()), (count == 60, count == 12), "{rows}");
        let list = s.one(".list");
        let mut seen = std::collections::HashSet::new();
        for part in 0..=16 {
            // Rows that nobody saw yet are counted as if their question were short.
            let end = s.window.ui.max_scroll(list).y;
            s.window.ui.scroll_to(list, 0.0, end * part as f32 / 16.0, stencil_ui::ScrollBehavior::Instant);
            s.run(50.0);
            let mut under: Option<f32> = None;
            for row in s.all(".list .line.holds") {
                let ([_, y, _, h], session) = (s.rect(row), s.part(row, ".session"));
                let (id, high) = (attr(&s, s.part(row, ".what"), "id"), s.rect(session)[3]);
                let is = highs.iter().find(|(it, _)| id == format!("side-{it}")).map(|it| *it.1 as f32);
                assert_eq!(Some(high), is, "{id}");
                assert!(under.is_none_or(|it| (it - y).abs() < 0.6), "{id} at {y}, the one before ends at {under:?}");
                under = Some(y + h);
                seen.insert(id);
            }
        }
        assert_eq!(seen.len(), rows, "each of them was there");
        let last = s.all(".list .line.holds").last().copied().unwrap();
        let ([_, y, _, h], [_, top, _, room]) = (s.rect(last), s.rect(list));
        assert!(y + h <= top + room + 0.6, "the last one is whole: {y} and {h} in {top} and {room}");
    }
}

/// What sessions are really called, with how each of them stands.
const REAL: [(&str, nova_model::Mark); 30] = {
    use nova_model::{Mark::*, Work};
    const WORKS: nova_model::Mark = Working { work: Work::Run };
    [
        ("Never charge a card twice", Asks),
        ("Fix the login on Safari", WORKS),
        ("Refund rules for gift cards", WORKS),
        ("Why the nightly build is slow", WORKS),
        ("Move the images to the new store", Fresh),
        ("Clean up old feature flags", Fresh),
        ("Update the privacy page", Stopped),
        ("Import customers from a spreadsheet", Seen),
        ("Dark mode for the settings", Seen),
        ("Write tests for the parser", Seen),
        ("Make search find typos", Seen),
        ("Upgrade to the latest Postgres", Seen),
        ("Rate limit the public API", Seen),
        ("Draft the release notes", Seen),
        ("Fix flaky checkout test", Seen),
        ("Compare three email providers", Seen),
        ("Shrink the Docker image", Seen),
        ("Add a Spanish translation", Seen),
        ("Explain the billing code", Seen),
        ("Remove the unused endpoints", Seen),
        ("Backups that restore themselves", Seen),
        ("Redesign the empty states", Seen),
        ("Cache the product pages", Seen),
        ("Sort invoices by due date", Seen),
        ("Investigate the memory leak", Seen),
        ("Keyboard shortcuts for the board", Seen),
        ("Merge duplicate contacts", Seen),
        ("Set up the staging server", Seen),
        ("Webhook retries with backoff", Seen),
        ("Accessibility pass on forms", Seen),
    ]
};

/// These thirty in one list, one here and the next on a computer in the office.
fn real() -> Screen {
    use nova_model::{Down, Host, HostId, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    s.window.nova.act(|d| {
        d.link("office");
        d.hear(
            "office",
            Down::Welcome {
                protocol: PROTOCOL,
                host: Host {
                    id: HostId::new(),
                    name: "DESKTOP-4Q7RT21".into(),
                    system: "windows".into(),
                    laptop: false,
                    made: None,
                    version: "1".into(),
                },
                start: StartId::new(),
                nova: ThingId::new(),
            },
        );
        for (at, link) in [nova_desk::HERE, "office"].into_iter().enumerate() {
            let spaces = ["Shop", "Website", "Mobile app"].map(|name| {
                let mut it = Workspace::new(WorkspaceId::new(), name.into(), None, now);
                it.rev = 1;
                it
            });
            let mut rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).collect();
            for (n, (name, mark)) in REAL.iter().enumerate().filter(|(n, _)| n % 2 == at) {
                let mut it = Thing::new(
                    ThingId::new(),
                    spaces[n % 3].id,
                    Kind::Thread { pick: None },
                    (*name).into(),
                    now - (n * n) as i64 * 120_000,
                );
                (it.rev, it.mark) = (1, *mark);
                it.times.note(mark, now - 95_000);
                // One was stopped, one waits for a command of its own, and one is at a limit.
                match n {
                    2 => (it.mark, it.line) = (nova_model::Mark::Seen, nova_model::STOPPED.into()),
                    3 => {
                        (it.mark, it.background) = (
                            nova_model::Mark::Fresh,
                            Some(nova_model::Background {
                                count: 1,
                                names: vec!["npm run build".into()],
                                serves: false,
                            }),
                        )
                    }
                    5 => {
                        (it.mark, it.limit) =
                            (nova_model::Mark::Stopped, Some(nova_model::AtLimit { until: Some(now + 3 * 3_600_000) }))
                    }
                    _ => {}
                }
                rows.push(Row::Thing(it));
            }
            d.hear(link, Down::Rows { rev: 1, rows, anew: at == 1 });
        }
    });
    s.until("they stand there", |s| s.all(".list .session").len() > 6);
    // Nova said something, and does one thing by itself, which has no row here.
    s.press("#nova-tile");
    s.say("say The prices on both sites are the same.");
    s.until("its words", |s| s.says(".nova-says").contains("The prices"));
    s.window.nova.act(|d| assert!(d.add_routine("Every day at 8 say what is new")));
    s.until("it is kept", |s| !s.window.nova.desk.routines().is_empty());
    s.press(".tab");
    s.over_nothing();
    s.run(400.0);
    s
}

/// For whom it waits has the first of three lines for itself: beside the project a letter or two would be left of either.
#[test]
fn with_three_lines_one_that_waits_says_for_whom_and_not_its_project() {
    let mut s = real();
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.run(400.0);
    let waits = s.all(".list .session.holds").into_iter();
    let waits: Vec<_> = waits.filter(|it| s.window.ui.text_content(*it).contains("Waiting for")).collect();
    assert!(!waits.is_empty());
    for row in waits {
        let over = s.part(row, ".works-in");
        assert_eq!(s.window.ui.text_content(over), "Waiting for npm run build");
        let part = s.part(over, ".comes-for");
        let ([x, _, w, _], [at, _, long, _]) = (s.rect(over), s.rect(part));
        assert!((x - at).abs() < 0.6 && long > w - 0.6, "all of the line: {long} of {w}");
    }
}

/// "Everything's the same size, everything's the same color so it's not really clear what's the most important."
#[test]
fn a_session_has_two_steps_and_one_that_rests_is_dimmer_than_one_that_works() {
    let mut s = real();
    s.window.nova.act(|d| d.show_lines(Lines::Three));
    s.press("#control");
    s.run(400.0);
    // How bright it is, and how large.
    let looks = |s: &Screen, what: &str| {
        let style = &s.window.ui.node(s.all(what)[0]).style().computed;
        ((style.color(Property::Color).g() * 255.0) as u32, style.font_size())
    };
    for of in [".asks", ".ready", ".wrong", ".read"] {
        let (name, project) =
            (looks(&s, &format!(".session{of} .name")), looks(&s, &format!(".session{of} .works-in .fades")));
        let computer = looks(&s, &format!(".session{of} .far"));
        assert!(
            name.0 >= project.0 + 25 && project == computer,
            "{of}: {name:?} over the one grey of {project:?} and {computer:?}"
        );
        assert!(name.1 > project.1 && project.1 == computer.1, "{of}: {name:?} over {project:?} and {computer:?}");
    }
    let rests = looks(&s, ".session.read:not(.holds) .name").0;
    // The words of what works are painted by the light over them, which rests in this colour.
    let works = s.window.ui.node(s.all(".session.busy .name")[0]).style().computed.var_color("--row-works").unwrap();
    assert!((works.g() * 255.0) as u32 >= rests + 40, "{works:?} over {rests}");
    for of in [".asks", ".ready", ".wrong"] {
        assert!(
            looks(&s, &format!(".session{of} .name")).0 >= rests + 40,
            "{of} calls more than one that rests at {rests}"
        );
    }
}

/// "Environment is really important: people can audit what's working and where, very fast."
#[test]
fn every_session_says_where_it_runs_in_one_column_and_all_words_begin_at_one_place() {
    let mut s = real();
    let pinned = s
        .window
        .nova
        .desk
        .left()
        .iter()
        .find_map(|it| if let nova_desk::Left::One(id) = it { Some(*id) } else { None })
        .unwrap();
    s.window.nova.act(|d| {
        d.show_lines(Lines::Three);
        ["Shop", "Website", "Mobile app"].into_iter().for_each(|name| d.fold_group(name));
        d.pin(pinned, true);
    });
    s.until("it is pinned", |s| !s.all(".pins").is_empty());
    s.run(400.0);
    let rows = s.all(".list .session");
    // Which one is too many, and whether it is on its way out.
    let told = || {
        let ui = &s.window.ui;
        let bye = |it: &NodeId| ui.closest(*it, ".bye").is_some();
        rows.iter().map(|it| (bye(it), ui.text_content(*it))).collect::<Vec<_>>()
    };
    assert_eq!(rows.len(), 30, "{:#?}\n{:?}", told(), s.window.nova.desk.left());
    let head = s.all("#default span")[0];
    let head = s.rect(head)[0];
    let mut seen = std::collections::BTreeMap::new();
    for row in rows {
        for (of, ends) in [(".name", false), (".works-in > .fades", false), (".end", true), (".far", false)] {
            let node = s.part(row, of);
            let [x, _, w, _] = s.rect(node);
            let (is, want) = if ends { (x + w, 252.0) } else { (x, head + 16.0) };
            assert!((is - want).abs() < 0.6, "{of} of {:?}: {is}, not {want}", s.window.ui.text_content(row));
        }
        let far = s.part(row, ".far");
        assert_eq!(s.window.ui.query_all_in(far, ".ico").unwrap().len(), 1);
        *seen.entry(s.window.ui.text_content(far)).or_insert(0) += 1;
    }
    assert_eq!(seen, [("MacBook".into(), 15), ("Desktop".into(), 15)].into());
    // Whoever hears it gets the whole name.
    let heard: Vec<_> = s
        .all(".session .what")
        .into_iter()
        .filter_map(|it| s.window.ui.attr(it, "aria-label").and_then(|it| it.text()).map(|it| it.into_owned()))
        .collect();
    assert!(
        heard.iter().filter(|it| it.contains("DESKTOP-4Q7RT21")).count() == 15
            && heard.iter().filter(|it| it.contains("MacBook Pro")).count() == 15
    );
}

/// The list at its narrowest and as wide as it comes, with one, two and three lines, in every look.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_calm_list() {
    let mut s = real();
    // What each of them would have said last.
    for link in [nova_desk::HERE, "office"] {
        s.window.nova.act(|d| {
            let its = d.things().filter(|it| it.is_thread() && d.computer_for(it.id).unwrap().road == Some(link));
            let rows: Vec<_> = its
                .cloned()
                .map(|mut it| {
                    it.rev = 4;
                    it.line = match it.mark {
                        nova_model::Mark::Asks => "May I take the old key out?",
                        nova_model::Mark::Stopped => "prices.csv is not there",
                        _ => "One request now, not 41",
                    }
                    .into();
                    nova_model::Row::Thing(it)
                })
                .collect();
            assert!(!rows.is_empty(), "nothing is on {link}");
            d.hear(link, nova_model::Down::Rows { rev: 4, rows, anew: false });
        });
    }
    s.window.nova.act(|d| d.fold_group("Website"));
    for ground in ["night", "ultra", "black", "dusk"] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (n, lines) in [Lines::One, Lines::Two, Lines::Three].into_iter().enumerate() {
            s.window.nova.act(|d| d.show_lines(lines));
            for wide in [200, 272] {
                s.window.nova.act(|d| d.make_left(Some(wide)));
                s.window.ui.set_viewport(900.0, 900.0, 2.0);
                s.over_nothing();
                s.run(500.0);
                s.shot(&format!("list-{ground}-{wide}-{}", n + 1));
            }
        }
    }
}

/// The card of each session that is there: each says how it stands in words of its own (#730). `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_cards_beside_the_list() {
    let mut s = real();
    s.window.ui.set_viewport(900.0, 900.0, 2.0);
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        s.run(600.0);
        let many = s.all(".session .name").len();
        assert!(many > 5, "{many} sessions are there");
        for n in 0..many {
            let name = s.all(".session .name")[n];
            s.over(name);
            s.until("its card", |s| !s.says("#about").is_empty());
            s.run(400.0);
            s.shot(&format!("card-{ground}-{n:02}"));
            s.over_nothing();
            s.run(600.0);
        }
    }
}

/// `NOVA_PICTURES=<folder>`: a group, a session that is done with and without the pointer on the list, a menu and a sheet,
/// 120 pictures for each second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_a_calm_list() {
    let mut s = real();
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.run(400.0);
    let mut n = 0;
    let mut takes = |s: &mut Screen, pictures: usize| {
        for _ in 0..pictures {
            s.pictures.invalidate();
            s.frame_at(s.now + 1_000.0 / 120.0);
            s.shot(&format!("calm-{n:04}"));
            n += 1;
        }
    };
    let hears = |s: &mut Screen, rev, name: &str, mark, line: &str| {
        s.window.nova.act(|d| {
            let mut it = d.things().find(|it| it.name == name).expect("one of the thirty").clone();
            (it.rev, it.mark, it.line) = (rev, mark, line.into());
            d.hear("office", nova_model::Down::Rows { rev, rows: vec![nova_model::Row::Thing(it)], anew: false });
        });
    };
    takes(&mut s, 24);
    for _ in 0..2 {
        let head = s.all("[id^='group-']")[0];
        s.press_with(head, PointerButton::Primary);
        takes(&mut s, 60);
    }
    s.over_nothing();
    hears(&mut s, 5, "Fix the login on Safari", nova_model::Mark::Fresh, "One request now, not 41");
    takes(&mut s, 90);
    // It waits as long as the pointer is on the list.
    let row = s.all(".list .session")[0];
    s.over(row);
    hears(&mut s, 6, "Import customers from a spreadsheet", nova_model::Mark::Asks, "Which column is the name?");
    takes(&mut s, 60);
    s.over_nothing();
    takes(&mut s, 90);
    let thing = s.window.nova.here().unwrap();
    for opens in [format!("#plus-{thing}"), format!("#model-{thing}")] {
        let it = s.one(&opens);
        s.press_with(it, PointerButton::Primary);
        takes(&mut s, 48);
        // A press beside it.
        let (x, y, button) = (1060.0, 100.0, PointerButton::Primary);
        let (pointer, mods) = (stencil_ui::Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        takes(&mut s, 48);
        assert!(s.all(".pop, .sheet").is_empty());
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore]
fn pictures() {
    let mut s = real();
    for (wide, high) in [(1440, 900), (900, 660)] {
        s.window.ui.set_viewport(wide as f32, high as f32, 2.0);
        s.run(400.0);
        s.shot(&format!("left-{wide}"));
        let light = |s: &Screen| {
            s.window
                .ui
                .node(s.part(s.all(".session.busy")[0], ".name"))
                .style()
                .computed
                .get(stencil_ui::css::Property::BackgroundPosition)
                .clone()
        };
        // Until one ends, and the next one begins and is half way.
        for moves in [true, false, true] {
            for _ in 0..500 {
                let before = light(&s);
                s.run(50.0);
                if (light(&s) != before) == moves {
                    break;
                }
            }
        }
        s.run(1000.0);
        s.shot(&format!("left-light-{wide}"));
        let row = s.all(".session.busy")[0];
        s.over(row);
        s.run(400.0);
        s.shot(&format!("left-over-{wide}"));
        s.over_nothing();
        s.press("#nova-tile");
        s.run(400.0);
        s.shot(&format!("left-nova-{wide}"));
        s.press(".tab");
    }
    for (wide, high) in [(1440, 900), (900, 660)] {
        s.window.ui.set_viewport(wide as f32, high as f32, 2.0);
        for (light, name) in [("holds", "waits"), ("busy", "works")] {
            let row = s.part(s.all(&format!(".session.{light}"))[0], ".what");
            s.press_with(row, PointerButton::Primary);
            s.over_nothing();
            s.run(400.0);
            s.shot(&format!("left-on-{name}-{wide}"));
        }
    }
}

/// In eighty steps it was seen as few pictures a second. While it crosses it is somewhere else in every picture, and while
/// it rests there is no picture for it.
#[test]
fn the_light_over_a_title_moves_in_every_picture_and_then_not_at_all() {
    let mut s = Screen::new();
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .name").is_empty());
    let name = *s.all(".session.busy .name-begins").first().unwrap_or(&s.one(".session.busy .name"));
    let at = |s: &Screen| s.window.ui.node(name).style().computed.get(Property::BackgroundPosition).clone();
    let (mut was, mut moved) = (at(&s), vec![]);
    // One whole round, 120 pictures a second.
    for _ in 0..23 * 120 {
        s.frame_at(s.now + 1000.0 / 120.0);
        let is = at(&s);
        if is != was {
            moved.push(s.window.ui.now);
        }
        was = is;
    }
    assert!((230..=245).contains(&moved.len()), "it moved {} times in one round", moved.len());
}

/// It was felt as five seconds and more. What moves is measured, not what the sheet says: two seconds at most, and seldom.
#[test]
fn the_light_over_a_title_at_work_is_gone_after_two_seconds() {
    let mut s = Screen::new();
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .name").is_empty());
    let name = *s.all(".session.busy .name-begins").first().unwrap_or(&s.one(".session.busy .name"));
    let at = |s: &Screen| s.window.ui.node(name).style().computed.get(Property::BackgroundPosition).clone();
    let (mut was, mut last, mut from, mut passes) = (at(&s), 0.0, None, vec![]);
    let begins = s.window.ui.now;
    while s.window.ui.now < begins + 60_000.0 {
        s.run(50.0);
        let (is, now) = (at(&s), s.window.ui.now - begins);
        if is != was {
            from.get_or_insert(now);
            last = now;
        } else if let Some(began) = from.filter(|_| now - last > 200.0) {
            passes.push((began, last - began));
            from = None;
        }
        was = is;
    }
    assert!((2..=3).contains(&passes.len()), "{passes:?}");
    // The first one may have been met in the middle.
    assert!(passes[1..].iter().all(|(_, long)| (1800.0..=2100.0).contains(long)), "{passes:?}");
}

/// The arrow is on its way as long as the group unrolls, and both stand in the same picture.
#[test]
fn the_arrow_of_a_group_lands_with_its_fold() {
    let mut s = real();
    let arrow = |s: &mut Screen| {
        let it = s.all("[id^='group-'] .turns-open")[0];
        s.window.ui.rect_now(it).raw()
    };
    let rows = |s: &mut Screen| {
        let last = *s.all(".list .line").last().unwrap();
        s.window.ui.rect_now(last).raw().y
    };
    let head = s.all("[id^='group-']")[0];
    s.press_with(head, PointerButton::Primary);
    let (mut turns, mut goes) = (vec![], vec![]);
    for _ in 0..24 {
        s.frame();
        let it = arrow(&mut s);
        turns.push(it.w + it.h);
        goes.push(rows(&mut s));
    }
    // Up to the last hundredth of its way.
    let lands = |all: &[f32]| {
        let (first, last) = (all[0], *all.last().unwrap());
        all.iter().rposition(|it| (it - last).abs() > (first - last).abs() / 100.0).unwrap_or(0)
    };
    let (turned, unrolled) = (lands(&turns), lands(&goes));
    assert!(turned > 2 && unrolled > 2, "both move: {turns:?} {goes:?}");
    assert!(turned.abs_diff(unrolled) <= 1, "{turned} and {unrolled} pictures: {turns:?} {goes:?}");
}

/// Compare the same scroll path at 120 Hz. Record work through GPU completion, without image readback.
#[test]
#[cfg(target_os = "macos")]
#[ignore = "measure on a quiet Mac with NOVA_PICTURES"]
fn cost_of_scrolling_under_menus() {
    use std::time::{Duration, Instant};
    let cpu = || {
        let got = std::process::Command::new("ps")
            .args(["-o", "cputime=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        assert!(got.status.success());
        String::from_utf8(got.stdout)
            .unwrap()
            .trim()
            .split(':')
            .fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap())
    };
    let old = ":is(.glass, .pop) { --pop-fill: rgb(76 76 76 / 40%); --pop-filter: blur(44px) saturate(0.5) brightness(0.34); }";
    let mut data = String::from("scene,filter,round,frame,work_ms,draw_ms,total_ms,cpu_batch_s,wall_batch_s\n");
    for (scene, scroll, menu) in [("answer", ".talk-scroll", ".names"), ("list", ".list", ".pop")] {
        let mut s = if scene == "list" { with(120, |_, it| it.mark = nova_model::Mark::Asks) } else { Screen::new() };
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.rate.screen = 120.0;
        if scene == "answer" {
            let line = "The second press now shows the receipt from the first charge.\\n\\n";
            s.say(&format!("say {}\nhold", line.repeat(100)));
            s.until("a long answer", |s| s.says(".answer").len() > 5000 && !s.all(".talk-now").is_empty());
            s.run(600.0);
            s.types("/");
        } else {
            s.until("waiting sessions", |s| s.window.nova.desk.needs().len() == 120);
            s.press("#control");
            s.run(600.0);
            super::change::list(&mut s.window.nova, super::Under::Point(32.0, 160.0));
        }
        s.run(600.0);
        let node = s.one(scroll);
        let top = s.window.ui.max_scroll(node).y;
        assert!(top >= 1300.0, "{scene} has {top}");
        let mut positions = Vec::new();
        // Run one complete path before recording the six alternating batches.
        for round in 0..=6 {
            let before = (round + usize::from(scene == "list")) % 2 == 0;
            let filter = if before { "old" } else { "new" };
            s.window.ui.add_sheet(
                "comparison",
                if before {
                    old
                } else {
                    ":is(.glass, .pop) { --pop-fill: rgb(255 255 255 / 3.5%); --pop-filter: blur(8px) nova-glass(); }"
                },
            );
            s.run(400.0);
            let (fill, blur) = crate::glass_tests::glass(&s, s.one(menu));
            assert!(blur && (fill > 0.3) == before, "{scene} {filter} {fill}");
            let mut frame = |s: &mut Screen, n: usize| {
                // Row anchoring adjusts the requested position. Compare the actual
                // path across filters and require motion in every rendered frame.
                let previous = s.window.ui.node(node).scroll.y;
                let offset = (n + 80).rem_euclid(100).abs_diff(50) as f32 * 12.0 + 100.0;
                let y = if scene == "answer" { top - offset } else { offset };
                let m = s.moment_of(|s| s.window.ui.scroll_to(node, 0.0, y, stencil_ui::ScrollBehavior::Instant));
                assert!(
                    m.drawn && (s.window.ui.node(node).scroll.y - previous) * (y - previous).signum() >= 1.0,
                    "{scene} {n} wanted {y}, got {}, drawn {}",
                    s.window.ui.node(node).scroll.y,
                    m.drawn
                );
                let actual = s.window.ui.node(node).scroll.y;
                if round == 1 {
                    positions.push(actual);
                } else if round > 1 {
                    assert_eq!(actual, positions[n], "{scene} {round} {n}");
                }
                (m.works, m.draws)
            };
            s.window.ui.scroll_to(
                node,
                0.0,
                if scene == "answer" { top - 448.0 } else { 448.0 },
                stencil_ui::ScrollBehavior::Instant,
            );
            s.run(200.0);
            if round == 0 {
                for n in 0..120 {
                    frame(&mut s, n);
                }
                continue;
            }
            for n in 0..20 {
                frame(&mut s, n);
            }
            let mut samples = Vec::with_capacity(100);
            let had = cpu();
            let start = Instant::now();
            for n in 0..100 {
                let one = Instant::now();
                samples.push(frame(&mut s, n + 20));
                std::thread::sleep(Duration::from_secs_f64(1.0 / 120.0).saturating_sub(one.elapsed()));
            }
            let wall = start.elapsed().as_secs_f64();
            let used = cpu() - had;
            assert_eq!(s.all(menu).len(), 1);
            for (n, (work, draw)) in samples.into_iter().enumerate() {
                data.push_str(&format!("{scene},{filter},{round},{n},{work},{draw},{},{used},{wall}\n", work + draw));
            }
            crate::tests::notes("menu-cost", &data);
        }
    }
}

/// One begins that the person has not in front. Only that finds a place above those that are there (decided 88).
fn another(s: &mut Screen, name: &str) {
    let it = crate::crowd::begin(s, "Shop", Some(name), "say Hello");
    s.until("the new one is done", |s| s.window.nova.desk.entry(it).is_some_and(|it| it.sign == Sign::New));
}

/// The list keeps its order while the pointer is on it. In a narrow window it closes under the pointer with the press on one
/// of its lines, and where nothing moves, as over Remote Desktop, nobody hears then that the pointer left.
#[test]
fn a_list_that_closed_under_the_pointer_keeps_no_order() {
    for less in [false, true] {
        closes_under_the_pointer(less);
    }
}

fn closes_under_the_pointer(less: bool) {
    let mut s = Screen::new();
    two(&mut s);
    let rows = |s: &Screen| s.each(".left.over .session .name");
    s.window.ui.set_viewport(700.0, 900.0, 1.0);
    s.window.ui.set_reduced_motion(less);
    s.run(300.0);
    let opens = |s: &mut Screen| {
        s.press("#fold");
        s.until("the list", |s| s.all(".left.over .session").len() >= 2);
    };
    opens(&mut s);
    assert_eq!(rows(&s), ["Say The second", "Say The first"]);
    let last = s.all(".left.over .session .what")[1];
    s.press_with(last, PointerButton::Primary);
    s.until("it closed", |s| s.all(".left.over").is_empty());
    s.over_nothing();
    s.press(".pane.on .field");
    s.types("say Once more");
    s.key(Key::Enter, Modifiers::default());
    s.until("it answers", |s| s.says(".answer").contains("Once more") && s.window.nova.desk.running().is_empty());
    another(&mut s, "Third");
    opens(&mut s);
    // The person wrote in the first one meanwhile (decided 131).
    assert_eq!(rows(&s), ["Third", "Say The first", "Say The second"], "the newest is the first, less motion: {less}");
}

/// A finger is over nothing before it touches. What comes under a pointer nobody saw, and it was pressed there all the same:
/// who touched the end of a line settled the session.
#[test]
fn a_finger_at_the_end_of_a_session_opens_it_and_held_there_it_gets_the_menu() {
    let mut s = Screen::new();
    two(&mut s);
    let other = |s: &Screen| s.all(".session:not(.on)")[0];
    let count = s.all(".session").len();
    let id = attr(&s, s.part(other(&s), ".what"), "id");
    for what in [".tick", ".pin"] {
        let at = s.part(other(&s), what);
        s.taps(at, 700.0);
        s.run(300.0);
        assert!(!s.all("[role=menu]").is_empty(), "held at {what}: its menu");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        assert!(s.all("[role=menu]").is_empty());
    }
    let tick = s.part(other(&s), ".tick");
    s.taps(tick, 60.0);
    s.run(600.0);
    assert_eq!(s.all(".session").len(), count, "it was not settled");
    assert_eq!(s.window.nova.here().map(|it| format!("side-{it}")), Some(id), "it is open");
}

/// Who presses a line as the pointer comes there means the line. A moment later one sees the tick, and means it.
#[test]
fn the_tick_of_a_session_takes_a_press_once_one_could_see_it() {
    use stencil_ui::InputEvent;
    let mut s = Screen::new();
    two(&mut s);
    let count = s.all(".session").len();
    let row = s.all(".session:not(.on)")[0];
    let (id, tick) = (attr(&s, s.part(row, ".what"), "id"), s.part(row, ".tick"));
    let (x, y) = s.middle(tick);
    let (pointer, mods, button) = (stencil_ui::Pointer::default(), Modifiers::default(), PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.frame();
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.frame();
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(600.0);
    assert_eq!(s.all(".session").len(), count, "it was not settled");
    assert_eq!(s.window.nova.here().map(|it| format!("side-{it}")), Some(id), "it is open");
    // The other one, and now one waits until it is there.
    s.over_nothing();
    let row = s.all(".session:not(.on)")[0];
    let tick = s.part(row, ".tick");
    s.over(tick);
    s.run(270.0);
    let (x, y) = s.middle(tick);
    s.press_at(x, y, PointerButton::Primary);
    s.run(600.0);
    assert_eq!(s.all(".session").len(), count - 1, "it was settled");
}

/// The list is drawn anew whenever something is new of a session. Who has seen the tick can press it at any moment of that.
#[test]
fn the_tick_takes_a_press_also_while_its_line_changes() {
    let mut s = Screen::new();
    two(&mut s);
    let row = |s: &Screen| s.all(".session:not(.on)")[0];
    let id = attr(&s, s.part(row(&s), ".what"), "id");
    let thing = s.window.nova.desk.things().find(|it| format!("side-{}", it.id) == id).unwrap().id;
    let tick = s.part(row(&s), ".tick");
    s.over(tick);
    s.run(300.0);
    let (x, y) = s.middle(tick);
    // Another name, pinned, and not any more: each makes the line anew.
    s.window.nova.act(|d| d.rename(thing, "Plums".into()));
    s.until("its name", |s| s.says(".left").contains("Plums"));
    for _ in 0..3 {
        s.frame();
    }
    s.press_at(x, y, PointerButton::Primary);
    s.run(600.0);
    assert_eq!(s.all(".session").len(), 1, "it was settled: {}", s.says(".left"));
}

/// Over Remote Desktop the pointer goes elsewhere and nothing says so. The list stood as it was for as long as nobody came
/// back, and one that had begun meanwhile did not stand on top.
#[test]
fn a_list_stands_still_for_a_pointer_only_as_long_as_that_moves() {
    use stencil_ui::InputEvent;
    let mut s = Screen::new();
    two(&mut s);
    let rows = |s: &Screen| s.each(".session .name");
    let id = |s: &Screen, at: usize| {
        let id = attr(s, s.part(s.all(".session")[at], ".what"), "id");
        s.window.nova.desk.things().map(|it| it.id).find(|it| id == format!("side-{it}")).unwrap()
    };
    let first = id(&s, 1);
    let was = ["Say The second", "Say The first"];
    assert_eq!(rows(&s), was);
    let (x, y) = s.middle(s.all(".session")[1]);
    let moves = |s: &mut Screen, x: f32| {
        s.does(InputEvent::PointerMove { x, y, pointer: stencil_ui::Pointer::default(), mods: Modifiers::default() });
        s.frame();
    };
    moves(&mut s, x);
    s.window.nova.act(|d| d.say(first, "say Once more"));
    another(&mut s, "Third");
    for n in 0..400 {
        moves(&mut s, x + (n % 2) as f32);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(s.window.nova.desk.running().is_empty(), "it answered");
    assert_eq!(rows(&s)[..2], was, "nothing moves away from a pointer that moves");
    s.run(1_800.0);
    assert_eq!(rows(&s)[..2], was);
    s.run(400.0);
    // The person wrote in the first one meanwhile (decided 131).
    let now = ["Third", "Say The first", "Say The second"];
    assert_eq!(rows(&s), now, "it lies there and means nothing");
    // It stands still again for one that moves on it.
    moves(&mut s, x);
    another(&mut s, "Fourth");
    s.window.nova.act(|d| d.go(View::Thing(first)));
    for n in 0..400 {
        moves(&mut s, x + (n % 2) as f32);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(rows(&s)[..3], now);
    s.over_nothing();
    s.frame();
    assert_eq!(rows(&s), ["Fourth", "Third", "Say The first", "Say The second"], "it left");
}

/// The second press at once came to the next line, which had moved there: it opened that session, and because it was the
/// second one, it began to give it another name.
#[test]
fn a_second_press_on_the_tick_does_nothing_else_to_the_line_that_came_there() {
    use stencil_ui::InputEvent;
    for wait in [0.0, 60.0, 160.0] {
        let mut s = Screen::new();
        two(&mut s);
        third_in_shop(&mut s);
        let here = s.window.nova.here();
        let row = s.all(".session:not(.on)")[0];
        let tick = s.part(row, ".tick");
        s.over(tick);
        s.run(300.0);
        let ((x, y), button) = (s.middle(tick), PointerButton::Primary);
        let (pointer, mods) = (stencil_ui::Pointer::default(), Modifiers::default());
        for clicks in 1..=2 {
            s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
            s.frame();
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
            s.run(wait);
        }
        s.run(600.0);
        // The tick of the next line counts too, once that is there.
        let left = s.all(".session").len();
        assert!((1..=2).contains(&left), "{left} of three are left, {wait} ms between: {}", s.says(".left"));
        assert_eq!(s.window.nova.here(), here, "and nobody went anywhere, {wait} ms between");
        assert!(s.all(".session input").is_empty(), "and no name is written, {wait} ms between");
    }
}

/// As with the crosses of tabs: the next tick comes under a pointer that stands still, and is meant as well.
#[test]
fn three_are_settled_with_three_presses_in_one_place() {
    use stencil_ui::InputEvent;
    let mut s = Screen::new();
    two(&mut s);
    third_in_shop(&mut s);
    let tick = s.part(s.all(".session")[0], ".tick");
    s.over(tick);
    s.run(300.0);
    let ((x, y), button) = (s.middle(tick), PointerButton::Primary);
    let (pointer, mods) = (stencil_ui::Pointer::default(), Modifiers::default());
    for clicks in 1..=3 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.frame();
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(200.0);
        assert_eq!(s.all(".session").len(), 3 - clicks as usize, "{}", s.says(".left"));
    }
}

/// The hand that lets go over the list is still a pointer on it, and one that held nothing keeps nothing in its place.
#[test]
fn the_list_stands_still_for_the_pointer_after_a_hand_and_for_no_empty_hand() {
    use stencil_ui::{EventKind, InputEvent, Pointer};
    let mut s = Screen::new();
    two(&mut s);
    s.run(400.0);
    let rows = |s: &Screen| s.each(".session .name");
    let id = |s: &Screen, at: usize| {
        let id = attr(s, s.part(s.all(".session")[at], ".what"), "id");
        s.window.nova.desk.things().map(|it| it.id).find(|it| id == format!("side-{it}")).unwrap()
    };
    let (second, first) = (id(&s, 0), id(&s, 1));
    let was = ["Say The second", "Say The first"];
    assert_eq!(rows(&s), was);
    // Something in the middle of the window that can be taken, or looks so.
    let body = s.window.ui.body();
    let it = s.window.ui.create(stencil_ui::Tag::Div);
    s.window.ui.set_style(it, "position: fixed; z-index: 9; left: 700px; top: 300px; width: 200px; height: 80px");
    s.window.ui.append(body, it);
    s.window.ui.on(it, EventKind::PointerDown, move |doc, ev| {
        crate::moving::taken(doc, ev, move |n| n.see::<Has>().0.and_then(|it| crate::gives::held(n, it)));
    });
    s.run(48.0);
    let from = (800.0, 340.0);
    let answers = |s: &mut Screen, thing| {
        let when = |s: &Screen| s.window.nova.desk.thing(thing).unwrap().touched;
        let was = when(s);
        s.window.nova.act(|d| d.say(thing, "say Once more"));
        s.until("it answers", |s| when(s) > was && matches!(s.window.nova.desk.entry(thing).unwrap().sign, Sign::New));
        s.run(48.0);
    };

    s.window.nova.my::<Has>().0 = Some(second);
    let row = s.all(".session")[1];
    let to = s.middle(row);
    s.carries(from, to);
    answers(&mut s, first);
    another(&mut s, "Third");
    assert_eq!(rows(&s)[..2], was, "nothing changes its place under the hand");
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
    for n in 0..20 {
        s.does(InputEvent::PointerMove { x: to.0 + (n % 2) as f32, y: to.1, pointer, mods });
        s.frame();
        assert_eq!(rows(&s)[..2], was, "nor under the pointer that is still there, {n}");
    }
    assert_eq!(s.window.nova.desk.paper(first).files.len(), 1, "it was given");
    s.over_nothing();
    s.frame();
    // The person wrote in the first one meanwhile (decided 131).
    assert_eq!(rows(&s), ["Third", "Say The first", "Say The second"], "the pointer left");

    s.window.nova.my::<Has>().0 = None;
    s.pulls(from, (900.0, 500.0));
    s.over_nothing();
    another(&mut s, "Fourth");
    assert_eq!(rows(&s)[0], "Fourth", "nothing was in that hand");
}

/// What a pull takes from that place.
#[derive(Default)]
struct Has(Option<nova_model::ThingId>);

/// The rule for less motion was weaker than the one that starts the light, so it went on over every name at work.
#[test]
fn with_less_motion_no_name_at_work_has_a_light() {
    let lit = |s: &Screen| {
        let light = |it: &NodeId| {
            format!("{:?}", s.window.ui.node(*it).style().computed.get(Property::AnimationName)).contains("passes")
        };
        s.all(".busy .name, .busy .name-begins").iter().filter(|it| light(it)).count()
    };
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    assert!(lit(&s) > 1, "else it has one");
    s.window.ui.set_reduced_motion(true);
    s.run(100.0);
    assert_eq!(lit(&s), 0, "less motion");
    s.window.ui.set_reduced_motion(false);
    s.window.ui.toggle_class(s.window.ui.root(), "afar", true);
    s.run(100.0);
    assert_eq!(lit(&s), 0, "seen from another computer");
}

/// Decided 31 and 88: nothing pushes the sign of a computer that is away out, and what one can do stands beside it.
#[test]
fn the_sign_of_a_computer_that_is_away_stays_under_the_pointer() {
    let mut s = Screen::new();
    // All of them are in sight.
    s.window.ui.set_viewport(1440.0, 2000.0, 1.0);
    list_of_a_day(&mut s);
    for lines in [Lines::One, Lines::Two, Lines::Three] {
        s.window.nova.act(|d| d.show_lines(lines));
        // One was at work there, one rests, and the last has a long name.
        for name in [
            "Names for the new teas and their labels",
            "Photos for the catalogue",
            "Opening hours for the spring and the summer holidays",
        ] {
            s.over_nothing();
            s.run(400.0);
            let it = row(&s, name);
            let sign = |s: &Screen| s.part(it, ".gone-is");
            let there = s.rect(sign(&s));
            s.over(it);
            s.run(400.0);
            assert_eq!(s.rect(sign(&s)), there, "{lines:?}, {name}: it does not move");
            for up in s.window.ui.inclusive_ancestors(sign(&s)).take_while(|up| *up != it) {
                let seen = s.window.ui.node(up).style().computed.number(Property::Opacity).unwrap_or(1.0);
                assert!(seen == 1.0 && !fades(&s, up), "{lines:?}, {name}: it is not all there");
            }
            let [x, y, w, h] = there;
            for button in s.window.ui.query_all_in(it, ".can button").unwrap() {
                let [left, top, wide, high] = s.rect(button);
                let over = left < x + w && x < left + wide && top < y + h && y < top + high;
                assert!(!over, "{lines:?}, {name}: a button lies over it");
            }
            // With one line at the end of it, and else where the computer is said.
            if lines == Lines::One {
                let [from, _, wide, _] = s.rect(it);
                assert!((from + wide - 14.0 - x - w).abs() < 0.6, "{lines:?}: it ends 14 before the row: {there:?}");
            }
            let beside = s.rect(s.part(it, if lines == Lines::One { ".first" } else { ".far" }));
            assert!((beside[1] + beside[3] / 2.0 - y - h / 2.0).abs() < 1.1, "{lines:?}: beside the words");
        }
    }
}

/// "Too transparent to read anything", said the owner of the card and of the list over a narrow window (decided 88). Behind them
/// lies a page full of white words, and the same page without them. In the picture, at two dots for each point, in each look: an
/// empty part of the ground is one colour, and no dot of it says that there are words.
/// What opens over something is clear since 98. These two are read, so they have the deep glass that Settings kept.
#[test]
fn nothing_can_be_read_through_the_card_or_the_list_in_a_narrow_window() {
    let mut wrong = vec![];
    for blurs in [true, false] {
        for (width, what) in [(1440.0, "#about"), (480.0, ".left.over"), (480.0, "#about")] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(width, 800.0, 2.0);
            list_of_a_day(&mut s);
            if width < 500.0 {
                crate::left::come(&mut s.window.nova);
                s.run(600.0);
            }
            if what == "#about" {
                // In the narrow window the box lies behind the first ones, and is lighter than the page by itself.
                let row = row(&s, if width < 500.0 { "Prices for the summer" } else { "Receipt one cent off" });
                s.over(row);
                s.until("its card", |s| !s.all("#about").is_empty());
                s.run(600.0);
            }
            // What stands on the ground says nothing about it.
            s.window.ui.add_sheet("bare", &format!("{what} * {{ visibility: hidden !important; }}"));
            if !blurs {
                s.window.ui.add_sheet("clear", "* { backdrop-filter: none !important; }");
            }
            // Over all that the page has, and under what is asked.
            let page = s.one(".pane.on");
            let doc = &mut s.window.ui;
            let behind = doc.create(stencil_ui::Tag::Div);
            let words = doc.create_text(&"These words are not for whoever reads the list. ".repeat(400));
            doc.append(behind, words);
            doc.append(page, behind);
            for look in nova_desk::Ground::ALL {
                s.window.nova.act(|d| _ = d.set("frame", look.key()));
                let [with, without] = ["#fff", "transparent"].map(|colour| {
                    let style =
                        "position: absolute; inset: 0; overflow: hidden; background: #101010; font: var(--talk)";
                    s.window.ui.set_style(behind, format!("{style}; color: {colour}"));
                    s.run(500.0);
                    let [x, y, w, h] = s.rect(s.one(what));
                    crate::tests::dots(&s.image(), [x + 14.0, y + 14.0, w - 28.0, h - 28.0])
                });
                let light = |it: &[stencil_ui::color::Rgba8]| {
                    let all = it.iter().map(|it| it.0[1]);
                    all.clone().max().unwrap() - all.min().unwrap()
                };
                let apart = with.iter().zip(without.iter()).flat_map(|(a, b)| (0..3).map(|n| a.0[n].abs_diff(b.0[n])));
                let (ground, apart) = (light(&with), apart.max().unwrap());
                if blurs && (ground > 6 || apart > 8) {
                    wrong.push(format!("{what}, {look:?}: the ground {ground}, with words and without {apart}"));
                }
                // So it is the blur that hides them. Deep glass lets less through by itself, and still far more than 8.
                if !blurs && apart < 20 {
                    wrong.push(format!("{what}, {look:?}: without a blur one reads nothing either: {apart}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Its engine says that it is in this group.
fn stands_in(s: &mut Screen, name: &str, group: &str) {
    let mut it = s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    (it.rev, it.group) = (it.rev + 1, Some(group.into()));
    let changed = nova_model::Down::Rows { rev: it.rev, rows: vec![nova_model::Row::Thing(it)], anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, changed));
    s.run(400.0);
}

/// With everything larger a row with a question keeps its height too while the pointer is in the list, and none below it moves.
#[test]
fn no_row_changes_its_height_under_the_pointer_at_any_size() {
    for size in [80, 125, 150] {
        let mut s = Screen::new();
        list_of_a_day(&mut s);
        s.window.nova.act(|d| {
            d.show_lines(Lines::Two);
            d.show_size(size);
        });
        s.run(400.0);
        turns_to(&mut s, "Receipt one cent off", nova_model::Mark::Asks, LONG);
        let rows = |s: &mut Screen| {
            s.all(".list .session").into_iter().map(|it| s.rect(it).map(f32::round)).collect::<Vec<_>>()
        };
        let before = rows(&mut s);
        s.over(row(&s, "Plan for the spring market"));
        turns_to(&mut s, "Labels for the honey jars", nova_model::Mark::Fresh, "All eight are ready.");
        assert_eq!(rows(&mut s), before, "at {size} %");
    }
}

/// What comes into the list while the pointer is there, behind "more" or in a group, keeps the height that it had at first.
#[test]
fn rows_that_come_under_the_pointer_keep_their_height_too() {
    use nova_model::Mark;
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    let (one, two) = ("Labels for the honey jars", "Receipt one cent off");
    s.window.nova.act(|d| d.show_lines(Lines::Two));
    [one, two].into_iter().for_each(|it| stands_in(&mut s, it, "Launch"));
    let count = s.all(".list .session").len();
    s.press("#group-Launch");
    s.run(400.0);
    assert_eq!(s.all(".list .session").len(), count + 2, "they came with the pointer in the list");
    let rows = |s: &mut Screen| s.all(".list .session").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let before = rows(&mut s);
    turns_to(&mut s, one, Mark::Asks, LONG);
    turns_to(&mut s, two, Mark::Seen, "");
    assert_eq!(rows(&mut s), before);
}

/// On a Mac its own three buttons stand before the one that brings the list, so that begins further right. The card stands
/// beside it all the same, and where there is no room for it none comes.
#[test]
fn the_card_stands_beside_the_list_of_a_narrow_window_wherever_that_begins() {
    for (wide, inset, comes) in [(860.0, 0.0, true), (860.0, 80.0, true), (440.0, 80.0, false)] {
        let mut s = Screen::new();
        list_of_a_day(&mut s);
        let root = s.window.ui.root();
        s.window.ui.set_style(root, format!("--tl-inset: {inset}px"));
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        super::come(&mut s.window.nova);
        s.run(600.0);
        s.over(row(&s, "Letter to all customers"));
        s.run(800.0);
        let [list, _, long, _] = s.rect(s.one(".left.over"));
        assert_eq!(!s.all("#about").is_empty(), comes, "{wide} beside {inset}: {list} and {long}");
        if comes {
            let [card, _, its, _] = s.rect(s.one("#about"));
            assert!(card >= list + long && card + its <= wide, "{inset}: {card} and {its} beside {list} and {long}");
        }
    }
}

/// The keys of a name that is written in a head are for that name, also where the head leads to who needs the person.
#[test]
fn a_name_is_written_to_its_end_in_a_head_that_says_who_asks() {
    let mut s = Screen::new();
    list_of_a_day(&mut s);
    stands_in(&mut s, "Receipt one cent off", "Launch");
    super::change::name(&mut s.window.nova, super::change::Named::Group("Launch".into()));
    s.run(400.0);
    let field = s.one("#naming");
    assert_eq!(s.window.ui.focused(), Some(field));
    for key in [Key::Right, Key::Left] {
        s.key(key, Modifiers { primary: true, ..Default::default() });
        s.run(100.0);
        assert_eq!((s.all("#naming").len(), s.window.ui.focused()), (1, Some(field)), "{key:?}");
    }
}

/// Over "1 needs you" one is over the head of that group: what one lets go there goes into it, and a right press opens its menu.
#[test]
fn what_a_head_says_of_who_asks_is_a_part_of_that_head() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("ask rm -r old");
    s.until("it asks", |s| !s.all(".session.asks").is_empty());
    let asks = s.window.nova.here().unwrap();
    s.press("#new-tab");
    s.say("say The second");
    s.until("an answer", |s| s.says(".answer").contains("The second"));
    let other = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.make_group("Launch");
        d.put_in_group(asks, Some("Launch"));
    });
    s.until("it says so", |s| s.each(".group-head .stuck") == ["1 needs you"]);
    s.run(400.0);
    let says = s.one(".group-head .stuck");
    s.press_with(says, PointerButton::Secondary);
    s.run(400.0);
    assert!(s.each(".mi").iter().any(|it| it.contains("Rename")), "{:?}", s.each(".mi"));
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    let (it, to) = (s.one(&format!("#side-{other}")), s.middle(says));
    let from = s.middle(it);
    s.pulls(from, to);
    s.until("it went there", |s| {
        s.window.nova.desk.thing(other).is_some_and(|it| it.group.as_deref() == Some("Launch"))
    });
    // And for a file or words from elsewhere.
    let says = s.one(".group-head .stuck");
    let at = s.middle(says);
    let below = crate::gives::under(&mut s.window.ui, at);
    assert!(matches!(&below, Some(crate::gives::Below::Group(name, _)) if name == "Launch"), "{below:?}");
}

/// Decided 71 and 88: on the card the word stands beside its sign and says how long ago. What was read has its dot and the time and
/// no word. Until its model is known the sign of its agent stands there alone. Who helps has their model, the computer where it is
/// another one, and the time.
#[test]
fn the_card_says_how_long_ago_which_model_and_of_a_helper_where_and_since_when() {
    use nova_model::{Down, Host, Mark, Pick, Ran, Row};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1_400.0, 1.0);
    list_of_a_day(&mut s);
    let of = |s: &Screen, name: &str| s.window.nova.desk.things().find(|it| it.name == name).unwrap().clone();
    let now = crate::nova::now();
    let mut calm = of(&s, "Labels for the honey jars");
    let mut helper = of(&s, "Letters after the order");
    let pick = |model: Option<&str>| Pick { agent: "claude".into(), model: model.map(Into::into), effort: None };
    let there = Host {
        id: nova_model::HostId::new(),
        name: "Studio PC".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    helper.kind = Kind::Thread { pick: Some(pick(Some("Opus 5.6"))) };
    helper.ran = vec![Ran {
        at: now,
        host: there,
        pick: pick(Some("Opus 5.6")),
        model: None,
        folder: String::new(),
        lies: None,
        rights: None,
        account: None,
    }];
    (calm.kind, calm.mark, calm.touched) = (Kind::Thread { pick: Some(pick(None)) }, Mark::Seen, now - 11 * 60_000);
    let rev = helper.rev.max(calm.rev) + 1;
    (helper.rev, calm.rev) = (rev, rev);
    let all = Down::Rows { rev, rows: vec![Row::Thing(helper), Row::Thing(calm)], anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, all));
    s.run(300.0);
    s.over(row(&s, "Labels for the honey jars"));
    s.run(800.0);
    assert_eq!((s.each(".about-word").concat(), s.says(".about-time")), (String::new(), "11 min ago".into()));
    let facts = s.says(".about-facts");
    assert!(!facts.contains("Claude"), "{facts}");
    assert_eq!(s.all(".about-sign").len(), s.each(".about-says").iter().filter(|it| !it.is_empty()).count() + 1);
    s.over(row(&s, "Order form on the phone"));
    s.run(800.0);
    let line =
        s.all(".about-crew p").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Letters")).unwrap();
    let says = [".about-who", ".about-model", ".about-on", ".about-since"].map(|it| {
        let part = s.part(line, it);
        s.window.ui.text_content(part)
    });
    assert_eq!(says[..3], ["Letters after the order", "Opus 5.6", "Desktop"], "its computer in one word");
    assert!(says[3].ends_with("min"), "{says:?}");
    // All of it in one line. The name is whole, and the words beside it go before it is cut.
    let (all, name) = (s.rect(line), s.part(line, ".about-who"));
    assert!(
        all[3] <= 20.0 && s.window.ui.max_scroll(name).x <= 0.5,
        "{all:?}: {:?} is cut",
        s.window.ui.max_scroll(name)
    );
}
