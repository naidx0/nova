//! 1040: the Pilots list is roomy (Grok bots, refs/03) and every step of New Pilot has Back. The template step and its
//! one-line descriptions left with the stepper (ui-r4 finding 17): the job step's sentence picks the preset now.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::describe;
use nova_scenes::pages::settings::pilots::LIST_ROW_HEIGHT;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open<'a>(cx: &'a mut TestAppContext, route: &str) -> (gpui::Entity<Nova>, &'a mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let route = Route::SettingsPage(route.into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Win));
    vcx.run_until_parked();
    (nova, vcx)
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

fn route(nova: &gpui::Entity<Nova>, cx: &mut VisualTestContext) -> Route {
    cx.update(|_, cx| nova.read(cx).route.clone())
}

/// Row height and gap, measured: each Pilot row stands the kit's list-row height, and the rows touch (a hairline, no
/// gap) so the list reads as one card. Contract change: the rows were 64, taller than every other Settings list; every
/// list now shares one row height (56), so a page of lists reads as one system.
#[gpui::test]
fn the_pilots_list_rows_are_the_kit_row_with_a_hairline_between(cx: &mut TestAppContext) {
    let (_nova, cx) = open(cx, "pilots");
    let slugs: Vec<String> = cx.update(|_, cx| cx.global::<Ui>().pilots().into_iter().map(|c| c.slug.to_string()).collect());
    assert!(slugs.len() >= 2, "the sample list has rows: {slugs:?}");
    let rows: Vec<_> = slugs.iter().map(|s| cx.debug_bounds(Box::leak(format!("pilot-{s}").into_boxed_str())).expect("a Pilot row")).collect();
    assert_eq!(LIST_ROW_HEIGHT, nova_kit::controls::ITEM_H);
    assert_eq!(f32::from(rows[0].size.height), nova_kit::controls::ITEM_H, "a row is the kit's list-row height");
    assert_eq!(f32::from(rows[1].top() - rows[0].bottom()), 0.0, "rows touch: the gap is the hairline inside the row");
}

/// Back on every step: forward through each step of the flow and Back through them again, to the Pilots list.
/// Contract change (ui-r4 finding 17): the one flow keeps its steps in its own state, not in routes, so the walk reads
/// the step it is on; the route stays "pilots/new" until Back leaves the first step.
#[gpui::test]
fn every_new_pilot_step_has_back_and_it_returns_to_the_previous_step(cx: &mut TestAppContext) {
    let booted = nova_data::testing::boot_temp("1040-back");
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
        describe::reset(cx);
    });
    let (nova, cx) = open(cx, "pilots/new");
    // Contract change (owner, Nov 29: chat-style setup is dropped): New Pilot is one form, so there is no step to go
    // back to; Cancel leaves it for the list, making nothing.
    assert!(cx.debug_bounds("describe-form").is_some(), "the one form");
    assert_eq!(route(&nova, cx), Route::SettingsPage("pilots/new".into()));
    click(cx, "describe-cancel");
    assert_eq!(route(&nova, cx), Route::SettingsPage("pilots".into()), "Cancel returns to the list");
}
