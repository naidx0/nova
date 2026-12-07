// The vendored gpui list's Infer sizing (`native/vendor/README.md`, "An Infer list lays its rows out once a frame"):
// a frame that skips the height pass must still size the list to its rows when they come out shorter than last
// frame's. gpui-pre's own tests do not build from the vendored snapshot, so they live here.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, list, px, size, Context, InteractiveElement, IntoElement, ListAlignment, ListSizingBehavior, ListState, ParentElement, Render, Styled,
    TestAppContext, VisualTestContext, Window,
};

/// An Infer list at the foot of a full-height column, bottom aligned, as the chat draws its thread. Row `ix` is
/// `heights[ix]` tall, or, when `wrap`, eight 100 px boxes wrapped to the list's width.
struct InferView {
    state: ListState,
    heights: Rc<RefCell<Vec<f32>>>,
    wrap: bool,
}

impl Render for InferView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (heights, wrap) = (self.heights.clone(), self.wrap);
        div().size_full().flex().flex_col().child(
            list(self.state.clone(), move |ix, _, _| {
                let row = div().debug_selector(move || format!("infer-row-{ix}"));
                if wrap {
                    row.w_full()
                        .flex()
                        .flex_wrap()
                        .children((0..8).map(|_| div().w(px(100.)).h(px(100.))))
                        .into_any_element()
                } else {
                    row.w_full().h(px(heights.borrow()[ix])).into_any_element()
                }
            })
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .w_full()
            .min_h(px(0.))
            .flex_shrink(1.),
        )
    }
}

fn infer_list(
    heights: Vec<f32>,
    wrap: bool,
    width: f32,
    cx: &mut TestAppContext,
) -> (ListState, Rc<RefCell<Vec<f32>>>, &mut VisualTestContext) {
    let state = ListState::new(heights.len(), ListAlignment::Bottom, px(600.));
    let heights = Rc::new(RefCell::new(heights));
    let (s, h) = (state.clone(), heights.clone());
    let (_, cx) = cx.add_window_view(move |_, _| InferView { state: s, heights: h, wrap });
    cx.simulate_resize(size(px(width), px(800.)));
    for _ in 0..3 {
        infer_frame(cx);
    }
    (state, heights, cx)
}

fn infer_frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// How far under the list's top its first row starts: a gap over the rows when the list is taller than they are.
/// `None` while the first row is scrolled out of the list.
fn first_row_gap(state: &ListState, cx: &mut VisualTestContext) -> Option<f32> {
    let top = cx.debug_bounds("infer-row-0")?.top();
    Some(f32::from(top - state.viewport_bounds().top()))
}

/// The rows shrink under the list's height after `remeasure` (a fold): the list is as tall as they are on the
/// first frame, not kept at last frame's height with a gap over the rows.
#[gpui::test]
fn infer_list_follows_rows_shrunk_by_remeasure(cx: &mut TestAppContext) {
    let (state, heights, cx) = infer_list(vec![85.; 10], false, 400., cx);
    assert!(first_row_gap(&state, cx).is_none_or(|g| g < 0.), "control: 850 px of rows overflow the 800 px list");
    *heights.borrow_mut() = vec![50.; 10];
    state.remeasure();
    infer_frame(cx);
    assert_eq!(first_row_gap(&state, cx), Some(0.), "the first frame after the fold");
}

/// The last row shrinks after `remeasure_items` (a streamed row settles shorter).
#[gpui::test]
fn infer_list_follows_a_row_shrunk_by_remeasure_items(cx: &mut TestAppContext) {
    let mut rows = vec![50.; 10];
    rows[9] = 400.;
    let (state, heights, cx) = infer_list(rows, false, 400., cx);
    assert!(first_row_gap(&state, cx).is_none_or(|g| g < 0.), "control: 850 px of rows overflow the 800 px list");
    heights.borrow_mut()[9] = 200.;
    state.remeasure_items(9..10);
    infer_frame(cx);
    assert_eq!(first_row_gap(&state, cx), Some(0.), "the first frame after the row settled");
}

/// A row shrinks with nothing invalidated (a theme or a size the view keeps itself): a frame may still draw with
/// last frame's height, but it asks for the next one, which corrects it.
#[gpui::test]
fn infer_list_asks_for_a_frame_when_its_rows_shrink_unannounced(cx: &mut TestAppContext) {
    let (state, heights, cx) = infer_list(vec![85.; 10], false, 400., cx);
    assert!(first_row_gap(&state, cx).is_none_or(|g| g < 0.), "control: 850 px of rows overflow the 800 px list");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    *heights.borrow_mut() = vec![50.; 10];
    infer_frame(cx);
    let gap = first_row_gap(&state, cx);
    let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(gap == Some(0.) || asked > 0, "a frame drew a {gap:?} px gap over the rows and asked for no next frame");
    infer_frame(cx);
    assert_eq!(first_row_gap(&state, cx), Some(0.), "the next frame");
}

/// The window widens: wrapped rows come out shorter at the new width on the first frame.
#[gpui::test]
fn infer_list_follows_rows_unwrapped_by_a_wider_window(cx: &mut TestAppContext) {
    let (state, _, cx) = infer_list(vec![0.; 5], true, 400., cx);
    assert!(first_row_gap(&state, cx).is_none_or(|g| g < 0.), "control: five 200 px rows overflow the 800 px list");
    cx.simulate_resize(size(px(800.), px(800.)));
    infer_frame(cx);
    assert_eq!(first_row_gap(&state, cx), Some(0.), "the first frame at the new width");
}


/// Rows that wrap at the list's width: a short list is as tall as its rows drawn at that width, so the first row
/// starts at its top. The height pass measured them unwrapped (max content), the list came out shorter than its rows,
/// and the first row was cut under the top.
#[gpui::test]
fn infer_list_sizes_wrapped_rows_at_their_width(cx: &mut TestAppContext) {
    let (state, _, cx) = infer_list(vec![0.; 3], true, 400., cx);
    assert_eq!(first_row_gap(&state, cx), Some(0.), "three 200 px rows in an 800 px column");
}
