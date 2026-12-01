//! #1029 review (PR 1267): the drawn ring shows on keyboard focus only (never after a click, gone on a mouse move and
//! a blur), Tab reaches each control once in drawing order without moving layout, and a stage pose ends when replaced.
use gpui::{
    div, px, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyUpEvent, Keystroke, Modifiers,
    ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext, Window,
};
use nova_kit::controls::{chip, focus, ListRow, Segmented, Slider, Toggle};
use nova_kit::overlays::GlyphButton;

struct Stage {
    root: FocusHandle,
    gone: bool,
}

const HOSTS: [(&str, &str); 7] = [
    ("h-chip", "v-chip-focus-ring"),
    ("h-toggle", "v-toggle-focus-ring"),
    ("h-seg", "v-seg-focus-ring"),
    ("h-row", "v-row-focus-ring"),
    ("h-slider", "v-slider-focus-ring"),
    ("h-glyph", "v-glyph-focus-ring"),
    ("h-pill", "v-pill-focus-ring"),
];

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let host = |name: &'static str, e: gpui::AnyElement| div().debug_selector(move || name.into()).child(e);
        let root = div()
            .size_full()
            .p(px(20.))
            .track_focus(&self.root)
            .on_key_down(|ev, window, cx| {
                if focus::tab_keys(ev, window, cx) {
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .items_start()
            // no gap: a ring that took layout space would push the next host down
            .child(host("h-top", div().w(px(50.)).h(px(10.)).into_any_element()));
        if self.gone {
            return root;
        }
        root.child(host("h-chip", chip("v-chip", "Design").on_click(|_, _, _| {}).into_any_element()))
            .child(host("h-toggle", Toggle::new("v-toggle", false).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-seg", Segmented::view("v-seg", ["Day", "Week"], 0).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-row", ListRow::new("v-row", "Inbox").on_click(|_, _, _| {}).into_any_element()).w(px(200.)))
            .child(host("h-slider", Slider::new("v-slider", 0.5, 10, 100.).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-glyph", GlyphButton::secondary("v-glyph", "Retry").on_click(|_, _, _| {}).into_any_element()))
            .child(host("h-pill", GlyphButton::primary("v-pill", "Start").pill().on_click(|_, _, _| {}).into_any_element()))
            .child(host("h-bottom", div().w(px(50.)).h(px(10.)).into_any_element()))
    }
}

fn key(cx: &mut VisualTestContext, k: &'static str) {
    cx.simulate_keystrokes(k);
    let ks = Keystroke::parse(k).unwrap();
    cx.update(|window, cx| window.dispatch_event(gpui::PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx));
    cx.run_until_parked();
    redraw(cx);
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn setup(cx: &mut TestAppContext) -> (gpui::Entity<Stage>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(|_, cx| Stage { root: cx.focus_handle(), gone: false });
    cx.update(|window, cx| {
        let f = view.read(cx).root.clone();
        window.focus(&f, cx);
        window.draw(cx).clear(cx);
    });
    (view, cx)
}

fn shown(cx: &mut VisualTestContext) -> Vec<&'static str> {
    HOSTS.iter().filter(|(_, sel)| cx.debug_bounds(sel).is_some()).map(|(_, sel)| *sel).collect()
}

fn layout(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    ["h-top", "h-chip", "h-toggle", "h-seg", "h-row", "h-slider", "h-glyph", "h-pill", "h-bottom"]
        .iter()
        .map(|h| cx.debug_bounds(h).unwrap_or_else(|| panic!("{h} drawn")))
        .collect()
}

fn centre(b: Bounds<Pixels>) -> gpui::Point<Pixels> {
    b.center()
}

/// Lens 1 + 3: Tab reaches each control once, in drawing order, with exactly one ring; no ring ever moves a host.
#[gpui::test]
fn tab_walks_each_control_once_in_order_and_never_moves_layout(cx: &mut TestAppContext) {
    let (_view, cx) = setup(cx);
    assert!(shown(cx).is_empty(), "no ring before any key");
    let rest = layout(cx);
    let mut order = Vec::new();
    for _ in 0..HOSTS.len() {
        key(cx, "tab");
        let s = shown(cx);
        assert_eq!(s.len(), 1, "exactly one ring per Tab: {s:?}");
        order.push(s[0]);
        assert_eq!(layout(cx), rest, "{} shown: no host moved or resized", s[0]);
    }
    let want: Vec<&str> = HOSTS.iter().map(|h| h.1).collect();
    assert_eq!(order, want, "one stop per control, drawing order");
    // Shift-Tab walks back the same way.
    let mut back = Vec::new();
    for _ in 0..HOSTS.len() - 1 {
        key(cx, "shift-tab");
        back.push(shown(cx)[0]);
    }
    let mut rev: Vec<&str> = want[..HOSTS.len() - 1].to_vec();
    rev.reverse();
    assert_eq!(back, rev);
}

/// Lens 1: a click focuses the control but draws no ring; the next Tab moves on from it and draws that ring.
#[gpui::test]
fn click_focuses_without_a_ring(cx: &mut TestAppContext) {
    let (_view, cx) = setup(cx);
    let chip_b = cx.debug_bounds("h-chip").unwrap();
    cx.simulate_click(centre(chip_b), Modifiers::none());
    redraw(cx);
    assert!(shown(cx).is_empty(), "a click draws no ring: {:?}", shown(cx));
    let focused_after_click = cx.update(|window, cx| window.focused(cx));
    assert!(focused_after_click.is_some(), "the click focused something");
    key(cx, "tab");
    assert_eq!(shown(cx), vec!["v-toggle-focus-ring"], "the click had focused the chip: Tab moves on to the toggle");
    // a click on the slider (another control) also leaves no ring
    let sb = cx.debug_bounds("h-slider").unwrap();
    cx.simulate_click(centre(sb), Modifiers::none());
    redraw(cx);
    assert!(shown(cx).is_empty(), "click on the slider: no ring: {:?}", shown(cx));
}

/// Lens 1: the ring goes on blur and on a mouse move (focus-visible), and comes back on the next key.
#[gpui::test]
fn ring_goes_on_blur_and_mouse_move(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    key(cx, "tab");
    key(cx, "tab");
    assert_eq!(shown(cx), vec!["v-toggle-focus-ring"]);
    cx.simulate_mouse_move(gpui::point(px(400.), px(5.)), None, Modifiers::none());
    redraw(cx);
    assert!(shown(cx).is_empty(), "a mouse move hides the ring: {:?}", shown(cx));
    key(cx, "tab");
    assert_eq!(shown(cx), vec!["v-seg-focus-ring"]);
    cx.update(|window, cx| {
        let f = view.read(cx).root.clone();
        window.focus(&f, cx);
    });
    redraw(cx);
    assert!(shown(cx).is_empty(), "blur (focus back to the root): no ring: {:?}", shown(cx));
}

/// A stage's pose shows the ring with no keyboard focus, and the next pose replaces it: `pose_focused(&[])` ends it,
/// so a control that shares a posed id draws no ring once the stage is gone.
#[gpui::test]
fn a_pose_shows_the_ring_until_it_is_replaced(cx: &mut TestAppContext) {
    let (_view, cx) = setup(cx);
    focus::pose_focused(&["v-chip", "v-row"]);
    redraw(cx);
    assert_eq!(shown(cx), vec!["v-chip-focus-ring", "v-row-focus-ring"], "posed: ringed with no keyboard focus");
    focus::pose_focused(&["v-row"]);
    redraw(cx);
    assert_eq!(shown(cx), vec!["v-row-focus-ring"], "a new pose replaces the old one");
    focus::pose_focused(&[]);
    redraw(cx);
    assert!(shown(cx).is_empty(), "an empty pose ends it: {:?}", shown(cx));
    assert!(!focus::posed("v-row"));
}
