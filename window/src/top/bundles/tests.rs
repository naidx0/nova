use nova_desk::{Bundle, Strip, TabId, View};
use nova_model::{Kind, Profile};
use stencil_ui::{InputEvent, Key, Modifiers, PointerButton};

use crate::tests::Screen;

/// A session and so many pages of the web, each in its tab. The last one is in front.
fn pages(names: &[&str]) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Plan the trip");
    for name in names {
        let before = s.window.nova.desk.tabs().len();
        let kind = Kind::Page {
            url: format!("https://{}.example/", name.to_lowercase().replace(' ', "-")),
            profile: Profile::Mine,
        };
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, kind, name);
        });
        s.until("the page", |s| s.window.nova.desk.tabs().len() == before + 1);
    }
    s.run(400.0);
    s
}

fn tab(s: &Screen, name: &str) -> TabId {
    s.window.nova.desk.tabs().iter().find(|it| it.look.name == name).expect("its tab").id
}

/// These pages in one group.
fn group(s: &mut Screen, name: &str, colour: u8, of: &[&str]) -> Bundle {
    let it = Bundle { name: name.into(), colour };
    for page in of {
        let tab = tab(s, page);
        s.window.nova.act(|d| d.bundle(tab, Some(&it)));
        s.run(200.0);
    }
    s.run(400.0);
    it
}

/// What stands in the row from left to right: a group as `[Trip]`, a tab by its name.
fn row(s: &mut Screen) -> Vec<String> {
    let mut all = vec![];
    for it in s.all(".tab-place:not(.bye) .tab") {
        all.push((s.rect(it)[0], s.window.ui.text_content(s.part(it, ".fades"))));
    }
    for it in s.all(".bundle-place:not(.bye) .bundle") {
        all.push((s.rect(it)[0], format!("[{}]", s.window.ui.text_content(it))));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|it| it.1).collect()
}

#[test]
fn pages_go_into_a_group_with_a_name_that_folds_them_with_a_press() {
    let mut s = pages(&["Hotel", "Flight", "Mail"]);
    let hotel = format!("#tab-{}", tab(&s, "Hotel"));
    let node = s.one(&hotel);
    s.press_with(node, PointerButton::Secondary);
    s.choose("Put in a group");
    s.choose("New group");
    s.run(64.0);
    // Its name is asked for right there.
    s.instead("Lisbon");
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "Hotel", "Flight", "Mail"]);
    let node = s.one(&format!("#tab-{}", tab(&s, "Flight")));
    s.press_with(node, PointerButton::Secondary);
    s.choose("Put in a group");
    s.choose("Lisbon");
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "Hotel", "Flight", "Mail"]);
    assert_eq!(s.all(".bundle-hue").len(), 2, "each of them has the line of its colour");
    s.press(".bundle");
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["[Lisbon2]", "Mail"], "a number says how many wait behind the name");
    s.press(".bundle");
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "Hotel", "Flight", "Mail"]);
}

/// Its left edge comes to `x`, and there it is still in the hand.
fn holds(s: &mut Screen, name: &str, x: f32) {
    let node = s.one(&format!("#tab-{}", tab(s, name)));
    let [left, y, _, h] = s.rect(node);
    s.carries((left + 40.0, y + h / 2.0), (x + 40.0, y + h / 2.0));
}

fn lets_go(s: &mut Screen) {
    let node = s.one(".carried");
    let [x, y, _, h] = s.rect(node);
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerUp { x: x + 40.0, y: y + h / 2.0, button: PointerButton::Primary, pointer, mods });
    s.run(400.0);
}

#[test]
fn a_tab_that_is_let_go_at_the_edge_of_a_group_joins_it_and_the_hand_shows_that() {
    let mut s = pages(&["Hotel", "Flight", "Mail", "News"]);
    group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    let left = |s: &mut Screen, name: &str| {
        let node = s.one(&format!("#tab-{}", tab(s, name)));
        s.rect(node)[0]
    };
    let bundled = |s: &Screen| {
        let desk = &s.window.nova.desk;
        let all = desk.tabs().into_iter().filter(|it| desk.bundle_in(it.id).is_some());
        all.map(|it| it.look.name.to_owned()).collect::<Vec<_>>()
    };
    // Right behind the last one of it.
    let x = left(&mut s, "Mail");
    holds(&mut s, "News", x);
    assert_eq!(s.all(".carried .bundle-hue").len(), 1);
    lets_go(&mut s);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "Hotel", "Flight", "News", "Mail"]);
    assert_eq!(bundled(&s), ["Hotel", "Flight", "News"]);
    // A little further it stands beside it.
    let x = left(&mut s, "News") + 60.0;
    holds(&mut s, "News", x);
    assert!(s.all(".carried .bundle-hue").is_empty());
    lets_go(&mut s);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "Hotel", "Flight", "News", "Mail"]);
    assert_eq!(bundled(&s), ["Hotel", "Flight"]);
    // Whoever only takes it up and puts it back changes nothing.
    let x = left(&mut s, "News") + 8.0;
    holds(&mut s, "News", x);
    lets_go(&mut s);
    assert_eq!(bundled(&s), ["Hotel", "Flight"]);
    // At the other edge: over the head it is the first in it, and before the head beside it.
    let x = left(&mut s, "Hotel");
    holds(&mut s, "News", x);
    lets_go(&mut s);
    assert_eq!(row(&mut s)[1..], ["[Lisbon]", "News", "Hotel", "Flight", "Mail"]);
    assert_eq!(bundled(&s), ["News", "Hotel", "Flight"]);
    let head = s.one(".bundle-place");
    let x = s.rect(head)[0];
    holds(&mut s, "News", x);
    lets_go(&mut s);
    assert_eq!(row(&mut s)[1..], ["News", "[Lisbon]", "Hotel", "Flight", "Mail"]);
    assert_eq!(bundled(&s), ["Hotel", "Flight"]);
}

/// Two tabs that are read alike each say where they differ, and from which word on that is depends on all the others. Those
/// that a folded group holds count for it as before.
#[test]
fn to_fold_a_group_gives_no_other_tab_another_name() {
    let [north, old, new] =
        ["north", "south old", "south new"].map(|it| format!("Weekly prices of all the shops in the {it}"));
    let mut s = pages(&[&north, &old, &new, "Mail"]);
    let at = tab(&s, &old);
    let says = |s: &Screen| s.says(&format!("#tab-{at} .fades"));
    group(&mut s, "Prices", 3, &[&new]);
    let before = says(&s);
    assert!(before.eq_ignore_ascii_case("old"), "{before}");
    s.press(".bundle");
    s.run(400.0);
    assert_eq!((s.all(".bundle.folded").len(), says(&s)), (1, before));
}

#[test]
fn a_group_in_the_hand_takes_all_its_pages_along() {
    let mut s = pages(&["Hotel", "Flight", "Mail", "News"]);
    group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    let (head, last) = (s.one(".bundle"), s.one(&format!("#tab-{}", tab(&s, "News"))));
    let (from, [x, y, w, h]) = (s.middle(head), s.rect(last));
    s.pulls(from, (x + w - 8.0, y + h / 2.0));
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["Mail", "News", "[Lisbon]", "Hotel", "Flight"]);
    assert!(s.all(".bundle.folded").is_empty(), "who carries it does not press it");
}

#[test]
fn a_group_that_is_closed_waits_on_a_new_page_also_after_a_new_start() {
    let mut s = pages(&["Hotel", "Flight", "Mail"]);
    group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    let head = s.one(".bundle");
    s.press_with(head, PointerButton::Secondary);
    s.choose("Close its tabs, keep the group");
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["Mail"]);
    assert!(s.text().contains("Lisbon is kept under Saved groups"), "it says where it is now");
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the page", |s| s.window.nova.desk.tabs().iter().any(|it| it.look.name == "Mail"));
    s.window.nova.act(|d| d.new_tab(Strip::Browser));
    s.until("the group", |s| !s.all(".bundle-line").is_empty());
    let says = s.says(".bundle-line");
    assert!(says.contains("Lisbon") && says.contains("Hotel, Flight"), "{says}");
    s.press(".bundle-line button:not(.bundle-forget)");
    s.run(400.0);
    let all = row(&mut s);
    let at = all.iter().position(|it| it == "[Lisbon]").expect("its name");
    assert_eq!(all[at + 1..at + 3], ["Hotel", "Flight"], "{all:?}");
    let hotel = s.window.nova.desk.tabs().iter().find(|it| it.here).map(|it| it.look.name.to_owned());
    assert_eq!(hotel.as_deref(), Some("Hotel"), "and its first page is in front");
    assert!(matches!(s.window.nova.desk.front(), View::Thing(_)));
}

#[test]
fn a_group_that_waits_on_a_new_page_is_forgotten_with_its_cross_and_undo_brings_it_back() {
    let mut s = pages(&["Hotel", "Flight", "Mail"]);
    let it = group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    s.window.nova.act(|d| d.close_bundle(&it));
    s.window.nova.act(|d| d.new_tab(Strip::Browser));
    s.until("the group", |s| !s.all(".bundle-line").is_empty());
    s.run(300.0);
    let was = s.says(".bundle-line");
    s.press(".bundle-forget");
    s.run(64.0);
    assert!(s.all(".bundle-line").is_empty());
    let undo = s.window.nova.way().expect("a way back").1;
    undo(&mut s.window.nova);
    s.until("as it was", |s| s.says(".bundle-line") == was);
}

#[test]
fn a_group_gets_another_colour_or_goes_and_leaves_its_pages() {
    let mut s = pages(&["Hotel", "Flight"]);
    group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    let asks = |s: &mut Screen, line: &str| {
        let head = s.one(".bundle");
        s.press_with(head, PointerButton::Secondary);
        s.choose(line);
    };
    asks(&mut s, "Another colour");
    s.choose("Moss");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.bundles(), [Bundle { name: "Lisbon".into(), colour: 6 }]);
    asks(&mut s, "Remove the group, keep its tabs");
    s.run(400.0);
    assert_eq!(row(&mut s)[1..], ["Hotel", "Flight"]);
}

/// "Never squeeze words": the one in front has its name, and the groups give way.
#[test]
fn where_there_is_little_room_a_group_is_its_first_letter_and_the_tab_in_front_has_its_name() {
    let mut s = pages(&["Hotel", "Invoices", "News"]);
    group(&mut s, "Lisbon", 3, &["Hotel"]);
    group(&mut s, "Money", 6, &["Invoices"]);
    s.window.ui.set_viewport(480.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(s.each(".bundle"), ["L", "M"]);
    assert_eq!(s.says(".tab.on .fades"), "News");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(s.each(".bundle"), ["Lisbon", "Money"]);
}

/// Somebody without a mouse goes along the tabs and the names of the groups with the arrows.
#[test]
fn a_group_is_reached_and_folded_with_the_keys() {
    let mut s = pages(&["Hotel", "Flight"]);
    group(&mut s, "Lisbon", 3, &["Hotel", "Flight"]);
    let head = s.one(".bundle");
    s.window.ui.focus(head);
    s.key(Key::Space, Modifiers::default());
    s.run(400.0);
    assert_eq!(s.all(".bundle.folded").len(), 1);
    assert_eq!(row(&mut s)[1..], ["[Lisbon2]", "Flight"], "the one in front stays where one sees it");
    s.key(Key::Right, Modifiers::default());
    assert!(s.window.ui.focused().is_some_and(|it| it != s.one(".bundle")), "on to the next one");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_groups_of_tabs() {
    for frame in ["night", "ultra"] {
        let mut s = pages(&["Hotel Avenida", "Flights to Lisbon", "Alfama walks", "Mail", "Invoices", "Bank", "News"]);
        s.window.nova.act(|d| _ = d.set("frame", frame));
        group(&mut s, "Lisbon", 3, &["Hotel Avenida", "Flights to Lisbon", "Alfama walks"]);
        let money = group(&mut s, "Money", 6, &["Invoices", "Bank"]);
        let sizes = [(1440.0, 900.0), (900.0, 700.0), (480.0, 700.0)];
        s.shots(&format!("groups-{frame}"), &sizes, 500.0);
        s.window.nova.act(|d| d.fold_bundle(&money));
        s.shots(&format!("groups-folded-{frame}"), &sizes, 500.0);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(300.0);
        let head = s.all(".bundle")[0];
        s.press_with(head, PointerButton::Secondary);
        s.run(400.0);
        s.shot(&format!("groups-menu-{frame}"));
        s.choose("Another colour");
        s.run(400.0);
        s.shot(&format!("groups-colours-{frame}"));
        s.choose("Violet");
        s.run(300.0);
        let lisbon = Bundle { name: "Lisbon".into(), colour: 3 };
        s.window.nova.act(|d| {
            d.close_bundle(&lisbon);
            d.close_bundle(&money);
            d.new_tab(Strip::Browser)
        });
        s.shots(&format!("groups-kept-{frame}"), &sizes, 600.0);
    }
}
