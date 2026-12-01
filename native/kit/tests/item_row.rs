//! The one list row: whatever it ends in (nothing, a state, work under way, one or two buttons of any size, a control),
//! it is the same height, its lead is the same square tile or circle, and its buttons are the row size.
use gpui::{div, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::{glyph_tile, tile, Button, ButtonKind, End, ItemRow, Lead, StatusMark, ITEM_H, TILE};
use nova_kit::theme::ActiveTheme;

struct Host;
impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let big = Button::setting("big", "Sign in", ButtonKind::Secondary).large();
        let two = vec![Button::setting("up", "Update", ButtonKind::Secondary), Button::setting("go", "Connect", ButtonKind::Secondary).large()];
        div()
            .w(gpui::px(560.))
            .flex()
            .flex_col()
            .child(ItemRow::new("r-none", Lead::Tile(glyph_tile("folder", &t)), "Folder"))
            .child(ItemRow::new("r-status", Lead::Tile(glyph_tile("monitor", &t)), "Screen Recording").line("On this computer", &t).end(End::Status(StatusMark::ok("s", "Allowed"))))
            .child(ItemRow::new("r-busy", Lead::Tile(tile(div(), &t)), "Codex").end(End::Busy("Checking".into())))
            .child(ItemRow::new("r-big", Lead::Tile(glyph_tile("globe", &t)), "Chrome").line("Needs one Allow", &t).end(End::Buttons(vec![big])))
            .child(ItemRow::new("r-two", Lead::Tile(glyph_tile("terminal", &t)), "Cursor Agent").end(End::Buttons(two)))
            .child(ItemRow::new("r-face", Lead::Face(div().size(gpui::px(32.)).into_any_element()), "Shipper").end(End::Control(div().size(gpui::px(16.)).into_any_element())))
    }
}

fn host(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(|_, _| Host);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx
}

fn css(v: gpui::Pixels) -> f32 {
    f32::from(v) / f32::from(nova_kit::units::u(1.))
}

const ROWS: [&str; 6] = ["r-none", "r-status", "r-busy", "r-big", "r-two", "r-face"];

#[gpui::test]
fn every_row_is_one_height(cx: &mut TestAppContext) {
    let cx = host(cx);
    for r in ROWS {
        let b = cx.debug_bounds(r).unwrap_or_else(|| panic!("{r} drawn"));
        assert_eq!(css(b.size.height), ITEM_H, "{r}");
    }
}

#[gpui::test]
fn row_buttons_are_the_small_size_whatever_they_were_built_as(cx: &mut TestAppContext) {
    let cx = host(cx);
    for b in ["r-big-button-0", "r-two-button-0", "r-two-button-1"] {
        let h = css(cx.debug_bounds(b).unwrap_or_else(|| panic!("button {b}")).size.height);
        assert_eq!(h, nova_kit::controls::PillSize::Small.height(), "{b}");
    }
}

#[gpui::test]
fn a_state_end_is_a_glyph_and_a_word(cx: &mut TestAppContext) {
    let cx = host(cx);
    assert!(cx.debug_bounds("status-s-label").is_some(), "the word");
    let mark = cx.debug_bounds("status-s-mark").expect("the mark");
    assert_eq!(css(mark.size.width), nova_kit::controls::STATUS_GLYPH, "a glyph, not the 6 px dot");
}

#[gpui::test]
fn titles_start_at_one_x(cx: &mut TestAppContext) {
    let cx = host(cx);
    let xs: Vec<f32> = ROWS.iter().map(|r| css(cx.debug_bounds(Box::leak(format!("{r}-title").into_boxed_str())).unwrap().origin.x)).collect();
    assert!(xs.windows(2).all(|w| w[0] == w[1]), "{xs:?}");
    assert_eq!(xs[0], nova_kit::controls::ITEM_TEXT_X, "past the {TILE} lead");
}
