//! What belongs together is one stack, one click opens it where it is, and "Group" says what that is.

use nova_model::{Kind, Pick, Thing};
use stencil_ui::anim::{AnimInfo, AnimKind};

use super::super::{key, letter};
use super::*;

/// So many sessions, each with so many things, one session after the other and the newest first. The first is the one that
/// is there.
fn sessions(s: &mut Screen, of: &[(&str, usize)]) -> Vec<Piece> {
    let mut all = things(s, of.iter().map(|it| it.1).sum());
    let mut n = 0;
    for (at, (from, many)) in of.iter().enumerate() {
        let thing = if at == 0 { all[0].thing } else { ThingId::new() };
        for it in &mut all[n..n + many] {
            (it.thing, it.from) = (thing, (*from).into());
        }
        n += many;
    }
    all
}

/// Twelve of one, one of another, and two of a third one.
fn three(s: &mut Screen) -> Vec<Piece> {
    let all = sessions(s, &[("Shop", 12), ("Letters", 1), ("The till", 2)]);
    library(s, &all, all.len());
    all
}

fn place(s: &mut Screen) -> Vec<[f32; 4]> {
    s.all(".piece").into_iter().map(|it| s.rect(it)).collect()
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".piece-name")
}

fn stack(s: &Screen, name: &str) -> NodeId {
    let all = s.all(".stack");
    let is = |it: &NodeId| s.window.ui.text_content(*it).contains(name);
    all.into_iter().find(is).unwrap_or_else(|| panic!("no stack {name}: {:?}", names(s)))
}

/// One click on the stack of this name.
fn click(s: &mut Screen, name: &str) {
    let it = stack(s, name);
    s.press_with(it, PointerButton::Primary);
    s.run(400.0);
}

fn said(s: &Screen, node: NodeId, what: &str) -> String {
    s.window.ui.attr(node, what).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

/// The card or the stack that the keys are at.
fn at(s: &Screen) -> String {
    let it = s.window.ui.focused().filter(|it| s.window.ui.matches(*it, ".piece-one"));
    it.map(|it| s.window.ui.text_content(it)).unwrap_or_default()
}

fn down(s: &Screen) -> f32 {
    s.window.ui.node(s.one(".centre-scroll")).scroll.y
}

/// Each thing was a card of its own, so that nobody saw what belongs together.
#[test]
fn what_one_session_made_is_one_stack() {
    let (mut s, _) = talk();
    let all = three(&mut s);
    assert_eq!(names(&s), ["Shop", "sheet 12.md", "The till"], "in the order of the newest of each");
    assert_eq!(s.all(".stack").len(), 2, "what a session made alone is a plain card");
    assert_eq!(s.each(".piece-from"), ["12 items", "Letters", "2 items"]);
    let (shop, till) = (stack(&s, "Shop"), stack(&s, "The till"));
    let within = |s: &Screen, it, what: &str| s.window.ui.query_all_in(it, what).unwrap();
    // The edges of at most two lie behind it, and they are fills: nothing is in them.
    for (it, many) in [(shop, 2), (till, 1)] {
        let under = within(&s, it, ".stack-under");
        assert_eq!(under.len(), many);
        assert!(under.iter().all(|it| s.window.ui.children(*it).is_empty()));
    }
    let id = said(&s, within(&s, shop, ".made-small")[0], "id");
    assert!(id.contains(&all[0].id.0.to_string()), "its newest is on top: {id}");
    let says = said(&s, within(&s, shop, ".piece-one")[0], "aria-label");
    assert!(says.starts_with("Shop, 12 items, "), "{says}");
    // It stands in line with a plain card.
    let all = place(&mut s);
    assert!(all.iter().all(|it| it[1] == all[0][1] && it[3] == all[0][3]), "{all:?}");
    let pictures: Vec<_> = s.all(".piece .made-picture").into_iter().map(|it| s.rect(it)).collect();
    assert!(pictures.iter().all(|it| it[1] == pictures[0][1] && it[3] == pictures[0][3]), "{pictures:?}");
}

/// A page with nothing but one stack would only cost a press.
#[test]
fn what_is_left_of_one_session_alone_is_no_stack() {
    let (mut s, _) = talk();
    let all = sessions(&mut s, &[("Shop", 6), ("Letters", 3)]);
    library(&mut s, &all[..6], 6);
    assert_eq!((s.all(".piece").len(), s.all(".stack").len()), (6, 0));
    let find = s.one("#find-made");
    s.over(find);
    library(&mut s, &all, 9);
    assert_eq!(names(&s), ["Shop", "Letters"]);
}

/// "One click opens the stack where it is": its line comes where the stack was, its cards under it, and the others go down.
#[test]
fn one_click_opens_it_where_it_is() {
    let (mut s, _) = talk();
    let of: Vec<_> = (0..30).map(|n| (format!("Session {n}."), 9)).collect();
    let of: Vec<_> = of.iter().map(|it| (it.0.as_str(), it.1)).collect();
    let all = sessions(&mut s, &of);
    library(&mut s, &all, all.len());
    let beside = across(&mut s);
    assert!(beside > 3);
    for (from, row) in [(0.0, 0), (330.0, 2)] {
        let page = s.one(".centre-scroll");
        s.window.ui.scroll_to(page, 0.0, from, stencil_ui::ScrollBehavior::Auto);
        s.run(200.0);
        let name = format!("Session {}.", row * beside + 2);
        let stood = s.rect(stack(&s, &name));
        let above = |s: &mut Screen| {
            let all: Vec<_> = names(s).into_iter().zip(place(s)).filter(|it| it.1[1] < stood[1] - 1.0).collect();
            all
        };
        let (had, was, before) = (names(&s), down(&s), above(&mut s));
        click(&mut s, &name);
        assert_eq!(s.each(".stack-name"), [name.clone()]);
        let line = s.rect(s.one(".stack-line"));
        assert!((line[1] - stood[1]).abs() < 1.0, "{line:?} where {stood:?} was");
        assert_eq!((down(&s), above(&mut s)), (was, before), "nothing above it moves");
        // All nine of it, and then the others as they stood, the whole row of it too.
        let now = names(&s);
        let first = now.iter().position(|it| !it.starts_with("Session")).unwrap();
        assert_eq!(first % beside, 0, "{now:?}");
        assert!(now[first..first + 9].iter().all(|it| !it.starts_with("Session")), "{now:?}");
        assert_eq!(now[first + 9], format!("Session {}.", row * beside));
        let cards = place(&mut s);
        assert!(cards[first][1] >= line[1] + line[3] - 1.0 && cards[first][1] < line[1] + line[3] + 24.0);
        assert!(cards[first + 9][1] > cards[first + 8][1]);
        // What one reads already in the line is not said on each card of it.
        let about = s.each(".piece-about")[first..first + 9].to_vec();
        assert!(!about.iter().any(|it| it.contains("Session")), "{about:?}");
        s.press(".stack-close");
        s.run(400.0);
        assert!(s.all(".stack-line").is_empty());
        assert_eq!((names(&s), down(&s)), (had, was), "and it is as it was");
        assert!((s.rect(stack(&s, &name))[1] - stood[1]).abs() < 1.0);
    }
}

/// Its upper part was under the line on top of the page when one pressed on it. Its own line does not stay there.
#[test]
fn opened_from_under_the_line_on_top_its_line_is_in_sight() {
    let (mut s, _) = talk();
    let of: Vec<_> = (0..30).map(|n| (format!("Session {n}."), 9)).collect();
    let of: Vec<_> = of.iter().map(|it| (it.0.as_str(), it.1)).collect();
    let all = sessions(&mut s, &of);
    library(&mut s, &all, all.len());
    let name = format!("Session {}.", 2 * across(&mut s) + 2);
    let bar = s.rect(s.one(".library-bar"));
    let from = s.rect(stack(&s, &name))[1] - bar[1] - bar[3] + 30.0;
    let page = s.one(".centre-scroll");
    s.window.ui.scroll_to(page, 0.0, from, stencil_ui::ScrollBehavior::Auto);
    s.run(200.0);
    let (bar, stood) = (s.rect(s.one(".library-bar")), s.rect(stack(&s, &name)));
    assert!(stood[1] < bar[1] + bar[3], "{stood:?} under {bar:?}");
    click(&mut s, &name);
    let line = s.rect(s.one(".stack-line"));
    assert!(line[1] >= bar[1] + bar[3] && line[1] - stood[1] < 60.0, "{line:?} under {bar:?}, from {stood:?}");
    s.press(".stack-close");
    s.run(300.0);
    assert!(s.all(".stack-line").is_empty());
}

#[test]
fn another_stack_closes_the_one_that_is_open() {
    let (mut s, _) = talk();
    three(&mut s);
    click(&mut s, "The till");
    assert_eq!(s.each(".stack-name"), ["The till"]);
    assert_eq!(names(&s), ["front 13.svg", "prices 14.csv", "Shop", "sheet 12.md"]);
    click(&mut s, "Shop");
    assert_eq!(s.each(".stack-name"), ["Shop"]);
    assert_eq!(s.all(".stack").len(), 1);
    assert_eq!(names(&s)[12..], ["sheet 12.md", "The till"]);
}

/// The logo of whoever worked in it stands in the line, and its button says what it closes.
#[test]
fn its_line_says_whose_it_is() {
    let (mut s, maker) = talk();
    three(&mut s);
    click(&mut s, "Shop");
    let logo = s.one(".stack-line .who");
    assert_eq!(said(&s, logo, "data-agent"), s.window.nova.desk.provider(maker));
    let close = s.one(".stack-close");
    assert_eq!((s.says(".stack-close").trim(), &*said(&s, close, "aria-label")), ("Close", "Close Shop"));
}

/// The arrows walk over cards and stacks, Enter opens, and Escape closes the stack first.
#[test]
fn by_keys_it_opens_and_closes() {
    let (mut s, maker) = talk();
    three(&mut s);
    let goes = |s: &mut Screen, it: Key| {
        key(s, it);
        s.run(100.0);
        at(s)
    };
    assert!(goes(&mut s, Key::Down).contains("Shop"));
    assert!(goes(&mut s, Key::Right).contains("sheet 12.md"));
    assert!(goes(&mut s, Key::Right).contains("The till"));
    goes(&mut s, Key::Left);
    assert!(goes(&mut s, Key::Left).contains("Shop"));
    let opened = goes(&mut s, Key::Enter);
    assert_eq!(s.each(".stack-name"), ["Shop"]);
    assert!(opened.contains("sheet 0.md"), "the keys are at its newest: {opened}");
    let beside = across(&mut s);
    assert!(goes(&mut s, Key::Down).contains(&names(&s)[beside]));
    assert!(goes(&mut s, Key::Escape).contains("Shop"), "the keys are at the stack again");
    assert!(s.all(".stack-line").is_empty());
    assert!(!s.all(".piece-list").is_empty(), "and the Library is still there");
    // From its last row into what stands behind it, and back.
    goes(&mut s, Key::Enter);
    for _ in 0..11 {
        goes(&mut s, Key::Right);
    }
    assert!(at(&s).contains("prices 11.csv"), "{}", at(&s));
    assert!(goes(&mut s, Key::Right).contains("sheet 12.md"));
    assert!(goes(&mut s, Key::Left).contains("prices 11.csv"));
    assert_eq!(s.all(".piece-one[tabindex=\"0\"]").len(), 1, "one stop for Tab");
    // A card of it opens beside its session, and one comes back to it in the open stack.
    key(&mut s, Key::Enter);
    s.until("it stands beside its session", |s| {
        s.window.nova.desk.tab().is_some_and(|it| it.pane_of(View::Thing(maker)).is_some())
            && crate::files::tests::named(s) == "prices 11.csv"
    });
    comes_back(&mut s);
    assert_eq!(s.each(".stack-name"), ["Shop"]);
    assert!(goes(&mut s, Key::Down).contains("prices 11.csv"), "{}", at(&s));
}

/// From far down in an open stack Escape leads back to it: it is in sight.
#[test]
fn closed_from_far_down_it_is_in_sight() {
    let (mut s, _) = talk();
    let of: Vec<_> = (0..12).map(|n| (format!("Session {n}."), if n == 6 { 90 } else { 2 })).collect();
    let of: Vec<_> = of.iter().map(|it| (it.0.as_str(), it.1)).collect();
    let all = sessions(&mut s, &of);
    library(&mut s, &all, all.len());
    click(&mut s, "Session 6.");
    let page = s.one(".centre-scroll");
    s.window.ui.scroll_to(page, 0.0, 3_000.0, stencil_ui::ScrollBehavior::Auto);
    s.run(200.0);
    key(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".stack-line").is_empty());
    let it = stack(&s, "Session 6.");
    let ([_, y, _, h], [_, top, _, high]) = (s.rect(it), s.rect(page));
    assert!(y > top && y + h <= top + high, "{y} and {h} high in {top} to {}", top + high);
}

/// Session, Project, Kind, None: what one chose stays, also after the next start.
#[test]
fn group_says_what_belongs_together() {
    use nova_model::{Workspace, WorkspaceId};
    let (mut s, _) = talk();
    let mut all = sessions(&mut s, &[("Shop", 4), ("Letters", 3), ("The till", 2)]);
    let shop = Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), "Tea shop".into(), None, 1) };
    all.iter_mut().step_by(2).for_each(|it| it.project = Some(shop.id));
    // One of a session in no project, as its engine says it. The others say nothing.
    all[1].project = Some(s.window.nova.desk.thing(all[1].thing).unwrap().workspace);
    let road = s.window.nova.road_for(all[0].thing).unwrap().to_owned();
    s.window.nova.act(|d| d.hear(&road, Down::Rows { rev: 1, rows: vec![Row::Workspace(shop)], anew: false }));
    library(&mut s, &all, 9);
    assert_eq!(menu(&mut s, "#made-group"), ["Session", "Project", "Kind", "None"]);
    assert_eq!(names(&s), ["Shop", "Letters", "The till"]);
    takes(&mut s, "#made-group", "Kind");
    assert_eq!(names(&s), ["Document", "Picture", "Table"]);
    click(&mut s, "Picture");
    assert_eq!(names(&s)[..3], ["front 1.svg", "front 4.svg", "front 7.svg"]);
    assert_eq!(s.each(".piece-from")[..3], ["Shop", "Letters", "The till"], "there each says from where it is");
    takes(&mut s, "#made-group", "Project");
    assert_eq!(
        (names(&s), s.each(".piece-from")),
        (vec!["Tea shop".to_owned(), "Home".into()], vec!["5 items".to_owned(), "4 items".into()],)
    );
    assert!(s.all(".stack-line").is_empty());
    // The menu beside it calls that place the same.
    assert_eq!(menu(&mut s, "#made-project"), ["All", "Tea shop5", "Home1"]);
    takes(&mut s, "#made-project", "Home");
    assert_eq!((names(&s), s.says("#made-project")), (vec!["front 1.svg".to_owned()], "Home".into()));
    takes(&mut s, "#made-project", "All");
    takes(&mut s, "#made-group", "None");
    assert_eq!((s.all(".piece").len(), s.all(".stack").len()), (9, 0));
    takes(&mut s, "#made-group", "Kind");
    let mut s = s.again();
    super::super::alt(&mut s, '4');
    library(&mut s, &all, 9);
    assert_eq!(names(&s), ["Document", "Picture", "Table"]);
}

/// By their names stacks stand among the cards by what one reads under them.
#[test]
fn by_name_a_stack_stands_at_its_own() {
    let (mut s, _) = talk();
    let all = sessions(&mut s, &[("Shop", 4), ("Letters", 1), ("A till", 2), ("Tea", 1)]);
    library(&mut s, &all, 8);
    takes(&mut s, "#made-by", "Name");
    let mut sorted = names(&s);
    assert_eq!(sorted[0], "A till");
    sorted.sort_by_key(|it| it.to_lowercase());
    assert_eq!(names(&s), sorted);
    click(&mut s, "Shop");
    let first = names(&s).iter().position(|it| it == "front 1.svg").unwrap();
    assert_eq!(names(&s)[first..first + 4], ["front 1.svg", "prices 2.csv", "sheet 0.md", "sheet 3.md"]);
}

#[test]
fn in_a_narrow_window_it_is_in_the_one_menu() {
    let (mut s, _) = talk();
    three(&mut s);
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    s.run(200.0);
    takes(&mut s, "#made-filters", "Group by");
    picks(&mut s, "Kind");
    assert_eq!(names(&s), ["Document", "Picture", "Table"]);
}

/// While one searches every result is a card, and nothing offers to group them.
#[test]
fn while_one_searches_there_are_no_stacks() {
    let (mut s, _) = talk();
    three(&mut s);
    click(&mut s, "The till");
    s.press("#find-made");
    s.types("sheet");
    s.until("what is found", |s| s.all(".piece").len() == 5);
    assert!(s.all(".stack").is_empty() && s.all(".stack-line").is_empty() && s.all("#made-group").is_empty());
    for _ in 0..5 {
        s.backspace();
    }
    s.until("they are stacks again", |s| !s.all(".stack").is_empty());
    assert!(!s.all("#made-group").is_empty());
}

/// "What is filtered by Kind is stacked too, with what is left of each."
#[test]
fn what_a_menu_leaves_is_stacked_too() {
    let (mut s, _) = talk();
    three(&mut s);
    takes(&mut s, "#made-kind", "Picture");
    assert_eq!(names(&s), ["Shop", "front 13.svg"]);
    assert_eq!(s.each(".piece-from"), ["4 items", "The till"]);
}

/// What comes while one looks waits behind its line, also when it belongs to a stack that is closed.
#[test]
fn what_comes_for_a_closed_stack_waits_too() {
    let (mut s, _) = talk();
    let all = sessions(&mut s, &[("Shop", 3), ("Letters", 3), ("The till", 3)]);
    // The newest of the last one is not there yet.
    let (mut new, mut old) = (all.clone(), all);
    new[6].at = new[0].at + 1;
    let late = new.remove(6);
    new.insert(0, late);
    let gone = old.remove(6);
    library(&mut s, &old, 8);
    let it = stack(&s, "Letters");
    s.over(it);
    let had = (names(&s), s.each(".piece-from"), place(&mut s));
    assert_eq!(had.1, ["3 items", "3 items", "2 items"]);
    library(&mut s, &new, 9);
    assert_eq!(s.says(".library-came"), "1 new");
    assert_eq!((names(&s), s.each(".piece-from"), place(&mut s)), had);
    s.press(".library-came");
    s.run(300.0);
    assert_eq!(names(&s), ["The till", "Shop", "Letters"]);
    assert_eq!(s.each(".piece-from"), ["3 items"; 3]);
    let top = s.window.ui.query_all_in(stack(&s, "The till"), ".made-small").unwrap()[0];
    assert!(said(&s, top, "id").contains(&gone.id.0.to_string()));
}

/// Older ones of other sessions come in under a hand: what stands there as cards does not become a stack.
#[test]
fn under_a_hand_cards_become_no_stack() {
    let (mut s, _) = talk();
    let all = sessions(&mut s, &[("Shop", 6), ("Letters", 3)]);
    opens(&mut s);
    studio(&mut s);
    super::says(&mut s, all[..6].to_vec());
    s.until("the cards", |s| s.all(".piece").len() == 6);
    let card = s.all(".piece-one")[0];
    s.over(card);
    let had = (names(&s), place(&mut s));
    super::says(&mut s, all.clone());
    assert_eq!((names(&s)[..6].to_vec(), place(&mut s)[..6].to_vec()), had);
}

/// The others go down and its cards come out of it, painted elsewhere on the way and nothing else. By key, and for whoever
/// wants less motion, all of it is there at once.
#[test]
fn what_makes_room_glides() {
    let (mut s, _) = talk();
    three(&mut s);
    let moves = |s: &Screen| -> Vec<AnimInfo> {
        let all = s.all(".piece-list *");
        s.window.ui.animations().into_iter().filter(|it| all.contains(&it.node) && it.end() > it.current).collect()
    };
    // What one points at may light up meanwhile.
    let ways = |s: &Screen| moves(s).iter().filter(|it| matches!(it.kind, AnimKind::Waapi)).count();
    s.run(300.0);
    assert_eq!(ways(&s), 0);
    let it = stack(&s, "The till");
    let stood = s.rect(it);
    s.press_with(it, PointerButton::Primary);
    assert!(ways(&s) >= 3, "{:?}", moves(&s));
    let first = s.all(".piece")[0];
    let (now, ends) = (s.window.ui.rect(first).raw(), crate::glide::off(&s.window.ui, first));
    assert!(now.x > 0.0 && ends.x > 0.0 && ends.x < stood[0] + 1.0, "it comes from the stack: {ends:?}");
    s.run(400.0);
    assert_eq!(ways(&s), 0);
    key(&mut s, Key::Escape);
    assert_eq!(ways(&s), 0, "a key moves nothing");
    s.run(300.0);
    s.window.ui.reduced_motion = true;
    let it = stack(&s, "The till");
    s.press_with(it, PointerButton::Primary);
    assert_eq!((s.each(".stack-name").len(), ways(&s)), (1, 0));
}

/// As with cards: so many stacks are made as are in sight, and of one that is open with thousands in it too.
#[test]
fn thousands_in_stacks_scroll_like_a_hundred() {
    let counts = |many: usize, each: usize, open: bool| {
        let mut there = 0;
        scrolls_of(many, each, open, |s, wheel| {
            s.does(wheel);
            s.frame_at(s.now + 1000.0 / 120.0);
            there = there.max(s.all(".piece").len());
        });
        (there, BUILT.get(), PICTURED.take().len())
    };
    let (few, many) = (counts(400, 4, false), counts(10_000, 4, false));
    println!("there at once, built, pictures: {few:?} {many:?}");
    assert_eq!((few.0, few.1), (many.0, many.1), "there at once, and built");
    let (few, many) = (counts(400, 200, true), counts(10_000, 5_000, true));
    println!("of an open one: {few:?} {many:?}");
    assert_eq!((few.0, few.1), (many.0, many.1), "there at once, and built");
    assert!(many.0 <= 60 && many.2 <= many.0 * 3, "{many:?}");
}

/// A day with five sessions, one of them with many things.
/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::library::stacks::pictures_of_a_day`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_day() {
    let (mut s, mut all) = shop();
    let maker = all[0].thing;
    // What was only shown is asked for where it was made.
    let shown: Vec<_> = all.iter().filter(|it| matches!(it.is, Made::Shown { .. })).map(|it| it.item).collect();
    s.window.nova.act(|d| shown.iter().for_each(|it| d.ask_showed(maker, *it)));
    s.until("what was shown", |s| shown.iter().all(|it| s.window.nova.desk.showed(*it).is_some()));
    let day: [(&str, &str, &[&str]); 5] = [
        (
            "Front of the shop",
            "claude",
            &[
                "front.svg",
                "cup.svg",
                "names.md",
                "leaf.svg",
                "how we open.md",
                "evening.svg",
                "Visitors since spring",
                "to the supplier.md",
            ],
        ),
        ("What sold in autumn", "codex", &["autumn.md", "november.csv", "Cups by day", "prices.csv"]),
        ("The new counter", "antigravity", &["sign.svg"]),
        ("Trip to Oslo", "grok", &["Hotels in Oslo", "guests.csv"]),
        ("The till", "opencode", &["way of an order.canvas.stx", "december.csv"]),
    ];
    let road = s.window.nova.road_for(maker).unwrap().to_owned();
    let like = s.window.nova.desk.thing(maker).unwrap().clone();
    let now = crate::nova::now();
    let mut kept = vec![];
    for (n, (from, agent, names)) in day.into_iter().enumerate() {
        let pick = Pick { agent: agent.into(), model: None, effort: None };
        let id = if n == 2 { maker } else { ThingId::new() };
        let kind = Kind::Thread { pick: Some(pick) };
        let it = Thing { id, kind, name: from.into(), rev: like.rev + 1 + n as u64, ..like.clone() };
        let it = Thing { touched: now - (4 + n as Ms * 47) * 60_000, answers: None, ran: vec![], ..it };
        s.window.nova.act(|d| d.hear(&road, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false }));
        for (at, name) in names.iter().enumerate() {
            let it = all.iter_mut().find(|it| super::super::super::library::name(it).0 == *name || it.name == *name);
            let it = it.unwrap_or_else(|| panic!("no {name}"));
            (it.thing, it.from) = (id, from.into());
            it.at = now - (4 + n as Ms * 47 + at as Ms * 13) * 60_000;
            kept.push(it.clone());
        }
    }
    kept.sort_by_key(|it| std::cmp::Reverse(it.at));
    library(&mut s, &kept, kept.len());
    for look in ["night", "black"] {
        assert!(s.window.nova.act(|d| d.set("frame", look)));
        for wide in [1440.0, 900.0, 640.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            let shoots = |s: &mut Screen, name: &str| {
                // A paper takes the system a moment, and a drawing comes with the next pictures.
                for _ in 0..12 {
                    s.run(100.0);
                    s.image();
                    std::thread::sleep(Duration::from_millis(100));
                }
                s.still(&format!("day-{name}-{look}-{wide}"));
            };
            shoots(&mut s, "1-sessions");
            if s.all(".stack").is_empty() {
                continue;
            }
            let (button, menu) = if wide > 560.0 { ("#made-group", None) } else { ("#made-filters", Some("Group by")) };
            let groups = |s: &mut Screen, by: &str| {
                takes(s, button, menu.unwrap_or(by));
                if menu.is_some() {
                    picks(s, by);
                }
            };
            // What one points at is lit, and has a button on it.
            let aside = |s: &mut Screen| {
                let it = s.one("#find-made");
                s.over(it);
            };
            click(&mut s, "Front of the shop");
            aside(&mut s);
            shoots(&mut s, "2-open");
            s.press(".stack-close");
            s.run(300.0);
            groups(&mut s, "Kind");
            aside(&mut s);
            shoots(&mut s, "3-by-kind");
            groups(&mut s, "Project");
            aside(&mut s);
            shoots(&mut s, "4-by-project");
            s.press(button);
            s.run(300.0);
            shoots(&mut s, "5-menu");
            key(&mut s, Key::Escape);
            s.run(300.0);
            groups(&mut s, "Session");
            aside(&mut s);
            s.run(300.0);
            letter(&mut s, 'j');
            s.run(300.0);
            shoots(&mut s, "6-by-key");
            s.window.ui.blur();
        }
    }
}
