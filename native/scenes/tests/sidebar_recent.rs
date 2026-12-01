//! Contract change (owner: "Recent: not even a big fan of this, we can get rid of that."):
//! the sidebar draws no Recent block (it was walk 1255 S1's places opened that no row above shows). The places the
//! person opened are still kept, newest first: Search lists them before anything is typed.

use gpui::{TestAppContext, VisualTestContext};
use nova_scenes::pages::foundations::settings;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn the_sidebar_draws_no_recent_block(cx: &mut TestAppContext) {
    nova_kit::motion::set_rest(true);
    cx.update(nova_kit::theme::init);
    // Control: the staged places opened are ones the sidebar hides, which Recent used to list.
    nova_scenes::fixtures::stage_recent();
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    assert!(vcx.debug_bounds("section-title-0").is_some(), "the sections draw");
    assert!(vcx.debug_bounds("recent-title").is_none(), "no Recent label");
    assert!(vcx.debug_bounds("sb-recent-0").is_none(), "no Recent rows");
}

/// On a real store the opens are still saved (Search reads them), and no Recent block comes of them.
#[gpui::test]
fn opened_places_are_kept_for_search_and_draw_no_block(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("sidebar-recent-real");
    let api = booted.api.clone();
    std::env::set_var("SEQUENCE_DATA", &booted.paths.data);
    settings::enable_for_this_test();
    let ids: Vec<i64> = (0..7).map(|i| api.create_thread(format!("Chat {i}"), "claude".into(), None, None, None).unwrap()).collect();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.update(|window, _| window.activate_window());
    frame(vcx);
    let go = |vcx: &mut VisualTestContext, r: Route| {
        vcx.update(|w, cx| nova.update(cx, |n, cx| n.go_to(r, w, cx)));
        frame(vcx);
        frame(vcx);
    };
    let key = |id: i64| nova_scenes::real::thread_key(id);
    for id in [ids[0], ids[1]] {
        go(vcx, Route::Channel(key(id).into()));
    }
    go(vcx, Route::Home);
    assert_eq!(nova_scenes::real::recent_opened(), [key(ids[1]), key(ids[0])].map(gpui::SharedString::from), "the opens are saved");
    assert!(vcx.debug_bounds("recent-title").is_none() && vcx.debug_bounds("sb-recent-0").is_none(), "and draw no Recent block");
    settings::isolate();
}
