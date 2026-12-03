//! The board by hand, through the real root view: a card dragged to another column moves its ticket
//! (on the sample and through the store's move table), and its right-click menu opens it or moves it.

use gpui::{point, px, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};
use nova_data::serde_json::json;
use nova_kit::overlays;
use nova_shell::{Chrome, Route};

use super::ask::AskHook;
use super::board::{CARD_MENU, MOVE_MENU};
use super::data::Column;
use super::{FactoryState, View};
use crate::Nova;

fn at(cx: &mut VisualTestContext, sel: &str) -> Point<Pixels> {
    cx.run_until_parked();
    let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
    cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn")).center()
}

fn drag(cx: &mut VisualTestContext, from: &str, to: &str) {
    let (a, b) = (at(cx, from), at(cx, to));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(a.x + px(4.), a.y + px(8.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn right_click(cx: &mut VisualTestContext, sel: &str) {
    let p = at(cx, sel);
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, sel: &str) {
    let p = at(cx, sel);
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.run_until_parked();
    let p = at(cx, sel);
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
}

fn column_of(id: i64, cx: &mut VisualTestContext) -> Option<Column> {
    cx.update(|_, cx| cx.global::<FactoryState>().ticket(id).and_then(|t| t.column()))
}

fn open_id(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string()))
}

#[gpui::test]
fn a_card_dragged_to_another_column_moves_and_its_menu_moves_it_too(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let first = cx.update(|_, cx| super::data::columns(&cx.global::<FactoryState>().tickets)[0].1[0].id);
    assert_eq!(column_of(first, cx), Some(Column::Queued));
    drag(cx, &format!("ticket-card-{first}"), "factory-col-checking");
    assert_eq!(column_of(first, cx), Some(Column::Checking), "dropped on Checking");

    right_click(cx, &format!("ticket-card-{first}"));
    assert_eq!(open_id(cx).as_deref(), Some(CARD_MENU));
    click(cx, "factory-card-menu-move");
    assert_eq!(open_id(cx).as_deref(), Some(MOVE_MENU), "Move to lists the other columns");
    assert!(cx.debug_bounds("factory-move-menu-to-checking").is_none(), "not the column it is in");
    click(cx, "factory-move-menu-to-done");
    assert_eq!(column_of(first, cx), Some(Column::Done));

    right_click(cx, &format!("ticket-card-{first}"));
    click(cx, "factory-card-menu-open");
    assert_eq!(cx.update(|_, cx| cx.global::<FactoryState>().view), View::Ticket(first), "Open opens the ticket");
}

#[gpui::test]
fn on_the_persons_board_a_drag_goes_through_the_move_table(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("factory-drag"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.home_call("ticket_create", json!({ "title": "Cookie banner", "spec": "Do it." })).unwrap()["id"].as_i64().unwrap();
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let status = |api: &nova_data::Api| api.home_call("factory_board", json!({})).unwrap()["columns"].as_array().unwrap().iter().find_map(|c| {
        c["cards"].as_array().unwrap().iter().find(|k| k["ticket"]["id"] == id).map(|k| k["ticket"]["status"].as_str().unwrap().to_string())
    });
    drag(cx, &format!("ticket-card-{id}"), "factory-col-building");
    assert_eq!(status(&api).as_deref(), Some("building"), "the store moved it");
    assert_eq!(column_of(id, cx), Some(Column::Running), "and the board follows");
    // A move the table refuses stays where it was and says why.
    drag(cx, &format!("ticket-card-{id}"), "factory-col-queued");
    assert_eq!(status(&api).as_deref(), Some("building"));
}

fn queued_titles(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| super::data::columns(&cx.global::<FactoryState>().tickets)[0].1.iter().map(|t| t.title.to_string()).collect())
}

/// T18 (a goal is set in the prompt box, not in a card that pops up): a goal typed into the
/// board's prompt box and sent with Enter is a Queued card with that title, and no overlay opens.
#[gpui::test]
fn a_goal_typed_in_the_boards_prompt_box_files_a_queued_card_and_opens_no_popup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    assert!(!queued_titles(cx).contains(&"Ship dark mode".to_string()));
    let p = at(cx, super::board::GOAL_BOX);
    cx.simulate_click(p, Modifiers::none());
    cx.simulate_input("Ship dark mode");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(queued_titles(cx).contains(&"Ship dark mode".to_string()), "a Queued card with the goal as its title: {:?}", queued_titles(cx));
    assert_eq!(open_id(cx), None, "no pop-up card");
}

/// T32 (right-click a ticket to open, move, close or delete it): Close abandons the ticket and Delete asks first, then
/// removes it; Cancel keeps it.
#[gpui::test]
fn a_cards_menu_closes_and_deletes_its_ticket(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let (a, b) = cx.update(|_, cx| {
        let cols = super::data::columns(&cx.global::<FactoryState>().tickets);
        (cols[0].1[0].id, cols[1].1[0].id)
    });
    right_click(cx, &format!("ticket-card-{a}"));
    for item in ["open", "move", "close", "delete"] {
        assert!(cx.debug_bounds(Box::leak(format!("factory-card-menu-{item}").into_boxed_str())).is_some(), "{item} is in the menu");
    }
    click(cx, "factory-card-menu-close");
    let status = cx.update(|_, cx| cx.global::<FactoryState>().ticket(a).map(|t| t.status));
    assert_eq!(status, Some(super::data::Status::Failed), "Close abandons it");

    right_click(cx, &format!("ticket-card-{b}"));
    click(cx, "factory-card-menu-delete");
    assert_eq!(open_id(cx).as_deref(), Some(super::board::DELETE_ASK), "Delete asks first");
    click(cx, "factory-delete-ticket-close");
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ticket(b).is_some()), "Cancel keeps it");
}

#[gpui::test]
fn deleting_from_a_cards_menu_removes_the_ticket_once_confirmed(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let b = cx.update(|_, cx| super::data::columns(&cx.global::<FactoryState>().tickets)[1].1[0].id);
    right_click(cx, &format!("ticket-card-{b}"));
    click(cx, "factory-card-menu-delete");
    assert_eq!(open_id(cx).as_deref(), Some(super::board::DELETE_ASK), "Delete asks first");
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ticket(b).is_some()), "nothing is deleted before the answer");
    click(cx, "factory-delete-ticket-ok");
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ticket(b).is_none()), "Delete removes it");
}

/// T32 on the person's board: Close moves the stored ticket to failed and Delete removes it from the store.
#[gpui::test]
fn on_the_persons_board_close_and_delete_go_through_the_store(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(nova_data::testing::boot_temp("factory-menu"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mk = |t: &str| api.home_call("ticket_create", json!({ "title": t, "spec": "Do it." })).unwrap()["id"].as_i64().unwrap();
    let (a, b) = (mk("Cookie banner"), mk("Pricing table"));
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let status = |api: &nova_data::Api, id: i64| api.home_call("factory_board", json!({})).unwrap()["columns"].as_array().unwrap().iter().find_map(|c| {
        c["cards"].as_array().unwrap().iter().find(|k| k["ticket"]["id"] == id).map(|k| k["ticket"]["status"].as_str().unwrap().to_string())
    });
    // Control: this back end has no agent program, so a ticket that tried to run would already read failed.
    assert_eq!(status(&api, a).as_deref(), Some("queued"), "queued before Close");
    right_click(cx, &format!("ticket-card-{a}"));
    click(cx, "factory-card-menu-close");
    assert_eq!(status(&api, a).as_deref(), Some("failed"), "the store closed it");
    assert_eq!(status(&api, b).as_deref(), Some("queued"), "queued on the board before Delete");
    right_click(cx, &format!("ticket-card-{b}"));
    click(cx, "factory-card-menu-delete");
    click(cx, "factory-delete-ticket-ok");
    assert_eq!(status(&api, b), None, "the store deleted it");
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ticket(b).is_none()), "and the board follows");
}

/// B9 (the prompt box answers questions about the page and the tickets): a question typed in the prompt box goes to the
/// Pilot with the board's snapshot and shows its answer in a card above the box, and files no goal; a goal still files.
#[gpui::test]
fn a_question_in_the_prompt_box_shows_the_answer_card_and_files_no_goal(cx: &mut TestAppContext) {
    // The ask runs on seq-shell's tokio workers (ask.rs), whose answer wakes this test's task: a loaded run (the Windows
    // runner) panicked "Detected activity on thread tokio-rt-worker" without this.
    cx.executor().allow_parking();
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let log = seen.clone();
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        cx.set_global(AskHook(Arc::new(move |q, snap| {
            log.lock().unwrap().push((q, snap));
            Box::pin(async { Ok("**Two** tickets need you.".to_string()) })
        })));
    });
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let before = cx.update(|_, cx| cx.global::<FactoryState>().tickets.len());
    let p = at(cx, super::board::GOAL_BOX);
    cx.simulate_click(p, Modifiers::none());
    cx.simulate_input("what is blocked?");
    cx.simulate_keystrokes("enter");
    for _ in 0..200 {
        cx.run_until_parked();
        if cx.debug_bounds(super::ask::ASK_CARD).is_some() && cx.update(|_, cx| cx.global::<FactoryState>().ask.as_ref().is_some_and(|c| c.answer.is_some())) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let card = cx.update(|_, cx| cx.global::<FactoryState>().ask.clone()).expect("the answer card");
    assert_eq!(card.question, "what is blocked?");
    assert_eq!(card.answer, Some(Ok("**Two** tickets need you.".to_string())));
    assert!(cx.debug_bounds(super::ask::ASK_CARD).is_some(), "the card is drawn");
    assert_eq!(cx.update(|_, cx| cx.global::<FactoryState>().tickets.len()), before, "a question files no goal");
    let asked = seen.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "what is blocked?");
    assert!(asked[0].1.lines().count() > 1 && asked[0].1.contains("#"), "the board snapshot goes with it: {}", asked[0].1);

    let close = at(cx, super::ask::ASK_CLOSE);
    cx.simulate_click(close, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ask.is_none()), "Close removes the card");

    let p = at(cx, super::board::GOAL_BOX);
    cx.simulate_click(p, Modifiers::none());
    cx.simulate_input("Fix the signup page");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(queued_titles(cx).contains(&"Fix the signup page".to_string()), "a goal still files a Queued card");
    assert!(cx.update(|_, cx| cx.global::<FactoryState>().ask.is_none()), "and asks nothing");
}

/// The ids of a column's cards, top to bottom, as the board draws them.
fn order_of(col: Column, cx: &mut VisualTestContext) -> Vec<i64> {
    cx.update(|_, cx| super::data::columns(&cx.global::<FactoryState>().tickets).into_iter().find(|(c, _)| *c == col).map(|(_, v)| v.iter().map(|t| t.id).collect()).unwrap_or_default())
}

/// Plan section 13, M4 (everything in general is draggable and moveable): a card held
/// over another in its column draws a line along the side it will land (the top of a card above it), and dropped there
/// takes that card's place; dropped back on itself nothing moves.
#[gpui::test]
fn a_card_dragged_onto_another_in_its_column_takes_its_place(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    cx.run_until_parked();
    let before = order_of(Column::Running, cx);
    assert!(before.len() >= 2, "the sample's Build column has two cards: {before:?}");
    let (first, second) = (before[0], before[1]);
    let (a, b) = (at(cx, &format!("ticket-card-{first}")), at(cx, &format!("ticket-card-{second}")));
    cx.simulate_mouse_down(b, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(b.x + px(4.), b.y - px(8.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(a, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let card = cx.debug_bounds(Box::leak(format!("ticket-card-{first}").into_boxed_str())).expect("the card under the pointer");
    let line = cx.debug_bounds(Box::leak(format!("ticket-drop-line-{first}").into_boxed_str())).expect("the line where it lands");
    assert!(line.top() >= card.top() && line.top() <= card.top() + px(4.), "along the top of the card it goes before: {line:?} in {card:?}");
    cx.simulate_mouse_up(a, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(order_of(Column::Running, cx)[..2], [second, first], "it took the first card's place");
    drag(cx, &format!("ticket-card-{second}"), &format!("ticket-card-{second}"));
    assert_eq!(order_of(Column::Running, cx)[..2], [second, first], "dropped on itself, nothing moves");
}

#[gpui::test]
fn at_1100_every_station_fits_and_at_720_the_board_scrolls_under_an_edge(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(|_, _| Nova::new(Route::Factory, Chrome::Mac));
    for (w, fits) in [(1404., true), (1100., true), (720., false)] {
        cx.simulate_resize(gpui::size(px(w), px(864.)));
        cx.run_until_parked();
        let board = cx.debug_bounds("factory-board").expect("the board is drawn");
        let shipped = cx.debug_bounds("factory-col-done").expect("Shipped is drawn");
        let queued = cx.debug_bounds("factory-col-queued").expect("Queued is drawn");
        assert!(f32::from(queued.size.width) >= super::board::COL_MIN, "{w}: a station keeps its floor");
        assert_eq!(shipped.right() <= board.right(), fits, "{w}: Shipped sits inside the page");
        assert_eq!(cx.debug_bounds(super::board::EDGE).is_some(), !fits, "{w}: a cut board shows its edge");
        let (mark, card) = (cx.debug_bounds("ticket-state-words").expect("the needs-you mark"), cx.debug_bounds("ticket-card-105").expect("its card"));
        assert!(mark.right() <= card.right() - px(8.), "{w}: the needs-you mark sits inside its card");
    }
}
