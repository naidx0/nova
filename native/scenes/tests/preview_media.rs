//! Max, Nov 22 2026: "the preview pane should render video, 3D, data, side by side with the chat". The pane opens a
//! video with its player, a glb model as a shaded view turned by dragging, and a JSON list of records as a table.

use gpui::{px, size, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::pages::surfaces::scene_route;
use nova_scenes::Nova;
use nova_shell::Chrome;

fn open<'a>(cx: &'a mut TestAppContext, key: &str) -> &'a mut VisualTestContext {
    cx.update(|cx| nova_kit::theme::init(cx));
    let route = scene_route(key);
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    }
    vcx
}

#[gpui::test]
fn a_json_list_of_records_opens_as_a_table_with_tree_and_raw_a_click_away(cx: &mut TestAppContext) {
    let cx = open(cx, "file/data/launches.json");
    let table = cx.debug_bounds("json-table").expect("a list of records reads as a table");
    assert!(f32::from(table.size.width) > 300.0, "the table spans the pane: {table:?}");
    assert!(cx.debug_bounds("json-mode-seg2").is_some(), "Table, Tree and Raw");
    let tree = cx.debug_bounds("json-mode-seg1").expect("the Tree segment");
    cx.simulate_click(tree.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("json-table").is_none(), "Tree shows the document, not the table");
}

#[gpui::test]
fn a_json_document_that_is_not_records_keeps_tree_and_raw(cx: &mut TestAppContext) {
    let cx = open(cx, "file/config/site.json");
    assert!(cx.debug_bounds("json-table").is_none(), "a config object is not a table");
    assert!(cx.debug_bounds("json-mode-seg1").is_some() && cx.debug_bounds("json-mode-seg2").is_none(), "only Tree and Raw");
}

#[gpui::test]
fn a_glb_model_draws_in_the_pane_and_turns_under_a_drag(cx: &mut TestAppContext) {
    let cx = open(cx, "file/models/rocket.glb");
    let view = cx.debug_bounds("model-view").expect("the model draws in the pane");
    assert!((f32::from(view.size.width) - nova_scenes::pages::surfaces::MODEL_VIEW_W).abs() < 1.0 && (f32::from(view.size.height) - nova_scenes::pages::surfaces::MODEL_VIEW_H).abs() < 1.0, "{view:?}");
    let stats = cx.debug_bounds("model-stats").expect("its size under it");
    assert!(stats.top() >= view.bottom(), "the size line is under the view");
    let before = nova_scenes::pages::surfaces::model_last_turn().expect("a frame was drawn");
    let c = view.center();
    cx.simulate_mouse_down(c, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(gpui::point(c.x + px(90.), c.y), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(gpui::point(c.x + px(90.), c.y), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let after = nova_scenes::pages::surfaces::model_last_turn().unwrap();
    assert!((after.0 - before.0 - std::f32::consts::FRAC_PI_4).abs() < 0.01 && (after.1 - before.1).abs() < 0.01, "a 90 point drag is an eighth turn: {before:?} -> {after:?}");
}

#[gpui::test]
fn a_video_opens_with_its_player(cx: &mut TestAppContext) {
    let cx = open(cx, "file/media/launch-film-v3.mp4");
    assert!(cx.debug_bounds("media-play").is_some(), "the play button over the poster");
}
